use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use novelforge_core::api::CurrentReadModel;
use novelforge_core::ids::JobId;
use novelforge_core::models::{AuditSeverity, FinalVerdict};
use novelforge_engine::workflow::{build_demo_read_model, run_mock_write_chapter, WorkflowResult};
use novelforge_llm::mock::MockProvider;
use serde::Serialize;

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
}

#[derive(Debug, Serialize)]
pub struct SettingsResponse {
    provider_kind: &'static str,
    api_key_configured: bool,
}

pub async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

#[allow(clippy::default_constructed_unit_structs)]
pub async fn write_chapter() -> Response {
    write_chapter_response(run_mock_write_chapter(&MockProvider::default()).await)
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

pub async fn current_read_model() -> Json<CurrentReadModel> {
    Json(build_demo_read_model())
}

pub async fn current_review() -> Json<ReviewResponse> {
    let read_model = build_demo_read_model();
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

    Json(ReviewResponse {
        final_verdict: verdict
            .map(|verdict| final_verdict_label(&verdict.final_verdict))
            .unwrap_or("pass"),
        fatal_findings,
    })
}

fn final_verdict_label(verdict: &FinalVerdict) -> &'static str {
    match verdict {
        FinalVerdict::Pass => "pass",
        FinalVerdict::Revise => "revise",
        FinalVerdict::HumanReview => "human_review",
        FinalVerdict::Blocked => "blocked",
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
