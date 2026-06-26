use anyhow::Context;
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use novelforge_core::api::CurrentReadModel;
use novelforge_core::events::{Actor, DomainEventType, EventEnvelope, WorkflowEventType};
use novelforge_core::ids::{
    AggregateId, CandidateArtifactId, CorrelationId, EventId, JobId, NovelId,
};
use novelforge_core::models::{AuditSeverity, FinalVerdict, RiskAction};
use novelforge_engine::workflow::{build_demo_read_model, run_mock_write_chapter, WorkflowResult};
use novelforge_llm::mock::MockProvider;
use novelforge_store::{
    event_store::EventStore,
    jobs::{
        create_job_if_absent, record_workflow_event_if_absent, save_candidate_artifact_if_absent,
        JobStatus,
    },
    projections::{load_current_read_model, save_current_read_model},
};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use uuid::Uuid;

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

pub async fn write_chapter(State(state): State<AppState>) -> Response {
    write_chapter_response(persisted_mock_write_chapter(&state.pool).await)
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

pub async fn current_read_model(State(state): State<AppState>) -> Json<CurrentReadModel> {
    Json(load_or_build_current_read_model(&state.pool).await)
}

pub async fn current_review(State(state): State<AppState>) -> Json<ReviewResponse> {
    let read_model = load_or_build_current_read_model(&state.pool).await;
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
        risk_score: read_model.latest_risk.as_ref().map(|risk| risk.score),
        risk_action: read_model
            .latest_risk
            .as_ref()
            .map(|risk| risk_action_label(&risk.action)),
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

fn risk_action_label(action: &RiskAction) -> &'static str {
    match action {
        RiskAction::AutoContinue => "auto_continue",
        RiskAction::AutoReview => "auto_review",
        RiskAction::EscalateAudit => "escalate_audit",
        RiskAction::PauseForHuman => "pause_for_human",
    }
}

async fn load_or_build_current_read_model(pool: &SqlitePool) -> CurrentReadModel {
    let demo = build_demo_read_model();

    match load_current_read_model(pool, demo.novel.id).await {
        Ok(Some(model)) => model,
        Ok(None) => demo,
        Err(error) => {
            tracing::warn!(error = %error, "failed to load current read model");
            demo
        }
    }
}

pub async fn settings() -> Json<SettingsResponse> {
    Json(SettingsResponse {
        provider_kind: "mock",
        api_key_configured: false,
    })
}

async fn persisted_mock_write_chapter(pool: &SqlitePool) -> anyhow::Result<WorkflowResult> {
    let result = run_mock_write_chapter(&MockProvider).await?;
    let read_model = build_demo_read_model();
    let novel_id = read_model.novel.id;
    let job_id = fixed_job_id();

    create_job_if_absent(
        pool,
        job_id,
        novel_id,
        JobStatus::Completed,
        &json!({ "workflow": "phase_1a_mock_write_chapter" }),
    )
    .await?;
    record_workflow_event_if_absent(
        pool,
        "phase-1a-workflow-job-started",
        novel_id,
        job_id,
        WorkflowEventType::JobStarted,
        &json!({ "job_id": job_id }),
    )
    .await?;

    for (index, scene) in read_model.scenes.iter().enumerate() {
        let status = if index == 1 { "rejected" } else { "accepted" };
        save_candidate_artifact_if_absent(
            pool,
            fixed_candidate_artifact_id(0x401 + index as u128),
            novel_id,
            job_id,
            "SceneDraft",
            &serde_json::to_value(scene)?,
            status,
        )
        .await?;
    }

    if let Some(verdict) = read_model.latest_verdict.as_ref() {
        save_candidate_artifact_if_absent(
            pool,
            fixed_candidate_artifact_id(0x421),
            novel_id,
            job_id,
            "AuditReport",
            &serde_json::to_value(verdict)?,
            "accepted",
        )
        .await?;
    }

    let event_store = EventStore::new(pool.clone());
    for (event, expected_version) in demo_events(&read_model)? {
        event_store
            .append(&event, expected_version)
            .await
            .with_context(|| {
                format!(
                    "append {} with idempotency key {}",
                    event.event_id.0,
                    event.idempotency_key.as_deref().unwrap_or("<none>")
                )
            })?;
    }

    save_current_read_model(pool, novel_id, &read_model).await?;
    record_workflow_event_if_absent(
        pool,
        "phase-1a-workflow-projection-updated",
        novel_id,
        job_id,
        WorkflowEventType::ProjectionUpdated,
        &json!({ "projection": "read_model_current" }),
    )
    .await?;

    Ok(WorkflowResult {
        job_id,
        accepted_scene_count: result.accepted_scene_count,
        blocked_scene_count: result.blocked_scene_count,
    })
}

fn demo_events(read_model: &CurrentReadModel) -> anyhow::Result<Vec<(EventEnvelope, u64)>> {
    let novel_id = read_model.novel.id;
    let chapter_id = read_model.chapter_promise.chapter_id;
    let scene_1 = &read_model.scenes[0];
    let scene_3 = &read_model.scenes[2];
    let verdict = read_model
        .latest_verdict
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("demo read model missing audit verdict"))?;
    let risk = read_model
        .latest_risk
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("demo read model missing risk score"))?;

    Ok(vec![
        (
            demo_event(
                0x201,
                novel_id,
                AggregateId(novel_id.0),
                1,
                DomainEventType::NovelCreated,
                json!({ "novel": read_model.novel }),
                "phase-1a:novel-created",
            ),
            0,
        ),
        (
            demo_event(
                0x202,
                novel_id,
                AggregateId(chapter_id.0),
                1,
                DomainEventType::ChapterPromiseCreated,
                json!({ "chapter_promise": read_model.chapter_promise }),
                "phase-1a:chapter-promise-created",
            ),
            0,
        ),
        (
            demo_event(
                0x203,
                novel_id,
                AggregateId(scene_1.id.0),
                1,
                DomainEventType::SceneDrafted,
                json!({ "scene": scene_1 }),
                "phase-1a:scene-1-drafted",
            ),
            0,
        ),
        (
            demo_event(
                0x204,
                novel_id,
                AggregateId(scene_1.id.0),
                2,
                DomainEventType::SceneAccepted,
                json!({ "scene_id": scene_1.id }),
                "phase-1a:scene-1-accepted",
            ),
            1,
        ),
        (
            demo_event(
                0x205,
                novel_id,
                AggregateId(scene_3.id.0),
                1,
                DomainEventType::SceneDrafted,
                json!({ "scene": scene_3 }),
                "phase-1a:scene-3-drafted",
            ),
            0,
        ),
        (
            demo_event(
                0x206,
                novel_id,
                AggregateId(scene_3.id.0),
                2,
                DomainEventType::SceneAccepted,
                json!({ "scene_id": scene_3.id }),
                "phase-1a:scene-3-accepted",
            ),
            1,
        ),
        (
            demo_event(
                0x207,
                novel_id,
                AggregateId(verdict.id.0),
                1,
                DomainEventType::AuditVerdictIssued,
                json!({ "verdict": verdict }),
                "phase-1a:audit-verdict-issued",
            ),
            0,
        ),
        (
            demo_event(
                0x208,
                novel_id,
                fixed_aggregate_id(0x122),
                1,
                DomainEventType::RiskScoreCalculated,
                json!({ "risk": risk }),
                "phase-1a:risk-score-calculated",
            ),
            0,
        ),
    ])
}

