use axum::{
    extract::{rejection::JsonRejection, Json as ExtractJson, Path, State},
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use novelforge_core::api::{
    CreateNovelRequest, CurrentReadModel, GeneratePreviewRequest, GeneratePreviewResponse,
    JobRequest, JobResponse, JobStatusResponse, ListNovelsResponse, NovelExportFormat,
    ProviderHealthResponse, ProviderSettingsRequest, QualityConfirmationRequest,
    QualityConfirmationResponse, RecoveryActionResponse, SaveSceneDraftRequest, SceneDraftResponse,
    SettingsResponse, StartWriteChapterRequest, ValidationError,
};
use novelforge_core::events::WorkflowEventType;
use novelforge_core::ids::{JobId, NovelId, SceneId};
use novelforge_core::models::{AuditSeverity, FinalVerdict, RiskAction};
use novelforge_engine::{
    agent_runtime::{build_agent_request, record_agent_call, AgentCallTelemetry, AgentKind},
    demo_runtime::{
        load_or_rebuild_demo_read_model, persist_submitted_write_chapter_command,
        persist_write_chapter_with_provider_metadata_target, PersistedWriteChapterResult,
        SubmittedWriteChapterCommand,
    },
    workflow::{SubmittedSceneDraft, WorkflowResult},
};
use novelforge_llm::{
    anthropic_messages::AnthropicMessagesProvider,
    azure_openai_chat_completions::AzureOpenAiChatCompletionsProvider,
    config::ProviderConfig,
    gemini_generate_content::GeminiGenerateContentProvider,
    mock::MockProvider,
    ollama_chat::OllamaChatProvider,
    openai_compatible::OpenAiCompatibleProvider,
    provider::{LlmProvider, LlmStreamEvent, LlmStreamSink},
};
use serde::Serialize;
use sqlx::SqlitePool;
use std::{
    future::Future,
    pin::Pin,
    time::{SystemTime, UNIX_EPOCH},
};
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
pub struct WriteChapterErrorResponse {
    error: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    retryable: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct ReviewResponse {
    final_verdict: &'static str,
    fatal_findings: usize,
    risk_score: Option<u8>,
    risk_action: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct OperationHistoryResponse {
    operations: Vec<OperationHistoryItem>,
}

#[derive(Debug, Serialize)]
pub struct OperationHistoryItem {
    operation_kind: String,
    status: String,
    message: String,
    created_at: String,
}

#[derive(Debug, Serialize)]
pub struct DiagnosticsExportResponse {
    trace_id: String,
    settings: SettingsResponse,
    diagnostics: novelforge_core::api::DiagnosticsResponse,
    recent_operations: Vec<OperationHistoryItem>,
    job_summary: JobSummary,
    migration_version: i64,
}

#[derive(Debug, Serialize)]
pub struct JobSummary {
    total_jobs: u64,
    queued_jobs: u64,
    running_jobs: u64,
    failed_jobs: u64,
    cancelled_jobs: u64,
}

pub async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

pub async fn create_novel(
    State(state): State<AppState>,
    ExtractJson(request): ExtractJson<CreateNovelRequest>,
) -> Response {
    if let Err(error) = request.validate() {
        return validation_error(error);
    }

    match novelforge_engine::product_runtime::create_novel(&state.pool, request).await {
        Ok(response) => (StatusCode::CREATED, Json(response)).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "create novel failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "create_novel_failed",
                }),
            )
                .into_response()
        }
    }
}

pub async fn list_novels(State(state): State<AppState>) -> Response {
    match novelforge_store::novels::list_novels(&state.pool).await {
        Ok(novels) => (StatusCode::OK, Json(ListNovelsResponse { novels })).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "list novels failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "list_novels_failed",
                }),
            )
                .into_response()
        }
    }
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
                };
                let outcome = match novelforge_engine::team_runtime::team_pipeline_mode() {
                    novelforge_engine::team_runtime::TeamPipelineMode::Off => {
                        persist_submitted_write_chapter_command(&state.pool, command).await
                    }
                    novelforge_engine::team_runtime::TeamPipelineMode::Shadow => {
                        run_team_write_chapter_command(&state.pool, command, false).await
                    }
                    novelforge_engine::team_runtime::TeamPipelineMode::Primary => {
                        run_team_write_chapter_command(&state.pool, command, true).await
                    }
                };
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

