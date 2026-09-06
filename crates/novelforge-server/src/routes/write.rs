//! v2 写章端点：HTTP 解析 + 调用 engine 编排层 + 响应映射。
//!
//! 章节计划构建、writer prompt 工程、“配置 → provider → 执行”调用链与
//! 写后状态落库位于 `novelforge_engine::orchestration`（ARCH-01）。

use crate::app::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::Json as ExtractJson;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use novelforge_core::api::StartWriteChapterRequest;
use novelforge_core::errors::CoreError;
use novelforge_core::ids::ChapterId;
use novelforge_core::ids::JobId;
use novelforge_core::ids::NovelId;
use novelforge_engine::orchestration::annotate_v2_write_job;
use novelforge_engine::orchestration::build_v2_chapter_plan;
use novelforge_engine::orchestration::chapter_plan_known_facts;
use novelforge_engine::orchestration::dispatch_write_chapter_command;
use novelforge_engine::orchestration::dispatch_write_chapter_command_with_target;
use novelforge_engine::orchestration::load_v2_write_target;
use novelforge_engine::orchestration::persist_configured_write_chapter;
use novelforge_engine::orchestration::record_v2_post_write_state;
use novelforge_engine::workflow::SubmittedSceneDraft;
use novelforge_engine::workflow::WorkflowResult;
use novelforge_engine::write_command::SubmittedWriteChapterCommand;
use serde::Serialize;

use super::bad_request;
use super::internal_error;
use super::validation_error;
use super::CoreErrorResponse;

#[derive(Debug, Serialize)]
pub struct WriteChapterResponse {
    job_id: JobId,
    accepted_scene_count: usize,
    blocked_scene_count: usize,
}

#[derive(Debug, Serialize)]
pub struct WriteChapterErrorResponse {
    error: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    retryable: Option<bool>,
}

pub async fn write_chapter(
    State(state): State<AppState>,
    request: Result<ExtractJson<StartWriteChapterRequest>, JsonRejection>,
) -> Response {
    match request {
        Ok(ExtractJson(request)) => {
            if request.scene_drafts.is_empty() {
                return bad_request("empty_scene_drafts");
            }
            if let Err(error) = request.validate() {
                return validation_error(error);
            }

            let submissions = request
                .scene_drafts
                .into_iter()
                .filter(|draft| !draft.text.trim().is_empty())
                .map(|draft| SubmittedSceneDraft {
                    scene_id: draft.scene_id,
                    text: draft.text,
                })
                .collect::<Vec<_>>();

            if submissions.is_empty() {
                bad_request("empty_scene_drafts")
            } else {
                let command = SubmittedWriteChapterCommand {
                    novel_id: request.novel_id,
                    idempotency_key: request.idempotency_key,
                    submissions,
                    context_facts: Vec::new(),
                };
                let outcome = dispatch_write_chapter_command(&state.pool, command).await;
                write_chapter_response(outcome.map(|result| WorkflowResult {
                    job_id: result.job_id,
                    accepted_scene_count: result.accepted_scene_count,
                    blocked_scene_count: result.blocked_scene_count,
                }))
            }
        }
        Err(JsonRejection::MissingJsonContentType(_)) => {
            write_chapter_response(persist_configured_write_chapter(&state.pool).await)
        }
        Err(rejection) => rejection.into_response(),
    }
}

pub async fn write_v2_chapter(
    State(state): State<AppState>,
    Path((novel_id, chapter_id)): Path<(String, String)>,
    ExtractJson(request): ExtractJson<StartWriteChapterRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let Ok(chapter_uuid) = chapter_id.parse() else {
        return bad_request("invalid_chapter_id");
    };
    let novel_id = NovelId(novel_uuid);
    let chapter_id = ChapterId(chapter_uuid);

    // 小说/章节存在性与存储可用性由 engine 以 CoreError 表达（ARCH-05），
    // 经统一映射转为 404/500 响应。
    let chapter = match load_v2_write_target(&state.pool, novel_id, chapter_id).await {
        Ok(chapter) => chapter,
        Err(error) => return CoreErrorResponse::from(error).into_response(),
    };

    if request
        .novel_id
        .is_some_and(|request_novel_id| request_novel_id != novel_id)
    {
        return bad_request("novel_id_mismatch");
    }
    if request.scene_drafts.is_empty() {
        return bad_request("empty_scene_drafts");
    }
    if let Err(error) = request.validate() {
        return validation_error(error);
    }
    let submissions = submitted_scene_drafts(request.scene_drafts);
    if submissions.is_empty() {
        return bad_request("empty_scene_drafts");
    }

    let chapter_plan = match build_v2_chapter_plan(&state.pool, novel_id, &chapter).await {
        Ok(plan) => plan,
        Err(error) => {
            tracing::error!(error = %error, "failed to build v2 chapter plan");
            return internal_error("chapter_plan_unavailable");
        }
    };
    let target_chars = chapter_plan["length_target"]["max"]
        .as_u64()
        .or_else(|| chapter_plan["length_target"]["min"].as_u64())
        .unwrap_or(7_000) as u32;
    let command = SubmittedWriteChapterCommand {
        novel_id: Some(novel_id),
        idempotency_key: request.idempotency_key,
        submissions,
        context_facts: chapter_plan_known_facts(&chapter_plan),
    };
    let chapter_plan_for_payload = chapter_plan.clone();
    let outcome =
        dispatch_write_chapter_command_with_target(&state.pool, command, target_chars).await;

    match outcome {
        Ok(result) => {
            if let Err(error) = annotate_v2_write_job(
                &state.pool,
                result.job_id,
                chapter_id,
                chapter_plan_for_payload.clone(),
            )
            .await
            {
                tracing::error!(error = %error, "failed to annotate v2 write job");
                return internal_error("write_chapter_failed");
            }
            if let Err(error) = record_v2_post_write_state(
                &state.pool,
                novel_id,
                chapter_id,
                &chapter_plan_for_payload,
            )
            .await
            {
                tracing::error!(error = %error, "failed to record v2 post-write state");
                return internal_error("write_chapter_failed");
            }
            write_chapter_response(Ok(WorkflowResult {
                job_id: result.job_id,
                accepted_scene_count: result.accepted_scene_count,
                blocked_scene_count: result.blocked_scene_count,
            }))
        }
        Err(error) => write_chapter_response(Err(error)),
    }
}

