use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::StatusCode,
    response::IntoResponse,
    response::Response,
};
use novelforge_core::{events::WorkflowEventType, ids::JobId, models::RiskAction};
use novelforge_engine::demo_runtime::load_or_rebuild_demo_read_model;
use novelforge_store::jobs::load_workflow_events_for_job;
use serde::Deserialize;
use serde_json::json;
use sqlx::SqlitePool;
use uuid::Uuid;

use crate::app::AppState;

#[derive(Debug, Deserialize)]
pub struct JobWsQuery {
    session: Option<String>,
}

pub async fn job_ws(
    State(state): State<AppState>,
    Path(job_id): Path<String>,
    Query(query): Query<JobWsQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    if query.session.as_deref() != Some(state.session_token.as_str()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    let Ok(job_id) = Uuid::parse_str(&job_id).map(JobId) else {
        return StatusCode::BAD_REQUEST.into_response();
    };

    ws.on_upgrade(move |socket| send_job_events(socket, state.pool, job_id))
        .into_response()
}

async fn send_job_events(mut socket: WebSocket, pool: SqlitePool, job_id: JobId) {
    let mut messages = Vec::new();

    if let Ok(events) = load_workflow_events_for_job(&pool, job_id).await {
        messages.extend(events.into_iter().map(|event| {
            json!({
                "kind": "job_step_changed",
                "step": workflow_event_label(&event.event_type),
                "payload": event.payload,
            })
        }));
    }

    if let Ok(Some(read_model)) = load_or_rebuild_demo_read_model(&pool).await {
        if let Some(risk) = read_model.latest_risk {
            messages.push(json!({
                "kind": "risk_score_changed",
                "score": risk.score,
                "action": risk_action_label(&risk.action),
            }));
        }
    }

    for message in messages {
        if socket
            .send(Message::Text(message.to_string()))
            .await
            .is_err()
        {
            return;
        }
    }

    while socket.recv().await.is_some() {}
}

fn workflow_event_label(event_type: &WorkflowEventType) -> &'static str {
    match event_type {
        WorkflowEventType::JobStarted => "job_started",
        WorkflowEventType::JobPaused => "job_paused",
        WorkflowEventType::JobResumed => "job_resumed",
        WorkflowEventType::JobCompleted => "job_completed",
        WorkflowEventType::CandidateArtifactCreated => "candidate_artifact_created",
        WorkflowEventType::CandidateArtifactRejected => "candidate_artifact_rejected",
        WorkflowEventType::CandidateArtifactAccepted => "candidate_artifact_accepted",
        WorkflowEventType::ProjectionUpdated => "projection_updated",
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