pub async fn create_queue_job(
    State(state): State<AppState>,
    ExtractJson(request): ExtractJson<JobRequest>,
) -> Response {
    if let Err(error) = request.validate() {
        return validation_error(error);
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
    let prompt = request.prompt;
    tokio::spawn(async move {
        if let Err(error) =
            run_generate_preview_job(pool, job_id, novel_id, operation, prompt).await
        {
            tracing::error!(error = %error, "preview generation failed");
        }
    });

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
}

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
        }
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
                    self.sequence += 1;
                    self.full_text.push_str(&delta);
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
                    .await?;
                }
                LlmStreamEvent::Finished { finish_reason } => {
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
        Ok(()) => get_queue_job(State(state), Path(queue_job_id)).await,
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

fn job_status_response(job: novelforge_store::job_queue::QueueJob) -> JobStatusResponse {
    JobStatusResponse {
        queue_job_id: job.queue_job_id,
        status: job.status,
        progress_step: job.progress_step,
        progress_percent: job.progress_percent,
    }
}

/// Team pipeline 启用时的写章命令：选择 provider 后调用 engine 的 team 命令。
async fn run_team_write_chapter_command(
    pool: &SqlitePool,
    command: SubmittedWriteChapterCommand,
    primary: bool,
) -> anyhow::Result<novelforge_engine::workflow::SubmittedWorkflowResult> {
    let settings = novelforge_store::settings::load_provider_settings(pool)
        .await?
        .unwrap_or_else(default_provider_settings);
    let target_chars = configured_chapter_character_target(pool).await?;
    let provider_kind = settings.provider_kind.clone();

    match provider_kind.as_str() {
        "mock" => {
            if primary {
                novelforge_engine::team_runtime::persist_team_write_chapter_primary_command(
                    pool,
                    &MockProvider,
                    &provider_kind,
                    target_chars,
                    command,
                )
                .await
            } else {
                novelforge_engine::team_runtime::persist_team_write_chapter_command(
                    pool,
                    &MockProvider,
                    &provider_kind,
                    target_chars,
                    command,
                )
                .await
            }
        }
        "openai_compatible"
        | "anthropic_messages"
        | "gemini_generate_content"
        | "ollama_chat"
        | "azure_openai_chat_completions" => {
            let provider = build_provider_from_settings(settings)?;
            if primary {
                novelforge_engine::team_runtime::persist_team_write_chapter_primary_command(
                    pool,
                    provider.as_ref(),
                    &provider_kind,
                    target_chars,
                    command,
                )
                .await
            } else {
                novelforge_engine::team_runtime::persist_team_write_chapter_command(
                    pool,
                    provider.as_ref(),
                    &provider_kind,
                    target_chars,
                    command,
                )
                .await
            }
        }
        other => anyhow::bail!("unsupported provider kind: {other}"),
    }
}

async fn persist_configured_write_chapter(pool: &SqlitePool) -> anyhow::Result<WorkflowResult> {
    let settings = novelforge_store::settings::load_provider_settings(pool)
        .await?
        .unwrap_or_else(default_provider_settings);
    let target_chars = configured_chapter_character_target(pool).await?;
    let writer_prompt = writer_provider_prompt_for_target(target_chars);
    let request =
        build_agent_request(pool, AgentKind::Writer, "draft_scenes", &writer_prompt).await?;
    let telemetry_operation = request.operation.clone();
    let telemetry_model = request
        .model_override
        .clone()
        .unwrap_or_else(|| settings.model.clone());
    let telemetry_provider_kind = settings.provider_kind.clone();

    match settings.provider_kind.as_str() {
        "mock" => {
            let provider = MockProvider;
            record_provider_workflow_result(
                pool,
                AgentKind::Writer,
                &telemetry_provider_kind,
                &telemetry_model,
                &telemetry_operation,
                persist_write_chapter_with_provider_metadata_target(
                    pool,
                    &provider,
                    request,
                    target_chars,
                )
                .await,
            )
            .await
        }
        "openai_compatible"
        | "anthropic_messages"
        | "gemini_generate_content"
        | "ollama_chat"
        | "azure_openai_chat_completions" => {
            let provider = match build_provider_from_settings(settings) {
                Ok(provider) => provider,
                Err(error) => {
                    record_provider_error(
                        pool,
                        AgentKind::Writer,
                        &telemetry_provider_kind,
                        &telemetry_model,
                        &telemetry_operation,
                    )
                    .await?;
                    return Err(error);
                }
            };
            record_provider_workflow_result(
                pool,
                AgentKind::Writer,
                &telemetry_provider_kind,
                &telemetry_model,
                &telemetry_operation,
                persist_write_chapter_with_provider_metadata_target(
                    pool,
                    provider.as_ref(),
                    request,
                    target_chars,
                )
                .await,
            )
            .await
        }
        provider_kind => anyhow::bail!("unsupported provider kind: {provider_kind}"),
    }
}

async fn configured_chapter_character_target(pool: &SqlitePool) -> anyhow::Result<u32> {
    Ok(load_or_rebuild_demo_read_model(pool)
        .await?
        .and_then(|model| {
            let target = model.chapter_length.target_chars;
            (7_000..=10_000).contains(&target).then_some(target)
        })
        .unwrap_or_else(random_chapter_character_target))
}

fn build_provider_from_settings(
    settings: ProviderSettingsRequest,
) -> anyhow::Result<Box<dyn LlmProvider>> {
    let config = ProviderConfig {
        provider_kind: settings.provider_kind.clone(),
        base_url: settings.base_url,
        model: settings.model,
        api_key_env: settings.api_key_env,
        allow_local_base_url: settings.allow_local_base_url,
    };

    match settings.provider_kind.as_str() {
        "openai_compatible" => Ok(Box::new(OpenAiCompatibleProvider::new(config)?)),
        "anthropic_messages" => Ok(Box::new(AnthropicMessagesProvider::new(config)?)),
        "gemini_generate_content" => Ok(Box::new(GeminiGenerateContentProvider::new(config)?)),
        "ollama_chat" => Ok(Box::new(OllamaChatProvider::new(config)?)),
        "azure_openai_chat_completions" => {
            Ok(Box::new(AzureOpenAiChatCompletionsProvider::new(config)?))
        }
        provider_kind => anyhow::bail!("unsupported provider kind: {provider_kind}"),
    }
}

async fn record_provider_workflow_result(
    pool: &SqlitePool,
    agent_kind: AgentKind,
    provider_kind: &str,
    model: &str,
    operation: &str,
    result: anyhow::Result<PersistedWriteChapterResult>,
) -> anyhow::Result<WorkflowResult> {
    match result {
        Ok(result) => {
            let response = &result.provider_response;
            record_agent_call(
                pool,
                AgentCallTelemetry {
                    agent_kind,
                    novel_id: None,
                    provider_kind,
                    model,
                    operation,
                    prompt_tokens: response.usage.prompt_tokens as u64,
                    completion_tokens: response.usage.completion_tokens as u64,
                    latency_ms: response.latency_ms,
                    retry_count: response.retry_count as u64,
                    status: response.status.as_str(),
                    error_kind: response.provider_error_kind.as_deref(),
                },
            )
            .await?;
            Ok(result.workflow_result)
        }
        Err(error) => {
            record_provider_error(pool, agent_kind, provider_kind, model, operation).await?;
            Err(error)
        }
    }
}

async fn record_provider_error(
    pool: &SqlitePool,
    agent_kind: AgentKind,
    provider_kind: &str,
    model: &str,
    operation: &str,
) -> anyhow::Result<()> {
    record_agent_call(
        pool,
        AgentCallTelemetry {
            agent_kind,
            novel_id: None,
            provider_kind,
            model,
            operation,
            prompt_tokens: 0,
            completion_tokens: 0,
            latency_ms: 0,
            retry_count: 0,
            status: "error",
            error_kind: Some("provider_error"),
        },
    )
    .await
}

pub async fn get_scene_draft(
    State(state): State<AppState>,
    Path((novel_id, scene_id)): Path<(String, String)>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let Ok(scene_uuid) = scene_id.parse() else {
        return bad_request("invalid_scene_id");
    };

    match novelforge_store::drafts::latest_scene_draft(
        &state.pool,
        NovelId(novel_uuid),
        SceneId(scene_uuid),
    )
    .await
    {
        Ok(Some(draft)) => (StatusCode::OK, Json(draft)).into_response(),
        Ok(None) => (
            StatusCode::OK,
            Json(SceneDraftResponse {
                scene_id: SceneId(scene_uuid),
                revision: 0,
                draft_text: String::new(),
            }),
        )
            .into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: "draft_unavailable",
            }),
        )
            .into_response(),
    }
}