fn demo_event(
    event_id_suffix: u128,
    novel_id: NovelId,
    aggregate_id: AggregateId,
    aggregate_version: u64,
    event_type: DomainEventType,
    payload_json: Value,
    idempotency_key: &str,
) -> EventEnvelope {
    EventEnvelope {
        event_id: fixed_event_id(event_id_suffix),
        novel_id,
        aggregate_id,
        aggregate_version,
        event_type,
        payload_schema_version: 1,
        payload_json: normalize_payload(payload_json),
        actor: Actor::System,
        causation_id: None,
        correlation_id: fixed_correlation_id(),
        idempotency_key: Some(idempotency_key.to_owned()),
        created_at: fixed_created_at(),
    }
}

fn fixed_job_id() -> JobId {
    JobId(fixed_uuid(0x301))
}

fn fixed_candidate_artifact_id(suffix: u128) -> CandidateArtifactId {
    CandidateArtifactId(fixed_uuid(suffix))
}

fn fixed_event_id(suffix: u128) -> EventId {
    EventId(fixed_uuid(suffix))
}

fn fixed_aggregate_id(suffix: u128) -> AggregateId {
    AggregateId(fixed_uuid(suffix))
}

fn fixed_correlation_id() -> CorrelationId {
    CorrelationId(fixed_uuid(0x250))
}

fn fixed_uuid(suffix: u128) -> Uuid {
    Uuid::from_u128(suffix)
}

fn fixed_created_at() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_782_432_000).expect("fixed timestamp is valid")
}

fn normalize_payload(payload: Value) -> Value {
    serde_json::from_str(&serde_json::to_string(&payload).expect("payload should serialize"))
        .expect("payload should deserialize")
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
