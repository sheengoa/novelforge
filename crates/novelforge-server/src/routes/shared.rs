//! 跨领域共享的私有辅助：错误响应构造、时间与路径解析、CSV/JSON 辅助、provider 构造、WS 广播等。

use crate::app::AppState;
use crate::ws::V2WsFrame;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use novelforge_core::api::ChapterAnnotationDto;
use novelforge_core::api::ChapterResponse;
use novelforge_core::api::ProviderSettingsRequest;
use novelforge_core::api::SettingsResponse;
use novelforge_core::api::ValidationError;
use novelforge_core::errors::CoreError;
use novelforge_core::ids::ChapterId;
use novelforge_core::ids::NovelId;
use novelforge_llm::provider::LlmProvider;
use serde::Serialize;
use time::OffsetDateTime;

#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    pub(crate) error: &'static str,
}

pub(crate) fn default_legacy_dossier_with_premise(content: &str) -> serde_json::Value {
    serde_json::json!({
        "status": "draft",
        "premise": content.lines().next().unwrap_or(content).chars().take(240).collect::<String>(),
        "genre": "",
        "protagonist": "",
        "protagonist_identity": "",
        "protagonist_goal": "",
        "core_conflict": "",
        "antagonist": "",
        "conflict_goal": "",
        "failure_stakes": "",
        "setting": "",
        "world_rules": [],
        "world_rules_not_applicable": false,
        "content_boundaries": "",
        "tone": "",
        "taboos": [],
        "pending_notes": [],
        "pending_field_candidates": [],
        "pending_story_candidates": [],
        "validation_errors": [],
    })
}

pub(crate) fn broadcast_pending_intervention(
    state: &AppState,
    row: &novelforge_store::interventions::InterventionRow,
) {
    if row.status != "pending" {
        return;
    }

    let _ = state
        .intervention_events
        .send(V2WsFrame::InterventionCreated {
            intervention_id: row.id.to_string(),
            novel_id: row.novel_id.0.to_string(),
            chapter_id: row.chapter_id.map(|chapter_id| chapter_id.0.to_string()),
            point: row.point.clone(),
            label: row.label.clone(),
            status: row.status.clone(),
        });
}

pub(crate) fn build_provider_from_settings(
    settings: ProviderSettingsRequest,
) -> anyhow::Result<Box<dyn LlmProvider>> {
    // provider 构造的唯一实现位于 engine 编排层（ARCH-01），此处仅为
    // 尚未下沉的路由（legacy agent chat、预览生成）保留入口。
    novelforge_engine::orchestration::build_provider_from_settings(settings)
}

pub(crate) fn default_provider_settings() -> ProviderSettingsRequest {
    novelforge_engine::orchestration::default_provider_settings()
}

/// [`CoreError`] 的 HTTP 响应包装（ARCH-05）：把核心错误类别映射为状态码，
/// 响应体形态与既有 `bad_request`/`not_found`/`internal_error` 完全一致，
/// 即 `{"error": <code>}`。
///
/// 说明：`CoreError` 与 axum 的 `Response` 均为外部类型，受孤儿规则约束，
/// 无法在 server 直接实现 `From<CoreError> for Response` 或
/// `IntoResponse for CoreError`，故用本地 newtype 承载该映射。
pub(crate) struct CoreErrorResponse(CoreError);

impl From<CoreError> for CoreErrorResponse {
    fn from(error: CoreError) -> Self {
        Self(error)
    }
}

impl IntoResponse for CoreErrorResponse {
    fn into_response(self) -> Response {
        let status = match &self.0 {
            CoreError::Validation { .. } => StatusCode::BAD_REQUEST,
            CoreError::PayloadTooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
            CoreError::NotFound { .. } => StatusCode::NOT_FOUND,
            CoreError::DraftConflict { .. } => StatusCode::CONFLICT,
            CoreError::ProviderUnavailable { .. } => StatusCode::SERVICE_UNAVAILABLE,
            CoreError::Internal { .. } => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (
            status,
            Json(ErrorResponse {
                error: self.0.code(),
            }),
        )
            .into_response()
    }
}

pub(crate) fn bad_request(error: &'static str) -> Response {
    (StatusCode::BAD_REQUEST, Json(ErrorResponse { error })).into_response()
}

pub(crate) fn not_found(error: &'static str) -> Response {
    (StatusCode::NOT_FOUND, Json(ErrorResponse { error })).into_response()
}

pub(crate) fn internal_error(error: &'static str) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse { error }),
    )
        .into_response()
}

fn payload_too_large(error: &'static str) -> Response {
    (StatusCode::PAYLOAD_TOO_LARGE, Json(ErrorResponse { error })).into_response()
}

pub(crate) fn validation_error(error: ValidationError) -> Response {
    match error {
        ValidationError::BadRequest(_) => bad_request(error.code()),
        ValidationError::PayloadTooLarge(_) => payload_too_large(error.code()),
    }
}

