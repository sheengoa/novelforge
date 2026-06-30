use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use novelforge_core::{events::WorkflowEventType, ids::JobId, models::RiskAction};
use novelforge_engine::demo_runtime::load_or_rebuild_demo_read_model;
use novelforge_store::jobs::{load_workflow_events_for_job_after, StoredWorkflowEvent};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::SqlitePool;
use std::time::{Duration, Instant};
use uuid::Uuid;

use crate::app::{AppState, JobWsTicket};

const WS_TICKET_TTL: Duration = Duration::from_secs(30);

#[derive(Debug, Deserialize)]
pub struct JobWsQuery {
    ticket: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct JobWsTicketResponse {
    ticket: String,
    expires_in_seconds: u64,
}

pub async fn create_job_ws_ticket(
    State(state): State<AppState>,
    Path(job_id): Path<String>,
) -> Response {
    let Ok(job_id) = Uuid::parse_str(&job_id).map(JobId) else {
        return StatusCode::BAD_REQUEST.into_response();
    };

    let ticket = Uuid::now_v7().to_string();
    let expires_at = Instant::now() + WS_TICKET_TTL;
    if let Ok(mut tickets) = state.ws_tickets.lock() {
        tickets.retain(|_, ticket_state| ticket_state.expires_at > Instant::now());
        tickets.insert(ticket.clone(), JobWsTicket { job_id, expires_at });
    } else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }

    (
        StatusCode::CREATED,
        Json(JobWsTicketResponse {
            ticket,
            expires_in_seconds: WS_TICKET_TTL.as_secs(),
        }),
    )
        .into_response()
}

pub async fn job_ws(
    State(state): State<AppState>,
    Path(job_id): Path<String>,
    Query(query): Query<JobWsQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let Ok(job_id) = Uuid::parse_str(&job_id).map(JobId) else {
        return StatusCode::BAD_REQUEST.into_response();
    };

    let Some(ticket) = query.ticket.as_deref() else {
        return StatusCode::UNAUTHORIZED.into_response();
    };

    if !consume_ticket(&state, ticket, job_id) {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    ws.on_upgrade(move |socket| send_job_events(socket, state.pool, job_id))
        .into_response()
}

async fn send_job_events(mut socket: WebSocket, pool: SqlitePool, job_id: JobId) {
    let mut last_event_id = None;
    let mut first_poll = true;

    loop {
        let Ok(events) =
            load_workflow_events_for_job_after(&pool, job_id, last_event_id.as_deref()).await
        else {
            return;
        };
        let mut should_stop = false;
        let mut messages = events
            .into_iter()
            .map(|event| {
                last_event_id = Some(event.workflow_event_id.clone());
                if matches!(
                    event.event_type,
                    WorkflowEventType::JobCompleted | WorkflowEventType::ProviderTextFailed
                ) {
                    should_stop = true;
                }
                workflow_event_message(event)
            })
            .collect::<Vec<_>>();

        if first_poll {
            if let Ok(Some(read_model)) = load_or_rebuild_demo_read_model(&pool).await {
                if let Some(risk) = read_model.latest_risk {
                    messages.push(json!({
                        "kind": "risk_score_changed",
                        "score": risk.score,
                        "action": risk_action_label(&risk.action),
                    }));
                }
            }
            first_poll = false;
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

        if should_stop {
            break;
        }

        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(100)) => {}
            message = socket.recv() => {
                if message.is_none() {
                    return;
                }
            }
        }
    }

    while socket.recv().await.is_some() {}
}

fn workflow_event_message(event: StoredWorkflowEvent) -> serde_json::Value {
    match event.event_type {
        WorkflowEventType::ProviderTextDelta => json!({
            "kind": "provider_text_delta",
            "job_id": event.payload.get("job_id").cloned().unwrap_or_default(),
            "operation": event.payload.get("operation").cloned().unwrap_or_default(),
            "sequence": event.payload.get("sequence").cloned().unwrap_or_default(),
            "delta": event.payload.get("delta").cloned().unwrap_or_default(),
        }),
        WorkflowEventType::ProviderTextCompleted => json!({
            "kind": "provider_text_completed",
            "job_id": event.payload.get("job_id").cloned().unwrap_or_default(),
            "operation": event.payload.get("operation").cloned().unwrap_or_default(),
            "text": event.payload.get("text").cloned().unwrap_or_default(),
            "finish_reason": event.payload.get("finish_reason").cloned().unwrap_or_default(),
        }),
        WorkflowEventType::ProviderTextFailed => json!({
            "kind": "provider_text_failed",
            "job_id": event.payload.get("job_id").cloned().unwrap_or_default(),
            "operation": event.payload.get("operation").cloned().unwrap_or_default(),
            "message": event.payload.get("message").cloned().unwrap_or_default(),
        }),
        event_type => json!({
            "kind": "job_step_changed",
            "step": workflow_event_label(&event_type),
            "payload": event.payload,
        }),
    }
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
        WorkflowEventType::ProviderTextDelta => "provider_text_delta",
        WorkflowEventType::ProviderTextCompleted => "provider_text_completed",
        WorkflowEventType::ProviderTextFailed => "provider_text_failed",
        WorkflowEventType::StageProgress => "stage_progress",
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

fn consume_ticket(state: &AppState, ticket: &str, job_id: JobId) -> bool {
    let Ok(mut tickets) = state.ws_tickets.lock() else {
        return false;
    };
    tickets.retain(|_, ticket_state| ticket_state.expires_at > Instant::now());

    let Some(ticket_state) = tickets.remove(ticket) else {
        return false;
    };

    ticket_state.job_id == job_id && ticket_state.expires_at > Instant::now()
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };

    use super::*;

    fn test_state() -> AppState {
        let pool = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(novelforge_store::db::connect_memory())
            .unwrap();

        AppState {
            pool,
            ws_tickets: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    #[test]
    fn consume_ticket_accepts_matching_single_use_ticket() {
        let state = test_state();
        let job_id = JobId(Uuid::now_v7());
        state.ws_tickets.lock().unwrap().insert(
            "ticket-1".to_owned(),
            JobWsTicket {
                job_id,
                expires_at: Instant::now() + WS_TICKET_TTL,
            },
        );

        assert!(consume_ticket(&state, "ticket-1", job_id));
        assert!(!consume_ticket(&state, "ticket-1", job_id));
    }

    #[test]
    fn consume_ticket_rejects_expired_or_mismatched_ticket() {
        let state = test_state();
        let job_id = JobId(Uuid::now_v7());
        state.ws_tickets.lock().unwrap().insert(
            "expired-ticket".to_owned(),
            JobWsTicket {
                job_id,
                expires_at: Instant::now() - Duration::from_secs(1),
            },
        );
        state.ws_tickets.lock().unwrap().insert(
            "other-job-ticket".to_owned(),
            JobWsTicket {
                job_id,
                expires_at: Instant::now() + WS_TICKET_TTL,
            },
        );

        assert!(!consume_ticket(&state, "expired-ticket", job_id));
        assert!(!consume_ticket(
            &state,
            "other-job-ticket",
            JobId(Uuid::now_v7())
        ));
    }

    #[test]
    fn workflow_event_label_maps_provider_text_events() {
        assert_eq!(
            workflow_event_label(&WorkflowEventType::ProviderTextDelta),
            "provider_text_delta"
        );
        assert_eq!(
            workflow_event_label(&WorkflowEventType::ProviderTextCompleted),
            "provider_text_completed"
        );
        assert_eq!(
            workflow_event_label(&WorkflowEventType::ProviderTextFailed),
            "provider_text_failed"
        );
    }
}