pub async fn save_scene_draft(
    State(state): State<AppState>,
    Path((novel_id, scene_id)): Path<(String, String)>,
    ExtractJson(request): ExtractJson<SaveSceneDraftRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let Ok(scene_uuid) = scene_id.parse() else {
        return bad_request("invalid_scene_id");
    };
    if let Err(error) = request.validate() {
        return validation_error(error);
    }

    match novelforge_store::drafts::save_scene_draft(
        &state.pool,
        NovelId(novel_uuid),
        SceneId(scene_uuid),
        request.base_revision,
        request.draft_text,
    )
    .await
    {
        Ok(response) => (StatusCode::OK, Json(response)).into_response(),
        Err(ref error)
            if error
                .downcast_ref::<novelforge_core::errors::CoreError>()
                .is_some_and(|e| {
                    matches!(e, novelforge_core::errors::CoreError::DraftConflict { .. })
                }) =>
        {
            (
                StatusCode::CONFLICT,
                Json(ErrorResponse {
                    error: "draft_revision_conflict",
                }),
            )
                .into_response()
        }
        Err(ref error)
            if error
                .downcast_ref::<novelforge_core::errors::CoreError>()
                .is_some_and(|e| {
                    matches!(e, novelforge_core::errors::CoreError::Validation(_))
                }) =>
        {
            let code = error
                .downcast_ref::<novelforge_core::errors::CoreError>()
                .unwrap()
                .code();
            match code {
                "empty_draft_text" => (
                    StatusCode::BAD_REQUEST,
                    Json(ErrorResponse {
                        error: "empty_draft_text",
                    }),
                ),
                "draft_too_large" => (
                    StatusCode::PAYLOAD_TOO_LARGE,
                    Json(ErrorResponse {
                        error: "draft_too_large",
                    }),
                ),
                _ => (StatusCode::BAD_REQUEST, Json(ErrorResponse { error: code })),
            }
            .into_response()
        }
        Err(error) => {
            tracing::error!(error = %error, "save scene draft failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "save_draft_failed",
                }),
            )
                .into_response()
        }
    }
}

