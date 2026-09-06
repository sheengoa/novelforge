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
use novelforge_store::{
    jobs::{load_workflow_events_for_job_after, StoredWorkflowEvent},
    projections::load_current_read_model_latest_risk,
    revision_requests::{insert_revision_request_with_event, RevisionRequestRow},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::SqlitePool;
use std::time::{Duration, Instant};
use time::OffsetDateTime;
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use crate::app::{AppState, JobWsTicket};

const WS_TICKET_TTL: Duration = Duration::from_secs(30);
const DEFAULT_GENERATION_TARGET_CHARS: u32 = 7_000;

#[derive(Debug, Deserialize)]
pub struct JobWsQuery {
    ticket: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct JobWsTicketResponse {
    ticket: String,
    expires_in_seconds: u64,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum V2WsFrame {
    #[serde(rename = "chat.message")]
    ChatMessage {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quote: Option<V2QuoteRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
        timestamp: String,
    },
    #[serde(rename = "stream.token")]
    StreamToken {
        chapter_id: novelforge_core::ids::ChapterId,
        token: String,
        position: u32,
    },
    #[serde(rename = "stream.annotation")]
    StreamAnnotation { annotation: V2AnnotationFrame },
    #[serde(rename = "stream.complete")]
    StreamComplete {
        chapter_id: novelforge_core::ids::ChapterId,
        word_count: u32,
    },
    #[serde(rename = "stream.interrupted")]
    StreamInterrupted {
        chapter_id: novelforge_core::ids::ChapterId,
        reason: String,
        position: u32,
    },
    #[serde(rename = "agent.status")]
    AgentStatus { agents: Vec<V2AgentStatus> },
    #[serde(rename = "intervention.created")]
    InterventionCreated {
        intervention_id: String,
        novel_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chapter_id: Option<String>,
        point: String,
        label: String,
        status: String,
    },
    #[serde(rename = "revision.hunk")]
    RevisionHunk {
        chapter_id: novelforge_core::ids::ChapterId,
        hunk_id: String,
        before: String,
        after: String,
        status: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action: Option<String>,
    },
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2QuoteRef {
    pub chapter_id: novelforge_core::ids::ChapterId,
    pub start_char: u32,
    pub end_char: u32,
    pub text: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2AnnotationFrame {
    pub id: String,
    pub start_char: u32,
    pub end_char: u32,
    pub severity: String,
    pub agent: String,
    pub category: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    pub created_at: String,
    pub resolved: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2AgentStatus {
    pub kind: String,
    pub status: String,
}

#[allow(dead_code)]
pub fn parse_v2_ws_frame(text: &str) -> serde_json::Result<V2WsFrame> {
    serde_json::from_str(text)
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

    ws.on_upgrade(move |socket| send_job_events(socket, state, job_id))
        .into_response()
}

async fn send_job_events(mut socket: WebSocket, state: AppState, job_id: JobId) {
    let pool = state.pool.clone();
    let mut intervention_events = state.intervention_events.subscribe();
    let mut last_event_id = None;
    let mut first_poll = true;
    let mut current_stream_position = 0_u32;
    // 空闲轮询指数退避：避免多观察页空转查询打满 SQLite；有新事件即复位。
    const WS_POLL_BASE: Duration = Duration::from_millis(100);
    const WS_POLL_MAX: Duration = Duration::from_secs(2);
    let mut poll_interval = WS_POLL_BASE;

    loop {
        let Ok(events) =
            load_workflow_events_for_job_after(&pool, job_id, last_event_id.as_deref()).await
        else {
            return;
        };
        if events.is_empty() {
            poll_interval = (poll_interval * 2).min(WS_POLL_MAX);
        } else {
            poll_interval = WS_POLL_BASE;
        }
        let mut should_stop = false;
        let mut messages = events
            .into_iter()
            .map(|event| {
                last_event_id = Some(event.workflow_event_id.clone());
                if event.event_type == WorkflowEventType::ProviderTextDelta {
                    current_stream_position = current_stream_position.saturating_add(
                        event
                            .payload
                            .get("delta")
                            .and_then(|value| value.as_str())
                            .map(|delta| delta.chars().count() as u32)
                            .unwrap_or_default(),
                    );
                }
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
            first_poll = false;
            // ARCH-07：首帧风险取自该 job 关联小说自己的读模型投影（单行只读查询，
            // 不触发重建），不再回落 demo 小说；查不到小说投影或尚无风险记录时不发送。
            if let Ok(Some(novel_id)) = load_workflow_job_novel_id(&pool, job_id).await {
                if let Ok(Some(risk)) = load_current_read_model_latest_risk(&pool, novel_id).await {
                    messages.push(json!({
                        "kind": "risk_score_changed",
                        "score": risk.score,
                        "action": risk_action_label(&risk.action),
                    }));
                }
            }
        }

        for message in messages {
            if socket
                .send(Message::Text(message.to_string().into()))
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
            _ = tokio::time::sleep(poll_interval) => {}
            event = intervention_events.recv() => {
                match event {
                    Ok(event) => {
                        let Ok(text) = v2_frame_text(&event) else {
                            continue;
                        };
                        if socket.send(Message::Text(text.into())).await.is_err() {
                            return;
                        }
                    }
                    // ARCH-09：广播队列溢出（Lagged）意味着此前有广播帧被丢弃，
                    // 显式发一帧 events_missed 提示客户端，由前端触发重连并依赖
                    // 服务端全量重放补偿，而不是无感知地继续；通道关闭则暂无
                    // 广播事件，回到轮询分支。
                    Err(RecvError::Lagged(_)) => {
                        let missed = json!({ "kind": "events_missed" });
                        if socket
                            .send(Message::Text(missed.to_string().into()))
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                    Err(RecvError::Closed) => continue,
                }
            }
            message = socket.recv() => {
                let Some(message) = message else {
                    return;
                };
                let Ok(message) = message else {
                    return;
                };

                match message {
                    Message::Text(text) => {
                        let Ok(frame) = parse_v2_ws_frame(&text) else {
                            continue;
                        };
                        let Ok(response) = handle_client_v2_frame_for_job(
                            &state,
                            job_id,
                            frame,
                            current_stream_position,
                            DEFAULT_GENERATION_TARGET_CHARS,
                        )
                        .await else {
                            continue;
                        };
                        if let Some(response) = response {
                            let Ok(response_text) = serde_json::to_string(&response) else {
                                continue;
                            };
                            if socket.send(Message::Text(response_text.into())).await.is_err() {
                                return;
                            }
                        }
                    }
                    Message::Close(_) => return,
                    _ => {}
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

fn v2_frame_text(frame: &V2WsFrame) -> serde_json::Result<String> {
    serde_json::to_string(frame)
}

fn handle_client_v2_frame(
    frame: V2WsFrame,
    current_position: u32,
    target_position: u32,
) -> Option<V2WsFrame> {
    let V2WsFrame::ChatMessage {
        id,
        text,
        quote: Some(quote),
        command,
        timestamp,
    } = frame
    else {
        return None;
    };

    if command.as_deref() != Some("/revise") {
        return None;
    }

    if should_interrupt_for_quote_revision(&text, current_position, target_position) {
        return Some(V2WsFrame::StreamInterrupted {
            chapter_id: quote.chapter_id,
            reason: "引用修改触发返修".to_owned(),
            position: quote.start_char,
        });
    }

    Some(V2WsFrame::ChatMessage {
        id: format!("queued-{id}"),
        text: "引用修改已排队，当前段完成后返修。".to_owned(),
        quote: None,
        command: Some("/queue-revision".to_owned()),
        timestamp,
    })
}

async fn handle_client_v2_frame_for_job(
    state: &AppState,
    job_id: JobId,
    frame: V2WsFrame,
    current_position: u32,
    target_position: u32,
) -> anyhow::Result<Option<V2WsFrame>> {
    let response = handle_client_v2_frame(frame.clone(), current_position, target_position);

    if matches!(response, Some(V2WsFrame::StreamInterrupted { .. })) {
        interrupt_active_job(state, job_id).await?;
    }

    if matches!(
        response,
        Some(V2WsFrame::ChatMessage {
            command: Some(ref command),
            ..
        }) if command == "/queue-revision"
    ) {
        if let V2WsFrame::ChatMessage {
            text,
            quote: Some(quote),
            ..
        } = frame
        {
            let now =
                OffsetDateTime::now_utc().format(&time::format_description::well_known::Rfc3339)?;
            let Some(chapter) = novelforge_store::chapters::load_chapter_by_chapter_id(
                &state.pool,
                quote.chapter_id,
            )
            .await?
            else {
                anyhow::bail!("revision quote chapter not found: {}", quote.chapter_id.0);
            };

            insert_revision_request_with_event(
                &state.pool,
                chapter.novel_id,
                &RevisionRequestRow {
                    id: Uuid::now_v7(),
                    job_id,
                    chapter_id: quote.chapter_id,
                    status: "queued".to_owned(),
                    decision: "queue".to_owned(),
                    revision_hunk_id: None,
                    instruction: text,
                    quote_text: quote.text,
                    quote_start_char: quote.start_char,
                    quote_end_char: quote.end_char,
                    created_at: now.clone(),
                    updated_at: now,
                },
            )
            .await?;
        }
    }

    Ok(response)
}

async fn interrupt_active_job(state: &AppState, job_id: JobId) -> anyhow::Result<()> {
    if let Ok(mut active_jobs) = state.active_jobs.lock() {
        if let Some(handle) = active_jobs.remove(&job_id) {
            handle.abort();
        }
    }

    if novelforge_engine::job_runner::cancel_background_job(&state.pool, &job_id.0.to_string())
        .await
        .is_ok()
    {
        return Ok(());
    }

    if let Some(status) = novelforge_store::jobs::load_job_status(&state.pool, job_id).await? {
        if status != "failed" && status != "completed" {
            let novel_id = load_workflow_job_novel_id(&state.pool, job_id)
                .await?
                .unwrap_or_else(novelforge_core::ids::NovelId::new);
            novelforge_store::jobs::record_workflow_event_if_absent(
                &state.pool,
                &format!("{}:quote-revision-interrupted", job_id.0),
                novel_id,
                job_id,
                WorkflowEventType::ProviderTextFailed,
                &json!({
                    "job_id": job_id,
                    "operation": "draft_chapter",
                    "message": "interrupted_by_quote_revision",
                }),
            )
            .await?;
            novelforge_store::jobs::update_job_status(
                &state.pool,
                job_id,
                novelforge_store::jobs::JobStatus::Failed,
            )
            .await?;
        }
    }

    Ok(())
}

async fn load_workflow_job_novel_id(
    pool: &SqlitePool,
    job_id: JobId,
) -> anyhow::Result<Option<novelforge_core::ids::NovelId>> {
    let Some(novel_id) = sqlx::query_scalar::<_, String>(
        r#"
        SELECT novel_id
        FROM jobs
        WHERE job_id = ?
        "#,
    )
    .bind(job_id.0.to_string())
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };

    Ok(Some(novelforge_core::ids::NovelId(Uuid::parse_str(
        &novel_id,
    )?)))
}

fn should_interrupt_for_quote_revision(
    instruction: &str,
    current_position: u32,
    target_position: u32,
) -> bool {
    let progress = if target_position == 0 {
        1.0
    } else {
        current_position as f32 / target_position as f32
    };

    progress < 0.3 || is_story_direction_revision(instruction)
}

fn is_story_direction_revision(instruction: &str) -> bool {
    ["情节", "方向", "主线", "撤退", "转折", "动机", "结局"]
        .iter()
        .any(|keyword| instruction.contains(keyword))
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
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::new())),
            intervention_events: tokio::sync::broadcast::channel(8).0,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    async fn async_test_state() -> AppState {
        AppState {
            pool: novelforge_store::db::connect_memory().await.unwrap(),
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::new())),
            intervention_events: tokio::sync::broadcast::channel(8).0,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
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

    #[test]
    fn provider_failure_event_maps_to_recoverable_ws_message() {
        let message = workflow_event_message(StoredWorkflowEvent {
            workflow_event_id: "event-1".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            event_type: WorkflowEventType::ProviderTextFailed,
            payload: json!({
                "job_id": "job-1",
                "operation": "draft_chapter",
                "message": "provider timeout"
            }),
        });

        assert_eq!(message["kind"], "provider_text_failed");
        assert_eq!(message["operation"], "draft_chapter");
        assert_eq!(message["message"], "provider timeout");
    }

    #[test]
    fn v2_chat_message_frame_roundtrips_with_quote() {
        let chapter_id = novelforge_core::ids::ChapterId::new();
        let frame = V2WsFrame::ChatMessage {
            id: "msg_1".to_owned(),
            text: "把这段改得更燃一些".to_owned(),
            quote: Some(V2QuoteRef {
                chapter_id,
                start_char: 452,
                end_char: 580,
                text: "修道之路，从来不是你争我夺...".to_owned(),
            }),
            command: None,
            timestamp: "2026-07-01T12:00:00Z".to_owned(),
        };

        let json = serde_json::to_value(&frame).unwrap();
        assert_eq!(json["type"], "chat.message");
        assert_eq!(json["quote"]["chapter_id"], chapter_id.0.to_string());
        assert_eq!(json["quote"]["start_char"], 452);
        assert_eq!(json["quote"]["end_char"], 580);

        let parsed = parse_v2_ws_frame(&json.to_string()).unwrap();
        assert_eq!(parsed, frame);
    }

    #[test]
    fn v2_stream_frames_serialize_with_type_discriminators() {
        let chapter_id = novelforge_core::ids::ChapterId::new();
        let annotation = V2AnnotationFrame {
            id: "ann_1".to_owned(),
            start_char: 10,
            end_char: 24,
            severity: "world_rule".to_owned(),
            agent: "Auditor".to_owned(),
            category: "world_rule_violation".to_owned(),
            message: "违反世界规则".to_owned(),
            suggestion: Some("补充代价".to_owned()),
            created_at: "2026-07-01T12:00:00Z".to_owned(),
            resolved: false,
        };

        let token = serde_json::to_value(V2WsFrame::StreamToken {
            chapter_id,
            token: "夜色如墨".to_owned(),
            position: 0,
        })
        .unwrap();
        let annotation_json = serde_json::to_value(V2WsFrame::StreamAnnotation {
            annotation: annotation.clone(),
        })
        .unwrap();
        let complete = serde_json::to_value(V2WsFrame::StreamComplete {
            chapter_id,
            word_count: 8432,
        })
        .unwrap();
        let interrupted = serde_json::to_value(V2WsFrame::StreamInterrupted {
            chapter_id,
            reason: "user_quote_revise".to_owned(),
            position: 2340,
        })
        .unwrap();

        assert_eq!(token["type"], "stream.token");
        assert_eq!(token["token"], "夜色如墨");
        assert_eq!(annotation_json["type"], "stream.annotation");
        assert_eq!(annotation_json["annotation"]["severity"], "world_rule");
        assert_eq!(complete["type"], "stream.complete");
        assert_eq!(complete["word_count"], 8432);
        assert_eq!(interrupted["type"], "stream.interrupted");
        assert_eq!(interrupted["reason"], "user_quote_revise");
        assert!(matches!(
            parse_v2_ws_frame(&interrupted.to_string()).unwrap(),
            V2WsFrame::StreamInterrupted { reason, position, .. }
                if reason == "user_quote_revise" && position == 2340
        ));
    }

    #[test]
    fn v2_agent_status_frame_roundtrips() {
        let frame = V2WsFrame::AgentStatus {
            agents: vec![
                V2AgentStatus {
                    kind: "Writer".to_owned(),
                    status: "working".to_owned(),
                },
                V2AgentStatus {
                    kind: "Auditor".to_owned(),
                    status: "waiting".to_owned(),
                },
            ],
        };

        let json = serde_json::to_value(&frame).unwrap();
        assert_eq!(json["type"], "agent.status");
        assert_eq!(json["agents"][0]["kind"], "Writer");
        assert_eq!(parse_v2_ws_frame(&json.to_string()).unwrap(), frame);
    }

    #[test]
    fn v2_intervention_created_frame_roundtrips() {
        let frame = V2WsFrame::InterventionCreated {
            intervention_id: "intervention-1".to_owned(),
            novel_id: "novel-1".to_owned(),
            chapter_id: Some("chapter-1".to_owned()),
            point: "deviation_review".to_owned(),
            label: "反向校验偏差".to_owned(),
            status: "pending".to_owned(),
        };

        let json = serde_json::to_value(&frame).unwrap();
        assert_eq!(json["type"], "intervention.created");
        assert_eq!(json["intervention_id"], "intervention-1");
        assert_eq!(json["chapter_id"], "chapter-1");
        assert_eq!(json["status"], "pending");
        assert_eq!(parse_v2_ws_frame(&json.to_string()).unwrap(), frame);
    }

    #[test]
    fn intervention_created_frame_serializes_for_socket_delivery() {
        let frame = V2WsFrame::InterventionCreated {
            intervention_id: "intervention-1".to_owned(),
            novel_id: "novel-1".to_owned(),
            chapter_id: None,
            point: "outline_expansion".to_owned(),
            label: "大纲延展".to_owned(),
            status: "pending".to_owned(),
        };

        let text = v2_frame_text(&frame).unwrap();

        assert_eq!(parse_v2_ws_frame(&text).unwrap(), frame);
    }

    #[test]
    fn revision_hunk_frame_roundtrips() {
        let chapter_id = novelforge_core::ids::ChapterId::new();
        let frame = V2WsFrame::RevisionHunk {
            chapter_id,
            hunk_id: "hunk-1".to_owned(),
            before: "自己还有退路".to_owned(),
            after: "自己已经没有退路".to_owned(),
            status: "created".to_owned(),
            action: None,
        };

        let json = serde_json::to_value(&frame).unwrap();
        assert_eq!(json["type"], "revision.hunk");
        assert_eq!(json["chapter_id"], chapter_id.0.to_string());
        assert_eq!(json["hunk_id"], "hunk-1");
        assert_eq!(json["status"], "created");
        assert_eq!(parse_v2_ws_frame(&json.to_string()).unwrap(), frame);
    }

    #[test]
    fn quote_revision_interrupts_generation_for_story_direction_changes() {
        let chapter_id = novelforge_core::ids::ChapterId::new();
        let frame = V2WsFrame::ChatMessage {
            id: "msg-quote-1".to_owned(),
            text: "这里要改情节方向，让主角立刻撤退".to_owned(),
            quote: Some(V2QuoteRef {
                chapter_id,
                start_char: 120,
                end_char: 180,
                text: "林越握紧残剑，准备冲向山门。".to_owned(),
            }),
            command: Some("/revise".to_owned()),
            timestamp: "2026-07-01T12:00:00Z".to_owned(),
        };

        assert_eq!(
            handle_client_v2_frame(frame, 400, 1_000),
            Some(V2WsFrame::StreamInterrupted {
                chapter_id,
                reason: "引用修改触发返修".to_owned(),
                position: 120,
            })
        );
    }

    #[test]
    fn quote_revision_queues_minor_late_generation_changes() {
        let chapter_id = novelforge_core::ids::ChapterId::new();
        let frame = V2WsFrame::ChatMessage {
            id: "msg-quote-2".to_owned(),
            text: "这句措辞更克制一点".to_owned(),
            quote: Some(V2QuoteRef {
                chapter_id,
                start_char: 800,
                end_char: 840,
                text: "夜风像刀一样刮过山脊。".to_owned(),
            }),
            command: Some("/revise".to_owned()),
            timestamp: "2026-07-01T12:01:00Z".to_owned(),
        };

        assert_eq!(
            handle_client_v2_frame(frame, 850, 1_000),
            Some(V2WsFrame::ChatMessage {
                id: "queued-msg-quote-2".to_owned(),
                text: "引用修改已排队，当前段完成后返修。".to_owned(),
                quote: None,
                command: Some("/queue-revision".to_owned()),
                timestamp: "2026-07-01T12:01:00Z".to_owned(),
            })
        );
    }

    #[tokio::test]
    async fn queued_quote_revision_is_persisted_for_later_repair() {
        let state = async_test_state().await;
        let pool = state.pool.clone();
        let job_id = JobId::new();
        let novel_id = novelforge_core::ids::NovelId::new();
        let chapter_id = novelforge_core::ids::ChapterId::new();
        novelforge_store::chapters::upsert_chapter(
            &pool,
            &novelforge_store::chapters::ChapterRow {
                chapter_id,
                novel_id,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "writing".to_owned(),
                plan_json: None,
                body_json: None,
                final_verdict: None,
                draft: None,
                content: Some("夜风像刀一样刮过山脊。".to_owned()),
                annotations_json: "[]".to_owned(),
                word_count: 1,
                length_target_min: None,
                length_target_max: None,
                published_at: None,
            },
        )
        .await
        .unwrap();
        let frame = V2WsFrame::ChatMessage {
            id: "msg-quote-3".to_owned(),
            text: "这句措辞更克制一点".to_owned(),
            quote: Some(V2QuoteRef {
                chapter_id,
                start_char: 800,
                end_char: 840,
                text: "夜风像刀一样刮过山脊。".to_owned(),
            }),
            command: Some("/revise".to_owned()),
            timestamp: "2026-07-01T12:01:00Z".to_owned(),
        };

        assert!(matches!(
            handle_client_v2_frame_for_job(&state, job_id, frame, 850, 1_000)
                .await
                .unwrap(),
            Some(V2WsFrame::ChatMessage { command: Some(command), .. })
                if command == "/queue-revision"
        ));

        let requests =
            novelforge_store::revision_requests::list_revision_requests_for_job(&pool, job_id)
                .await
                .unwrap();

        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].chapter_id, chapter_id);
        assert_eq!(requests[0].status, "queued");
        assert_eq!(requests[0].decision, "queue");
        assert_eq!(requests[0].instruction, "这句措辞更克制一点");
        assert_eq!(requests[0].quote_start_char, 800);
        assert_eq!(requests[0].quote_end_char, 840);

        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::RevisionRequestUpserted
                && event.payload_json["status"] == "queued"
        }));
    }

    #[tokio::test]
    async fn interrupting_quote_revision_cancels_active_generation_job() {
        let state = async_test_state().await;
        let pool = state.pool.clone();
        let job = novelforge_store::job_queue::enqueue_job(
            &pool,
            None,
            "write_chapter",
            serde_json::json!({ "source": "ws-revise" }),
        )
        .await
        .unwrap();
        novelforge_store::job_queue::update_job_progress(
            &pool,
            &job.queue_job_id,
            "running",
            "writer_streaming",
            20,
        )
        .await
        .unwrap();
        let job_id = JobId(Uuid::parse_str(&job.queue_job_id).unwrap());
        let chapter_id = novelforge_core::ids::ChapterId::new();
        let frame = V2WsFrame::ChatMessage {
            id: "msg-quote-4".to_owned(),
            text: "这里要改情节方向，让主角立刻撤退".to_owned(),
            quote: Some(V2QuoteRef {
                chapter_id,
                start_char: 120,
                end_char: 180,
                text: "林越握紧残剑，准备冲向山门。".to_owned(),
            }),
            command: Some("/revise".to_owned()),
            timestamp: "2026-07-01T12:02:00Z".to_owned(),
        };

        assert!(matches!(
            handle_client_v2_frame_for_job(&state, job_id, frame, 200, 1_000)
                .await
                .unwrap(),
            Some(V2WsFrame::StreamInterrupted { position: 120, .. })
        ));

        let cancelled = novelforge_store::job_queue::load_job(&pool, &job.queue_job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cancelled.status, "cancelled");
        assert_eq!(cancelled.progress_step, "cancelled");
    }

    #[tokio::test]
    async fn interrupting_quote_revision_marks_workflow_job_interrupted() {
        let state = async_test_state().await;
        let pool = state.pool.clone();
        let job_id = JobId::new();
        let novel_id = novelforge_core::ids::NovelId::new();
        novelforge_store::jobs::create_job_if_absent(
            &pool,
            job_id,
            novel_id,
            novelforge_store::jobs::JobStatus::Running,
            &serde_json::json!({ "workflow": "provider_generate_preview" }),
        )
        .await
        .unwrap();
        let chapter_id = novelforge_core::ids::ChapterId::new();
        let frame = V2WsFrame::ChatMessage {
            id: "msg-quote-5".to_owned(),
            text: "这里要改情节方向，让主角立刻撤退".to_owned(),
            quote: Some(V2QuoteRef {
                chapter_id,
                start_char: 120,
                end_char: 180,
                text: "林越握紧残剑，准备冲向山门。".to_owned(),
            }),
            command: Some("/revise".to_owned()),
            timestamp: "2026-07-01T12:03:00Z".to_owned(),
        };

        assert!(matches!(
            handle_client_v2_frame_for_job(&state, job_id, frame, 200, 1_000)
                .await
                .unwrap(),
            Some(V2WsFrame::StreamInterrupted { position: 120, .. })
        ));

        assert_eq!(
            novelforge_store::jobs::load_job_status(&pool, job_id)
                .await
                .unwrap()
                .as_deref(),
            Some("failed")
        );

        let events = novelforge_store::jobs::load_workflow_events_for_job(&pool, job_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::WorkflowEventType::ProviderTextFailed
                && event.payload["message"] == "interrupted_by_quote_revision"
        }));
    }

    #[tokio::test]
    async fn interrupting_quote_revision_aborts_registered_active_job_handle() {
        let state = async_test_state().await;
        let job_id = JobId::new();
        let novel_id = novelforge_core::ids::NovelId::new();
        novelforge_store::jobs::create_job_if_absent(
            &state.pool,
            job_id,
            novel_id,
            novelforge_store::jobs::JobStatus::Running,
            &serde_json::json!({ "workflow": "provider_generate_preview" }),
        )
        .await
        .unwrap();
        let handle = tokio::spawn(async {
            tokio::time::sleep(Duration::from_secs(60)).await;
        });
        let abort_handle = handle.abort_handle();
        state
            .active_jobs
            .lock()
            .unwrap()
            .insert(job_id, abort_handle.clone());
        let chapter_id = novelforge_core::ids::ChapterId::new();
        let frame = V2WsFrame::ChatMessage {
            id: "msg-quote-6".to_owned(),
            text: "这里要改情节方向，让主角立刻撤退".to_owned(),
            quote: Some(V2QuoteRef {
                chapter_id,
                start_char: 120,
                end_char: 180,
                text: "林越握紧残剑，准备冲向山门。".to_owned(),
            }),
            command: Some("/revise".to_owned()),
            timestamp: "2026-07-01T12:04:00Z".to_owned(),
        };

        assert!(matches!(
            handle_client_v2_frame_for_job(&state, job_id, frame, 200, 1_000)
                .await
                .unwrap(),
            Some(V2WsFrame::StreamInterrupted { .. })
        ));

        assert!(abort_handle.is_finished());
        assert!(!state.active_jobs.lock().unwrap().contains_key(&job_id));
        assert!(handle.await.unwrap_err().is_cancelled());
    }
}
