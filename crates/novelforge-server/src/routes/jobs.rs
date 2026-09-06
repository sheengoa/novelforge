//! 任务队列：创建、查询、取消、重试与预览生成等队列域端点。

use crate::app::AppState;
use axum::extract::Json as ExtractJson;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use novelforge_core::api::GeneratePreviewRequest;
use novelforge_core::api::GeneratePreviewResponse;
use novelforge_core::api::JobRequest;
use novelforge_core::api::JobResponse;
use novelforge_core::api::JobStatusResponse;
use novelforge_core::api::RevisionRepairJobResponse;
use novelforge_core::api::RevisionRepairJobStatus;
use novelforge_core::api::ValidationError;
use novelforge_core::events::WorkflowEventType;
use novelforge_core::ids::JobId;
use novelforge_core::ids::NovelId;
use novelforge_llm::mock::MockProvider;
use novelforge_llm::provider::LlmProvider;
use novelforge_llm::provider::LlmStreamEvent;
use novelforge_llm::provider::LlmStreamSink;
use sqlx::SqlitePool;
use std::future::Future;
use std::pin::Pin;
use uuid::Uuid;

use super::bad_request;
use super::broadcast_pending_intervention;
use super::build_provider_from_settings;
use super::default_provider_settings;
use super::internal_error;
use super::now_rfc3339;
use super::validation_error;
use super::ErrorResponse;

pub async fn create_queue_job(
    State(state): State<AppState>,
    ExtractJson(request): ExtractJson<JobRequest>,
) -> Response {
    if let Err(error) = request.validate() {
        return validation_error(error);
    }
    // 队列只接受 worker 能消费的任务类型，否则任务会永久滞留 queued。
    if !novelforge_engine::job_runner::WORKER_JOB_KINDS.contains(&request.job_kind.as_str()) {
        return validation_error(ValidationError::BadRequest("unsupported_job_kind"));
    }

    match novelforge_engine::job_runner::enqueue_background_job(
        &state.pool,
        request.novel_id,
        &request.job_kind,
        request.payload_json,
    )
    .await
    {
        Ok(job) => (
            StatusCode::CREATED,
            Json(JobResponse {
                queue_job_id: job.queue_job_id,
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to enqueue job");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "job_enqueue_failed",
                }),
            )
                .into_response()
        }
    }
}

pub async fn generate_preview(
    State(state): State<AppState>,
    ExtractJson(request): ExtractJson<GeneratePreviewRequest>,
) -> Response {
    if let Err(error) = request.validate() {
        return validation_error(error);
    }

    let job_id = JobId::new();
    let novel_id = request.novel_id.unwrap_or_else(NovelId::new);
    let operation = request
        .operation
        .clone()
        .unwrap_or_else(|| "draft_chapter".to_owned());
    if let Err(error) = novelforge_store::jobs::create_job_if_absent(
        &state.pool,
        job_id,
        novel_id,
        novelforge_store::jobs::JobStatus::Running,
        &serde_json::json!({
            "workflow": "provider_generate_preview",
            "operation": operation,
        }),
    )
    .await
    {
        tracing::error!(error = %error, "failed to create preview job");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: "preview_job_create_failed",
            }),
        )
            .into_response();
    }

    let pool = state.pool.clone();
    let active_jobs = state.active_jobs.clone();
    let prompt = request.prompt;
    let handle = tokio::spawn(async move {
        if let Err(error) =
            run_generate_preview_job(pool, job_id, novel_id, operation, prompt).await
        {
            tracing::error!(error = %error, "preview generation failed");
        }
        if let Ok(mut active_jobs) = active_jobs.lock() {
            active_jobs.remove(&job_id);
        }
    });
    if let Ok(mut active_jobs) = state.active_jobs.lock() {
        active_jobs.insert(job_id, handle.abort_handle());
    }

    (
        StatusCode::CREATED,
        Json(GeneratePreviewResponse { job_id }),
    )
        .into_response()
}