fn bad_request(error: &'static str) -> Response {
    (StatusCode::BAD_REQUEST, Json(ErrorResponse { error })).into_response()
}

fn payload_too_large(error: &'static str) -> Response {
    (StatusCode::PAYLOAD_TOO_LARGE, Json(ErrorResponse { error })).into_response()
}

fn validation_error(error: ValidationError) -> Response {
    match error {
        ValidationError::BadRequest(_) => bad_request(error.code()),
        ValidationError::PayloadTooLarge(_) => payload_too_large(error.code()),
    }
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
            let (status, response) = classify_write_chapter_error(&error);

            (status, Json(response)).into_response()
        }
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

pub async fn current_read_model(State(state): State<AppState>) -> Response {
    match load_current_read_model_response(&state.pool).await {
        Ok(read_model) => (StatusCode::OK, Json(read_model)).into_response(),
        Err(response) => response,
    }
}

pub async fn novel_read_model(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };

    match novelforge_engine::product_runtime::load_read_model(&state.pool, NovelId(uuid)).await {
        Ok(Some(read_model)) => (StatusCode::OK, Json(read_model)).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "novel_not_found",
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to load novel read model");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "read_model_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn current_review(State(state): State<AppState>) -> Response {
    let read_model = match load_current_read_model_response(&state.pool).await {
        Ok(read_model) => read_model,
        Err(response) => return response,
    };
    review_response(read_model)
}

pub async fn novel_review(State(state): State<AppState>, Path(novel_id): Path<String>) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };

    match novelforge_engine::product_runtime::load_read_model(&state.pool, NovelId(uuid)).await {
        Ok(Some(read_model)) => review_response(read_model),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "novel_not_found",
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to load novel review");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "review_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn current_quality_report(State(state): State<AppState>) -> Response {
    let read_model = match load_current_read_model_response(&state.pool).await {
        Ok(read_model) => read_model,
        Err(response) => return response,
    };

    quality_report_response(read_model)
}

pub async fn novel_quality_report(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };

    let novel_id = NovelId(uuid);
    match novelforge_engine::product_runtime::load_read_model(&state.pool, NovelId(uuid)).await {
        Ok(Some(read_model)) => {
            let confirmation =
                match novelforge_store::quality_confirmation::load_quality_confirmation(
                    &state.pool,
                    novel_id,
                )
                .await
                {
                    Ok(confirmation) => confirmation,
                    Err(error) => {
                        tracing::error!(error = %error, "failed to load quality confirmation");
                        return (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(ErrorResponse {
                                error: "quality_report_unavailable",
                            }),
                        )
                            .into_response();
                    }
                };

            let report = novelforge_engine::quality_report::build_quality_report(&read_model);
            (
                StatusCode::OK,
                Json(apply_quality_confirmation(report, confirmation)),
            )
                .into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "novel_not_found",
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to load novel quality report");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "quality_report_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn confirm_current_quality_report(
    ExtractJson(request): ExtractJson<QualityConfirmationRequest>,
) -> Response {
    quality_confirmation_response(&request.action)
}

pub async fn confirm_novel_quality_report(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<QualityConfirmationRequest>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };

    if !matches!(
        request.action.as_str(),
        "confirm_human_review" | "mark_false_positive"
    ) {
        return bad_request("invalid_quality_confirmation_action");
    }

    let novel_id = NovelId(uuid);
    match novelforge_engine::product_runtime::load_read_model(&state.pool, novel_id).await {
        Ok(Some(_)) => {
            let state = match novelforge_store::quality_confirmation::save_quality_confirmation(
                &state.pool,
                novel_id,
                &request.action,
            )
            .await
            {
                Ok(state) => state,
                Err(error) => {
                    tracing::error!(error = %error, "failed to save quality confirmation");
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ErrorResponse {
                            error: "quality_confirmation_unavailable",
                        }),
                    )
                        .into_response();
                }
            };

            quality_confirmation_state_response(&request.action, state)
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "novel_not_found",
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to confirm novel quality report");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "quality_confirmation_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn export_novel(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };

    match novelforge_engine::product_runtime::export_novel(&state.pool, NovelId(uuid)).await {
        Ok(Some(export)) => {
            match NovelExportFormat::from_query(query.get("format").map(String::as_str)) {
                NovelExportFormat::Json => (StatusCode::OK, Json(export)).into_response(),
                NovelExportFormat::Txt => (
                    StatusCode::OK,
                    [(
                        axum::http::header::CONTENT_TYPE,
                        HeaderValue::from_static("text/plain; charset=utf-8"),
                    )],
                    novelforge_engine::product_runtime::render_novel_export_txt(&export),
                )
                    .into_response(),
                NovelExportFormat::Md => (
                    StatusCode::OK,
                    [(
                        axum::http::header::CONTENT_TYPE,
                        HeaderValue::from_static("text/markdown; charset=utf-8"),
                    )],
                    novelforge_engine::product_runtime::render_novel_export_md(&export),
                )
                    .into_response(),
            }
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "novel_not_found",
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to export novel");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "export_unavailable",
                }),
            )
                .into_response()
        }
    }
}