fn submitted_scene_drafts(
    drafts: Vec<novelforge_core::api::SceneDraftSubmission>,
) -> Vec<SubmittedSceneDraft> {
    drafts
        .into_iter()
        .filter(|draft| !draft.text.trim().is_empty())
        .map(|draft| SubmittedSceneDraft {
            scene_id: draft.scene_id,
            text: draft.text,
        })
        .collect()
}

fn write_chapter_response(result: anyhow::Result<WorkflowResult>) -> Response {
    match result {
        Ok(result) => (
            StatusCode::OK,
            Json(WriteChapterResponse {
                job_id: result.job_id,
                accepted_scene_count: result.accepted_scene_count,
                blocked_scene_count: result.blocked_scene_count,
            }),
        )
            .into_response(),
        Err(error) => match error.downcast::<CoreError>() {
            // engine 以 CoreError 表达的用户可见错误（如 provider_unavailable）
            // 走统一映射；其余保持既有分类逻辑。
            Ok(core_error) => CoreErrorResponse::from(core_error).into_response(),
            Err(error) => {
                tracing::error!(error = %error, "write_chapter workflow failed");
                let (status, response) = classify_write_chapter_error(&error);

                (status, Json(response)).into_response()
            }
        },
    }
}

fn classify_write_chapter_error(error: &anyhow::Error) -> (StatusCode, WriteChapterErrorResponse) {
    let message = error.to_string().to_lowercase();
    if message.contains("provider http 429")
        || message.contains("\"code\":\"1309\"")
        || message.contains("plan")
        || message.contains("quota")
    {
        return (
            StatusCode::BAD_GATEWAY,
            WriteChapterErrorResponse {
                error: "provider_quota_or_plan_unavailable",
                retryable: Some(false),
            },
        );
    }

    (
        StatusCode::INTERNAL_SERVER_ERROR,
        WriteChapterErrorResponse {
            error: "write_chapter_failed",
            retryable: None,
        },
    )
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use serde_json::Value;

    use super::*;

    #[tokio::test]
    async fn write_chapter_error_response_hides_internal_details() {
        let response =
            write_chapter_response(Err(anyhow::anyhow!("provider secret: sk-test-internal")));

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let body_text = String::from_utf8(body.to_vec()).expect("body should be UTF-8");
        let json: Value = serde_json::from_str(&body_text).expect("body should be JSON");

        assert_eq!(json, serde_json::json!({ "error": "write_chapter_failed" }));
        assert!(!body_text.contains("sk-test-internal"));
    }

    #[tokio::test]
    async fn write_chapter_error_response_classifies_provider_quota_errors() {
        let response = write_chapter_response(Err(anyhow::anyhow!(
            "{}",
            r#"provider HTTP 429 Too Many Requests: {"error":{"code":"1309","message":"plan expired","secret":"sk-test-internal"}}"#
        )));

        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let body_text = String::from_utf8(body.to_vec()).expect("body should be UTF-8");
        let json: Value = serde_json::from_str(&body_text).expect("body should be JSON");

        assert_eq!(json["error"], "provider_quota_or_plan_unavailable");
        assert_eq!(json["retryable"], false);
        assert!(!body_text.contains("sk-test-internal"));
    }

    #[tokio::test]
    async fn write_chapter_error_response_maps_core_errors() {
        let response = write_chapter_response(Err(CoreError::ProviderUnavailable {
            code: "provider_unavailable",
        }
        .into()));

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["error"], "provider_unavailable");
    }
}
