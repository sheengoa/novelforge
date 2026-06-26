use axum::{http::StatusCode, response::IntoResponse, Json};
use novelforge_core::ids::JobId;
use novelforge_engine::workflow::run_mock_write_chapter;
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
    error: String,
}

#[derive(Debug, Serialize)]
pub struct ReadModelResponse {
    status: &'static str,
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
pub async fn write_chapter() -> impl IntoResponse {
    match run_mock_write_chapter(&MockProvider::default()).await {
        Ok(result) => (
            StatusCode::OK,
            Json(WriteChapterResponse {
                job_id: result.job_id,
                accepted_scene_count: result.accepted_scene_count,
                blocked_scene_count: result.blocked_scene_count,
            }),
        )
            .into_response(),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: error.to_string(),
            }),
        )
            .into_response(),
    }
}

pub async fn read_model_current() -> Json<ReadModelResponse> {
    Json(ReadModelResponse {
        status: "demo_read_model",
    })
}

pub async fn review_current() -> Json<ReviewResponse> {
    Json(ReviewResponse {
        final_verdict: "blocked",
        fatal_findings: 1,
    })
}

pub async fn settings() -> Json<SettingsResponse> {
    Json(SettingsResponse {
        provider_kind: "mock",
        api_key_configured: false,
    })
}