fn quality_report_response(read_model: CurrentReadModel) -> Response {
    (
        StatusCode::OK,
        Json(novelforge_engine::quality_report::build_quality_report(
            &read_model,
        )),
    )
        .into_response()
}

fn apply_quality_confirmation(
    mut report: novelforge_core::api::QualityReportResponse,
    state: Option<novelforge_store::quality_confirmation::QualityConfirmationState>,
) -> novelforge_core::api::QualityReportResponse {
    if let Some(state) = state {
        report.false_positive_state = state.false_positive_state;
        report.human_confirmation_state = state.human_confirmation_state;
    }

    report
}

fn quality_confirmation_response(action: &str) -> Response {
    let response = match action {
        "confirm_human_review" => QualityConfirmationResponse {
            false_positive_state: "unreviewed".to_owned(),
            human_confirmation_state: "confirmed".to_owned(),
            message: "Human review confirmed.".to_owned(),
        },
        "mark_false_positive" => QualityConfirmationResponse {
            false_positive_state: "marked_false_positive".to_owned(),
            human_confirmation_state: "confirmed".to_owned(),
            message: "Finding marked as false positive after human review.".to_owned(),
        },
        _ => return bad_request("invalid_quality_confirmation_action"),
    };

    (StatusCode::OK, Json(response)).into_response()
}

fn quality_confirmation_state_response(
    action: &str,
    state: novelforge_store::quality_confirmation::QualityConfirmationState,
) -> Response {
    let message = match action {
        "confirm_human_review" => "Human review confirmed.",
        "mark_false_positive" => "Finding marked as false positive after human review.",
        _ => return bad_request("invalid_quality_confirmation_action"),
    };

    (
        StatusCode::OK,
        Json(QualityConfirmationResponse {
            false_positive_state: state.false_positive_state,
            human_confirmation_state: state.human_confirmation_state,
            message: message.to_owned(),
        }),
    )
        .into_response()
}