async fn run_generate_preview_job(
    pool: SqlitePool,
    job_id: JobId,
    novel_id: NovelId,
    operation: String,
    prompt: String,
) -> anyhow::Result<()> {
    let job_key = job_id.0;
    novelforge_store::jobs::record_workflow_event_if_absent(
        &pool,
        &format!("{job_key}:preview-started"),
        novel_id,
        job_id,
        WorkflowEventType::JobStarted,
        &serde_json::json!({ "job_id": job_id, "step": "provider_generation_started" }),
    )
    .await?;

    let settings = novelforge_store::settings::load_provider_settings(&pool)
        .await?
        .unwrap_or_else(default_provider_settings);
    let provider = if settings.provider_kind == "mock" {
        None
    } else {
        match build_provider_from_settings(settings) {
            Ok(provider) => Some(provider),
            Err(error) => {
                record_preview_failed_event(&pool, job_id, novel_id, &operation, error.to_string())
                    .await?;
                return Ok(());
            }
        }
    };

    let mut sink = PreviewEventSink::new(pool.clone(), job_id, novel_id, operation.clone());
    let stream_result = if let Some(provider) = provider {
        provider
            .stream_complete_into(
                novelforge_llm::provider::LlmRequest::new(operation.clone(), prompt),
                &mut sink,
            )
            .await
    } else {
        MockProvider
            .stream_complete_into(
                novelforge_llm::provider::LlmRequest::new("draft_scenes", "Draft preview."),
                &mut sink,
            )
            .await
    };

    if let Err(error) = stream_result {
        record_preview_failed_event(&pool, job_id, novel_id, &operation, error.to_string()).await?;
        novelforge_store::jobs::update_job_status(
            &pool,
            job_id,
            novelforge_store::jobs::JobStatus::Failed,
        )
        .await?;
        return Ok(());
    }

    if !sink.provider_failed {
        novelforge_store::jobs::record_workflow_event_if_absent(
            &pool,
            &format!("{job_key}:preview-job-completed"),
            novel_id,
            job_id,
            WorkflowEventType::JobCompleted,
            &serde_json::json!({ "job_id": job_id }),
        )
        .await?;
        novelforge_store::jobs::update_job_status(
            &pool,
            job_id,
            novelforge_store::jobs::JobStatus::Completed,
        )
        .await?;
    } else {
        novelforge_store::jobs::update_job_status(
            &pool,
            job_id,
            novelforge_store::jobs::JobStatus::Failed,
        )
        .await?;
    }

    Ok(())
}

struct PreviewEventSink {
    pool: SqlitePool,
    job_id: JobId,
    novel_id: NovelId,
    operation: String,
    sequence: u64,
    full_text: String,
    provider_failed: bool,
    pending_delta: String,
}

/// 流式 delta 聚合落盘阈值：避免每 token 一次 SQLite 写独占连接池。
const PREVIEW_DELTA_FLUSH_BYTES: usize = 4096;

impl PreviewEventSink {
    fn new(pool: SqlitePool, job_id: JobId, novel_id: NovelId, operation: String) -> Self {
        Self {
            pool,
            job_id,
            novel_id,
            operation,
            sequence: 0,
            full_text: String::new(),
            provider_failed: false,
            pending_delta: String::new(),
        }
    }

    async fn flush_pending_delta(&mut self) -> anyhow::Result<()> {
        if self.pending_delta.is_empty() {
            return Ok(());
        }
        let job_key = self.job_id.0;
        let delta = std::mem::take(&mut self.pending_delta);
        self.sequence += 1;
        novelforge_store::jobs::record_workflow_event_if_absent(
            &self.pool,
            &format!(
                "{job_key}:preview-delta-{sequence:08}",
                sequence = self.sequence
            ),
            self.novel_id,
            self.job_id,
            WorkflowEventType::ProviderTextDelta,
            &serde_json::json!({
                "job_id": self.job_id,
                "operation": self.operation,
                "sequence": self.sequence,
                "delta": delta,
            }),
        )
        .await
    }
}

impl LlmStreamSink for PreviewEventSink {
    fn push<'a>(
        &'a mut self,
        event: LlmStreamEvent,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'a>> {
        Box::pin(async move {
            let job_key = self.job_id.0;
            match event {
                LlmStreamEvent::TextDelta(delta) => {
                    self.full_text.push_str(&delta);
                    self.pending_delta.push_str(&delta);
                    if self.pending_delta.len() >= PREVIEW_DELTA_FLUSH_BYTES {
                        self.flush_pending_delta().await?;
                    }
                }
                LlmStreamEvent::Finished { finish_reason } => {
                    self.flush_pending_delta().await?;
                    novelforge_store::jobs::record_workflow_event_if_absent(
                        &self.pool,
                        &format!("{job_key}:preview-completed"),
                        self.novel_id,
                        self.job_id,
                        WorkflowEventType::ProviderTextCompleted,
                        &serde_json::json!({
                            "job_id": self.job_id,
                            "operation": self.operation,
                            "text": self.full_text,
                            "finish_reason": finish_reason,
                        }),
                    )
                    .await?;
                }
                LlmStreamEvent::ProviderError { message } => {
                    self.provider_failed = true;
                    record_preview_failed_event(
                        &self.pool,
                        self.job_id,
                        self.novel_id,
                        &self.operation,
                        message,
                    )
                    .await?;
                }
                LlmStreamEvent::Usage(_) => {}
            }

            Ok(())
        })
    }
}