pub(crate) fn parse_novel_chapter_ids(
    novel_id: &str,
    chapter_id: &str,
) -> Option<(NovelId, ChapterId)> {
    Some((
        NovelId(novel_id.parse().ok()?),
        ChapterId(chapter_id.parse().ok()?),
    ))
}

pub(crate) fn now_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_owned())
}

pub(crate) fn chapter_response(
    chapter: novelforge_engine::series::chapter::Chapter,
) -> ChapterResponse {
    ChapterResponse {
        chapter_id: chapter.id,
        novel_id: chapter.novel_id,
        chapter_number: chapter.index,
        title: chapter.title,
        status: chapter.status.as_str().to_owned(),
        draft: chapter.draft,
        content: chapter.content,
        annotations: chapter
            .annotations
            .into_iter()
            .map(annotation_to_dto)
            .collect(),
        word_count: chapter.word_count,
        length_target_min: chapter.length_target_min,
        length_target_max: chapter.length_target_max,
        published_at: chapter.published_at,
    }
}

pub(crate) fn annotation_to_dto(
    annotation: novelforge_engine::series::chapter::ChapterAnnotation,
) -> ChapterAnnotationDto {
    ChapterAnnotationDto {
        id: annotation.id,
        start_char: annotation.start_char,
        end_char: annotation.end_char,
        severity: match annotation.severity {
            novelforge_engine::series::chapter::ChapterAnnotationSeverity::Fatal => "fatal",
            novelforge_engine::series::chapter::ChapterAnnotationSeverity::Important => "important",
            novelforge_engine::series::chapter::ChapterAnnotationSeverity::WorldRule => {
                "world_rule"
            }
            novelforge_engine::series::chapter::ChapterAnnotationSeverity::Suggestion => {
                "suggestion"
            }
        }
        .to_owned(),
        agent: annotation.agent,
        category: annotation.category,
        message: annotation.message,
        suggestion: annotation.suggestion,
        created_at: annotation.created_at,
        resolved: annotation.resolved,
    }
}

pub(crate) fn parse_stored_json(raw: &str) -> serde_json::Value {
    serde_json::from_str(raw).unwrap_or_else(|_| serde_json::Value::String(raw.to_owned()))
}

pub(crate) fn settings_response(settings: ProviderSettingsRequest) -> SettingsResponse {
    let api_key_configured = settings
        .api_key_env
        .as_ref()
        .filter(|value| !value.trim().is_empty())
        .and_then(|env_name| std::env::var(env_name).ok())
        .is_some_and(|value| !value.trim().is_empty());

    SettingsResponse {
        provider_kind: settings.provider_kind,
        base_url: settings.base_url,
        model: settings.model,
        api_key_env: settings.api_key_env,
        api_key_configured,
        allow_local_base_url: settings.allow_local_base_url,
    }
}

#[cfg(test)]
mod core_error_response_tests {
    use super::*;
    use axum::body::to_bytes;

    /// ARCH-05 快照：每个 CoreError 变体映射到固定状态码，
    /// 且响应体形态与既有 `{"error": <code>}` 完全一致。
    #[tokio::test]
    async fn maps_core_errors_to_expected_status_and_code() {
        let cases: Vec<(CoreError, StatusCode, &str)> = vec![
            (
                CoreError::Validation {
                    code: "invalid_novel_id",
                },
                StatusCode::BAD_REQUEST,
                "invalid_novel_id",
            ),
            (
                CoreError::PayloadTooLarge {
                    code: "draft_too_large",
                },
                StatusCode::PAYLOAD_TOO_LARGE,
                "draft_too_large",
            ),
            (
                CoreError::NotFound {
                    code: "novel_not_found",
                },
                StatusCode::NOT_FOUND,
                "novel_not_found",
            ),
            (
                CoreError::DraftConflict {
                    current_revision: 2,
                },
                StatusCode::CONFLICT,
                "draft_revision_conflict",
            ),
            (
                CoreError::ProviderUnavailable {
                    code: "provider_unavailable",
                },
                StatusCode::SERVICE_UNAVAILABLE,
                "provider_unavailable",
            ),
            (
                CoreError::Internal {
                    code: "chapter_unavailable",
                },
                StatusCode::INTERNAL_SERVER_ERROR,
                "chapter_unavailable",
            ),
        ];

        for (error, expected_status, expected_code) in cases {
            let response = CoreErrorResponse::from(error).into_response();

            assert_eq!(response.status(), expected_status);
            let body = to_bytes(response.into_body(), usize::MAX)
                .await
                .expect("body should read");
            let json: serde_json::Value =
                serde_json::from_slice(&body).expect("body should be JSON");
            assert_eq!(json["error"], expected_code);
        }
    }
}