fn review_response(read_model: CurrentReadModel) -> Response {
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

pub async fn settings(State(state): State<AppState>) -> Response {
    match novelforge_store::settings::load_provider_settings(&state.pool).await {
        Ok(Some(settings)) => (StatusCode::OK, Json(settings_response(settings))).into_response(),
        Ok(None) => (
            StatusCode::OK,
            Json(settings_response(default_provider_settings())),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "load settings failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "settings_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn save_provider_settings(
    State(state): State<AppState>,
    ExtractJson(request): ExtractJson<ProviderSettingsRequest>,
) -> Response {
    if let Err(error) = request.validate() {
        return validation_error(error);
    }

    let config = novelforge_llm::config::ProviderConfig {
        provider_kind: request.provider_kind.clone(),
        base_url: request.base_url.clone(),
        model: request.model.clone(),
        api_key_env: request.api_key_env.clone(),
        allow_local_base_url: request.allow_local_base_url,
    };

    if let Err(error) = novelforge_llm::config::validate_provider_config(&config) {
        tracing::warn!(error = %error, "provider settings rejected");
        return bad_request("invalid_provider_settings");
    }

    match novelforge_store::settings::save_provider_settings(&state.pool, &request).await {
        Ok(()) => (StatusCode::OK, Json(settings_response(request))).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "save provider settings failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "save_provider_settings_failed",
                }),
            )
                .into_response()
        }
    }
}

pub async fn provider_health(State(state): State<AppState>) -> Response {
    let settings = match novelforge_store::settings::load_provider_settings(&state.pool).await {
        Ok(Some(settings)) => settings,
        Ok(None) => default_provider_settings(),
        Err(error) => {
            tracing::error!(error = %error, "load settings for provider health failed");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "settings_unavailable",
                }),
            )
                .into_response();
        }
    };

    // Not configured: report as "unconfigured" rather than "ok"
    if settings.api_key_env.is_none() {
        return Json(ProviderHealthResponse {
            status: "unconfigured".to_owned(),
            provider_kind: settings.provider_kind,
            model: settings.model,
        })
        .into_response();
    }

    // Check if the actual API key env var is set
    let api_key_set = std::env::var(settings.api_key_env.as_deref().unwrap_or("")).is_ok();

    let status = if api_key_set {
        "configured".to_owned()
    } else {
        "missing_credentials".to_owned()
    };

    Json(ProviderHealthResponse {
        status,
        provider_kind: settings.provider_kind,
        model: settings.model,
    })
    .into_response()
}

pub async fn diagnostics(State(state): State<AppState>) -> Response {
    match novelforge_store::telemetry::load_diagnostics(&state.pool).await {
        Ok(diagnostics) => (StatusCode::OK, Json(diagnostics)).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "load diagnostics failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "diagnostics_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn diagnostics_export(State(state): State<AppState>) -> Response {
    let trace_id = Uuid::now_v7().to_string();

    match load_diagnostics_export(&state.pool, &trace_id).await {
        Ok(export) => {
            let mut response = (StatusCode::OK, Json(export)).into_response();
            if let Ok(header_value) = HeaderValue::from_str(&trace_id) {
                response
                    .headers_mut()
                    .insert("x-novelforge-trace-id", header_value);
            }
            response
        }
        Err(error) => {
            tracing::error!(trace_id = %trace_id, error = %error, "load diagnostics export failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "diagnostics_export_unavailable",
                }),
            )
                .into_response()
        }
    }
}

async fn load_diagnostics_export(
    pool: &SqlitePool,
    trace_id: &str,
) -> anyhow::Result<DiagnosticsExportResponse> {
    let settings = novelforge_store::settings::load_provider_settings(pool)
        .await?
        .unwrap_or_else(default_provider_settings);
    let diagnostics = novelforge_store::telemetry::load_diagnostics(pool).await?;
    let recent_operations = novelforge_store::operation_history::list_operations(pool, 50)
        .await?
        .into_iter()
        .map(|operation| OperationHistoryItem {
            operation_kind: operation.operation_kind,
            status: operation.status,
            message: operation.message,
            created_at: operation.created_at,
        })
        .collect();
    let job_summary = load_job_summary(pool).await?;
    let migration_version = sqlx::query_scalar::<_, i64>("PRAGMA user_version")
        .fetch_one(pool)
        .await?;

    Ok(DiagnosticsExportResponse {
        trace_id: trace_id.to_owned(),
        settings: settings_response(settings),
        diagnostics,
        recent_operations,
        job_summary,
        migration_version,
    })
}

