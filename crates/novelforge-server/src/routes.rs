use axum::{
    extract::{rejection::JsonRejection, Json as ExtractJson, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use novelforge_core::api::{CurrentReadModel, StartWriteChapterRequest};
use novelforge_core::ids::JobId;
use novelforge_core::models::{AuditSeverity, FinalVerdict, RiskAction};
use novelforge_engine::{
    demo_runtime::{
        load_or_rebuild_demo_read_model, persist_mock_write_chapter,
        persist_submitted_write_chapter_command, SubmittedWriteChapterCommand,
    },
    workflow::{SubmittedSceneDraft, WorkflowResult},
};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::app::AppState;

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    status: &'static str,
}

#[derive(Debug, Serialize)]
pub struct WriteChapterResponse {
    job_id: JobId,
    accepted_scene_count: usize,
    blocked_scene_count: usize,
}

#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    error: &'static str,
}

#[derive(Debug, Serialize)]
pub struct ReviewResponse {
    final_verdict: &'static str,
    fatal_findings: usize,
    risk_score: Option<u8>,
    risk_action: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct SettingsResponse {
    provider_kind: &'static str,
    api_key_configured: bool,
}

pub async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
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
                write_chapter_response(
                    persist_submitted_write_chapter_command(
                        &state.pool,
                        SubmittedWriteChapterCommand {
                            idempotency_key: request.idempotency_key,
                            submissions,
                        },
                    )
                    .await
                    .map(|result| WorkflowResult {
                        job_id: result.job_id,
                        accepted_scene_count: result.accepted_scene_count,
                        blocked_scene_count: result.blocked_scene_count,
                    }),
                )
            }
        }
        Err(JsonRejection::MissingJsonContentType(_)) => {
            write_chapter_response(persist_mock_write_chapter(&state.pool).await)
        }
        Err(rejection) => rejection.into_response(),
    }
}

fn bad_request(error: &'static str) -> Response {
    (StatusCode::BAD_REQUEST, Json(ErrorResponse { error })).into_response()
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
        Err(error) => {
            tracing::error!(error = %error, "write_chapter workflow failed");

            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "write_chapter_failed",
                }),
            )
                .into_response()
        }
    }
}

pub async fn current_read_model(State(state): State<AppState>) -> Response {
    match load_current_read_model_response(&state.pool).await {
        Ok(read_model) => (StatusCode::OK, Json(read_model)).into_response(),
        Err(response) => response,
    }
}

pub async fn current_review(State(state): State<AppState>) -> Response {
    let read_model = match load_current_read_model_response(&state.pool).await {
        Ok(read_model) => read_model,
        Err(response) => return response,
    };
    let verdict = read_model.latest_verdict.as_ref();
    let fatal_findings = verdict
        .map(|verdict| {
            verdict
                .accepted_findings
                .iter()
                .filter(|finding| finding.severity == AuditSeverity::Fatal)
                .count()
        })
        .unwrap_or(0);

    (
        StatusCode::OK,
        Json(ReviewResponse {
            final_verdict: verdict
                .map(|verdict| final_verdict_label(&verdict.final_verdict))
                .unwrap_or("pass"),
            fatal_findings,
            risk_score: read_model.latest_risk.as_ref().map(|risk| risk.score),
            risk_action: read_model
                .latest_risk
                .as_ref()
                .map(|risk| risk_action_label(&risk.action)),
        }),
    )
        .into_response()
}

fn final_verdict_label(verdict: &FinalVerdict) -> &'static str {
    match verdict {
        FinalVerdict::Pass => "pass",
        FinalVerdict::Revise => "revise",
        FinalVerdict::HumanReview => "human_review",
        FinalVerdict::Blocked => "blocked",
    }
}

fn risk_action_label(action: &RiskAction) -> &'static str {
    match action {
        RiskAction::AutoContinue => "auto_continue",
        RiskAction::AutoReview => "auto_review",
        RiskAction::EscalateAudit => "escalate_audit",
        RiskAction::PauseForHuman => "pause_for_human",
    }
}

async fn load_current_read_model_response(pool: &SqlitePool) -> Result<CurrentReadModel, Response> {
    match load_or_rebuild_demo_read_model(pool).await {
        Ok(Some(model)) => Ok(model),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "demo_not_seeded",
            }),
        )
            .into_response()),
        Err(error) => {
            tracing::error!(error = %error, "failed to load current read model");
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "read_model_unavailable",
                }),
            )
                .into_response())
        }
    }
}

pub async fn settings() -> Json<SettingsResponse> {
    Json(SettingsResponse {
        provider_kind: "mock",
        api_key_configured: false,
    })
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
}