async fn record_preview_failed_event(
    pool: &SqlitePool,
    job_id: JobId,
    novel_id: NovelId,
    operation: &str,
    message: String,
) -> anyhow::Result<()> {
    let job_key = job_id.0;
    novelforge_store::jobs::record_workflow_event_if_absent(
        pool,
        &format!("{job_key}:preview-failed"),
        novel_id,
        job_id,
        WorkflowEventType::ProviderTextFailed,
        &serde_json::json!({
            "job_id": job_id,
            "operation": operation,
            "message": message,
        }),
    )
    .await?;
    novelforge_store::jobs::update_job_status(
        pool,
        job_id,
        novelforge_store::jobs::JobStatus::Failed,
    )
    .await?;

    Ok(())
}

pub async fn get_queue_job(
    State(state): State<AppState>,
    Path(queue_job_id): Path<String>,
) -> Response {
    match novelforge_store::job_queue::load_job(&state.pool, &queue_job_id).await {
        Ok(Some(job)) => (StatusCode::OK, Json(job_status_response(job))).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "job_not_found",
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to load queue job");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "job_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn cancel_queue_job(
    State(state): State<AppState>,
    Path(queue_job_id): Path<String>,
) -> Response {
    match novelforge_engine::job_runner::cancel_background_job(&state.pool, &queue_job_id).await {
        Ok(()) => {
            abort_registered_active_job(&state, &queue_job_id);
            get_queue_job(State(state), Path(queue_job_id)).await
        }
        Err(error) => {
            tracing::error!(error = %error, "failed to cancel queue job");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "job_cancel_failed",
                }),
            )
                .into_response()
        }
    }
}

fn abort_registered_active_job(state: &AppState, queue_job_id: &str) {
    let Ok(job_uuid) = Uuid::parse_str(queue_job_id) else {
        return;
    };
    if let Ok(mut active_jobs) = state.active_jobs.lock() {
        if let Some(handle) = active_jobs.remove(&JobId(job_uuid)) {
            handle.abort();
        }
    }
}

pub async fn retry_queue_job(
    State(state): State<AppState>,
    Path(queue_job_id): Path<String>,
) -> Response {
    match novelforge_engine::job_runner::retry_background_job(&state.pool, &queue_job_id).await {
        Ok(_) => get_queue_job(State(state), Path(queue_job_id)).await,
        Err(error) => {
            tracing::error!(error = %error, "failed to retry queue job");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "job_retry_failed",
                }),
            )
                .into_response()
        }
    }
}