async fn load_job_summary(pool: &SqlitePool) -> anyhow::Result<JobSummary> {
    let (total_jobs, queued_jobs, running_jobs, failed_jobs, cancelled_jobs) =
        sqlx::query_as::<_, (i64, i64, i64, i64, i64)>(
            r#"
            SELECT
                COUNT(*) AS total_jobs,
                COALESCE(SUM(CASE WHEN status IN ('queued', 'retry_queued') THEN 1 ELSE 0 END), 0) AS queued_jobs,
                COALESCE(SUM(CASE WHEN status = 'running' THEN 1 ELSE 0 END), 0) AS running_jobs,
                COALESCE(SUM(CASE WHEN status = 'failed' THEN 1 ELSE 0 END), 0) AS failed_jobs,
                COALESCE(SUM(CASE WHEN status = 'cancelled' THEN 1 ELSE 0 END), 0) AS cancelled_jobs
            FROM job_queue
            "#,
        )
        .fetch_one(pool)
        .await?;

    Ok(JobSummary {
        total_jobs: total_jobs as u64,
        queued_jobs: queued_jobs as u64,
        running_jobs: running_jobs as u64,
        failed_jobs: failed_jobs as u64,
        cancelled_jobs: cancelled_jobs as u64,
    })
}

pub async fn operations(State(state): State<AppState>) -> Response {
    match novelforge_store::operation_history::list_operations(&state.pool, 50).await {
        Ok(operations) => {
            let operations = operations
                .into_iter()
                .map(|operation| OperationHistoryItem {
                    operation_kind: operation.operation_kind,
                    status: operation.status,
                    message: operation.message,
                    created_at: operation.created_at,
                })
                .collect();

            (
                StatusCode::OK,
                Json(OperationHistoryResponse { operations }),
            )
                .into_response()
        }
        Err(error) => {
            tracing::error!(error = %error, "load operations failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "operations_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn recover_provider_config(State(state): State<AppState>) -> Response {
    let settings = match novelforge_store::settings::load_provider_settings(&state.pool).await {
        Ok(Some(settings)) => settings,
        Ok(None) => default_provider_settings(),
        Err(error) => {
            tracing::error!(error = %error, "failed to load provider recovery settings");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "recovery_unavailable",
                }),
            )
                .into_response();
        }
    };

    let response = match settings
        .api_key_env
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        Some(env_name) if std::env::var(env_name).is_err() => RecoveryActionResponse {
            action: "provider-config".to_owned(),
            status: "needs_user_action".to_owned(),
            message: format!(
                "Set environment variable {env_name} and retry provider health check."
            ),
        },
        _ => RecoveryActionResponse {
            action: "provider-config".to_owned(),
            status: "ok".to_owned(),
            message: "Provider configuration is ready.".to_owned(),
        },
    };

    (StatusCode::OK, Json(response)).into_response()
}

pub async fn recover_draft_conflict() -> Response {
    (
        StatusCode::OK,
        Json(RecoveryActionResponse {
            action: "draft-conflict".to_owned(),
            status: "needs_user_action".to_owned(),
            message: "Reload scene or keep local copy before saving again.".to_owned(),
        }),
    )
        .into_response()
}

pub async fn recover_backup_restore(State(state): State<AppState>) -> Response {
    let operations =
        match novelforge_store::operation_history::list_operations(&state.pool, 50).await {
            Ok(operations) => operations,
            Err(error) => {
                tracing::error!(error = %error, "load backup recovery operation failed");
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse {
                        error: "recovery_unavailable",
                    }),
                )
                    .into_response();
            }
        };

    let response = operations
        .into_iter()
        .find(|operation| {
            operation.operation_kind == "backup" || operation.operation_kind == "restore"
        })
        .map(|operation| RecoveryActionResponse {
            action: "backup-restore".to_owned(),
            status: operation.status,
            message: format!(
                "Latest {} operation: {}",
                operation.operation_kind, operation.message
            ),
        })
        .unwrap_or_else(|| RecoveryActionResponse {
            action: "backup-restore".to_owned(),
            status: "not_available".to_owned(),
            message: "Operation history is not available yet.".to_owned(),
        });

    (StatusCode::OK, Json(response)).into_response()
}

fn default_provider_settings() -> ProviderSettingsRequest {
    ProviderSettingsRequest {
        provider_kind: "mock".to_owned(),
        base_url: None,
        model: "mock-three-scenes".to_owned(),
        api_key_env: None,
        allow_local_base_url: false,
    }
}

fn settings_response(settings: ProviderSettingsRequest) -> SettingsResponse {
    let api_key_configured = settings
        .api_key_env
        .as_ref()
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

fn random_chapter_character_target() -> u32 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);

    7_000 + (nanos % 3_001) as u32
}

struct SceneTarget {
    scene_key: &'static str,
    structural_role: &'static str,
    min_chars: u32,
    max_chars: u32,
}

fn scene_targets_for_chapter(target_chars: u32) -> [SceneTarget; 3] {
    [
        SceneTarget {
            scene_key: "scene_1",
            structural_role: "setup",
            min_chars: target_chars * 25 / 100,
            max_chars: target_chars * 30 / 100,
        },
        SceneTarget {
            scene_key: "scene_2",
            structural_role: "escalation",
            min_chars: target_chars * 35 / 100,
            max_chars: target_chars * 40 / 100,
        },
        SceneTarget {
            scene_key: "scene_3",
            structural_role: "payoff",
            min_chars: target_chars * 30 / 100,
            max_chars: target_chars * 35 / 100,
        },
    ]
}

fn writer_provider_prompt_for_target(target_chars: u32) -> String {
    let target_chars = target_chars.clamp(7_000, 10_000);
    let scene_targets = scene_targets_for_chapter(target_chars)
        .into_iter()
        .map(|target| {
            format!(
                "{} {}: {}-{} Chinese characters",
                target.scene_key, target.structural_role, target.min_chars, target.max_chars
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        r#"Draft one full xuanhuan chapter in three scenes.
Target {target_chars} Chinese characters total for the whole chapter.
Return only compact JSON with this exact shape:
{{"scene_1":"...","scene_2":"...","scene_3":"..."}}
Each value must be a non-empty scene section matching its structural target:
{scene_targets}
Keep the three scenes continuous, vary the chapter length naturally, and do not wrap the JSON in markdown.
故事质量约束：
- 线索必须有因果来源：来自人物选择、前文铺垫、帮手布局或派系行动，不能靠随手捡到、偶然撞见解决。
- 反派不能降智：必须有动机、准备、掩护、同伙、退路或备用计划，身份越高越要谨慎。
- 修炼体系、宗门层级、派系利益、力量限制要穿插进动作或对话，不能整段说明文硬塞。
- 配角必须有个人目标、记忆点或持续支线，不能只作为一次性递线索工具。
- 章末必须留下钩子：具体未解压力、危险、选择或新线索。"#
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

    #[test]
    fn writer_provider_prompt_requires_scene_json_contract() {
        let prompt = writer_provider_prompt_for_target(8_500);
        assert!(prompt.contains("\"scene_1\""));
        assert!(prompt.contains("\"scene_2\""));
        assert!(prompt.contains("\"scene_3\""));
        assert!(prompt.contains("8500 Chinese characters"));
        assert!(prompt.contains("scene_1 setup: 2125-2550 Chinese characters"));
        assert!(prompt.contains("scene_2 escalation: 2975-3400 Chinese characters"));
        assert!(prompt.contains("scene_3 payoff: 2550-2975 Chinese characters"));
        assert!(prompt.contains("Return only compact JSON"));
    }

    #[test]
    fn writer_provider_prompt_uses_structural_scene_targets() {
        let prompt = writer_provider_prompt_for_target(8_400);

        assert!(prompt.contains("scene_1 setup: 2100-2520 Chinese characters"));
        assert!(prompt.contains("scene_2 escalation: 2940-3360 Chinese characters"));
        assert!(prompt.contains("scene_3 payoff: 2520-2940 Chinese characters"));
    }

    #[test]
    fn writer_provider_prompt_contains_story_quality_constraints() {
        let prompt = writer_provider_prompt_for_target(8_400);

        assert!(prompt.contains("线索必须有因果来源"));
        assert!(prompt.contains("反派不能降智"));
        assert!(prompt.contains("修炼体系"));
        assert!(prompt.contains("配角必须有个人目标"));
        assert!(prompt.contains("章末必须留下钩子"));
    }

    #[test]
    fn random_chapter_character_target_stays_in_natural_length_range() {
        for _ in 0..100 {
            let target = random_chapter_character_target();
            assert!((7_000..=10_000).contains(&target));
        }
    }
}