pub async fn create_revision_repair_job(
    State(state): State<AppState>,
    Path(job_id): Path<String>,
) -> Response {
    let Ok(job_id) = Uuid::parse_str(&job_id).map(JobId) else {
        return bad_request("invalid_job_id");
    };

    let request =
        match novelforge_store::revision_requests::claim_next_revision_request(&state.pool, job_id)
            .await
        {
            Ok(Some(request)) => request,
            Ok(None) => {
                return (
                    StatusCode::NOT_FOUND,
                    Json(ErrorResponse {
                        error: "revision_request_not_found",
                    }),
                )
                    .into_response();
            }
            Err(error) => {
                tracing::error!(error = %error, "failed to claim revision request");
                return internal_error("revision_request_unavailable");
            }
        };

    let chapter = match novelforge_store::chapters::load_chapter_by_chapter_id(
        &state.pool,
        request.chapter_id,
    )
    .await
    {
        Ok(Some(chapter)) => chapter,
        Ok(None) => {
            tracing::error!(
                chapter_id = %request.chapter_id.0,
                "revision request chapter not found"
            );
            return internal_error("chapter_unavailable");
        }
        Err(error) => {
            tracing::error!(error = %error, "failed to load revision request chapter");
            return internal_error("chapter_unavailable");
        }
    };

    if let Err(error) = novelforge_store::revision_requests::record_revision_request_event(
        &state.pool,
        chapter.novel_id,
        &request,
    )
    .await
    {
        tracing::error!(error = %error, "failed to record revision request event");
        return internal_error("revision_request_unavailable");
    }

    let payload = serde_json::json!({
        "revision_request_id": request.id.to_string(),
        "source_job_id": request.job_id.0.to_string(),
        "chapter_id": request.chapter_id.0.to_string(),
        "instruction": request.instruction,
        "quote": {
            "text": request.quote_text,
            "start_char": request.quote_start_char,
            "end_char": request.quote_end_char,
        },
    });

    match novelforge_store::job_queue::enqueue_job(&state.pool, None, "revision_repair", payload)
        .await
    {
        Ok(job) => {
            // 任务由队列 worker 统一消费；这里不再 spawn 直接执行，
            // 避免与 worker 形成同一任务的双执行方竞态。
            let now = now_rfc3339();
            let intervention_row = novelforge_store::interventions::InterventionRow {
                id: Uuid::now_v7(),
                novel_id: chapter.novel_id,
                chapter_id: Some(request.chapter_id),
                point: "revision_arbitration".to_owned(),
                label: "返修裁定".to_owned(),
                description: "确认审查结果或覆盖误报。".to_owned(),
                actions_json: r#"["approve","modify","override_false_positive"]"#.to_owned(),
                status: "pending".to_owned(),
                decision: None,
                decision_note: None,
                created_at: now.clone(),
                updated_at: now,
                resolved_at: None,
            };
            if let Err(error) = novelforge_store::interventions::insert_intervention_with_event(
                &state.pool,
                &intervention_row,
            )
            .await
            {
                tracing::error!(error = %error, "failed to persist revision arbitration intervention");
                return internal_error("intervention_unavailable");
            }
            broadcast_pending_intervention(&state, &intervention_row);

            (
                StatusCode::CREATED,
                Json(RevisionRepairJobResponse {
                    revision_request_id: request.id.to_string(),
                    chapter_id: request.chapter_id,
                    job: RevisionRepairJobStatus {
                        queue_job_id: job.queue_job_id,
                        job_kind: job.job_kind,
                        status: job.status,
                        progress_step: job.progress_step,
                        progress_percent: job.progress_percent,
                        payload_json: job.payload_json,
                    },
                }),
            )
                .into_response()
        }
        Err(error) => {
            tracing::error!(error = %error, "failed to enqueue revision repair job");
            internal_error("job_enqueue_failed")
        }
    }
}

fn job_status_response(job: novelforge_store::job_queue::QueueJob) -> JobStatusResponse {
    JobStatusResponse {
        queue_job_id: job.queue_job_id,
        status: job.status,
        progress_step: job.progress_step,
        progress_percent: job.progress_percent,
    }
}

#[cfg(test)]
mod queue_job_route_tests {
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
        time::Duration,
    };

    use axum::{
        extract::{Path, State},
        http::StatusCode,
    };
    use tokio::sync::broadcast;

    use super::*;
    use crate::app::JobWsTicket;

    #[tokio::test]
    async fn cancelling_queue_job_aborts_registered_active_job_handle() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let state = AppState {
            pool: pool.clone(),
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::<String, JobWsTicket>::new())),
            intervention_events: broadcast::channel(8).0,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
        };
        let job = novelforge_store::job_queue::enqueue_job(
            &pool,
            None,
            "write_chapter",
            serde_json::json!({ "source": "manual-cancel" }),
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
        let handle = tokio::spawn(async {
            tokio::time::sleep(Duration::from_secs(60)).await;
        });
        let abort_handle = handle.abort_handle();
        state
            .active_jobs
            .lock()
            .unwrap()
            .insert(job_id, abort_handle.clone());

        let response = cancel_queue_job(State(state.clone()), Path(job.queue_job_id.clone())).await;

        assert_eq!(response.status(), StatusCode::OK);
        assert!(abort_handle.is_finished());
        assert!(!state.active_jobs.lock().unwrap().contains_key(&job_id));
        assert!(handle.await.unwrap_err().is_cancelled());
    }
}
