use axum::{
    extract::{rejection::JsonRejection, Json as ExtractJson, Path, Query, Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use novelforge_core::api::{
    ApplyRevisionHunkRequest, ApplyRevisionHunkResponse, ArcDto, ChapterAnnotationDto,
    ChapterResponse, ChapterSnapshotResponse, CharacterResponse, CreateChapterRequest,
    CreateCharacterRequest, CreateMasterOutlineBranchRequest, CreateNovelRequest,
    CrossEntityFindingDto, CrossEntityValidationReport, CurrentReadModel,
    DeferGuidedSetupCrossValidationRequest, GeneratePreviewRequest, GeneratePreviewResponse,
    GuidedSetupDraftRequest, GuidedSetupDraftResponse, GuidedSetupRequest, GuidedSetupResponse,
    InterventionResponse, JobRequest, JobResponse, JobStatusResponse, ListChapterSnapshotsResponse,
    ListChaptersResponse, ListCharactersResponse, ListInterventionsResponse,
    ListMasterOutlineBranchesResponse, ListMasterOutlineSnapshotsResponse, ListNovelsResponse,
    MasterBeatDto, MasterOutlineBranchDiffItem, MasterOutlineBranchMergeDecision,
    MasterOutlineBranchResponse, MasterOutlineResponse, MasterOutlineSnapshotResponse,
    MergeMasterOutlineBranchRequest, NovelExportFormat, PendingInterventionDto,
    ProduceNextChapterRequest, ProduceNextChapterResponse, ProviderHealthResponse,
    ProviderSettingsRequest, QualityConfirmationRequest, QualityConfirmationResponse,
    RecoveryActionResponse, ResolveInterventionRequest, ResolveInterventionResponse,
    RevisionRepairJobResponse, RevisionRepairJobStatus, SaveSceneDraftRequest, SceneDraftResponse,
    SettingsResponse, StageHistoryDto, StartWriteChapterRequest, UpdateChapterRequest,
    UpsertMasterOutlineRequest, UpsertNovelSettingsRequest, UpsertWorldBibleRequest,
    ValidationError, WorldBibleResponse,
};
use novelforge_core::contracts::{
    AgentMessage, ApiError as ContractApiError, ApiErrorEnvelope, ChapterSnapshot, DecisionAction,
    DecisionCard, InterventionSnapshot, JobSnapshot, RevisionHunk, RevisionSnapshot,
    WorkbenchSnapshot, NOVEL_WORKBENCH_CONTRACT_VERSION,
};
use novelforge_core::events::WorkflowEventType;
use novelforge_core::ids::{
    AggregateId, ChapterId, CorrelationId, EventId, JobId, NovelId, SceneId,
};
use novelforge_core::models::{AuditSeverity, FinalVerdict, RiskAction};
use novelforge_engine::{
    agent_runtime::{build_agent_request, record_agent_call, AgentCallTelemetry, AgentKind},
    demo_runtime::{
        load_or_rebuild_demo_read_model, persist_submitted_write_chapter_command,
        persist_write_chapter_with_provider_metadata_target, PersistedWriteChapterResult,
        SubmittedWriteChapterCommand,
    },
    series::{
        master_outline::{BeatType, Constraint, MasterBeat},
        validation::{validate_cross_entity, ValidationSeverity},
    },
    team::context::KnowledgeFact,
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
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    time::{SystemTime, UNIX_EPOCH},
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{app::AppState, ws::V2WsFrame};

#[derive(Debug, Default)]
struct OutlineUpdateDecision {
    note: Option<String>,
    target_node: Option<String>,
    merge_strategy: Option<String>,
    dependency_impact: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArcUpdateField {
    Title,
    Summary,
    ChapterRangeStart,
    ChapterRangeEnd,
    Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BeatUpdateField {
    Summary,
    BeatType,
    ChapterSlot,
    Constraints,
    Foreshadowing,
    CharacterRefs,
    Plotlines,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BeatJsonPathTarget {
    arc_index: u32,
    beat_index: u32,
    field: BeatUpdateField,
    path: Vec<JsonPathSegment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum JsonPathSegment {
    Key(String),
    Index(usize),
}

#[derive(Clone, Debug)]
struct AutoBindWorldRule {
    id: String,
    description: String,
    params: serde_json::Map<String, serde_json::Value>,
}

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

#[derive(Debug, serde::Deserialize)]
pub struct ListInterventionsQuery {
    status: Option<String>,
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

#[derive(Debug, Deserialize)]
pub struct LegacyAgentChatRequest {
    pub message: String,
    #[serde(default)]
    pub setup_mode: Option<String>,
    #[serde(default)]
    pub decision_mode: Option<String>,
    #[serde(default = "default_true")]
    pub record_user_message: bool,
}

#[derive(Debug, Deserialize)]
pub struct LegacyWriteChapterRequest {
    pub chapter_id: String,
    pub idempotency_key: String,
    pub title: String,
    pub goal: String,
}

#[derive(Debug, Deserialize)]
pub struct LegacyWriteSeriesRequest {
    pub idempotency_key: String,
    pub start_chapter_index: u32,
    pub chapter_count: u32,
    pub title_prefix: String,
    pub goal: String,
}

#[derive(Debug, Deserialize)]
pub struct LegacyImportRequest {
    pub start_mode: String,
    pub content: String,
}

#[derive(Debug, Deserialize)]
pub struct LegacyDecisionActionRequest {
    pub card_id: String,
    pub action_id: String,
    pub action: String,
    #[serde(default)]
    pub payload: serde_json::Value,
    #[serde(rename = "card")]
    pub _card: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub struct LegacyDirectorCommandRequest {
    pub command: String,
    pub target: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LegacyInterventionResolveRequest {
    pub decision: String,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LegacyQuoteRevisionRequest {
    pub quote_text: String,
    pub quote_range: (u32, u32),
    pub instruction: String,
}

#[derive(Debug, Deserialize)]
pub struct LegacyRevisionDecisionRequest {
    pub action: String,
    pub manual_after: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LegacyRevisionBatchRequest {
    pub decisions: Vec<LegacyRevisionDecisionItem>,
}

#[derive(Debug, Deserialize)]
pub struct LegacyRevisionDecisionItem {
    pub hunk_id: String,
    pub action: String,
    pub manual_after: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LegacyExportRequest {
    #[serde(default = "default_legacy_export_format")]
    pub target_format: String,
    #[allow(dead_code)]
    pub chapter_ids: Option<Vec<String>>,
}

fn default_legacy_export_format() -> String {
    "md".to_owned()
}

#[derive(Debug, Deserialize)]
pub struct LegacyWritingFlowUpdateRequest {
    pub workflow_stage: Option<String>,
    pub start_mode: Option<String>,
    pub setup_mode: Option<String>,
    pub decision_mode: Option<String>,
    pub confirmation_node: Option<String>,
    pub writing_mode: Option<String>,
    pub writing_chapter_count: Option<u32>,
    pub setup_dossier: Option<serde_json::Value>,
    pub chapter_plan: Option<serde_json::Value>,
    pub import_candidates: Option<serde_json::Value>,
    pub decision_card: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub struct LegacySetupRequest {
    pub premise: String,
    #[serde(default)]
    pub world_rules: Vec<String>,
    #[serde(default)]
    pub characters: Vec<serde_json::Value>,
    #[serde(default)]
    pub plotlines: Vec<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub struct LegacyPlanRequest {
    pub title_prefix: String,
    pub goal: String,
}

#[derive(Debug, Deserialize)]
pub struct LegacyPaginationQuery {
    #[serde(default = "default_page")]
    pub page: usize,
    #[serde(default = "default_page_size")]
    pub size: usize,
    pub cursor: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    20
}

pub async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

/// 仅接受本机回环来源的请求：`Host` 必须是 localhost/127.0.0.1/[::1]，
/// 且携带 `Sec-Fetch-Site` 时必须是同源/同站（阻断 DNS rebinding 与跨站脚本包含）。
fn runtime_config_request_is_local(headers: &HeaderMap) -> bool {
    if let Some(site) = headers
        .get("sec-fetch-site")
        .and_then(|value| value.to_str().ok())
    {
        if !matches!(site, "same-origin" | "same-site" | "none") {
            return false;
        }
    }

    headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(is_loopback_host_header)
        .unwrap_or(false)
}

fn is_loopback_host_header(value: &str) -> bool {
    let value = value.trim();
    if let Some(stripped) = value.strip_prefix('[') {
        let host = stripped.split(']').next().unwrap_or("");
        return host == "::1";
    }
    match value.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
            matches!(host, "localhost" | "127.0.0.1")
        }
        _ => matches!(value, "localhost" | "127.0.0.1"),
    }
}

pub async fn runtime_config(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !runtime_config_request_is_local(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let token = state.session_token;
    let token_json =
        serde_json::to_string(&token).unwrap_or_else(|_| "\"local-dev-token\"".to_owned());
    let body =
        format!("globalThis.__NOVELFORGE_RUNTIME_CONFIG__ = {{ sessionToken: {token_json} }};\n");

    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/javascript; charset=utf-8")
        .header("cache-control", "no-store")
        .header("x-content-type-options", "nosniff")
        .body(body.into())
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub async fn readiness(State(state): State<AppState>) -> (StatusCode, Json<serde_json::Value>) {
    // Keep the local mock provider usable when optional infrastructure is absent.
    // Other provider kinds remain unavailable
    // until their configured credentials are verified by the provider flow.
    let provider_check = match novelforge_store::settings::load_provider_settings(&state.pool).await
    {
        Ok(Some(settings)) if settings.provider_kind == "mock" => {
            serde_json::json!({
                "ready": true,
                "status": "mock",
                "message": "mock provider ready"
            })
        }
        Ok(None) => serde_json::json!({
            "ready": true,
            "status": "mock",
            "message": "mock provider ready"
        }),
        Ok(Some(_)) => serde_json::json!({
            "ready": false,
            "status": "not_configured",
            "message": "模型服务未配置"
        }),
        Err(error) => {
            tracing::warn!(error = %error, "failed to load provider readiness");
            serde_json::json!({
                "ready": false,
                "status": "unavailable",
                "message": "模型服务状态不可用"
            })
        }
    };
    let database_ready = sqlx::query("SELECT 1").execute(&state.pool).await.is_ok();
    let provider_ready = provider_check
        .get("ready")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let ready = database_ready && provider_ready;
    let status = if ready { "ready" } else { "degraded" };

    (
        if ready {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        },
        Json(serde_json::json!({
            "status": status,
            "checks": {
                "database": {
                    "ready": database_ready,
                    "message": if database_ready { serde_json::Value::Null } else { serde_json::json!("本地数据库不可用") }
                },
                "cache": { "ready": true, "optional": true },
                "object_storage": { "ready": true, "optional": true },
                "artifacts": { "ready": true, "optional": true },
                "search": { "ready": true, "optional": true },
                "provider": provider_check,
                "worker_queue": { "ready": true, "mode": "in_process" },
            }
        })),
    )
}

/// 为前端事件流提供短期本地票据。
pub async fn legacy_events_token() -> impl IntoResponse {
    Json(serde_json::json!({"sse_token": "novelforge-local-sse"}))
}

pub async fn legacy_events_stream() -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "text/event-stream")
        .header("cache-control", "no-cache")
        .body(axum::body::Body::from(": connected\n\n"))
        .unwrap_or_else(|_| StatusCode::OK.into_response())
}

/// V2 客户端兼容边界，内部复用 NovelForge 领域快照。
pub async fn legacy_agent_chat(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<LegacyAgentChatRequest>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return workbench_error(
            StatusCode::BAD_REQUEST,
            "INVALID_NOVEL_ID",
            "小说 ID 格式无效",
            false,
        );
    };
    let novel_id = NovelId(uuid);
    let Some(read_model) =
        (match novelforge_engine::product_runtime::load_read_model(&state.pool, novel_id).await {
            Ok(model) => model,
            Err(error) => {
                tracing::error!(error = %error, "failed to load legacy agent chat novel");
                return workbench_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "WORKBENCH_UNAVAILABLE",
                    "小说工作台暂时不可用",
                    true,
                );
            }
        })
    else {
        return workbench_error(
            StatusCode::NOT_FOUND,
            "NOVEL_NOT_FOUND",
            "小说不存在",
            false,
        );
    };
    if request.message.trim().is_empty() {
        return bad_request("message_required");
    }
    let provider_settings = match novelforge_store::settings::load_provider_settings(&state.pool)
        .await
    {
        Ok(Some(settings)) => settings,
        Ok(None) => default_provider_settings(),
        Err(error) => {
            tracing::error!(error = %error, "failed to load provider settings for legacy agent chat");
            return legacy_api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "NOVEL_AGENT_UNAVAILABLE",
                "NOVEL_PROVIDER=gateway is required for Director chat",
            );
        }
    };
    let message = request.message.trim();
    let provider_kind = provider_settings.provider_kind.clone();
    let provider = match build_provider_from_settings(provider_settings) {
        Ok(provider) => provider,
        Err(error) => {
            tracing::error!(error = %error, "failed to build provider for legacy agent chat");
            return legacy_api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "NOVEL_AGENT_UNAVAILABLE",
                &error.to_string(),
            );
        }
    };
    let prompt = format!(
        "你是 Director。请严格返回 JSON 对象，字段为 reply、setup_note、command、decision_action、questions、quick_replies。\\n用户消息：{}\\nsetup_mode：{}\\ndecision_mode：{}\\n当前项目：{}",
        message,
        request.setup_mode.as_deref().unwrap_or("focused"),
        request.decision_mode.as_deref().unwrap_or("key_moments"),
        serde_json::to_string(&read_model).unwrap_or_else(|_| "{}".to_owned()),
    );
    let response = match provider
        .complete(novelforge_llm::provider::LlmRequest::new(
            "director_chat",
            prompt,
        ))
        .await
    {
        Ok(response) => response,
        Err(error) => {
            tracing::error!(error = %error, "legacy agent provider request failed");
            return legacy_api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "NOVEL_AGENT_UNAVAILABLE",
                &error.to_string(),
            );
        }
    };
    let director = parse_legacy_director_response(&response.text);
    let content = director
        .get("reply")
        .and_then(serde_json::Value::as_str)
        .filter(|reply| !reply.trim().is_empty())
        .unwrap_or_else(|| response.text.trim())
        .to_owned();
    if request.record_user_message {
        if let Err(error) = append_legacy_agent_message(
            &state.pool,
            novel_id,
            "user:chat",
            request.message.trim(),
            &provider_kind,
        )
        .await
        {
            tracing::error!(error = %error, "failed to persist legacy user message");
            return workbench_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "AGENT_MESSAGE_UNAVAILABLE",
                "消息暂时无法保存",
                true,
            );
        }
    }
    if let Err(error) = append_legacy_agent_message_with_metadata(
        &state.pool,
        novel_id,
        "agent:director",
        &content,
        &provider_kind,
        &director,
    )
    .await
    {
        tracing::error!(error = %error, "failed to persist legacy agent message");
        return workbench_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "AGENT_MESSAGE_UNAVAILABLE",
            "消息暂时无法保存",
            true,
        );
    }
    match load_workbench_snapshot(&state.pool, novel_id, read_model).await {
        Ok(snapshot) => (
            StatusCode::OK,
            Json(legacy_agent_chat_response(snapshot, &director)),
        )
            .into_response(),
        Err(_) => workbench_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "WORKBENCH_UNAVAILABLE",
            "小说工作台暂时不可用",
            true,
        ),
    }
}

pub async fn legacy_agent_flow(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    request: Request,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(uuid);
    let Some(read_model) =
        (match novelforge_engine::product_runtime::load_read_model(&state.pool, novel_id).await {
            Ok(model) => model,
            Err(_) => return internal_error("workbench_unavailable"),
        })
    else {
        return not_found("novel_not_found");
    };
    match load_workbench_snapshot(&state.pool, novel_id, read_model).await {
        Ok(snapshot) => {
            let revision = format!("{}:{}", snapshot.phase, snapshot.messages.len());
            let etag = format!("\"{revision}\"");
            if request
                .headers()
                .get("if-none-match")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| {
                    value
                        .split(',')
                        .any(|candidate| candidate.trim() == etag || candidate.trim() == "*")
                })
            {
                return Response::builder()
                    .status(StatusCode::NOT_MODIFIED)
                    .header("etag", etag)
                    .body(axum::body::Body::empty())
                    .unwrap_or_else(|_| StatusCode::NOT_MODIFIED.into_response());
            }
            (
            StatusCode::OK,
            [("etag", etag)],
            Json(serde_json::json!({
                "project_id": snapshot.project_id,
                "agent_flow_revision": revision,
                "decision_action_results": [], "decision_cards": snapshot.decision_cards,
                "agent_messages": snapshot.messages.iter().map(legacy_agent_message_json).collect::<Vec<_>>(),
            })),
        )
            .into_response()
        }
        Err(_) => internal_error("workbench_unavailable"),
    }
}

pub async fn legacy_workbench_snapshot(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    request: Request,
) -> Response {
    match load_legacy_snapshot(&state.pool, &novel_id).await {
        Ok(snapshot) => {
            let Ok((jobs, interventions)) =
                load_legacy_activity(&state.pool, &snapshot.project_id).await
            else {
                return internal_error("workbench_unavailable");
            };
            let payload = legacy_workbench_json(snapshot, jobs, interventions);
            let revision = payload
                .get("workbench_revision")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("legacy");
            let etag = format!("\"{revision}\"");
            if request
                .headers()
                .get("if-none-match")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| {
                    value
                        .split(',')
                        .any(|candidate| candidate.trim() == etag || candidate.trim() == "*")
                })
            {
                return Response::builder()
                    .status(StatusCode::NOT_MODIFIED)
                    .header("etag", etag)
                    .body(axum::body::Body::empty())
                    .unwrap_or_else(|_| StatusCode::NOT_MODIFIED.into_response());
            }
            (StatusCode::OK, [("etag", etag)], Json(payload)).into_response()
        }
        Err(response) => response,
    }
}

pub async fn legacy_context_overview(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    match load_legacy_snapshot(&state.pool, &novel_id).await {
        Ok(snapshot) => {
            let Ok((_, interventions)) =
                load_legacy_activity(&state.pool, &snapshot.project_id).await
            else {
                return internal_error("context_overview_unavailable");
            };
            let latest_chapter = snapshot.chapters.last().cloned();
            let world_rules = snapshot.context["world_rules"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let world_rules = world_rules
                .into_iter()
                .filter_map(|value| {
                    value
                        .as_str()
                        .map(str::to_owned)
                        .or_else(|| value["description"].as_str().map(str::to_owned))
                })
                .collect::<Vec<_>>();
            let characters = snapshot.context["characters"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let plotlines = snapshot.context["plotlines"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            (StatusCode::OK, Json(serde_json::json!({
                "project_id": snapshot.project_id, "chapter_count": snapshot.chapters.len(),
                "latest_chapter": latest_chapter, "world_rules": world_rules,
                "characters": characters, "plotlines": plotlines,
                "revision_hunks_total": snapshot.revision.as_ref().map_or(0, |revision| revision.hunks.len()),
                "pending_interventions_total": interventions.iter().filter(|item| item.get("status").and_then(serde_json::Value::as_str) == Some("pending")).count(),
                "continuity_memory_total": 0,
            }))).into_response()
        }
        Err(response) => response,
    }
}

pub async fn legacy_context_details(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    match load_legacy_snapshot(&state.pool, &novel_id).await {
        Ok(snapshot) => (StatusCode::OK, Json(serde_json::json!({
            "project_id": snapshot.project_id,
            "outline": snapshot.context.get("outline").cloned().unwrap_or_else(|| serde_json::json!({})),
            "world_bible": snapshot.context.get("world").cloned().unwrap_or_else(|| serde_json::json!({})),
            "setup_dossier": snapshot.dossier,
            "continuity_memory": snapshot.context.get("continuity_memory").cloned().unwrap_or_else(|| serde_json::json!([])),
        }))).into_response(),
        Err(response) => response,
    }
}

pub async fn legacy_runtime_activity(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    Query(query): Query<LegacyPaginationQuery>,
    request: Request,
) -> Response {
    match load_legacy_snapshot(&state.pool, &novel_id).await {
        Ok(snapshot) => {
            let Ok((jobs, interventions)) =
                load_legacy_activity(&state.pool, &snapshot.project_id).await
            else {
                return internal_error("runtime_activity_unavailable");
            };
            let revision = format!("{}:{}:{}", snapshot.phase, jobs.len(), interventions.len());
            let etag = format!("\"{revision}\"");
            if request
                .headers()
                .get("if-none-match")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| {
                    value
                        .split(',')
                        .any(|candidate| candidate.trim() == etag || candidate.trim() == "*")
                })
            {
                return Response::builder()
                    .status(StatusCode::NOT_MODIFIED)
                    .header("etag", etag)
                    .body(axum::body::Body::empty())
                    .unwrap_or_else(|_| StatusCode::NOT_MODIFIED.into_response());
            }
            (StatusCode::OK, [("etag", etag)], Json(serde_json::json!({
                "project_id": snapshot.project_id,
                "runtime_activity_revision": revision,
                "runtime_activity_cursor": format!("{}:{}", jobs.len(), interventions.len()),
                "runtime_activity_delta": query.cursor.is_some(),
                "jobs": jobs, "jobs_total": jobs.len(), "jobs_pages": usize::from(!jobs.is_empty()),
                "interventions": interventions, "interventions_total": interventions.len(),
                "interventions_pages": usize::from(!interventions.is_empty()),
                "pending_interventions_total": interventions.iter().filter(|item| item.get("status").and_then(serde_json::Value::as_str) == Some("pending")).count(),
                "page": query.page.max(1), "size": query.size.clamp(1, 100),
            }))).into_response()
        }
        Err(response) => response,
    }
}

pub async fn legacy_list_chapters(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    Query(query): Query<LegacyPaginationQuery>,
) -> Response {
    match load_legacy_snapshot(&state.pool, &novel_id).await {
        Ok(snapshot) => {
            let items = snapshot.chapters.iter().map(|chapter| serde_json::json!({
                "id": chapter.id, "project_id": snapshot.project_id, "index": chapter.number,
                "title": chapter.title, "status": chapter.status, "summary": null,
                "draft": chapter.content, "content": chapter.content, "word_count": chapter.content.as_deref().map_or(0, |value| value.chars().filter(|character| !character.is_whitespace()).count()),
                "length_target_min": null, "length_target_max": null, "annotations": [],
            })).collect::<Vec<_>>();
            let total = items.len();
            (StatusCode::OK, Json(serde_json::json!({"items": items, "total": total, "page": query.page.max(1), "size": query.size.clamp(1, 100), "pages": usize::from(total > 0)}))).into_response()
        }
        Err(response) => response,
    }
}

pub async fn legacy_list_characters(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    Query(query): Query<LegacyPaginationQuery>,
) -> Response {
    match load_legacy_snapshot(&state.pool, &novel_id).await {
        Ok(snapshot) => {
            let items = snapshot.context["characters"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let total = items.len();
            (StatusCode::OK, Json(serde_json::json!({"items": items, "total": total, "page": query.page.max(1), "size": query.size.clamp(1, 100), "pages": usize::from(total > 0)}))).into_response()
        }
        Err(response) => response,
    }
}

pub async fn legacy_list_interventions(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    Query(query): Query<LegacyPaginationQuery>,
) -> Response {
    match load_legacy_snapshot(&state.pool, &novel_id).await {
        Ok(snapshot) => {
            let Ok((_, items)) = load_legacy_activity(&state.pool, &snapshot.project_id).await
            else {
                return internal_error("intervention_unavailable");
            };
            let total = items.len();
            (StatusCode::OK, Json(serde_json::json!({"items": items, "total": total, "page": query.page.max(1), "size": query.size.clamp(1, 100), "pages": usize::from(total > 0)}))).into_response()
        }
        Err(response) => response,
    }
}

async fn load_legacy_snapshot(
    pool: &SqlitePool,
    novel_id: &str,
) -> Result<WorkbenchSnapshot, Response> {
    let uuid = novel_id
        .parse()
        .map_err(|_| bad_request("invalid_novel_id"))?;
    let novel_id = NovelId(uuid);
    let read_model = novelforge_engine::product_runtime::load_read_model(pool, novel_id)
        .await
        .map_err(|_| internal_error("workbench_unavailable"))?
        .ok_or_else(|| not_found("novel_not_found"))?;
    load_workbench_snapshot(pool, novel_id, read_model)
        .await
        .map_err(|_| internal_error("workbench_unavailable"))
}

async fn load_legacy_activity(
    pool: &SqlitePool,
    novel_id: &str,
) -> anyhow::Result<(Vec<serde_json::Value>, Vec<serde_json::Value>)> {
    let novel_id = NovelId(novel_id.parse::<Uuid>()?);
    let jobs = novelforge_store::job_queue::list_jobs_for_novel(pool, novel_id)
        .await?
        .into_iter()
        .map(|job| legacy_queue_job_json(&job))
        .collect::<Vec<_>>();
    let interventions =
        novelforge_store::interventions::list_interventions_for_novel(pool, novel_id)
            .await?
            .into_iter()
            .map(|row| legacy_intervention_json(&row))
            .collect::<Vec<_>>();
    Ok((jobs, interventions))
}

fn legacy_intervention_json(
    row: &novelforge_store::interventions::InterventionRow,
) -> serde_json::Value {
    serde_json::json!({
        "id": row.id,
        "novel_id": row.novel_id,
        "project_id": row.novel_id,
        "chapter_id": row.chapter_id,
        "point": row.point,
        "label": row.label,
        "description": row.description,
        "actions": parse_stored_json(&row.actions_json),
        "status": row.status,
        "decision": row.decision,
        "decision_note": row.decision_note,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "resolved_at": row.resolved_at,
    })
}

fn legacy_workbench_json(
    snapshot: WorkbenchSnapshot,
    jobs: Vec<serde_json::Value>,
    interventions: Vec<serde_json::Value>,
) -> serde_json::Value {
    let revision_hunks = snapshot
        .revision
        .as_ref()
        .map(|revision| revision.hunks.clone())
        .unwrap_or_default();
    let chapters = snapshot
        .chapters
        .iter()
        .map(|chapter| {
            serde_json::json!({
                "id": chapter.id,
                "project_id": snapshot.project_id,
                "index": chapter.number,
                "title": chapter.title,
                "status": chapter.status,
                "summary": serde_json::Value::Null,
                "draft": chapter.content,
                "content": chapter.content,
                "word_count": chapter.content.as_deref().map_or(0, |value| value.chars().filter(|character| !character.is_whitespace()).count()),
                "length_target_min": serde_json::Value::Null,
                "length_target_max": serde_json::Value::Null,
                "annotations": [],
            })
        })
        .collect::<Vec<_>>();
    let agent_messages = snapshot
        .messages
        .iter()
        .map(legacy_agent_message_json)
        .collect::<Vec<_>>();
    let flow = snapshot
        .dossier
        .get("draft")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let workflow_stage = flow
        .get("workflow_stage")
        .cloned()
        .unwrap_or_else(|| serde_json::Value::String(snapshot.phase.clone()));
    let decision_action_results = flow
        .get("decision_action_results")
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));
    let active_status = if snapshot.phase == "writing" {
        "working"
    } else {
        "idle"
    };
    serde_json::json!({
        "project_id": snapshot.project_id, "title": snapshot.title,
        "agents": {
            "director": active_status, "outliner": "idle", "writer": active_status,
            "auditor": "idle", "continuity": "idle", "series_updater": "idle", "polisher": "idle"
        },
        "workbench_revision": format!("{}:{}:{}:{}:{}", snapshot.phase, snapshot.messages.len(), snapshot.chapters.len(), jobs.len(), interventions.len()),
        "outline": snapshot.context.get("outline").cloned().unwrap_or_else(|| serde_json::json!({})),
        "world_bible": snapshot.context.get("world").cloned().unwrap_or_else(|| serde_json::json!({})),
        "characters": snapshot.context.get("characters").cloned().unwrap_or_else(|| serde_json::json!([])),
        "characters_total": snapshot.context["characters"].as_array().map_or(0, Vec::len),
        "plotlines": snapshot.context.get("plotlines").cloned().unwrap_or_else(|| serde_json::json!([])),
        "plotlines_total": snapshot.context["plotlines"].as_array().map_or(0, Vec::len),
        "chapters": chapters, "chapters_total": snapshot.chapters.len(),
        "jobs": jobs, "jobs_total": jobs.len(), "jobs_pages": usize::from(!jobs.is_empty()), "annotations": {}, "revision_requests": [],
        "revision_hunks": revision_hunks, "revision_hunks_total": revision_hunks.len(),
        "interventions": interventions, "interventions_total": interventions.len(),
        "interventions_pages": usize::from(!interventions.is_empty()),
        "pending_interventions_total": interventions.iter().filter(|item| item.get("status").and_then(serde_json::Value::as_str) == Some("pending")).count(),
        "workflow_stage": workflow_stage,
        "start_mode": flow.get("start_mode").cloned().unwrap_or(serde_json::Value::Null),
        "setup_mode": flow.get("setup_mode").cloned().unwrap_or(serde_json::Value::Null),
        "decision_mode": flow.get("decision_mode").cloned().unwrap_or(serde_json::Value::Null),
        "confirmation_node": flow.get("confirmation_node").cloned().unwrap_or(serde_json::Value::Null),
        "writing_mode": flow.get("writing_mode").cloned().unwrap_or(serde_json::Value::Null),
        "writing_chapter_count": flow.get("writing_chapter_count").cloned().unwrap_or(serde_json::Value::Null),
        "setup_dossier": snapshot.dossier,
        "chapter_plan": flow.get("chapter_plan").cloned().unwrap_or(serde_json::Value::Null),
        "import_candidates": flow.get("import_candidates").cloned().unwrap_or(serde_json::Value::Null),
        "decision_action_results": decision_action_results,
        "decision_cards": snapshot.decision_cards,
        "continuity_memory": flow.get("continuity_memory").cloned().unwrap_or_else(|| serde_json::json!([])),
        "agent_messages": agent_messages,
    })
}

pub async fn legacy_writing_flow(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<LegacyWritingFlowUpdateRequest>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(uuid);
    let Some(read_model) =
        (match novelforge_engine::product_runtime::load_read_model(&state.pool, novel_id).await {
            Ok(model) => model,
            Err(_) => return internal_error("workbench_unavailable"),
        })
    else {
        return not_found("novel_not_found");
    };
    match load_workbench_snapshot(&state.pool, novel_id, read_model).await {
        Ok(snapshot) => {
            let existing =
                novelforge_store::guided_setup::load_guided_setup_draft(&state.pool, novel_id)
                    .await
                    .ok()
                    .flatten();
            let mut flow = existing
                .as_ref()
                .map(|row| parse_stored_json(&row.draft_json))
                .unwrap_or_else(|| serde_json::json!({}));
            for (key, value) in [
                (
                    "workflow_stage",
                    request
                        .workflow_stage
                        .clone()
                        .map(serde_json::Value::String),
                ),
                (
                    "start_mode",
                    request.start_mode.clone().map(serde_json::Value::String),
                ),
                (
                    "setup_mode",
                    request.setup_mode.clone().map(serde_json::Value::String),
                ),
                (
                    "decision_mode",
                    request.decision_mode.clone().map(serde_json::Value::String),
                ),
                (
                    "confirmation_node",
                    request
                        .confirmation_node
                        .clone()
                        .map(serde_json::Value::String),
                ),
                (
                    "writing_mode",
                    request.writing_mode.clone().map(serde_json::Value::String),
                ),
                (
                    "writing_chapter_count",
                    request.writing_chapter_count.map(serde_json::Value::from),
                ),
                ("setup_dossier", request.setup_dossier.clone()),
                ("chapter_plan", request.chapter_plan.clone()),
                ("import_candidates", request.import_candidates.clone()),
                ("decision_card", request.decision_card.clone()),
            ] {
                if let Some(value) = value {
                    flow[key] = value;
                }
            }
            let draft_row = novelforge_store::guided_setup::GuidedSetupDraftRow {
                novel_id,
                current_step: flow
                    .get("workflow_stage")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
                draft_json: flow.to_string(),
                updated_at: now_rfc3339(),
            };
            let _ = novelforge_store::guided_setup::upsert_guided_setup_draft_with_event(
                &state.pool,
                &draft_row,
            )
            .await;
            if persist_legacy_flow_choice_messages(&state.pool, novel_id, &request)
                .await
                .is_err()
            {
                return internal_error("agent_message_unavailable");
            }
            let agent_messages = load_legacy_agent_messages(&state.pool, novel_id)
                .await
                .unwrap_or_else(|_| {
                    snapshot
                        .messages
                        .iter()
                        .map(legacy_agent_message_json)
                        .collect()
                });
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "workflow_stage": flow.get("workflow_stage").and_then(serde_json::Value::as_str).unwrap_or("setup_chat"),
                    "start_mode": flow.get("start_mode").cloned().unwrap_or(serde_json::Value::Null),
                    "setup_mode": flow.get("setup_mode").cloned().unwrap_or(serde_json::Value::Null),
                    "decision_mode": flow.get("decision_mode").cloned().unwrap_or(serde_json::Value::Null),
                    "confirmation_node": flow.get("confirmation_node").cloned().unwrap_or(serde_json::Value::Null),
                    "writing_mode": flow.get("writing_mode").cloned().unwrap_or(serde_json::Value::Null),
                    "writing_chapter_count": flow.get("writing_chapter_count").cloned().unwrap_or(serde_json::Value::Null),
                    "setup_dossier": flow.get("setup_dossier").cloned().unwrap_or(snapshot.dossier),
                    "chapter_plan": flow.get("chapter_plan").cloned().unwrap_or(serde_json::Value::Null),
                    "import_candidates": flow.get("import_candidates").cloned().unwrap_or(serde_json::Value::Null),
                    "decision_card": flow.get("decision_card").cloned().unwrap_or(serde_json::Value::Null),
                    "decision_action_results": flow.get("decision_action_results").cloned().unwrap_or(serde_json::json!([])),
                    "decision_cards": snapshot.decision_cards,
                    "agent_messages": agent_messages,
                    "continuity_memory": flow.get("continuity_memory").cloned().unwrap_or(serde_json::json!([])),
                    "characters": snapshot.context.get("characters").cloned().unwrap_or_else(|| serde_json::json!([])),
                })),
            ).into_response()
        }
        Err(_) => internal_error("workbench_unavailable"),
    }
}

pub async fn legacy_guided_setup(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<LegacySetupRequest>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(uuid);
    let legacy_outline = serde_json::json!({
        "status": "ready",
        "premise": request.premise.trim(),
        "acts": [],
        "beats": [],
    });
    let legacy_world = serde_json::json!({
        "rules": request.world_rules.iter().enumerate().map(|(index, description)| serde_json::json!({
            "id": format!("world-rule-{}", index + 1),
            "description": description.trim(),
            "scope": serde_json::Value::Null,
            "breakable": false,
            "beat_bindings": [],
        })).collect::<Vec<_>>(),
        "locations": [],
        "timeline": [],
    });
    let mut legacy_characters = Vec::new();
    for character in request.characters {
        let Some(name) = character
            .get("name")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let row = novelforge_store::characters::CharacterRow {
            id: character
                .get("id")
                .and_then(serde_json::Value::as_str)
                .and_then(|id| id.parse().ok())
                .unwrap_or_else(Uuid::now_v7),
            novel_id,
            name: name.to_owned(),
            aliases_json: "[]".to_owned(),
            role: character
                .get("description")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            traits_json: serde_json::to_string(
                &character
                    .get("traits")
                    .and_then(serde_json::Value::as_array)
                    .cloned()
                    .unwrap_or_default(),
            )
            .unwrap_or_else(|_| "[]".to_owned()),
            relationships_json: "[]".to_owned(),
            arc_stage: "".to_owned(),
            arc_beats_json: "[]".to_owned(),
            rule_bindings_json: "[]".to_owned(),
            first_appearance_chapter: None,
            status: "active".to_owned(),
            died_in_chapter: None,
            updated_at: now_rfc3339(),
        };
        if novelforge_store::characters::upsert_character_with_event(&state.pool, &row)
            .await
            .is_err()
        {
            return internal_error("character_unavailable");
        }
        legacy_characters.push(serde_json::json!({"id": row.id, "name": row.name, "description": row.role, "traits": parse_stored_json(&row.traits_json), "life_status": "active"}));
    }
    let plotlines = request.plotlines;
    let mut legacy_plotlines = Vec::new();
    for (index, plotline) in plotlines.iter().enumerate() {
        let name = plotline
            .get("name")
            .or_else(|| plotline.get("title"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("未命名剧情线")
            .trim();
        if name.is_empty() {
            continue;
        }
        let row = novelforge_store::plotlines::PlotLineRow {
            id: plotline
                .get("id")
                .and_then(serde_json::Value::as_str)
                .and_then(|id| id.parse().ok())
                .unwrap_or_else(Uuid::now_v7),
            novel_id,
            name: name.to_owned(),
            line_type: plotline
                .get("type")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("main")
                .to_owned(),
            priority: plotline
                .get("priority")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or((plotlines.len() - index) as u64) as u32,
            status: plotline
                .get("status")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("active")
                .to_owned(),
            last_chapter_progressed: None,
            forget_risk_score: 0.0,
            notes_json: plotline
                .get("beats")
                .cloned()
                .unwrap_or_else(|| serde_json::json!([]))
                .to_string(),
        };
        if novelforge_store::plotlines::upsert_plot_line_with_event(&state.pool, &row)
            .await
            .is_err()
        {
            return internal_error("plotline_unavailable");
        }
        legacy_plotlines.push(serde_json::json!({"id": row.id, "project_id": novel_id, "title": row.name, "name": row.name, "type": row.line_type, "priority": row.priority, "status": row.status, "beats": parse_stored_json(&row.notes_json), "forget_risk_score": row.forget_risk_score}));
    }
    let draft = serde_json::json!({
        "workflow_stage": "setup_dossier",
        "legacy_outline": legacy_outline,
        "legacy_world_bible": legacy_world,
        "legacy_characters": legacy_characters,
        "legacy_plotlines": legacy_plotlines,
    });
    let row = novelforge_store::guided_setup::GuidedSetupDraftRow {
        novel_id,
        current_step: Some("setup_dossier".to_owned()),
        draft_json: draft.to_string(),
        updated_at: now_rfc3339(),
    };
    if let Err(error) =
        novelforge_store::guided_setup::upsert_guided_setup_draft_with_event(&state.pool, &row)
            .await
    {
        tracing::error!(error = %error, novel_id = %novel_id.0, "failed to persist legacy guided setup draft");
        return internal_error("guided_setup_unavailable");
    }
    if append_legacy_agent_message_with_key(
        &state.pool,
        novel_id,
        "guided-setup-user",
        "user:setup",
        request.premise.trim(),
        "system",
        &serde_json::Value::Null,
    )
    .await
    .is_err()
    {
        return internal_error("agent_message_unavailable");
    }
    if append_legacy_agent_message_with_key(
        &state.pool,
        novel_id,
        "guided-setup-agent",
        "agent:director",
        "设定档案已整理完成，可以继续确认总纲或规划下一章。",
        "system",
        &serde_json::json!({
            "quick_replies": ["确认总纲", "规划下一章"],
        }),
    )
    .await
    .is_err()
    {
        return internal_error("agent_message_unavailable");
    }
    let agent_messages = load_legacy_agent_messages(&state.pool, novel_id)
        .await
        .unwrap_or_default();
    (StatusCode::OK, Json(serde_json::json!({
        "project_id": novel_id,
        "title": novelforge_store::novels::load_novel(&state.pool, novel_id).await.ok().flatten().map(|novel| novel.title).unwrap_or_default(),
        "outline": legacy_outline,
        "world_bible": legacy_world,
        "characters": legacy_characters,
        "plotlines": legacy_plotlines,
        "agent_messages": agent_messages,
    }))).into_response()
}

pub async fn legacy_plan_next_chapter(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<LegacyPlanRequest>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id_value = NovelId(uuid);
    let chapters =
        match novelforge_store::chapters::list_chapters(&state.pool, novel_id_value).await {
            Ok(chapters) => chapters,
            Err(error) => {
                tracing::error!(error = %error, "failed to list chapters for legacy plan");
                return internal_error("chapter_plan_unavailable");
            }
        };
    let index = chapters
        .iter()
        .map(|chapter| chapter.chapter_index)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let title = format!("{} 第{}章", request.title_prefix.trim(), index);
    let goal = request.goal.trim().to_owned();
    let draft = load_legacy_draft(&state.pool, novel_id_value)
        .await
        .unwrap_or_else(|| serde_json::json!({}));
    let dossier = draft
        .get("setup_dossier")
        .or_else(|| draft.get("legacy_setup_dossier"))
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let protagonist = dossier
        .get("protagonist")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("主角");
    let conflict = dossier
        .get("core_conflict")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(&goal);
    let pending_intervention =
        novelforge_store::interventions::list_interventions_for_novel(&state.pool, novel_id_value)
            .await
            .ok()
            .and_then(|items| {
                items
                    .into_iter()
                    .rev()
                    .find(|item| item.status == "pending")
            })
            .map(|item| {
                serde_json::json!({
                    "id": item.id,
                    "point": item.point,
                    "label": item.label,
                    "description": item.description,
                    "actions": parse_stored_json(&item.actions_json),
                })
            })
            .unwrap_or(serde_json::Value::Null);
    let plan = serde_json::json!({
        "chapter_id": format!("chapter-{}", index),
        "index": index,
        "title": title,
        "goal": goal,
        "viewpoint_character": protagonist,
        "conflict": conflict,
        "scenes": [
            format!("{}为“{}”采取具体行动", protagonist, request.goal.trim()),
            format!("{}迫使{}改变原定策略", conflict, protagonist),
            "行动产生不可逆的新后果，并推进下一章",
        ],
        "reveals": [format!("揭示与“{}”直接相关的新事实", conflict)],
        "ending_hook": format!("{}发现当前行动引出了更紧迫的选择", protagonist),
        "target_words": {"min": 1800, "max": 2400},
        "pending_intervention": pending_intervention,
    });
    if append_legacy_agent_message_with_key(
        &state.pool,
        novel_id_value,
        &format!("plan-next-{}", index),
        "agent:outliner",
        &format!("下一章计划已生成：{}。{}", title, goal),
        "system",
        &serde_json::json!({
            "quick_replies": ["确认章节计划", "先调整档案"],
        }),
    )
    .await
    .is_err()
    {
        return internal_error("agent_message_unavailable");
    }
    (StatusCode::OK, Json(plan)).into_response()
}

async fn load_legacy_draft(pool: &SqlitePool, novel_id: NovelId) -> Option<serde_json::Value> {
    novelforge_store::guided_setup::load_guided_setup_draft(pool, novel_id)
        .await
        .ok()
        .flatten()
        .and_then(|row| serde_json::from_str(&row.draft_json).ok())
}

pub async fn legacy_get_outline(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(uuid);
    match load_legacy_draft(&state.pool, novel_id)
        .await
        .and_then(|draft| draft.get("legacy_outline").cloned())
    {
        Some(outline) => (StatusCode::OK, Json(outline)).into_response(),
        None => (
            StatusCode::OK,
            Json(serde_json::json!({"status":"empty","premise":"","acts":[],"beats":[]})),
        )
            .into_response(),
    }
}

pub async fn legacy_upsert_outline(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(value): ExtractJson<serde_json::Value>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(uuid);
    let premise = value
        .get("premise")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .trim();
    if premise.is_empty() {
        return bad_request("premise_required");
    }
    let outline = serde_json::json!({
        "status": value.get("status").and_then(serde_json::Value::as_str).unwrap_or("ready"),
        "premise": premise,
        "acts": value.get("acts").cloned().unwrap_or_else(|| serde_json::json!([])),
        "beats": value.get("beats").cloned().unwrap_or_else(|| serde_json::json!([])),
    });
    let mut draft = load_legacy_draft(&state.pool, novel_id)
        .await
        .unwrap_or_else(|| serde_json::json!({}));
    draft["legacy_outline"] = outline.clone();
    let row = novelforge_store::guided_setup::GuidedSetupDraftRow {
        novel_id,
        current_step: Some("setup_dossier".to_owned()),
        draft_json: draft.to_string(),
        updated_at: now_rfc3339(),
    };
    if novelforge_store::guided_setup::upsert_guided_setup_draft_with_event(&state.pool, &row)
        .await
        .is_err()
    {
        return internal_error("outline_unavailable");
    }
    (StatusCode::OK, Json(outline)).into_response()
}

pub async fn legacy_get_world_bible(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(uuid);
    match load_legacy_draft(&state.pool, novel_id)
        .await
        .and_then(|draft| draft.get("legacy_world_bible").cloned())
    {
        Some(world) => (StatusCode::OK, Json(world)).into_response(),
        None => (
            StatusCode::OK,
            Json(serde_json::json!({"rules":[],"locations":[],"timeline":[]})),
        )
            .into_response(),
    }
}

pub async fn legacy_upsert_world_bible(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(value): ExtractJson<serde_json::Value>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(uuid);
    let rules = value
        .get("rules")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let rules = rules.into_iter().enumerate().filter_map(|(index, rule)| {
        let description = rule.as_str().map(str::to_owned).or_else(|| rule.get("description").and_then(serde_json::Value::as_str).map(str::to_owned))?;
        Some(serde_json::json!({"id": rule.get("id").cloned().unwrap_or_else(|| serde_json::json!(format!("world-rule-{}", index + 1))), "description": description, "scope": rule.get("scope").cloned().unwrap_or(serde_json::Value::Null), "breakable": rule.get("breakable").and_then(serde_json::Value::as_bool).unwrap_or(false), "beat_bindings": rule.get("beat_bindings").cloned().unwrap_or_else(|| serde_json::json!([]))}))
    }).collect::<Vec<_>>();
    let world = serde_json::json!({"rules": rules, "locations": value.get("locations").cloned().unwrap_or_else(|| serde_json::json!([])), "timeline": value.get("timeline").cloned().unwrap_or_else(|| serde_json::json!([]))});
    let store_request = UpsertWorldBibleRequest {
        settings: vec![],
        rules: world["rules"].as_array().cloned().unwrap_or_default(),
        locations: world["locations"].as_array().cloned().unwrap_or_default(),
        timeline: world["timeline"].as_array().cloned().unwrap_or_default(),
    };
    let next_version = novelforge_store::world_bible::load_world_bible(&state.pool, novel_id)
        .await
        .ok()
        .flatten()
        .map(|row| row.version + 1)
        .unwrap_or(1);
    let Ok(row) = world_bible_row_from_request(novel_id, store_request, next_version) else {
        return internal_error("world_bible_unavailable");
    };
    if novelforge_store::world_bible::upsert_world_bible_with_event(&state.pool, &row)
        .await
        .is_err()
    {
        return internal_error("world_bible_unavailable");
    }
    let mut draft = load_legacy_draft(&state.pool, novel_id)
        .await
        .unwrap_or_else(|| serde_json::json!({}));
    draft["legacy_world_bible"] = world.clone();
    let draft_row = novelforge_store::guided_setup::GuidedSetupDraftRow {
        novel_id,
        current_step: Some("setup_dossier".to_owned()),
        draft_json: draft.to_string(),
        updated_at: now_rfc3339(),
    };
    if novelforge_store::guided_setup::upsert_guided_setup_draft_with_event(&state.pool, &draft_row)
        .await
        .is_err()
    {
        return internal_error("world_bible_unavailable");
    }
    (StatusCode::OK, Json(world)).into_response()
}

pub async fn legacy_create_character(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(value): ExtractJson<serde_json::Value>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(uuid);
    let Some(name) = value
        .get("name")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
    else {
        return bad_request("name_required");
    };
    let id = value
        .get("id")
        .and_then(serde_json::Value::as_str)
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(Uuid::now_v7);
    let description = value
        .get("description")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let traits = value
        .get("traits")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let row = novelforge_store::characters::CharacterRow {
        id,
        novel_id,
        name: name.to_owned(),
        aliases_json: "[]".to_owned(),
        role: description.clone(),
        traits_json: serde_json::to_string(&traits).unwrap_or_else(|_| "[]".to_owned()),
        relationships_json: "[]".to_owned(),
        arc_stage: "".to_owned(),
        arc_beats_json: "[]".to_owned(),
        rule_bindings_json: "[]".to_owned(),
        first_appearance_chapter: None,
        status: "active".to_owned(),
        died_in_chapter: None,
        updated_at: now_rfc3339(),
    };
    if novelforge_store::characters::upsert_character_with_event(&state.pool, &row)
        .await
        .is_err()
    {
        return internal_error("character_unavailable");
    }
    let character = serde_json::json!({"id": id, "name": name, "description": description, "traits": traits, "life_status": "active"});
    let mut draft = load_legacy_draft(&state.pool, novel_id)
        .await
        .unwrap_or_else(|| serde_json::json!({}));
    let mut characters = draft
        .get("legacy_characters")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    characters.retain(|item| {
        item.get("name") != Some(&serde_json::Value::String(name.to_owned()))
            && item.get("id") != Some(&serde_json::json!(id))
    });
    characters.push(character.clone());
    draft["legacy_characters"] = serde_json::Value::Array(characters);
    let row = novelforge_store::guided_setup::GuidedSetupDraftRow {
        novel_id,
        current_step: Some("setup_dossier".to_owned()),
        draft_json: draft.to_string(),
        updated_at: now_rfc3339(),
    };
    let _ = novelforge_store::guided_setup::upsert_guided_setup_draft_with_event(&state.pool, &row)
        .await;
    (StatusCode::OK, Json(character)).into_response()
}

pub async fn legacy_create_plotline(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(value): ExtractJson<serde_json::Value>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(uuid);
    let Some(title) = value
        .get("title")
        .or_else(|| value.get("name"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|title| !title.is_empty())
    else {
        return bad_request("title_required");
    };
    let id = value
        .get("id")
        .and_then(serde_json::Value::as_str)
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(Uuid::now_v7);
    let status = value
        .get("status")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("active");
    let beats = value
        .get("beats")
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));
    let row = novelforge_store::plotlines::PlotLineRow {
        id,
        novel_id,
        name: title.to_owned(),
        line_type: "main".to_owned(),
        priority: 1,
        status: status.to_owned(),
        last_chapter_progressed: None,
        forget_risk_score: 0.0,
        notes_json: beats.to_string(),
    };
    if novelforge_store::plotlines::upsert_plot_line_with_event(&state.pool, &row)
        .await
        .is_err()
    {
        return internal_error("plotline_unavailable");
    }
    let plotline = serde_json::json!({"id": id, "project_id": novel_id, "title": title, "name": title, "status": status, "beats": beats, "forget_risk_score": 0.0});
    let mut draft = load_legacy_draft(&state.pool, novel_id)
        .await
        .unwrap_or_else(|| serde_json::json!({}));
    let mut plotlines = draft
        .get("legacy_plotlines")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    plotlines.retain(|item| {
        item.get("title") != Some(&serde_json::Value::String(title.to_owned()))
            && item.get("id") != Some(&serde_json::json!(id))
    });
    plotlines.push(plotline.clone());
    draft["legacy_plotlines"] = serde_json::Value::Array(plotlines);
    let row = novelforge_store::guided_setup::GuidedSetupDraftRow {
        novel_id,
        current_step: Some("setup_dossier".to_owned()),
        draft_json: draft.to_string(),
        updated_at: now_rfc3339(),
    };
    let _ = novelforge_store::guided_setup::upsert_guided_setup_draft_with_event(&state.pool, &row)
        .await;
    (StatusCode::OK, Json(plotline)).into_response()
}

pub async fn legacy_import_material(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<LegacyImportRequest>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    if !matches!(
        request.start_mode.as_str(),
        "continue_existing" | "import_material"
    ) || request.content.trim().is_empty()
    {
        return bad_request("invalid_import_request");
    }
    let novel_id = NovelId(uuid);
    let chapters = request
        .content
        .split("\n\n")
        .filter(|chunk| !chunk.trim().is_empty())
        .enumerate()
        .map(|(index, chunk)| {
            let mut lines = chunk.lines();
            let first = lines.next().unwrap_or_default().trim();
            let (title, content) = if first.starts_with('#') {
                (
                    first.trim_start_matches('#').trim().to_owned(),
                    lines.collect::<Vec<_>>().join("\n"),
                )
            } else {
                (format!("第{}章", index + 1), chunk.to_owned())
            };
            serde_json::json!({
                "id": format!("import-{}", index + 1),
                "index": index + 1,
                "title": title,
                "content": content,
                "word_count": content.chars().filter(|character| !character.is_whitespace()).count(),
                "status": "pending",
            })
        })
        .collect::<Vec<_>>();
    let candidates = serde_json::json!({
        "status": "pending",
        "source_mode": request.start_mode,
        "dossier_notes": ["已从导入材料提取章节候选，请确认后继续。"],
        "chapters": chapters,
        "raw_excerpt": request.content.chars().take(500).collect::<String>(),
    });
    let dossier = default_legacy_dossier_with_premise(&request.content);
    let draft = serde_json::json!({
        "setup_dossier": dossier,
        "import_candidates": candidates,
        "continuity_memory": [],
        "workflow_stage": "setup_dossier",
        "start_mode": request.start_mode,
    });
    let row = novelforge_store::guided_setup::GuidedSetupDraftRow {
        novel_id,
        current_step: Some("import".to_owned()),
        draft_json: draft.to_string(),
        updated_at: now_rfc3339(),
    };
    if novelforge_store::guided_setup::upsert_guided_setup_draft_with_event(&state.pool, &row)
        .await
        .is_err()
    {
        return internal_error("import_unavailable");
    }
    if append_legacy_agent_message_with_key(
        &state.pool,
        novel_id,
        "import-material-user",
        "user:import",
        "已提交设定或章节材料，请整理导入候选。",
        "system",
        &serde_json::json!({"source_mode": draft["start_mode"]}),
    )
    .await
    .is_err()
        || append_legacy_agent_message_with_key(
            &state.pool,
            novel_id,
            "import-material-agent",
            "agent:director",
            "已提取导入候选，请确认后写入章节和档案。",
            "system",
            &serde_json::json!({"import_candidates": draft["import_candidates"]}),
        )
        .await
        .is_err()
    {
        return internal_error("agent_message_unavailable");
    }
    let agent_messages = load_legacy_agent_messages(&state.pool, novel_id)
        .await
        .unwrap_or_default();
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "workflow_stage": "setup_dossier",
            "start_mode": draft["start_mode"],
            "setup_dossier": draft["setup_dossier"],
            "import_candidates": draft["import_candidates"],
            "continuity_memory": [],
            "agent_messages": agent_messages,
        })),
    )
        .into_response()
}

pub async fn legacy_confirm_import(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(uuid);
    let Some(row) = novelforge_store::guided_setup::load_guided_setup_draft(&state.pool, novel_id)
        .await
        .ok()
        .flatten()
    else {
        return bad_request("NOVEL_IMPORT_CANDIDATES_REQUIRED");
    };
    let mut draft = parse_stored_json(&row.draft_json);
    let already_confirmed = draft
        .get("import_candidates")
        .and_then(|value| value.get("status"))
        .and_then(serde_json::Value::as_str)
        == Some("confirmed");
    if already_confirmed {
        let candidates = draft
            .get("import_candidates")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        return (
            StatusCode::OK,
            Json(serde_json::json!({
                "workflow_stage": draft.get("workflow_stage").cloned().unwrap_or_else(|| serde_json::json!("setup_dossier")),
                "setup_dossier": draft.get("setup_dossier").cloned().unwrap_or_else(|| serde_json::json!({})),
                "import_candidates": candidates,
                "chapters": novelforge_engine::series::persistence::list_chapters(&state.pool, novel_id).await.unwrap_or_default().into_iter().map(|chapter| serde_json::to_value(chapter_response(chapter)).unwrap_or_default()).collect::<Vec<_>>(),
                "continuity_memory": draft.get("continuity_memory").cloned().unwrap_or_else(|| serde_json::json!([])),
                "agent_messages": load_legacy_agent_messages(&state.pool, novel_id).await.unwrap_or_default(),
            })),
        )
            .into_response();
    }
    let Some(candidates) = draft.get_mut("import_candidates") else {
        return bad_request("NOVEL_IMPORT_CANDIDATES_REQUIRED");
    };
    candidates["status"] = serde_json::json!("confirmed");
    let chapters = candidates["chapters"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for candidate in &chapters {
        let Some(title) = candidate.get("title").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let Some(content) = candidate.get("content").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let chapter = novelforge_engine::series::chapter::Chapter {
            id: ChapterId::new(),
            novel_id,
            index: candidate
                .get("index")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(1) as u32,
            title: title.to_owned(),
            status: novelforge_engine::series::chapter::ChapterStatus::Draft,
            draft: None,
            content: Some(content.to_owned()),
            annotations: Vec::new(),
            word_count: content
                .chars()
                .filter(|character| !character.is_whitespace())
                .count() as u32,
            length_target_min: None,
            length_target_max: None,
            body: None,
            final_verdict: None,
            published_at: None,
        };
        if novelforge_engine::series::persistence::save_chapter_with_event(&state.pool, &chapter)
            .await
            .is_err()
        {
            return internal_error("import_unavailable");
        }
    }
    draft["workflow_stage"] = serde_json::json!("setup_dossier");
    let updated = novelforge_store::guided_setup::GuidedSetupDraftRow {
        novel_id,
        current_step: row.current_step,
        draft_json: draft.to_string(),
        updated_at: now_rfc3339(),
    };
    let _ =
        novelforge_store::guided_setup::upsert_guided_setup_draft_with_event(&state.pool, &updated)
            .await;
    if append_legacy_agent_message_with_key(
        &state.pool,
        novel_id,
        "import-confirmed-user",
        "user:import-confirm",
        "确认导入候选",
        "system",
        &serde_json::Value::Null,
    )
    .await
    .is_err()
        || append_legacy_agent_message_with_key(
            &state.pool,
            novel_id,
            "import-confirmed-agent",
            "agent:director",
            "导入候选已确认，章节和连续性记忆已写入工作区。",
            "system",
            &serde_json::Value::Null,
        )
        .await
        .is_err()
    {
        return internal_error("agent_message_unavailable");
    }
    let agent_messages = load_legacy_agent_messages(&state.pool, novel_id)
        .await
        .unwrap_or_default();
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "workflow_stage": "setup_dossier",
            "setup_dossier": draft["setup_dossier"],
            "import_candidates": draft["import_candidates"],
            "chapters": novelforge_engine::series::persistence::list_chapters(&state.pool, novel_id).await.unwrap_or_default().into_iter().map(|chapter| serde_json::to_value(chapter_response(chapter)).unwrap_or_default()).collect::<Vec<_>>(),
            "continuity_memory": [],
            "agent_messages": agent_messages,
        })),
    )
        .into_response()
}

pub async fn legacy_decision_action(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<LegacyDecisionActionRequest>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(uuid);
    let Some(row) = novelforge_store::guided_setup::load_guided_setup_draft(&state.pool, novel_id)
        .await
        .ok()
        .flatten()
    else {
        return bad_request("decision_state_unavailable");
    };
    let mut draft = parse_stored_json(&row.draft_json);
    let action_result = serde_json::json!({
        "card_id": request.card_id,
        "action_id": request.action_id,
        "action": request.action,
        "payload": request.payload,
        "status": "completed",
        "completed_at": now_rfc3339(),
    });
    let results = draft
        .get("decision_action_results")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut results = results;
    results.push(action_result.clone());
    draft["decision_action_results"] = serde_json::Value::Array(results.clone());
    if let Some(card) = draft.get_mut("decision_card") {
        if card.get("id").and_then(serde_json::Value::as_str) == Some(request.card_id.as_str()) {
            card["completed_action_id"] = serde_json::Value::String(request.action_id.clone());
            card["status"] = serde_json::json!("completed");
        }
    }
    let updated = novelforge_store::guided_setup::GuidedSetupDraftRow {
        novel_id,
        current_step: row.current_step,
        draft_json: draft.to_string(),
        updated_at: now_rfc3339(),
    };
    if novelforge_store::guided_setup::upsert_guided_setup_draft_with_event(&state.pool, &updated)
        .await
        .is_err()
    {
        return internal_error("decision_state_unavailable");
    }
    let action_key = format!("decision-action-{}-{}", request.card_id, request.action_id);
    if append_legacy_agent_message_with_key(
        &state.pool,
        novel_id,
        &format!("{action_key}-user"),
        "user:decision",
        &format!("{}：{}", request.action, request.action_id),
        "system",
        &serde_json::Value::Null,
    )
    .await
    .is_err()
        || append_legacy_agent_message_with_key(
            &state.pool,
            novel_id,
            &format!("{action_key}-agent"),
            "agent:director",
            "我会根据这次选择继续推进下一步。",
            "system",
            &serde_json::Value::Null,
        )
        .await
        .is_err()
    {
        return internal_error("agent_message_unavailable");
    }
    let agent_messages = load_legacy_agent_messages(&state.pool, novel_id)
        .await
        .unwrap_or_default();
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "decision_action_result": action_result,
            "decision_action_results": results,
            "setup_dossier": draft.get("setup_dossier").cloned().unwrap_or_else(|| serde_json::json!({})),
            "decision_cards": draft.get("decision_cards").cloned().unwrap_or_else(|| serde_json::json!([])),
            "agent_messages": agent_messages,
            "continuity_memory": draft.get("continuity_memory").cloned().unwrap_or_else(|| serde_json::json!([])),
        })),
    )
        .into_response()
}

pub async fn legacy_director_command(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<LegacyDirectorCommandRequest>,
) -> Response {
    let accepted = matches!(request.command.trim(), "/guide" | "/outline" | "/revise");
    if let Ok(uuid) = novel_id.parse() {
        let novel_id_value = NovelId(uuid);
        let status = if accepted { "已接受" } else { "已忽略" };
        if append_legacy_agent_message_with_key(
            &state.pool,
            novel_id_value,
            &format!("director-command-user-{}", request.command.trim()),
            "user:command",
            request.command.trim(),
            "system",
            &serde_json::json!({"target": request.target}),
        )
        .await
        .is_err()
            || append_legacy_agent_message_with_key(
                &state.pool,
                novel_id_value,
                &format!("director-command-agent-{}", request.command.trim()),
                "agent:director",
                &format!("Director 指令{}。", status),
                "system",
                &serde_json::json!({"command": request.command, "status": if accepted { "accepted" } else { "ignored" }}),
            )
            .await
            .is_err()
        {
            return internal_error("agent_message_unavailable");
        }
    }
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "command": {"command": request.command, "target": request.target, "project_id": novel_id, "status": if accepted { "accepted" } else { "ignored" }}
        })),
    )
        .into_response()
}

pub async fn legacy_agent_runs(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let events = novelforge_store::EventStore::new(state.pool.clone())
        .load_all(NovelId(uuid))
        .await
        .unwrap_or_default();
    let items = events
        .into_iter()
        .filter(|event| event.event_type == novelforge_core::events::DomainEventType::LlmCallRecorded)
        .map(|event| serde_json::json!({"id": event.event_id, "operation": event.payload_json["operation"], "status": event.payload_json["status"], "created_at": event.created_at}))
        .collect::<Vec<_>>();
    (StatusCode::OK, Json(serde_json::json!({"items": items}))).into_response()
}

pub async fn legacy_resolve_intervention(
    State(state): State<AppState>,
    Path((novel_id, intervention_id)): Path<(String, String)>,
    ExtractJson(request): ExtractJson<LegacyInterventionResolveRequest>,
) -> Response {
    resolve_intervention(
        State(state),
        Path((novel_id, intervention_id)),
        ExtractJson(ResolveInterventionRequest {
            decision: request.decision,
            decision_note: request.note,
        }),
    )
    .await
}

fn default_legacy_dossier_with_premise(content: &str) -> serde_json::Value {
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

pub async fn legacy_list_plotlines(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    Query(query): Query<LegacyPaginationQuery>,
) -> Response {
    match load_legacy_snapshot(&state.pool, &novel_id).await {
        Ok(snapshot) => {
            let items = snapshot.context["plotlines"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let total = items.len();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "items": items,
                    "total": total,
                    "page": query.page.max(1),
                    "size": query.size.clamp(1, 100),
                    "pages": usize::from(total > 0),
                })),
            )
                .into_response()
        }
        Err(response) => response,
    }
}

pub async fn legacy_chapter_annotations(
    State(state): State<AppState>,
    Path((novel_id, chapter_id)): Path<(String, String)>,
) -> Response {
    let Some((novel_id, chapter_id)) = parse_novel_chapter_ids(&novel_id, &chapter_id) else {
        return bad_request("invalid_chapter_id");
    };
    match novelforge_engine::series::persistence::load_chapter_by_id(
        &state.pool,
        novel_id,
        chapter_id,
    )
    .await
    {
        Ok(Some(chapter)) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "items": chapter.annotations.into_iter().map(|annotation| serde_json::to_value(annotation_to_dto(annotation)).unwrap_or_default()).collect::<Vec<_>>()
            })),
        )
            .into_response(),
        Ok(None) => not_found("chapter_not_found"),
        Err(_) => internal_error("chapter_unavailable"),
    }
}

pub async fn legacy_write_chapter(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<LegacyWriteChapterRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let Ok(chapter_uuid) = request.chapter_id.parse() else {
        return bad_request("invalid_chapter_id");
    };
    let novel_id = NovelId(novel_uuid);
    let chapter_id = ChapterId(chapter_uuid);
    let Ok(Some(chapter)) = novelforge_engine::series::persistence::load_chapter_by_id(
        &state.pool,
        novel_id,
        chapter_id,
    )
    .await
    else {
        return not_found("chapter_not_found");
    };
    if request.idempotency_key.trim().is_empty()
        || request.title.trim().is_empty()
        || request.goal.trim().is_empty()
    {
        return bad_request("invalid_write_request");
    }
    let command = SubmittedWriteChapterCommand {
        novel_id: Some(novel_id),
        idempotency_key: Some(request.idempotency_key.clone()),
        submissions: vec![SubmittedSceneDraft {
            scene_id: None,
            text: request.goal,
        }],
        context_facts: Vec::new(),
    };
    let result = match novelforge_engine::team_runtime::team_pipeline_mode() {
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
    match result {
        Ok(result) => {
            let chapter = novelforge_engine::series::persistence::load_chapter_by_id(
                &state.pool,
                novel_id,
                chapter_id,
            )
            .await
            .ok()
            .flatten()
            .unwrap_or(chapter);
            if append_legacy_agent_message_with_key(
                &state.pool,
                novel_id,
                &format!(
                    "chapter-written-{}-{}",
                    chapter_id.0, request.idempotency_key
                ),
                "agent:director",
                &format!(
                    "正文任务已完成：{}。正文已经写入工作区，请先审阅。",
                    chapter.title
                ),
                "system",
                &serde_json::json!({
                    "quick_replies": ["查看正文", "定稿本章", "继续"],
                }),
            )
            .await
            .is_err()
            {
                return internal_error("agent_message_unavailable");
            }
            let agent_messages = load_legacy_agent_messages(&state.pool, novel_id)
                .await
                .unwrap_or_default();
            let job = serde_json::json!({
                "id": result.job_id,
                "project_id": novel_id,
                "chapter_id": chapter_id,
                "idempotency_key": request.idempotency_key,
                "status": "completed",
                "current_role": serde_json::Value::Null,
                "error": serde_json::Value::Null,
            });
            let chapter_json = serde_json::json!({
                "id": chapter.id,
                "project_id": novel_id,
                "index": chapter.index,
                "title": chapter.title,
                "status": chapter.status,
                "content": chapter.content,
                "draft": chapter.draft,
                "word_count": chapter.word_count,
                "annotations": [],
            });
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "job": job,
                    "chapter": chapter_json,
                    "agent_runs": [],
                    "agent_messages": agent_messages,
                })),
            )
                .into_response()
        }
        Err(_) => workbench_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "NOVEL_WRITE_FAILED",
            "章节写作失败",
            true,
        ),
    }
}

pub async fn legacy_quote_revision(
    State(state): State<AppState>,
    Path((novel_id, chapter_id)): Path<(String, String)>,
    ExtractJson(request): ExtractJson<LegacyQuoteRevisionRequest>,
) -> Response {
    let Some((novel_id, chapter_id)) = parse_novel_chapter_ids(&novel_id, &chapter_id) else {
        return bad_request("invalid_chapter_id");
    };
    if request.quote_text.trim().is_empty()
        || request.instruction.trim().is_empty()
        || request.quote_range.0 > request.quote_range.1
    {
        return bad_request("invalid_revision_request");
    }
    let Ok(Some(_chapter)) = novelforge_engine::series::persistence::load_chapter_by_id(
        &state.pool,
        novel_id,
        chapter_id,
    )
    .await
    else {
        return not_found("chapter_not_found");
    };
    let job = match novelforge_store::job_queue::enqueue_job(
        &state.pool,
        Some(novel_id),
        "revision_quote",
        serde_json::json!({
            "chapter_id": chapter_id,
            "quote_text": request.quote_text,
            "quote_range": request.quote_range,
            "instruction": request.instruction,
        }),
    )
    .await
    {
        Ok(job) => job,
        Err(_) => return internal_error("revision_job_unavailable"),
    };
    let now = now_rfc3339();
    let revision_request = novelforge_store::revision_requests::RevisionRequestRow {
        id: Uuid::now_v7(),
        job_id: JobId(Uuid::parse_str(&job.queue_job_id).unwrap_or_else(|_| Uuid::now_v7())),
        chapter_id,
        status: "queued".to_owned(),
        decision: "queue".to_owned(),
        revision_hunk_id: None,
        instruction: request.instruction.clone(),
        quote_text: request.quote_text.clone(),
        quote_start_char: request.quote_range.0,
        quote_end_char: request.quote_range.1,
        created_at: now.clone(),
        updated_at: now,
    };
    if novelforge_store::revision_requests::insert_revision_request_with_event(
        &state.pool,
        novel_id,
        &revision_request,
    )
    .await
    .is_err()
    {
        return internal_error("revision_request_unavailable");
    }
    if append_legacy_agent_message_with_key(
        &state.pool,
        novel_id,
        &format!("quote-revision-user-{}-{}", chapter_id.0, request.quote_range.0),
        "user:revision",
        &request.instruction,
        "system",
        &serde_json::json!({"chapter_id": chapter_id, "quote_text": request.quote_text, "quote_range": request.quote_range}),
    )
    .await
    .is_err()
        || append_legacy_agent_message_with_key(
            &state.pool,
            novel_id,
            &format!("quote-revision-agent-{}-{}", chapter_id.0, request.quote_range.0),
            "agent:director",
            "引用返修任务已排队，完成后会在返修 Diff 中展示。",
            "system",
            &serde_json::json!({"job_id": job.queue_job_id, "chapter_id": chapter_id}),
        )
        .await
        .is_err()
    {
        return internal_error("agent_message_unavailable");
    }
    let agent_messages = load_legacy_agent_messages(&state.pool, novel_id)
        .await
        .unwrap_or_default();
    let job_json = legacy_queue_job_json(&job);
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "revision_request": {
                "id": revision_request.id,
                "chapter_id": revision_request.chapter_id,
                "status": revision_request.status,
                "decision": revision_request.decision,
                "instruction": revision_request.instruction,
                "quote_text": revision_request.quote_text,
                "quote_range": [revision_request.quote_start_char, revision_request.quote_end_char],
            },
            "job": job_json,
            "agent_messages": agent_messages,
        })),
    )
        .into_response()
}

pub async fn legacy_list_revision_hunks(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    Query(query): Query<LegacyPaginationQuery>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let events = match novelforge_store::EventStore::new(state.pool.clone())
        .load_all(NovelId(uuid))
        .await
    {
        Ok(events) => events,
        Err(_) => return internal_error("revision_unavailable"),
    };
    let mut items = Vec::new();
    let mut applied = std::collections::HashMap::<String, serde_json::Value>::new();
    for event in events {
        if event.event_type == novelforge_core::events::DomainEventType::RevisionHunkCreated {
            items.push(serde_json::json!({
                "id": event.payload_json["hunk_id"],
                "chapter_id": event.payload_json["chapter_id"],
                "before": event.payload_json["before"],
                "after": event.payload_json["after"],
                "instruction": event.payload_json["instruction"],
                "action": serde_json::Value::Null,
            }));
        } else if event.event_type == novelforge_core::events::DomainEventType::RevisionHunkApplied
        {
            if let Some(hunk_id) = event.payload_json["hunk_id"].as_str() {
                applied.insert(hunk_id.to_owned(), event.payload_json);
            }
        }
    }
    for item in &mut items {
        if let Some(hunk_id) = item["id"].as_str() {
            if let Some(event) = applied.get(hunk_id) {
                item["action"] = event["action"].clone();
                item["content"] = event["content"].clone();
                item["word_count"] = event["word_count"].clone();
            }
        }
    }
    let total = items.len();
    let page = query.page.max(1);
    let size = query.size.clamp(1, 100);
    let start = (page - 1).saturating_mul(size);
    let page_items = items.into_iter().skip(start).take(size).collect::<Vec<_>>();
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "items": page_items,
            "total": total,
            "page": page,
            "size": size,
            "pages": if total == 0 { 0 } else { total.div_ceil(size) },
        })),
    )
        .into_response()
}

pub async fn legacy_revision_hunk_decision(
    State(state): State<AppState>,
    Path((novel_id, hunk_id)): Path<(String, String)>,
    ExtractJson(request): ExtractJson<LegacyRevisionDecisionRequest>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(uuid);
    let Some((chapter_id, before, after)) =
        load_legacy_hunk_context(&state.pool, novel_id, &hunk_id).await
    else {
        return not_found("revision_hunk_not_found");
    };
    let action = match request.action.as_str() {
        "apply" | "accept" => "accept",
        "revert" | "reject" => "revert",
        _ => return bad_request("invalid_revision_action"),
    };
    let after = request.manual_after.unwrap_or(after);
    let Some((chapter, content)) = apply_legacy_revision(
        &state, novel_id, chapter_id, &hunk_id, &before, &after, action,
    )
    .await
    else {
        return bad_request("revision_hunk_not_found");
    };
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "revision_hunk": {"id": hunk_id, "chapter_id": chapter_id, "before": before, "after": after, "action": action},
            "result": {"action": action, "content": content, "chapter_id": chapter_id},
            "chapter": serde_json::to_value(chapter_response(chapter)).unwrap_or_default(),
        })),
    )
        .into_response()
}

pub async fn legacy_revision_hunk_batch(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<LegacyRevisionBatchRequest>,
) -> Response {
    let mut results = Vec::with_capacity(request.decisions.len());
    for item in request.decisions {
        let response = legacy_revision_hunk_decision(
            State(state.clone()),
            Path((novel_id.clone(), item.hunk_id)),
            ExtractJson(LegacyRevisionDecisionRequest {
                action: item.action,
                manual_after: item.manual_after,
            }),
        )
        .await;
        if response.status() != StatusCode::OK {
            return response;
        }
        let body = match axum::body::to_bytes(response.into_body(), usize::MAX).await {
            Ok(body) => body,
            Err(_) => return internal_error("revision_unavailable"),
        };
        let value = match serde_json::from_slice::<serde_json::Value>(&body) {
            Ok(value) => value,
            Err(_) => return internal_error("revision_unavailable"),
        };
        results.push(value);
    }
    (
        StatusCode::OK,
        Json(serde_json::json!({"results": results})),
    )
        .into_response()
}

pub async fn legacy_export(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<LegacyExportRequest>,
) -> Response {
    let Ok(uuid): Result<Uuid, _> = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let Ok(Some(mut export)) =
        novelforge_engine::product_runtime::export_novel(&state.pool, NovelId(uuid)).await
    else {
        return not_found("novel_not_found");
    };
    if let Some(chapter_ids) = request.chapter_ids {
        let ids = chapter_ids
            .into_iter()
            .filter_map(|value| value.parse::<Uuid>().ok())
            .collect::<std::collections::HashSet<_>>();
        export
            .chapters
            .retain(|chapter| ids.contains(&chapter.chapter_id.0));
        export.chapter_records.retain(|chapter| {
            chapter
                .get("chapter_id")
                .and_then(serde_json::Value::as_str)
                .and_then(|value| value.parse::<Uuid>().ok())
                .is_some_and(|id| ids.contains(&id))
        });
        export.chapter_snapshots.retain(|snapshot| {
            snapshot
                .get("chapter_id")
                .and_then(serde_json::Value::as_str)
                .and_then(|value| value.parse::<Uuid>().ok())
                .is_some_and(|id| ids.contains(&id))
        });
    }
    let format = request.target_format.to_ascii_lowercase();
    let content = match format.as_str() {
        "txt" => novelforge_engine::product_runtime::render_novel_export_txt(&export),
        "json" => serde_json::to_string_pretty(&export).unwrap_or_default(),
        _ => novelforge_engine::product_runtime::render_novel_export_md(&export),
    };
    (
        StatusCode::OK,
        Json(serde_json::json!({"target_format": format, "content": content})),
    )
        .into_response()
}

pub async fn legacy_reset_project(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<serde_json::Value>,
) -> Response {
    let Ok(uuid): Result<Uuid, _> = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    if request
        .get("confirmation")
        .and_then(serde_json::Value::as_str)
        != Some("重新开始")
    {
        return bad_request("NOVEL_PROJECT_RESET_CONFIRMATION_INVALID");
    }
    let id = uuid.to_string();
    let mut transaction = match state.pool.begin().await {
        Ok(transaction) => transaction,
        Err(_) => return internal_error("reset_unavailable"),
    };
    let statements = [
        // 保留创建小说时的基础事件，让重置后的项目仍可由事件流重建并重新打开。
        "DELETE FROM event_store WHERE novel_id = ? AND idempotency_key NOT LIKE 'create-novel:%'",
        "DELETE FROM workflow_events WHERE novel_id = ?",
        "DELETE FROM candidate_artifacts WHERE novel_id = ?",
        "DELETE FROM jobs WHERE novel_id = ?",
        "DELETE FROM job_attempts WHERE queue_job_id IN (SELECT queue_job_id FROM job_queue WHERE novel_id = ?)",
        "DELETE FROM job_queue WHERE novel_id = ?",
        "DELETE FROM projection_status WHERE novel_id = ?",
        "DELETE FROM read_model_current WHERE novel_id = ?",
        "DELETE FROM scene_draft_revisions WHERE novel_id = ?",
        "DELETE FROM export_manifests WHERE novel_id = ?",
        "DELETE FROM quality_confirmations WHERE novel_id = ?",
        "DELETE FROM revision_requests WHERE chapter_id IN (SELECT chapter_id FROM chapters WHERE novel_id = ?)",
        "DELETE FROM deviation_log WHERE chapter_id IN (SELECT chapter_id FROM chapters WHERE novel_id = ?)",
        "DELETE FROM chapter_anchor WHERE chapter_id IN (SELECT chapter_id FROM chapters WHERE novel_id = ?)",
        "DELETE FROM chapter_snapshots WHERE chapter_id IN (SELECT chapter_id FROM chapters WHERE novel_id = ?)",
        "DELETE FROM master_outline_snapshots WHERE outline_id IN (SELECT id FROM master_outline WHERE novel_id = ?)",
        "DELETE FROM master_beats WHERE arc_id IN (SELECT id FROM arcs WHERE outline_id IN (SELECT id FROM master_outline WHERE novel_id = ?))",
        "DELETE FROM arcs WHERE outline_id IN (SELECT id FROM master_outline WHERE novel_id = ?)",
        "DELETE FROM master_outline_branches WHERE parent_outline_id IN (SELECT id FROM master_outline WHERE novel_id = ?)",
        "DELETE FROM chapters WHERE novel_id = ?",
        "DELETE FROM series_state WHERE novel_id = ?",
        "DELETE FROM master_outline WHERE novel_id = ?",
        "DELETE FROM world_bible WHERE novel_id = ?",
        "DELETE FROM characters WHERE novel_id = ?",
        "DELETE FROM plot_lines WHERE novel_id = ?",
        "DELETE FROM interventions WHERE novel_id = ?",
        "DELETE FROM guided_setup_drafts WHERE novel_id = ?",
        "DELETE FROM novel_settings WHERE novel_id = ?",
    ];
    for statement in statements {
        if sqlx::query(statement)
            .bind(&id)
            .execute(&mut *transaction)
            .await
            .is_err()
        {
            let _ = transaction.rollback().await;
            return internal_error("reset_unavailable");
        }
    }
    if transaction.commit().await.is_err() {
        return internal_error("reset_unavailable");
    }
    if novelforge_engine::product_runtime::rebuild_read_model_projection(&state.pool, NovelId(uuid))
        .await
        .ok()
        .flatten()
        .is_none()
    {
        return internal_error("reset_unavailable");
    }
    (
        StatusCode::OK,
        Json(serde_json::json!({"project_id": id, "reset": true})),
    )
        .into_response()
}

pub async fn legacy_write_series(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<LegacyWriteSeriesRequest>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    if request.idempotency_key.trim().is_empty()
        || request.title_prefix.trim().is_empty()
        || request.goal.trim().is_empty()
        || !(1..=10).contains(&request.chapter_count)
        || request.start_chapter_index == 0
    {
        return bad_request("invalid_write_series_request");
    }
    let novel_id = NovelId(uuid);
    let existing_job = sqlx::query_as::<_, (String, String, String)>(
        "SELECT queue_job_id, status, payload_json FROM job_queue WHERE novel_id = ? AND job_kind = 'write_series' AND json_extract(payload_json, '$.idempotency_key') = ? ORDER BY created_at DESC LIMIT 1",
    )
    .bind(novel_id.0.to_string())
    .bind(&request.idempotency_key)
    .fetch_optional(&state.pool)
    .await;
    if let Ok(Some((queue_job_id, status, payload_json))) = existing_job {
        let payload = parse_stored_json(&payload_json);
        let chapters = novelforge_engine::series::persistence::list_chapters(&state.pool, novel_id)
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|chapter| serde_json::to_value(chapter_response(chapter)).unwrap_or_default())
            .collect::<Vec<_>>();
        let agent_messages = load_legacy_agent_messages(&state.pool, novel_id)
            .await
            .unwrap_or_default();
        return (
            StatusCode::OK,
            Json(serde_json::json!({
                "project_id": novel_id,
                "status": status,
                "chapters": chapters,
                "chapter_results": [],
                "continuity_updates": [],
                "job": {"id": queue_job_id, "project_id": novel_id, "status": status, "idempotency_key": payload["idempotency_key"], "current_role": null, "error": null, "context": payload},
                "agent_messages": agent_messages,
            })),
        )
            .into_response();
    }
    let existing_chapters =
        novelforge_engine::series::persistence::list_chapters(&state.pool, novel_id)
            .await
            .unwrap_or_default();
    for index in request.start_chapter_index..request.start_chapter_index + request.chapter_count {
        if existing_chapters
            .iter()
            .any(|chapter| chapter.index == index)
        {
            continue;
        }
        let chapter = novelforge_engine::series::chapter::Chapter {
            id: ChapterId::new(),
            novel_id,
            index,
            title: format!("{}{}", request.title_prefix.trim(), index),
            status: novelforge_engine::series::chapter::ChapterStatus::Draft,
            draft: None,
            content: None,
            annotations: Vec::new(),
            word_count: 0,
            length_target_min: None,
            length_target_max: None,
            body: None,
            final_verdict: None,
            published_at: None,
        };
        if novelforge_engine::series::persistence::save_chapter_with_event(&state.pool, &chapter)
            .await
            .is_err()
        {
            return internal_error("write_series_unavailable");
        }
    }
    match novelforge_store::job_queue::enqueue_job(
        &state.pool,
        Some(novel_id),
        "write_series",
        serde_json::json!({
            "idempotency_key": request.idempotency_key,
            "start_chapter_index": request.start_chapter_index,
            "chapter_count": request.chapter_count,
            "title_prefix": request.title_prefix,
            "goal": request.goal,
        }),
    )
    .await
    {
        Ok(job) => {
            let chapters =
                novelforge_engine::series::persistence::list_chapters(&state.pool, novel_id)
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .map(|chapter| {
                        serde_json::to_value(chapter_response(chapter)).unwrap_or_default()
                    })
                    .collect::<Vec<_>>();
            if append_legacy_agent_message_with_key(
                &state.pool,
                novel_id,
                &format!("series-written-{}", request.idempotency_key),
                "agent:director",
                &format!(
                    "连续写作任务已排队：准备生成 {} 章。",
                    request.chapter_count
                ),
                "system",
                &serde_json::json!({
                    "quick_replies": ["查看最新章节", "继续"],
                }),
            )
            .await
            .is_err()
            {
                return internal_error("agent_message_unavailable");
            }
            let agent_messages = load_legacy_agent_messages(&state.pool, novel_id)
                .await
                .unwrap_or_default();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "project_id": novel_id,
                    "status": "queued",
                    "chapters": chapters,
                    "chapter_results": [],
                    "continuity_updates": [],
                    "job": legacy_queue_job_json(&job),
                    "agent_messages": agent_messages,
                })),
            )
                .into_response()
        }
        Err(_) => internal_error("write_series_unavailable"),
    }
}

pub async fn legacy_submit_series_job(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<LegacyWriteSeriesRequest>,
) -> Response {
    let response = legacy_write_series(State(state), Path(novel_id), ExtractJson(request)).await;
    response
}

pub async fn legacy_get_job(
    State(state): State<AppState>,
    Path((_novel_id, job_id)): Path<(String, String)>,
) -> Response {
    let Ok(novel_uuid) = _novel_id.parse::<Uuid>() else {
        return bad_request("invalid_novel_id");
    };
    let requested_novel = NovelId(novel_uuid);
    if let Ok(Some(job)) = novelforge_store::job_queue::load_job(&state.pool, &job_id).await {
        if job.novel_id != Some(requested_novel) {
            return not_found("job_not_found");
        }
        return (StatusCode::OK, Json(legacy_queue_job_json(&job))).into_response();
    }
    let row = sqlx::query_as::<_, (String, String, Option<String>)>(
        "SELECT job_id, status, payload_json FROM jobs WHERE job_id = ? AND novel_id = ?",
    )
    .bind(&job_id)
    .bind(&_novel_id)
    .fetch_optional(&state.pool)
    .await;
    match row {
        Ok(Some((id, status, payload))) => {
            let context = payload
                .as_deref()
                .map(parse_stored_json)
                .unwrap_or_else(|| serde_json::json!({}));
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "id": id,
                    "status": status,
                    "project_id": _novel_id,
                    "idempotency_key": context.get("idempotency_key"),
                    "current_role": serde_json::Value::Null,
                    "error": serde_json::Value::Null,
                    "context": context,
                })),
            )
                .into_response()
        }
        Ok(None) => not_found("job_not_found"),
        Err(_) => internal_error("job_unavailable"),
    }
}

pub async fn legacy_cancel_job(
    State(state): State<AppState>,
    Path((novel_id, job_id)): Path<(String, String)>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse::<Uuid>() else {
        return bad_request("invalid_novel_id");
    };
    if let Ok(Some(job)) = novelforge_store::job_queue::load_job(&state.pool, &job_id).await {
        if job.novel_id != Some(NovelId(novel_uuid)) {
            return not_found("job_not_found");
        }
    }
    if novelforge_engine::job_runner::cancel_background_job(&state.pool, &job_id)
        .await
        .is_ok()
    {
        return legacy_get_job(State(state), Path((novel_id, job_id))).await;
    }
    not_found("job_not_found")
}

fn legacy_queue_job_json(job: &novelforge_store::job_queue::QueueJob) -> serde_json::Value {
    let status = match job.status.as_str() {
        "succeeded" => "completed",
        "retry_queued" => "queued",
        "cancel_requested" => "cancelling",
        other => other,
    };
    serde_json::json!({
        "id": job.queue_job_id,
        "project_id": job.novel_id.map(|id| id.0.to_string()),
        "status": status,
        "idempotency_key": job.payload_json.get("idempotency_key"),
        "current_role": serde_json::Value::Null,
        "error": serde_json::Value::Null,
        "context": job.payload_json,
    })
}

async fn load_legacy_hunk_context(
    pool: &SqlitePool,
    novel_id: NovelId,
    hunk_id: &str,
) -> Option<(ChapterId, String, String)> {
    let events = novelforge_store::EventStore::new(pool.clone())
        .load_all(novel_id)
        .await
        .ok()?;
    events.into_iter().rev().find_map(|event| {
        (event.event_type == novelforge_core::events::DomainEventType::RevisionHunkCreated
            && event.payload_json["hunk_id"].as_str() == Some(hunk_id))
        .then(|| {
            Some((
                ChapterId(event.payload_json["chapter_id"].as_str()?.parse().ok()?),
                event.payload_json["before"].as_str()?.to_owned(),
                event.payload_json["after"].as_str()?.to_owned(),
            ))
        })?
    })
}

async fn apply_legacy_revision(
    state: &AppState,
    novel_id: NovelId,
    chapter_id: ChapterId,
    hunk_id: &str,
    before: &str,
    after: &str,
    action: &str,
) -> Option<(novelforge_engine::series::chapter::Chapter, String)> {
    let mut chapter = novelforge_engine::series::persistence::load_chapter_by_id(
        &state.pool,
        novel_id,
        chapter_id,
    )
    .await
    .ok()??;
    let content = chapter.content.clone().unwrap_or_default();
    let next_content = match action {
        "accept" if content.contains(before) => content.replacen(before, after, 1),
        "revert" if content.contains(after) => content.replacen(after, before, 1),
        "revert" if content.contains(before) => content,
        _ => return None,
    };
    chapter.content = Some(next_content.clone());
    chapter.word_count = next_content.chars().count() as u32;
    novelforge_engine::series::persistence::save_chapter_with_event(&state.pool, &chapter)
        .await
        .ok()?;
    novelforge_store::revision_hunks::record_revision_hunk_applied(
        &state.pool,
        &novelforge_store::revision_hunks::RevisionHunkAppliedRow {
            novel_id,
            chapter_id,
            hunk_id: hunk_id.to_owned(),
            before: before.to_owned(),
            after: after.to_owned(),
            action: action.to_owned(),
            content: next_content.clone(),
            word_count: chapter.word_count,
        },
    )
    .await
    .ok()?;
    Some((chapter, next_content))
}

async fn append_legacy_agent_message(
    pool: &SqlitePool,
    novel_id: NovelId,
    operation: &str,
    content: &str,
    provider_kind: &str,
) -> anyhow::Result<()> {
    let event_store = novelforge_store::EventStore::new(pool.clone());
    let expected_version = event_store
        .aggregate_version(AggregateId(novel_id.0))
        .await?;
    let event_id = EventId::new();
    let event = novelforge_core::events::EventEnvelope {
        event_id,
        novel_id,
        aggregate_id: AggregateId(novel_id.0),
        aggregate_version: expected_version + 1,
        event_type: novelforge_core::events::DomainEventType::LlmCallRecorded,
        payload_schema_version: 1,
        payload_json: serde_json::json!({"operation": operation, "status": "completed", "content": content, "provider_kind": provider_kind, "model": "director", "prompt_tokens": 0, "completion_tokens": 0}),
        actor: if operation.starts_with("user:") {
            novelforge_core::events::Actor::User
        } else {
            novelforge_core::events::Actor::Agent("director".to_owned())
        },
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!("legacy-agent-message:{}", event_id.0),
        created_at: OffsetDateTime::now_utc(),
    };
    event_store.append(&event, expected_version).await
}

async fn append_legacy_agent_message_with_metadata(
    pool: &SqlitePool,
    novel_id: NovelId,
    operation: &str,
    content: &str,
    provider_kind: &str,
    metadata: &serde_json::Value,
) -> anyhow::Result<()> {
    let event_store = novelforge_store::EventStore::new(pool.clone());
    let expected_version = event_store
        .aggregate_version(AggregateId(novel_id.0))
        .await?;
    let event_id = EventId::new();
    let mut payload = serde_json::json!({
        "operation": operation,
        "status": "completed",
        "content": content,
        "provider_kind": provider_kind,
        "model": "director",
        "prompt_tokens": 0,
        "completion_tokens": 0,
    });
    if let Some(object) = metadata.as_object() {
        if let Some(payload_object) = payload.as_object_mut() {
            for (key, value) in object {
                payload_object.insert(key.clone(), value.clone());
            }
        }
    }
    let event = novelforge_core::events::EventEnvelope {
        event_id,
        novel_id,
        aggregate_id: AggregateId(novel_id.0),
        aggregate_version: expected_version + 1,
        event_type: novelforge_core::events::DomainEventType::LlmCallRecorded,
        payload_schema_version: 1,
        payload_json: payload,
        actor: novelforge_core::events::Actor::Agent("director".to_owned()),
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!("legacy-agent-message:{}", event_id.0),
        created_at: OffsetDateTime::now_utc(),
    };
    event_store.append(&event, expected_version).await
}

async fn append_legacy_agent_message_with_key(
    pool: &SqlitePool,
    novel_id: NovelId,
    key: &str,
    operation: &str,
    content: &str,
    provider_kind: &str,
    metadata: &serde_json::Value,
) -> anyhow::Result<()> {
    let idempotency_key = format!("legacy-agent-message:{}:{key}", novel_id.0);
    let already_exists: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM event_store WHERE novel_id = ? AND idempotency_key = ? LIMIT 1",
    )
    .bind(novel_id.0.to_string())
    .bind(&idempotency_key)
    .fetch_optional(pool)
    .await?;
    if already_exists.is_some() {
        return Ok(());
    }

    let event_store = novelforge_store::EventStore::new(pool.clone());
    let expected_version = event_store
        .aggregate_version(AggregateId(novel_id.0))
        .await?;
    let event_id = EventId::new();
    let mut payload = serde_json::json!({
        "operation": operation,
        "status": "completed",
        "content": content,
        "provider_kind": provider_kind,
        "model": "director",
        "prompt_tokens": 0,
        "completion_tokens": 0,
    });
    if let Some(object) = metadata.as_object() {
        if let Some(payload_object) = payload.as_object_mut() {
            for (key, value) in object {
                payload_object.insert(key.clone(), value.clone());
            }
        }
    }
    let event = novelforge_core::events::EventEnvelope {
        event_id,
        novel_id,
        aggregate_id: AggregateId(novel_id.0),
        aggregate_version: expected_version + 1,
        event_type: novelforge_core::events::DomainEventType::LlmCallRecorded,
        payload_schema_version: 1,
        payload_json: payload,
        actor: if operation.starts_with("user:") {
            novelforge_core::events::Actor::User
        } else {
            novelforge_core::events::Actor::Agent("director".to_owned())
        },
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key,
        created_at: OffsetDateTime::now_utc(),
    };
    event_store.append(&event, expected_version).await
}

async fn load_legacy_agent_messages(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> anyhow::Result<Vec<serde_json::Value>> {
    let events = novelforge_store::EventStore::new(pool.clone())
        .load_all(novel_id)
        .await?;
    Ok(workbench_messages_from_events(&events)
        .iter()
        .map(legacy_agent_message_json)
        .collect())
}

async fn persist_legacy_flow_choice_messages(
    pool: &SqlitePool,
    novel_id: NovelId,
    request: &LegacyWritingFlowUpdateRequest,
) -> anyhow::Result<()> {
    if let Some(start_mode) = request.start_mode.as_deref() {
        let (choice, reply) = match start_mode {
            "continue_existing" => (
                "续写已有内容",
                "把已有正文或前文摘要贴进聊天框。我会先提炼档案、人物状态和未回收线索，再规划下一章。",
            ),
            "import_material" => (
                "导入设定或章节",
                "把已有设定、大纲或章节贴进聊天框。我会先整理成档案，不会直接开始写正文。",
            ),
            _ => ("从零开书", "好，我们先确定沟通节奏。你想先抓重点，还是把设定拆细聊清楚？"),
        };
        append_legacy_agent_message_with_key(
            pool,
            novel_id,
            &format!("opening-start-choice-user-{start_mode}"),
            "user:choice",
            choice,
            "system",
            &serde_json::Value::Null,
        )
        .await?;
        append_legacy_agent_message_with_key(
            pool,
            novel_id,
            &format!("opening-start-choice-agent-{start_mode}"),
            "agent:director",
            reply,
            "system",
            &serde_json::Value::Null,
        )
        .await?;
    }
    if let Some(setup_mode) = request.setup_mode.as_deref() {
        let (choice, reply) = if setup_mode == "detailed" {
            (
                "详细沟通",
                "我们逐项拆清楚题材、世界规则、主角、人际关系和剧情线。你可以先从任意一项开始。",
            )
        } else {
            (
                "重点沟通",
                "先告诉我题材、主角和核心冲突。你也可以只说一句想法，我会整理成档案。",
            )
        };
        append_legacy_agent_message_with_key(
            pool,
            novel_id,
            &format!("opening-setup-choice-user-{setup_mode}"),
            "user:choice",
            choice,
            "system",
            &serde_json::Value::Null,
        )
        .await?;
        append_legacy_agent_message_with_key(
            pool,
            novel_id,
            &format!("opening-setup-choice-agent-{setup_mode}"),
            "agent:director",
            reply,
            "system",
            &serde_json::Value::Null,
        )
        .await?;
    }
    if let Some(decision_mode) = request.decision_mode.as_deref() {
        let reply = match decision_mode {
            "ask_each_time" => "明白。后续涉及设定和剧情选择时，我会逐项征求你的确认。",
            "auto_progress" => {
                "明白。后续设定和剧情选择都由我直接决定并继续推进，不再把选择题交回给你。"
            }
            _ => "明白。普通设定由我继续推进，遇到主线转折、人物生死等关键节点时再请你确认。",
        };
        append_legacy_agent_message_with_key(
            pool,
            novel_id,
            &format!("opening-decision-mode-agent-{decision_mode}"),
            "agent:director",
            reply,
            "system",
            &serde_json::Value::Null,
        )
        .await?;
    }
    Ok(())
}

fn legacy_agent_message_json(message: &AgentMessage) -> serde_json::Value {
    let is_user = message.role == "user";
    let (quick_replies, questions) =
        if !message.quick_replies.is_empty() || !message.questions.is_empty() {
            (message.quick_replies.clone(), message.questions.clone())
        } else if is_user {
            (Vec::<String>::new(), Vec::<String>::new())
        } else if message.content.contains("核心方向") {
            (
                vec![
                    "从一个模糊想法开始".to_owned(),
                    "继续已有内容".to_owned(),
                    "导入设定或章节材料".to_owned(),
                ],
                vec!["你想从零开始，还是继续已有内容？".to_owned()],
            )
        } else if message.content.contains("下一章") {
            (
                vec!["确认章节计划".to_owned(), "先调整档案".to_owned()],
                vec!["要现在生成下一章计划吗？".to_owned()],
            )
        } else if message.content.contains("引用") {
            (
                vec!["引用正文后返修".to_owned(), "先继续沟通".to_owned()],
                Vec::new(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
    serde_json::json!({
        "id": message.id,
        "role": if is_user { "user" } else { "agent" },
        "title": if is_user { "我" } else { "Director" },
        "body": message.content,
        "agentKind": if is_user { serde_json::Value::Null } else { serde_json::json!("director") },
        "status": message.status,
        "timestamp": message.created_at,
        "quickReplies": quick_replies,
        "questions": questions,
    })
}

fn parse_legacy_director_response(text: &str) -> serde_json::Value {
    let parsed = serde_json::from_str::<serde_json::Value>(text.trim()).ok();
    match parsed {
        Some(value) if value.is_object() => value,
        _ => serde_json::json!({
            "reply": text.trim(),
            "questions": [],
            "quick_replies": [],
        }),
    }
}

fn legacy_agent_chat_response(
    snapshot: WorkbenchSnapshot,
    director: &serde_json::Value,
) -> serde_json::Value {
    let mut agent_messages = snapshot
        .messages
        .iter()
        .map(legacy_agent_message_json)
        .collect::<Vec<_>>();
    let questions = director
        .get("questions")
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));
    let quick_replies = director
        .get("quick_replies")
        .or_else(|| director.get("quickReplies"))
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));
    if let Some(last) = agent_messages.last_mut() {
        last["questions"] = questions;
        last["quickReplies"] = quick_replies;
    }
    serde_json::json!({
        "message": agent_messages.last().cloned(),
        "agent_messages": agent_messages,
    })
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

pub async fn get_novel_settings(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(novel_uuid);

    match novelforge_store::novels::load_novel(&state.pool, novel_id).await {
        Ok(Some(_)) => {}
        Ok(None) => return not_found("novel_not_found"),
        Err(error) => {
            tracing::error!(error = %error, "failed to load novel for settings");
            return internal_error("novel_settings_unavailable");
        }
    }

    match load_novel_length_target(&state.pool, novel_id).await {
        Ok((min, max)) => (
            StatusCode::OK,
            Json(novelforge_core::api::NovelSettingsResponse {
                novel_id,
                default_length_target_min: min,
                default_length_target_max: max,
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to load novel settings");
            internal_error("novel_settings_unavailable")
        }
    }
}

pub async fn upsert_novel_settings(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<UpsertNovelSettingsRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    if let Err(error) = request.validate() {
        return validation_error(error);
    }
    let novel_id = NovelId(novel_uuid);

    match novelforge_store::novels::load_novel(&state.pool, novel_id).await {
        Ok(Some(_)) => {}
        Ok(None) => return not_found("novel_not_found"),
        Err(error) => {
            tracing::error!(error = %error, "failed to load novel for settings update");
            return internal_error("novel_settings_unavailable");
        }
    }

    let row = novelforge_store::novel_settings::NovelSettingsRow {
        novel_id: novel_id.0.to_string(),
        default_length_target_min: request.default_length_target_min,
        default_length_target_max: request.default_length_target_max,
        updated_at: now_rfc3339(),
    };

    match novelforge_store::novel_settings::upsert_novel_settings(&state.pool, &row).await {
        Ok(()) => (
            StatusCode::OK,
            Json(novelforge_core::api::NovelSettingsResponse {
                novel_id,
                default_length_target_min: row.default_length_target_min,
                default_length_target_max: row.default_length_target_max,
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to save novel settings");
            internal_error("novel_settings_unavailable")
        }
    }
}

pub async fn create_chapter(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<CreateChapterRequest>,
) -> Response {
    create_chapter_internal(state, novel_id, request, true).await
}

pub async fn legacy_create_chapter(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<CreateChapterRequest>,
) -> Response {
    create_chapter_internal(state, novel_id, request, true).await
}

async fn create_chapter_internal(
    state: AppState,
    novel_id: String,
    request: CreateChapterRequest,
    inherit_default_target: bool,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    if let Err(error) = request.validate() {
        return validation_error(error);
    }

    let novel_id = NovelId(novel_uuid);
    let inherited_target = if inherit_default_target {
        match novelforge_store::novel_settings::load_novel_settings(
            &state.pool,
            &novel_id.0.to_string(),
        )
        .await
        {
            Ok(Some(settings)) => Some((
                settings.default_length_target_min,
                settings.default_length_target_max,
            )),
            Ok(None) => None,
            Err(error) => {
                tracing::error!(error = %error, "failed to load novel settings for chapter");
                return internal_error("chapter_unavailable");
            }
        }
    } else {
        None
    };
    let index =
        match novelforge_engine::series::persistence::next_chapter_index(&state.pool, novel_id)
            .await
        {
            Ok(index) => index,
            Err(error) => {
                tracing::error!(error = %error, "failed to allocate chapter index");
                return internal_error("chapter_unavailable");
            }
        };
    let chapter = novelforge_engine::series::chapter::Chapter {
        id: ChapterId::new(),
        novel_id,
        index,
        title: request.title.trim().to_owned(),
        status: novelforge_engine::series::chapter::ChapterStatus::Draft,
        draft: request.draft,
        content: None,
        annotations: vec![],
        word_count: 0,
        length_target_min: request
            .length_target_min
            .or_else(|| inherited_target.as_ref().map(|target| target.0)),
        length_target_max: request
            .length_target_max
            .or_else(|| inherited_target.as_ref().map(|target| target.1)),
        body: None,
        final_verdict: None,
        published_at: None,
    };

    match novelforge_engine::series::persistence::save_chapter_with_event(&state.pool, &chapter)
        .await
    {
        Ok(()) => (StatusCode::CREATED, Json(chapter_response(chapter))).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to create chapter");
            internal_error("chapter_unavailable")
        }
    }
}

pub async fn list_chapters(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };

    match novelforge_engine::series::persistence::list_chapters(&state.pool, NovelId(novel_uuid))
        .await
    {
        Ok(chapters) => (
            StatusCode::OK,
            Json(ListChaptersResponse {
                chapters: chapters.into_iter().map(chapter_response).collect(),
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to list chapters");
            internal_error("chapter_unavailable")
        }
    }
}

pub async fn get_chapter(
    State(state): State<AppState>,
    Path((novel_id, chapter_id)): Path<(String, String)>,
) -> Response {
    let Some((novel_id, chapter_id)) = parse_novel_chapter_ids(&novel_id, &chapter_id) else {
        return bad_request("invalid_chapter_id");
    };

    match novelforge_engine::series::persistence::load_chapter_by_id(
        &state.pool,
        novel_id,
        chapter_id,
    )
    .await
    {
        Ok(Some(chapter)) => (StatusCode::OK, Json(chapter_response(chapter))).into_response(),
        Ok(None) => not_found("chapter_not_found"),
        Err(error) => {
            tracing::error!(error = %error, "failed to load chapter");
            internal_error("chapter_unavailable")
        }
    }
}

pub async fn update_chapter(
    State(state): State<AppState>,
    Path((novel_id, chapter_id)): Path<(String, String)>,
    ExtractJson(request): ExtractJson<UpdateChapterRequest>,
) -> Response {
    let Some((novel_id, chapter_id)) = parse_novel_chapter_ids(&novel_id, &chapter_id) else {
        return bad_request("invalid_chapter_id");
    };
    if let Err(error) = request.validate() {
        return validation_error(error);
    }

    let mut chapter = match novelforge_engine::series::persistence::load_chapter_by_id(
        &state.pool,
        novel_id,
        chapter_id,
    )
    .await
    {
        Ok(Some(chapter)) => chapter,
        Ok(None) => return not_found("chapter_not_found"),
        Err(error) => {
            tracing::error!(error = %error, "failed to load chapter for update");
            return internal_error("chapter_unavailable");
        }
    };

    if let Some(title) = request.title {
        chapter.title = title.trim().to_owned();
    }
    if request.draft.is_some() {
        chapter.draft = request.draft;
    }
    if request.content.is_some() {
        chapter.content = request.content;
    }
    if let Some(status) = request.status {
        chapter.status = novelforge_engine::series::chapter::ChapterStatus::parse_str(&status);
    }
    if let Some(annotations) = request.annotations {
        chapter.annotations = annotations
            .into_iter()
            .map(annotation_from_dto)
            .collect::<Result<Vec<_>, _>>()
            .unwrap_or_default();
    }
    if request.length_target_min.is_some() {
        chapter.length_target_min = request.length_target_min;
    }
    if request.length_target_max.is_some() {
        chapter.length_target_max = request.length_target_max;
    }
    if let Some(content) = chapter.content.as_deref() {
        chapter.word_count = content.chars().count() as u32;
    }

    match novelforge_engine::series::persistence::save_chapter_with_event(&state.pool, &chapter)
        .await
    {
        Ok(()) => (StatusCode::OK, Json(chapter_response(chapter))).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to update chapter");
            internal_error("chapter_unavailable")
        }
    }
}

pub async fn publish_chapter(
    State(state): State<AppState>,
    Path((novel_id, chapter_id)): Path<(String, String)>,
) -> Response {
    let Some((novel_id, chapter_id)) = parse_novel_chapter_ids(&novel_id, &chapter_id) else {
        return bad_request("invalid_chapter_id");
    };

    let mut chapter = match novelforge_engine::series::persistence::load_chapter_by_id(
        &state.pool,
        novel_id,
        chapter_id,
    )
    .await
    {
        Ok(Some(chapter)) => chapter,
        Ok(None) => return not_found("chapter_not_found"),
        Err(error) => {
            tracing::error!(error = %error, "failed to load chapter for publish");
            return internal_error("chapter_unavailable");
        }
    };

    let before = chapter.content.clone().unwrap_or_default();
    let now = now_rfc3339();
    chapter.status = novelforge_engine::series::chapter::ChapterStatus::Published;
    chapter.word_count = before.chars().count() as u32;
    chapter.published_at = Some(now.clone());

    if let Err(error) =
        novelforge_engine::series::persistence::save_chapter_with_event(&state.pool, &chapter).await
    {
        tracing::error!(error = %error, "failed to publish chapter");
        return internal_error("chapter_unavailable");
    }

    if let Err(error) = persist_character_change_interventions(&state, &chapter, &now).await {
        tracing::error!(error = %error, "failed to persist character change interventions");
        return internal_error("intervention_unavailable");
    }

    for (snapshot_type, content) in [
        ("pre_revise", before.clone()),
        ("post_revise", chapter.content.clone().unwrap_or_default()),
    ] {
        let snapshot = novelforge_store::chapters::ChapterSnapshotRow {
            id: Uuid::now_v7(),
            chapter_id,
            snapshot_type: snapshot_type.to_owned(),
            content,
            created_at: now.clone(),
        };
        if let Err(error) = novelforge_store::chapters::insert_chapter_snapshot_with_event(
            &state.pool,
            novel_id,
            &snapshot,
        )
        .await
        {
            tracing::error!(error = %error, "failed to record chapter snapshot");
            return internal_error("chapter_unavailable");
        }
    }

    (StatusCode::OK, Json(chapter_response(chapter))).into_response()
}

async fn persist_character_change_interventions(
    state: &AppState,
    chapter: &novelforge_engine::series::chapter::Chapter,
    now: &str,
) -> anyhow::Result<()> {
    let Some(content) = chapter.content.as_deref() else {
        return Ok(());
    };
    let existing_characters =
        novelforge_store::characters::list_characters(&state.pool, chapter.novel_id)
            .await?
            .into_iter()
            .map(|character| (character.name.clone(), character))
            .collect::<std::collections::HashMap<_, _>>();

    for candidate in
        novelforge_engine::series::updater::SeriesUpdater::extract_character_update_candidates(
            chapter.index,
            content,
        )
        .into_iter()
        .filter(|candidate| candidate.requires_review)
    {
        let conflicts = character_change_conflicts(
            existing_characters.get(&candidate.name),
            &candidate.relationships,
        );
        let detail = serde_json::json!({
            "name": candidate.name,
            "first_seen_chapter": candidate.first_seen_chapter,
            "traits": candidate.traits,
            "relationships": candidate.relationships.into_iter().map(|relationship| {
                serde_json::json!({
                    "target": relationship.target,
                    "relation": relationship.relation,
                    "evidence": relationship.evidence,
                })
            }).collect::<Vec<_>>(),
            "evidence": candidate.evidence,
            "conflicts": conflicts,
        });
        let row = novelforge_store::interventions::InterventionRow {
            id: Uuid::now_v7(),
            novel_id: chapter.novel_id,
            chapter_id: Some(chapter.id),
            point: "character_change".to_owned(),
            label: "人物变更".to_owned(),
            description: format!("审阅人物库更新建议：{}", detail),
            actions_json: r#"["approve","reject"]"#.to_owned(),
            status: "pending".to_owned(),
            decision: None,
            decision_note: None,
            created_at: now.to_owned(),
            updated_at: now.to_owned(),
            resolved_at: None,
        };
        novelforge_store::interventions::insert_intervention_with_event(&state.pool, &row).await?;
        broadcast_pending_intervention(state, &row);
    }

    Ok(())
}

fn character_change_conflicts(
    existing: Option<&novelforge_store::characters::CharacterRow>,
    candidate_relationships: &[novelforge_engine::series::updater::CharacterRelationshipCandidate],
) -> Vec<String> {
    let Some(existing) = existing else {
        return vec![];
    };

    let mut conflicts = match existing.status.as_str() {
        "dead" => vec![format!(
            "人物已在第 {} 章标记为死亡，新的章节抽取仍包含出场或关系更新",
            existing
                .died_in_chapter
                .map(|chapter| chapter.to_string())
                .unwrap_or_else(|| "未知".to_owned())
        )],
        "dormant" => vec!["人物当前为休眠状态，新的章节抽取仍包含出场或关系更新".to_owned()],
        _ => vec![],
    };

    if let Ok(existing_relationships) =
        serde_json::from_str::<serde_json::Value>(&existing.relationships_json)
    {
        for candidate in candidate_relationships {
            if let Some(existing_relation) =
                relationship_relation_for_target(&existing_relationships, &candidate.target)
            {
                if existing_relation != candidate.relation {
                    conflicts.push(format!(
                        "关系字段冲突：{} 已记录为“{}”，候选为“{}”",
                        candidate.target, existing_relation, candidate.relation
                    ));
                }
            }
        }
    }

    conflicts
}

fn relationship_relation_for_target(
    relationships: &serde_json::Value,
    target: &str,
) -> Option<String> {
    relationships.as_array()?.iter().find_map(|relationship| {
        let record = relationship.as_object()?;
        let relationship_target = record.get("target")?.as_str()?;
        if relationship_target != target {
            return None;
        }

        record
            .get("relation")
            .or_else(|| record.get("type"))
            .and_then(|value| value.as_str())
            .map(str::to_owned)
    })
}

pub async fn list_chapter_snapshots(
    State(state): State<AppState>,
    Path((novel_id, chapter_id)): Path<(String, String)>,
) -> Response {
    let Some((novel_id, chapter_id)) = parse_novel_chapter_ids(&novel_id, &chapter_id) else {
        return bad_request("invalid_chapter_id");
    };
    match novelforge_engine::series::persistence::load_chapter_by_id(
        &state.pool,
        novel_id,
        chapter_id,
    )
    .await
    {
        Ok(Some(_)) => {}
        Ok(None) => return not_found("chapter_not_found"),
        Err(error) => {
            tracing::error!(error = %error, "failed to load chapter for snapshots");
            return internal_error("chapter_unavailable");
        }
    }

    match novelforge_store::chapters::list_chapter_snapshots(&state.pool, chapter_id).await {
        Ok(snapshots) => (
            StatusCode::OK,
            Json(ListChapterSnapshotsResponse {
                snapshots: snapshots
                    .into_iter()
                    .map(|snapshot| ChapterSnapshotResponse {
                        id: snapshot.id.to_string(),
                        chapter_id: snapshot.chapter_id,
                        snapshot_type: snapshot.snapshot_type,
                        content: snapshot.content,
                        created_at: snapshot.created_at,
                    })
                    .collect(),
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to list chapter snapshots");
            internal_error("chapter_unavailable")
        }
    }
}

pub async fn apply_revision_hunk(
    State(state): State<AppState>,
    Path((novel_id, chapter_id)): Path<(String, String)>,
    ExtractJson(request): ExtractJson<ApplyRevisionHunkRequest>,
) -> Response {
    let Some((novel_id, chapter_id)) = parse_novel_chapter_ids(&novel_id, &chapter_id) else {
        return bad_request("invalid_chapter_id");
    };
    if let Err(error) = request.validate() {
        return validation_error(error);
    }

    let mut chapter = match novelforge_engine::series::persistence::load_chapter_by_id(
        &state.pool,
        novel_id,
        chapter_id,
    )
    .await
    {
        Ok(Some(chapter)) => chapter,
        Ok(None) => return not_found("chapter_not_found"),
        Err(error) => {
            tracing::error!(error = %error, "failed to load chapter for revision hunk");
            return internal_error("chapter_unavailable");
        }
    };

    let content = chapter.content.clone().unwrap_or_default();
    let next_content = match request.action.as_str() {
        "accept" => {
            if !content.contains(&request.before) {
                return bad_request("revision_hunk_not_found");
            }
            content.replacen(&request.before, &request.after, 1)
        }
        "revert" => {
            if content.contains(&request.after) {
                content.replacen(&request.after, &request.before, 1)
            } else if content.contains(&request.before) {
                content
            } else {
                return bad_request("revision_hunk_not_found");
            }
        }
        _ => return bad_request("invalid_revision_action"),
    };

    chapter.content = Some(next_content.clone());
    chapter.word_count = next_content.chars().count() as u32;

    if let Err(error) =
        novelforge_engine::series::persistence::save_chapter_with_event(&state.pool, &chapter).await
    {
        tracing::error!(error = %error, "failed to save revision hunk decision");
        return internal_error("chapter_unavailable");
    }

    if let Err(error) = novelforge_store::revision_hunks::record_revision_hunk_applied(
        &state.pool,
        &novelforge_store::revision_hunks::RevisionHunkAppliedRow {
            novel_id,
            chapter_id,
            hunk_id: request.hunk_id.clone(),
            before: request.before.clone(),
            after: request.after.clone(),
            action: request.action.clone(),
            content: next_content.clone(),
            word_count: chapter.word_count,
        },
    )
    .await
    {
        tracing::error!(error = %error, "failed to record revision hunk event");
        return internal_error("chapter_unavailable");
    }
    broadcast_revision_hunk(
        &state,
        chapter_id,
        &request.hunk_id,
        &request.before,
        &request.after,
        "applied",
        Some(&request.action),
    );

    (
        StatusCode::OK,
        Json(ApplyRevisionHunkResponse {
            hunk_id: request.hunk_id,
            action: request.action,
            chapter_id,
            content: next_content,
            word_count: chapter.word_count,
        }),
    )
        .into_response()
}

pub async fn upsert_master_outline(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<UpsertMasterOutlineRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(novel_uuid);
    match save_master_outline(
        &state.pool,
        novel_id,
        request.title,
        request.premise,
        request.ending_anchor,
        request.arcs,
    )
    .await
    {
        Ok(response) => (StatusCode::OK, Json(response)).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to save master outline");
            internal_error("outline_unavailable")
        }
    }
}

pub async fn get_master_outline(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(novel_uuid);

    let outline =
        match novelforge_store::master_outline::load_active_master_outline(&state.pool, novel_id)
            .await
        {
            Ok(Some(outline)) => outline,
            Ok(None) => {
                return match novelforge_store::novels::load_novel(&state.pool, novel_id).await {
                    Ok(Some(_)) => (
                        StatusCode::OK,
                        Json(MasterOutlineResponse {
                            outline_id: String::new(),
                            novel_id,
                            title: String::new(),
                            premise: String::new(),
                            ending_anchor: String::new(),
                            version: 0,
                            arcs: Vec::new(),
                        }),
                    )
                        .into_response(),
                    Ok(None) => not_found("novel_not_found"),
                    Err(error) => {
                        tracing::error!(error = %error, "failed to load novel for empty outline");
                        internal_error("outline_unavailable")
                    }
                };
            }
            Err(error) => {
                tracing::error!(error = %error, "failed to load outline");
                return internal_error("outline_unavailable");
            }
        };

    let arcs = match load_arc_dtos(&state.pool, outline.id).await {
        Ok(arcs) => arcs,
        Err(error) => {
            tracing::error!(error = %error, "failed to load outline arcs");
            return internal_error("outline_unavailable");
        }
    };

    (StatusCode::OK, Json(master_outline_response(outline, arcs))).into_response()
}

pub async fn list_master_outline_snapshots(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(novel_uuid);

    let outline =
        match novelforge_store::master_outline::load_active_master_outline(&state.pool, novel_id)
            .await
        {
            Ok(Some(outline)) => outline,
            Ok(None) => return not_found("outline_not_found"),
            Err(error) => {
                tracing::error!(error = %error, "failed to load outline for snapshots");
                return internal_error("outline_unavailable");
            }
        };

    match novelforge_store::master_outline::list_master_outline_snapshots(&state.pool, outline.id)
        .await
    {
        Ok(snapshots) => (
            StatusCode::OK,
            Json(ListMasterOutlineSnapshotsResponse {
                snapshots: snapshots
                    .into_iter()
                    .map(master_outline_snapshot_response)
                    .collect(),
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to list outline snapshots");
            internal_error("outline_unavailable")
        }
    }
}

pub async fn restore_master_outline_snapshot(
    State(state): State<AppState>,
    Path((novel_id, snapshot_id)): Path<(String, String)>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let Ok(snapshot_id) = Uuid::parse_str(&snapshot_id) else {
        return bad_request("invalid_snapshot_id");
    };
    let novel_id = NovelId(novel_uuid);

    let snapshot = match novelforge_store::master_outline::load_master_outline_snapshot(
        &state.pool,
        snapshot_id,
    )
    .await
    {
        Ok(Some(snapshot)) => snapshot,
        Ok(None) => return not_found("outline_snapshot_not_found"),
        Err(error) => {
            tracing::error!(error = %error, "failed to load outline snapshot");
            return internal_error("outline_unavailable");
        }
    };
    let request = match master_outline_request_from_snapshot_json(&snapshot.outline_json) {
        Ok(request) => request,
        Err(error) => {
            tracing::error!(error = %error, snapshot_id = %snapshot.id, "failed to parse outline snapshot");
            return internal_error("outline_unavailable");
        }
    };

    match restore_master_outline_from_snapshot(&state.pool, novel_id, request).await {
        Ok(response) => (StatusCode::OK, Json(response)).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to restore outline snapshot");
            internal_error("outline_unavailable")
        }
    }
}

pub async fn merge_master_outline_branch(
    State(state): State<AppState>,
    Path((novel_id, branch_id)): Path<(String, String)>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let Ok(branch_id) = Uuid::parse_str(&branch_id) else {
        return bad_request("invalid_branch_id");
    };
    let novel_id = NovelId(novel_uuid);

    match novelforge_store::master_outline::merge_master_outline_branch_with_event(
        &state.pool,
        novel_id,
        branch_id,
    )
    .await
    {
        Ok(row) => (StatusCode::OK, Json(master_outline_branch_response(row))).into_response(),
        Err(error) => {
            tracing::error!(error = %error, branch_id = %branch_id, "failed to merge outline branch");
            internal_error("outline_branch_unavailable")
        }
    }
}

pub async fn merge_master_outline_branch_selected(
    State(state): State<AppState>,
    Path((novel_id, branch_id)): Path<(String, String)>,
    ExtractJson(request): ExtractJson<MergeMasterOutlineBranchRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let Ok(branch_id) = Uuid::parse_str(&branch_id) else {
        return bad_request("invalid_branch_id");
    };
    let novel_id = NovelId(novel_uuid);
    let selections = request
        .selections
        .into_iter()
        .map(
            |selection| novelforge_store::master_outline::BranchMergeSelection {
                kind: selection.kind,
                label: selection.label,
                decision: match selection.decision {
                    MasterOutlineBranchMergeDecision::UseBranch => {
                        novelforge_store::master_outline::BranchMergeDecision::UseBranch
                    }
                    MasterOutlineBranchMergeDecision::KeepMain => {
                        novelforge_store::master_outline::BranchMergeDecision::KeepMain
                    }
                },
            },
        )
        .collect::<Vec<_>>();

    match novelforge_store::master_outline::merge_master_outline_branch_with_selection_with_event(
        &state.pool,
        novel_id,
        branch_id,
        &selections,
    )
    .await
    {
        Ok(row) => (StatusCode::OK, Json(master_outline_branch_response(row))).into_response(),
        Err(error) => {
            tracing::error!(error = %error, branch_id = %branch_id, "failed to merge selected outline branch");
            internal_error("outline_branch_unavailable")
        }
    }
}

pub async fn list_master_outline_branches(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(novel_uuid);

    let outline =
        match novelforge_store::master_outline::load_active_master_outline(&state.pool, novel_id)
            .await
        {
            Ok(Some(outline)) => outline,
            Ok(None) => return not_found("outline_not_found"),
            Err(error) => {
                tracing::error!(error = %error, "failed to load outline for branch list");
                return internal_error("outline_unavailable");
            }
        };

    let branches = match novelforge_store::master_outline::list_master_outline_branches(
        &state.pool,
        outline.id,
    )
    .await
    {
        Ok(branches) => branches,
        Err(error) => {
            tracing::error!(error = %error, outline_id = %outline.id, "failed to list outline branches");
            return internal_error("outline_branch_unavailable");
        }
    };

    let parent_arcs = match novelforge_store::master_outline::list_arcs(&state.pool, outline.id)
        .await
    {
        Ok(arcs) => arcs,
        Err(error) => {
            tracing::error!(error = %error, outline_id = %outline.id, "failed to load parent outline arcs");
            return internal_error("outline_unavailable");
        }
    };

    let mut responses = Vec::with_capacity(branches.len());
    for branch in branches {
        match master_outline_branch_response_with_summary(
            &state.pool,
            novel_id,
            &outline,
            &parent_arcs,
            branch,
        )
        .await
        {
            Ok(response) => responses.push(response),
            Err(error) => {
                tracing::error!(error = %error, "failed to summarize outline branch");
                return internal_error("outline_branch_unavailable");
            }
        }
    }

    (
        StatusCode::OK,
        Json(ListMasterOutlineBranchesResponse {
            branches: responses,
        }),
    )
        .into_response()
}

pub async fn create_master_outline_branch(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<CreateMasterOutlineBranchRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    if let Err(error) = request.validate() {
        return validation_error(error);
    }
    let novel_id = NovelId(novel_uuid);

    match fork_active_master_outline_branch(&state.pool, novel_id, request.label.trim()).await {
        Ok(row) => (
            StatusCode::CREATED,
            Json(master_outline_branch_response(row)),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to create outline branch");
            internal_error("outline_branch_unavailable")
        }
    }
}

pub async fn abandon_master_outline_branch(
    State(state): State<AppState>,
    Path((novel_id, branch_id)): Path<(String, String)>,
) -> Response {
    update_master_outline_branch_status(state, novel_id, branch_id, "Abandoned").await
}

async fn update_master_outline_branch_status(
    state: AppState,
    novel_id: String,
    branch_id: String,
    status: &str,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let Ok(branch_id) = Uuid::parse_str(&branch_id) else {
        return bad_request("invalid_branch_id");
    };
    let novel_id = NovelId(novel_uuid);
    let merged_from_branch_id = (status == "Merged").then_some(branch_id);

    match novelforge_store::master_outline::update_master_outline_branch_status_with_event(
        &state.pool,
        novel_id,
        branch_id,
        status,
        merged_from_branch_id,
    )
    .await
    {
        Ok(row) => (StatusCode::OK, Json(master_outline_branch_response(row))).into_response(),
        Err(error) => {
            tracing::error!(error = %error, branch_id = %branch_id, "failed to update outline branch");
            internal_error("outline_branch_unavailable")
        }
    }
}

async fn fork_active_master_outline_branch(
    pool: &SqlitePool,
    novel_id: NovelId,
    label: &str,
) -> anyhow::Result<novelforge_store::master_outline::MasterOutlineBranchRow> {
    let parent = novelforge_store::master_outline::load_active_master_outline(pool, novel_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("active master outline not found"))?;
    let now = now_rfc3339();
    let branch = novelforge_store::master_outline::MasterOutlineBranchRow {
        id: Uuid::now_v7(),
        parent_outline_id: parent.id,
        label: label.to_owned(),
        status: "Active".to_owned(),
        merged_from_branch_id: None,
        created_at: now.clone(),
    };
    novelforge_store::master_outline::insert_master_outline_branch_with_event(
        pool, novel_id, &branch,
    )
    .await?;

    let branch_outline = novelforge_store::master_outline::MasterOutlineRow {
        id: Uuid::now_v7(),
        novel_id,
        branch_id: Some(branch.id),
        version: parent.version + 1,
        title: parent.title,
        premise: parent.premise,
        ending_anchor: parent.ending_anchor,
        status: "Draft".to_owned(),
        created_at: now.clone(),
        updated_at: now.clone(),
    };
    novelforge_store::master_outline::insert_master_outline(pool, &branch_outline).await?;

    let parent_arcs = novelforge_store::master_outline::list_arcs(pool, parent.id).await?;
    let mut copied_tree = Vec::with_capacity(parent_arcs.len());
    for arc in parent_arcs {
        let copied_arc = novelforge_store::master_outline::ArcRow {
            id: Uuid::now_v7(),
            outline_id: branch_outline.id,
            arc_index: arc.arc_index,
            title: arc.title,
            summary: arc.summary,
            chapter_range_start: arc.chapter_range_start,
            chapter_range_end: arc.chapter_range_end,
            status: arc.status,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        novelforge_store::master_outline::insert_arc(pool, &copied_arc).await?;
        let parent_beats =
            novelforge_store::master_outline::list_master_beats(pool, arc.id).await?;
        let mut copied_beats = Vec::with_capacity(parent_beats.len());
        for beat in parent_beats {
            let copied_beat = novelforge_store::master_outline::MasterBeatRow {
                id: Uuid::now_v7(),
                arc_id: copied_arc.id,
                beat_type: beat.beat_type,
                chapter_slot: beat.chapter_slot,
                anchored: beat.anchored,
                intensity: beat.intensity,
                summary: beat.summary,
                constraints_json: beat.constraints_json,
                foreshadowing_json: beat.foreshadowing_json,
                character_refs_json: beat.character_refs_json,
                plotlines_json: beat.plotlines_json,
                dependencies_json: beat.dependencies_json,
                sort_order: beat.sort_order,
                created_at: now.clone(),
                updated_at: now.clone(),
            };
            novelforge_store::master_outline::insert_master_beat(pool, &copied_beat).await?;
            copied_beats.push(copied_beat);
        }
        copied_tree.push((copied_arc, copied_beats));
    }
    novelforge_store::master_outline::record_master_outline_tree_event(
        pool,
        &branch_outline,
        &copied_tree,
    )
    .await?;

    Ok(branch)
}

pub async fn upsert_world_bible(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<UpsertWorldBibleRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(novel_uuid);
    let next_version =
        match novelforge_store::world_bible::load_world_bible(&state.pool, novel_id).await {
            Ok(Some(existing)) => existing.version.saturating_add(1),
            Ok(None) => 1,
            Err(error) => {
                tracing::error!(error = %error, "failed to load world bible version");
                return internal_error("world_bible_unavailable");
            }
        };
    let row = match world_bible_row_from_request(novel_id, request, next_version) {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, "failed to serialize world bible");
            return internal_error("world_bible_unavailable");
        }
    };

    match novelforge_store::world_bible::upsert_world_bible_with_event(&state.pool, &row).await {
        Ok(()) => {
            if let Err(error) = auto_bind_world_rules_to_outline(&state.pool, novel_id, &row).await
            {
                tracing::error!(error = %error, "failed to auto bind world rules to outline");
                return internal_error("world_bible_unavailable");
            }
            (StatusCode::OK, Json(world_bible_response(row))).into_response()
        }
        Err(error) => {
            tracing::error!(error = %error, "failed to save world bible");
            internal_error("world_bible_unavailable")
        }
    }
}

pub async fn get_world_bible(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(novel_uuid);
    match novelforge_store::world_bible::load_world_bible(&state.pool, novel_id).await {
        Ok(Some(row)) => (StatusCode::OK, Json(world_bible_response(row))).into_response(),
        Ok(None) => match novelforge_store::novels::load_novel(&state.pool, novel_id).await {
            Ok(Some(_)) => (
                StatusCode::OK,
                Json(WorldBibleResponse {
                    novel_id,
                    settings: Vec::new(),
                    rules: Vec::new(),
                    locations: Vec::new(),
                    timeline: Vec::new(),
                    version: 0,
                }),
            )
                .into_response(),
            Ok(None) => not_found("novel_not_found"),
            Err(error) => {
                tracing::error!(error = %error, "failed to load novel for empty world bible");
                internal_error("world_bible_unavailable")
            }
        },
        Err(error) => {
            tracing::error!(error = %error, "failed to load world bible");
            internal_error("world_bible_unavailable")
        }
    }
}

pub async fn create_character(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<CreateCharacterRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let row = match character_row_from_request(NovelId(novel_uuid), request) {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, "failed to serialize character");
            return internal_error("character_unavailable");
        }
    };

    match novelforge_store::characters::upsert_character_with_event(&state.pool, &row).await {
        Ok(()) => (StatusCode::CREATED, Json(character_response(row))).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to save character");
            internal_error("character_unavailable")
        }
    }
}

pub async fn list_characters(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    match novelforge_store::characters::list_characters(&state.pool, NovelId(novel_uuid)).await {
        Ok(characters) => (
            StatusCode::OK,
            Json(ListCharactersResponse {
                characters: characters.into_iter().map(character_response).collect(),
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to list characters");
            internal_error("character_unavailable")
        }
    }
}

pub async fn complete_guided_setup(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<GuidedSetupRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(novel_uuid);

    let outline = match save_master_outline(
        &state.pool,
        novel_id,
        "默认总纲".to_owned(),
        request.premise,
        request.ending_anchor,
        request.arcs,
    )
    .await
    {
        Ok(outline) => outline,
        Err(error) => {
            tracing::error!(error = %error, "guided setup outline save failed");
            return internal_error("guided_setup_unavailable");
        }
    };
    let world_row = match world_bible_row_from_request(novel_id, request.world_bible, 1) {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, "guided setup world serialization failed");
            return internal_error("guided_setup_unavailable");
        }
    };
    if let Err(error) =
        novelforge_store::world_bible::upsert_world_bible_with_event(&state.pool, &world_row).await
    {
        tracing::error!(error = %error, "guided setup world save failed");
        return internal_error("guided_setup_unavailable");
    }

    let mut characters = Vec::with_capacity(request.characters.len());
    for character in request.characters {
        let row = match character_row_from_request(novel_id, character) {
            Ok(row) => row,
            Err(error) => {
                tracing::error!(error = %error, "guided setup character serialization failed");
                return internal_error("guided_setup_unavailable");
            }
        };
        if let Err(error) =
            novelforge_store::characters::upsert_character_with_event(&state.pool, &row).await
        {
            tracing::error!(error = %error, "guided setup character save failed");
            return internal_error("guided_setup_unavailable");
        }
        characters.push(character_response(row));
    }

    (
        StatusCode::CREATED,
        Json(GuidedSetupResponse {
            outline,
            world_bible: world_bible_response(world_row),
            characters,
            initial_cross_validation: match initial_cross_validation_report(&state.pool, novel_id)
                .await
            {
                Ok(report) => report,
                Err(error) => {
                    tracing::error!(error = %error, "guided setup initial cross validation failed");
                    CrossEntityValidationReport {
                        finding_count: 0,
                        findings: Vec::new(),
                    }
                }
            },
        }),
    )
        .into_response()
}

pub async fn defer_guided_setup_cross_validation(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<DeferGuidedSetupCrossValidationRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(novel_uuid);
    let actions = vec!["modify".to_owned(), "ignore".to_owned()];
    let actions_json = match serde_json::to_string(&actions) {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "failed to serialize guided setup intervention actions");
            return internal_error("intervention_unavailable");
        }
    };
    let now = now_rfc3339();
    let row = novelforge_store::interventions::InterventionRow {
        id: Uuid::now_v7(),
        novel_id,
        chapter_id: None,
        point: "cross_entity_validation".to_owned(),
        label: "初始交叉校验".to_owned(),
        description: format!(
            "{}：{}（{}）",
            request.category, request.message, request.severity
        ),
        actions_json,
        status: "pending".to_owned(),
        decision: None,
        decision_note: None,
        created_at: now.clone(),
        updated_at: now,
        resolved_at: None,
    };

    if let Err(error) =
        novelforge_store::interventions::insert_intervention_with_event(&state.pool, &row).await
    {
        tracing::error!(error = %error, "failed to persist guided setup cross validation intervention");
        return internal_error("intervention_unavailable");
    }
    broadcast_pending_intervention(&state, &row);

    match intervention_response(row) {
        Ok(response) => (StatusCode::CREATED, Json(response)).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to map guided setup cross validation intervention");
            internal_error("intervention_unavailable")
        }
    }
}

pub async fn get_guided_setup_draft(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(novel_uuid);

    match novelforge_store::guided_setup::load_guided_setup_draft(&state.pool, novel_id).await {
        Ok(Some(row)) => match guided_setup_draft_response(row) {
            Ok(response) => (StatusCode::OK, Json(response)).into_response(),
            Err(error) => {
                tracing::error!(error = %error, "failed to map guided setup draft");
                internal_error("guided_setup_draft_unavailable")
            }
        },
        Ok(None) => (
            StatusCode::OK,
            Json(GuidedSetupDraftResponse {
                current_step: None,
                draft: serde_json::json!({}),
                updated_at: String::new(),
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to load guided setup draft");
            internal_error("guided_setup_draft_unavailable")
        }
    }
}

pub async fn upsert_guided_setup_draft(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<GuidedSetupDraftRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(novel_uuid);
    let draft_json = match serde_json::to_string(&request.draft) {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "failed to serialize guided setup draft");
            return internal_error("guided_setup_draft_unavailable");
        }
    };
    let row = novelforge_store::guided_setup::GuidedSetupDraftRow {
        novel_id,
        current_step: request.current_step,
        draft_json,
        updated_at: now_rfc3339(),
    };

    if let Err(error) =
        novelforge_store::guided_setup::upsert_guided_setup_draft_with_event(&state.pool, &row)
            .await
    {
        tracing::error!(error = %error, "failed to save guided setup draft");
        return internal_error("guided_setup_draft_unavailable");
    }

    match guided_setup_draft_response(row) {
        Ok(response) => (StatusCode::OK, Json(response)).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to map saved guided setup draft");
            internal_error("guided_setup_draft_unavailable")
        }
    }
}

fn guided_setup_draft_response(
    row: novelforge_store::guided_setup::GuidedSetupDraftRow,
) -> serde_json::Result<GuidedSetupDraftResponse> {
    Ok(GuidedSetupDraftResponse {
        current_step: row.current_step,
        draft: serde_json::from_str(&row.draft_json)?,
        updated_at: row.updated_at,
    })
}

pub async fn produce_next_chapter_plan(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<ProduceNextChapterRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(novel_uuid);
    let outline =
        match novelforge_store::master_outline::load_active_master_outline(&state.pool, novel_id)
            .await
        {
            Ok(outline) => {
                outline.map(
                    |row| novelforge_engine::series::master_outline::MasterOutline {
                        id: row.id,
                        novel_id: row.novel_id,
                        branch_id: row.branch_id,
                        version: row.version,
                        title: row.title,
                        premise: row.premise,
                        ending_anchor: row.ending_anchor,
                        arcs: vec![],
                    },
                )
            }
            Err(error) => {
                tracing::error!(error = %error, "failed to load outline for next chapter plan");
                return internal_error("chapter_plan_unavailable");
            }
        };
    let plan = novelforge_engine::series::controller::SeriesController::produce_next_chapter_plan(
        outline.as_ref(),
        request.human_intervention_required,
        request
            .intervention_point
            .as_deref()
            .and_then(intervention_point_from_str),
    );
    let mut plan = plan;
    if !request.human_intervention_required {
        match cross_entity_preflight_intervention(&state.pool, novel_id).await {
            Ok(Some(intervention)) => {
                plan.stages =
                    vec![novelforge_engine::series::controller::ProductionStage::PausedForHuman];
                plan.history = vec![novelforge_engine::series::controller::StageHistoryEntry {
                    stage: novelforge_engine::series::controller::ProductionStage::PausedForHuman,
                    status: "waiting".to_owned(),
                }];
                plan.pending_intervention = Some(intervention);
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(error = %error, "failed to run cross entity preflight");
                return internal_error("chapter_plan_unavailable");
            }
        }
    }
    let pending_intervention = if let Some(intervention) = plan.pending_intervention {
        let actions: Vec<String> = intervention
            .actions
            .into_iter()
            .map(|action| intervention_action_str(action).to_owned())
            .collect();
        let intervention_id = Uuid::now_v7();
        let now = now_rfc3339();
        let intervention_row = novelforge_store::interventions::InterventionRow {
            id: intervention_id,
            novel_id,
            chapter_id: None,
            point: intervention_point_str(intervention.point).to_owned(),
            label: intervention.label.clone(),
            description: intervention.description.clone(),
            actions_json: match serde_json::to_string(&actions) {
                Ok(value) => value,
                Err(error) => {
                    tracing::error!(error = %error, "failed to serialize intervention actions");
                    return internal_error("intervention_unavailable");
                }
            },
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
            tracing::error!(error = %error, "failed to persist pending intervention");
            return internal_error("intervention_unavailable");
        }
        broadcast_pending_intervention(&state, &intervention_row);

        Some(PendingInterventionDto {
            id: Some(intervention_id.to_string()),
            point: intervention_point_str(intervention.point).to_owned(),
            label: intervention.label,
            description: intervention.description,
            actions,
        })
    } else {
        None
    };

    (
        StatusCode::OK,
        Json(ProduceNextChapterResponse {
            mode: production_mode_str(plan.mode).to_owned(),
            stages: plan
                .stages
                .into_iter()
                .map(|stage| production_stage_str(stage).to_owned())
                .collect(),
            history: plan
                .history
                .into_iter()
                .map(|entry| StageHistoryDto {
                    stage: production_stage_str(entry.stage).to_owned(),
                    status: entry.status,
                })
                .collect(),
            pending_intervention,
        }),
    )
        .into_response()
}

async fn cross_entity_preflight_intervention(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> anyhow::Result<Option<novelforge_engine::series::controller::PendingIntervention>> {
    let report = initial_cross_validation_report(pool, novel_id).await?;
    let fatal_messages: Vec<String> = report
        .findings
        .into_iter()
        .filter(|finding| finding.severity == "fatal")
        .map(|finding| finding.message)
        .collect();

    if fatal_messages.is_empty() {
        return Ok(None);
    }

    let mut intervention =
        novelforge_engine::series::controller::SeriesController::pending_intervention(
            novelforge_engine::series::controller::InterventionPoint::OutlineExpansion,
        );
    intervention.description = format!(
        "规划检查发现 {} 个致命跨实体矛盾：{}",
        fatal_messages.len(),
        fatal_messages.join("；")
    );
    Ok(Some(intervention))
}

async fn initial_cross_validation_report(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> anyhow::Result<CrossEntityValidationReport> {
    let Some(outline) =
        novelforge_store::master_outline::load_active_master_outline(pool, novel_id).await?
    else {
        return Ok(CrossEntityValidationReport {
            finding_count: 0,
            findings: Vec::new(),
        });
    };
    if outline.ending_anchor.trim().is_empty() {
        return Ok(CrossEntityValidationReport {
            finding_count: 0,
            findings: Vec::new(),
        });
    }

    let characters = novelforge_store::characters::list_characters(pool, novel_id).await?;
    let mut findings = Vec::new();
    for arc in novelforge_store::master_outline::list_arcs(pool, outline.id).await? {
        for beat_row in novelforge_store::master_outline::list_master_beats(pool, arc.id).await? {
            let beat = master_beat_from_row(&beat_row, &characters)?;
            findings.extend(
                validate_cross_entity(&beat, "", &[])
                    .into_iter()
                    .map(|finding| CrossEntityFindingDto {
                        severity: match finding.severity {
                            ValidationSeverity::Fatal => "fatal".to_owned(),
                            ValidationSeverity::Warning => "warning".to_owned(),
                        },
                        category: finding.category,
                        message: finding.message,
                    }),
            );
        }
    }

    Ok(CrossEntityValidationReport {
        finding_count: findings.len(),
        findings,
    })
}

fn master_beat_from_row(
    row: &novelforge_store::master_outline::MasterBeatRow,
    characters: &[novelforge_store::characters::CharacterRow],
) -> anyhow::Result<MasterBeat> {
    Ok(MasterBeat {
        id: row.id,
        arc_id: row.arc_id,
        beat_type: beat_type_from_str(&row.beat_type),
        chapter_slot: row.chapter_slot,
        anchored: row.anchored,
        intensity: row.intensity as f32,
        summary: row.summary.clone(),
        constraints: enrich_constraints_with_character_state(
            serde_json::from_str(&row.constraints_json)?,
            characters,
        ),
        foreshadowing: serde_json::from_str(&row.foreshadowing_json).unwrap_or_default(),
        character_refs: serde_json::from_str(&row.character_refs_json).unwrap_or_default(),
        plotlines_advanced: serde_json::from_str(&row.plotlines_json).unwrap_or_default(),
        dependencies: serde_json::from_str(&row.dependencies_json).unwrap_or_default(),
        sort_order: row.sort_order,
    })
}

fn beat_type_from_str(value: &str) -> BeatType {
    match value {
        "Confrontation" => BeatType::Confrontation,
        "Climax" => BeatType::Climax,
        "Resolution" => BeatType::Resolution,
        "Twist" => BeatType::Twist,
        "Transition" => BeatType::Transition,
        _ => BeatType::Setup,
    }
}

fn enrich_constraints_with_character_state(
    constraints: Vec<Constraint>,
    characters: &[novelforge_store::characters::CharacterRow],
) -> Vec<Constraint> {
    constraints
        .into_iter()
        .map(|mut constraint| {
            if let Some(required) = constraint
                .params
                .get_mut("requires_characters")
                .and_then(|value| value.as_array_mut())
            {
                for requirement in required {
                    enrich_character_requirement(requirement, characters);
                }
            }
            constraint
        })
        .collect()
}

fn enrich_character_requirement(
    requirement: &mut serde_json::Value,
    characters: &[novelforge_store::characters::CharacterRow],
) {
    let Some(character_id) = requirement
        .get("character_id")
        .and_then(|value| value.as_str())
        .and_then(|value| uuid::Uuid::parse_str(value).ok())
    else {
        return;
    };
    let Some(character) = characters
        .iter()
        .find(|character| character.id == character_id)
    else {
        return;
    };
    if let Some(object) = requirement.as_object_mut() {
        object.insert(
            "name".to_owned(),
            serde_json::Value::String(character.name.clone()),
        );
        object.insert(
            "status".to_owned(),
            serde_json::Value::String(character.status.clone()),
        );
        if let Some(chapter) = character.died_in_chapter {
            object.insert(
                "died_in_chapter".to_owned(),
                serde_json::Value::Number(serde_json::Number::from(chapter)),
            );
        }
    }
}

fn broadcast_pending_intervention(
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

fn broadcast_revision_hunk(
    state: &AppState,
    chapter_id: ChapterId,
    hunk_id: &str,
    before: &str,
    after: &str,
    status: &str,
    action: Option<&str>,
) {
    let _ = state.intervention_events.send(V2WsFrame::RevisionHunk {
        chapter_id,
        hunk_id: hunk_id.to_owned(),
        before: before.to_owned(),
        after: after.to_owned(),
        status: status.to_owned(),
        action: action.map(str::to_owned),
    });
}

#[cfg(test)]
mod intervention_notification_tests {
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };

    use tokio::sync::broadcast;

    use super::*;
    use crate::app::JobWsTicket;

    #[tokio::test]
    async fn pending_intervention_notification_is_broadcast() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let (sender, mut receiver) = broadcast::channel(8);
        let state = AppState {
            pool,
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::<String, JobWsTicket>::new())),
            intervention_events: sender,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
        };
        let row = novelforge_store::interventions::InterventionRow {
            id: Uuid::now_v7(),
            novel_id: NovelId::new(),
            chapter_id: None,
            point: "pacing_allocation".to_owned(),
            label: "节奏分配".to_owned(),
            description: "审阅本章节奏。".to_owned(),
            actions_json: r#"["approve"]"#.to_owned(),
            status: "pending".to_owned(),
            decision: None,
            decision_note: None,
            created_at: "2026-07-01T12:00:00Z".to_owned(),
            updated_at: "2026-07-01T12:00:00Z".to_owned(),
            resolved_at: None,
        };

        broadcast_pending_intervention(&state, &row);

        assert_eq!(
            receiver.recv().await.unwrap(),
            V2WsFrame::InterventionCreated {
                intervention_id: row.id.to_string(),
                novel_id: row.novel_id.0.to_string(),
                chapter_id: None,
                point: "pacing_allocation".to_owned(),
                label: "节奏分配".to_owned(),
                status: "pending".to_owned(),
            }
        );
    }

    #[tokio::test]
    async fn next_chapter_plan_broadcasts_created_intervention() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let (sender, mut receiver) = broadcast::channel(8);
        let state = AppState {
            pool,
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::<String, JobWsTicket>::new())),
            intervention_events: sender,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
        };
        let novel_id = NovelId::new();

        let response = produce_next_chapter_plan(
            State(state),
            Path(novel_id.0.to_string()),
            ExtractJson(ProduceNextChapterRequest {
                human_intervention_required: true,
                intervention_point: Some("pacing_allocation".to_owned()),
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);

        let frame = tokio::time::timeout(std::time::Duration::from_millis(100), receiver.recv())
            .await
            .expect("intervention notification should be broadcast")
            .expect("broadcast frame should be readable");

        assert!(matches!(
            frame,
            V2WsFrame::InterventionCreated {
                novel_id: broadcast_novel_id,
                point,
                label,
                status,
                ..
            } if broadcast_novel_id == novel_id.0.to_string()
                && point == "pacing_allocation"
                && label == "节奏分配"
                && status == "pending"
        ));
    }

    #[tokio::test]
    async fn guided_setup_cross_validation_deferral_is_broadcast() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let (sender, mut receiver) = broadcast::channel(8);
        let state = AppState {
            pool,
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::<String, JobWsTicket>::new())),
            intervention_events: sender,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
        };
        let novel_id = NovelId::new();

        let response = defer_guided_setup_cross_validation(
            State(state),
            Path(novel_id.0.to_string()),
            ExtractJson(DeferGuidedSetupCrossValidationRequest {
                severity: "fatal".to_owned(),
                category: "BeatMissed".to_owned(),
                message: "缺少必须发生事件：护法者见证传承".to_owned(),
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);

        let frame = tokio::time::timeout(std::time::Duration::from_millis(100), receiver.recv())
            .await
            .expect("guided setup intervention notification should be broadcast")
            .expect("broadcast frame should be readable");

        assert!(matches!(
            frame,
            V2WsFrame::InterventionCreated {
                novel_id: broadcast_novel_id,
                point,
                label,
                status,
                ..
            } if broadcast_novel_id == novel_id.0.to_string()
                && point == "cross_entity_validation"
                && label == "初始交叉校验"
                && status == "pending"
        ));
    }

    #[tokio::test]
    async fn character_change_interventions_are_broadcast() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let (sender, mut receiver) = broadcast::channel(8);
        let state = AppState {
            pool,
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::<String, JobWsTicket>::new())),
            intervention_events: sender,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
        };
        let novel_id = NovelId::new();
        let chapter = novelforge_engine::series::chapter::Chapter {
            id: ChapterId::new(),
            novel_id,
            index: 1,
            title: "第一章".to_owned(),
            draft: None,
            content: Some("林越沉默地望向苏瑶。苏瑶冷静地说：必须去雷劫峰。".to_owned()),
            annotations: vec![],
            word_count: 0,
            length_target_min: None,
            length_target_max: None,
            body: None,
            final_verdict: None,
            status: novelforge_engine::series::chapter::ChapterStatus::Published,
            published_at: None,
        };

        persist_character_change_interventions(&state, &chapter, "2026-07-01T12:00:00Z")
            .await
            .unwrap();

        let frame = receiver.recv().await.unwrap();
        assert!(matches!(
            frame,
            V2WsFrame::InterventionCreated {
                novel_id: broadcast_novel_id,
                chapter_id: Some(broadcast_chapter_id),
                point,
                label,
                status,
                ..
            } if broadcast_novel_id == novel_id.0.to_string()
                && broadcast_chapter_id == chapter.id.0.to_string()
                && point == "character_change"
                && label == "人物变更"
                && status == "pending"
        ));
    }

    #[tokio::test]
    async fn revision_arbitration_intervention_is_broadcast() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let (sender, mut receiver) = broadcast::channel(8);
        let state = AppState {
            pool,
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::<String, JobWsTicket>::new())),
            intervention_events: sender,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
        };
        let novel_id = NovelId::new();
        let chapter_id = ChapterId::new();
        let job_id = JobId::new();
        novelforge_store::chapters::upsert_chapter(
            &state.pool,
            &novelforge_store::chapters::ChapterRow {
                chapter_id,
                novel_id,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "published".to_owned(),
                plan_json: None,
                body_json: None,
                final_verdict: None,
                draft: None,
                content: Some("夜色如墨，林越盘膝坐于山巅。".to_owned()),
                annotations_json: "[]".to_owned(),
                word_count: 16,
                length_target_min: None,
                length_target_max: None,
                published_at: Some("2026-07-01T12:00:00Z".to_owned()),
            },
        )
        .await
        .unwrap();
        novelforge_store::revision_requests::insert_revision_request_with_event(
            &state.pool,
            novel_id,
            &novelforge_store::revision_requests::RevisionRequestRow {
                id: Uuid::now_v7(),
                job_id,
                chapter_id,
                status: "queued".to_owned(),
                decision: "queue".to_owned(),
                revision_hunk_id: None,
                instruction: "这段改得更克制".to_owned(),
                quote_text: "夜色如墨".to_owned(),
                quote_start_char: 0,
                quote_end_char: 4,
                created_at: "2026-07-01T12:00:00Z".to_owned(),
                updated_at: "2026-07-01T12:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let pool = state.pool.clone();
        let response = create_revision_repair_job(State(state), Path(job_id.0.to_string())).await;
        assert_eq!(response.status(), StatusCode::CREATED);

        let frame = receiver.recv().await.unwrap();
        assert!(matches!(
            frame,
            V2WsFrame::InterventionCreated {
                novel_id: broadcast_novel_id,
                chapter_id: Some(broadcast_chapter_id),
                point,
                label,
                status,
                ..
            } if broadcast_novel_id == novel_id.0.to_string()
                && broadcast_chapter_id == chapter_id.0.to_string()
                && point == "revision_arbitration"
                && label == "返修裁定"
                && status == "pending"
        ));
        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::RevisionRequestUpserted
                && event.payload_json["status"] == "processing"
        }));
    }

    #[tokio::test]
    async fn revision_hunk_notification_is_broadcast() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let (sender, mut receiver) = broadcast::channel(8);
        let state = AppState {
            pool,
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::<String, JobWsTicket>::new())),
            intervention_events: sender,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
        };
        let chapter_id = ChapterId::new();

        broadcast_revision_hunk(
            &state,
            chapter_id,
            "hunk-1",
            "自己还有退路",
            "自己已经没有退路",
            "applied",
            Some("accept"),
        );

        assert_eq!(
            receiver.recv().await.unwrap(),
            V2WsFrame::RevisionHunk {
                chapter_id,
                hunk_id: "hunk-1".to_owned(),
                before: "自己还有退路".to_owned(),
                after: "自己已经没有退路".to_owned(),
                status: "applied".to_owned(),
                action: Some("accept".to_owned()),
            }
        );
    }
}

pub async fn resolve_intervention(
    State(state): State<AppState>,
    Path((novel_id, intervention_id)): Path<(String, String)>,
    ExtractJson(request): ExtractJson<ResolveInterventionRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(novel_uuid);
    if let Some(deviation_id) = intervention_id.strip_prefix("deviation:") {
        return resolve_deviation_intervention(state, novel_id, deviation_id, request).await;
    }
    let Ok(intervention_id) = Uuid::parse_str(&intervention_id) else {
        return bad_request("invalid_intervention_id");
    };
    if !is_valid_intervention_decision(&request.decision) {
        return bad_request("invalid_intervention_decision");
    }

    let interventions =
        match novelforge_store::interventions::list_interventions_for_novel(&state.pool, novel_id)
            .await
        {
            Ok(interventions) => interventions,
            Err(error) => {
                tracing::error!(error = %error, "failed to load interventions for resolve");
                return internal_error("intervention_unavailable");
            }
        };
    let Some(intervention) = interventions.iter().find(|intervention| {
        intervention.id == intervention_id && intervention.status == "pending"
    }) else {
        return bad_request("intervention_not_found");
    };

    if intervention.point == "character_change" && request.decision == "approve" {
        let merge_selection =
            CharacterChangeMergeSelection::from_note(request.decision_note.as_deref());
        if let Err(error) = apply_character_change_intervention(
            &state.pool,
            novel_id,
            intervention,
            merge_selection,
        )
        .await
        {
            tracing::error!(error = %error, "failed to apply character change intervention");
            return internal_error("character_change_apply_failed");
        }
    }

    if intervention.point == "outline_rollback" && request.decision == "restore_snapshot" {
        let Some(snapshot_id) = snapshot_id_from_decision(request.decision_note.as_deref()) else {
            return bad_request("missing_outline_snapshot_id");
        };
        if let Err(error) =
            restore_outline_snapshot_for_intervention(&state.pool, novel_id, snapshot_id).await
        {
            tracing::error!(error = %error, "failed to restore outline snapshot intervention");
            return internal_error("outline_restore_failed");
        }
    }

    if intervention.point == "branch_switch" && request.decision == "switch_branch" {
        let Some(branch_id) = branch_id_from_decision(request.decision_note.as_deref()) else {
            return bad_request("missing_outline_branch_id");
        };
        if let Err(error) =
            switch_outline_branch_for_intervention(&state.pool, novel_id, branch_id).await
        {
            tracing::error!(error = %error, "failed to switch outline branch intervention");
            return internal_error("outline_branch_switch_failed");
        }
    }

    if let Err(error) = novelforge_store::interventions::resolve_intervention_with_event(
        &state.pool,
        novel_id,
        intervention_id,
        &request.decision,
        request.decision_note.as_deref(),
    )
    .await
    {
        tracing::error!(error = %error, "failed to resolve intervention");
        return internal_error("intervention_unavailable");
    }

    (
        StatusCode::OK,
        Json(ResolveInterventionResponse {
            intervention_id: intervention_id.to_string(),
            status: "resolved".to_owned(),
            decision: request.decision,
            decision_note: request.decision_note,
        }),
    )
        .into_response()
}

async fn restore_outline_snapshot_for_intervention(
    pool: &SqlitePool,
    novel_id: NovelId,
    snapshot_id: Uuid,
) -> anyhow::Result<()> {
    let snapshot =
        novelforge_store::master_outline::load_master_outline_snapshot(pool, snapshot_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("outline snapshot not found: {snapshot_id}"))?;
    let request = master_outline_request_from_snapshot_json(&snapshot.outline_json)?;
    restore_master_outline_from_snapshot(pool, novel_id, request).await?;
    Ok(())
}

async fn switch_outline_branch_for_intervention(
    pool: &SqlitePool,
    novel_id: NovelId,
    branch_id: Uuid,
) -> anyhow::Result<()> {
    novelforge_store::master_outline::merge_master_outline_branch_with_event(
        pool, novel_id, branch_id,
    )
    .await?;
    Ok(())
}

async fn apply_character_change_intervention(
    pool: &SqlitePool,
    novel_id: NovelId,
    intervention: &novelforge_store::interventions::InterventionRow,
    merge_selection: CharacterChangeMergeSelection,
) -> anyhow::Result<()> {
    let Some(detail_json) = intervention
        .description
        .strip_prefix("审阅人物库更新建议：")
    else {
        return Ok(());
    };
    let detail: serde_json::Value = serde_json::from_str(detail_json)?;
    let Some(name) = detail
        .get("name")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Ok(());
    };

    let mut existing_characters = novelforge_store::characters::list_characters(pool, novel_id)
        .await?
        .into_iter();
    let existing = existing_characters.find(|character| character.name == name);
    let trait_candidates = detail.get("traits").map(|value| {
        filter_json_array(value, |item| {
            match merge_selection.selected_traits.as_ref() {
                Some(selected) => item
                    .as_str()
                    .is_some_and(|trait_name| selected.iter().any(|value| value == trait_name)),
                None => true,
            }
        })
    });
    let traits = if merge_selection.include_traits {
        merge_json_arrays(
            existing
                .as_ref()
                .map(|character| character.traits_json.as_str()),
            trait_candidates.as_ref(),
        )?
    } else {
        json_array_from_existing(
            existing
                .as_ref()
                .map(|character| character.traits_json.as_str()),
        )?
    };
    let relationship_candidates = detail.get("relationships").map(|value| {
        filter_json_array(value, |item| {
            match merge_selection.selected_relationship_targets.as_ref() {
                Some(selected) => item
                    .get("target")
                    .and_then(|value| value.as_str())
                    .is_some_and(|target| selected.iter().any(|value| value == target)),
                None => true,
            }
        })
    });
    let relationships = if merge_selection.include_relationships {
        merge_json_arrays(
            existing
                .as_ref()
                .map(|character| character.relationships_json.as_str()),
            relationship_candidates.as_ref(),
        )?
    } else {
        json_array_from_existing(
            existing
                .as_ref()
                .map(|character| character.relationships_json.as_str()),
        )?
    };
    let first_seen_chapter = detail
        .get("first_seen_chapter")
        .and_then(|value| value.as_u64())
        .and_then(|value| u32::try_from(value).ok());
    let now = now_rfc3339();

    novelforge_store::characters::upsert_character_with_event(
        pool,
        &novelforge_store::characters::CharacterRow {
            id: existing
                .as_ref()
                .map(|character| character.id)
                .unwrap_or_else(Uuid::now_v7),
            novel_id,
            name: name.to_owned(),
            aliases_json: existing
                .as_ref()
                .map(|character| character.aliases_json.clone())
                .unwrap_or_else(|| "[]".to_owned()),
            role: existing
                .as_ref()
                .map(|character| character.role.clone())
                .unwrap_or_else(|| "supporting".to_owned()),
            traits_json: serde_json::to_string(&traits)?,
            relationships_json: serde_json::to_string(&relationships)?,
            arc_stage: existing
                .as_ref()
                .map(|character| character.arc_stage.clone())
                .unwrap_or_else(|| "introduced".to_owned()),
            arc_beats_json: existing
                .as_ref()
                .map(|character| character.arc_beats_json.clone())
                .unwrap_or_else(|| "[]".to_owned()),
            rule_bindings_json: existing
                .as_ref()
                .map(|character| character.rule_bindings_json.clone())
                .unwrap_or_else(|| "[]".to_owned()),
            first_appearance_chapter: existing
                .as_ref()
                .and_then(|character| character.first_appearance_chapter)
                .or(first_seen_chapter),
            status: existing
                .as_ref()
                .map(|character| character.status.clone())
                .unwrap_or_else(|| "active".to_owned()),
            died_in_chapter: existing
                .as_ref()
                .and_then(|character| character.died_in_chapter),
            updated_at: now,
        },
    )
    .await?;
    Ok(())
}

#[derive(Debug, Clone)]
struct CharacterChangeMergeSelection {
    include_traits: bool,
    include_relationships: bool,
    selected_traits: Option<Vec<String>>,
    selected_relationship_targets: Option<Vec<String>>,
}

impl CharacterChangeMergeSelection {
    fn from_note(note: Option<&str>) -> Self {
        let Some(note) = note else {
            return Self::all();
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(note) else {
            return Self::all();
        };

        Self {
            include_traits: value
                .get("include_traits")
                .and_then(|value| value.as_bool())
                .unwrap_or(true),
            include_relationships: value
                .get("include_relationships")
                .and_then(|value| value.as_bool())
                .unwrap_or(true),
            selected_traits: string_array_field(&value, "selected_traits"),
            selected_relationship_targets: string_array_field(
                &value,
                "selected_relationship_targets",
            ),
        }
    }

    fn all() -> Self {
        Self {
            include_traits: true,
            include_relationships: true,
            selected_traits: None,
            selected_relationship_targets: None,
        }
    }
}

fn string_array_field(value: &serde_json::Value, key: &str) -> Option<Vec<String>> {
    value.get(key).and_then(|value| {
        value.as_array().map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        })
    })
}

fn filter_json_array(
    value: &serde_json::Value,
    mut keep: impl FnMut(&serde_json::Value) -> bool,
) -> serde_json::Value {
    serde_json::Value::Array(
        value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter(|item| keep(item))
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default(),
    )
}

fn json_array_from_existing(existing_json: Option<&str>) -> anyhow::Result<Vec<serde_json::Value>> {
    Ok(existing_json
        .map(serde_json::from_str::<Vec<serde_json::Value>>)
        .transpose()?
        .unwrap_or_default())
}

fn merge_json_arrays(
    existing_json: Option<&str>,
    incoming: Option<&serde_json::Value>,
) -> anyhow::Result<Vec<serde_json::Value>> {
    let mut values = json_array_from_existing(existing_json)?;
    if let Some(incoming_values) = incoming.and_then(|value| value.as_array()) {
        for value in incoming_values {
            if !values.iter().any(|existing| existing == value) {
                values.push(value.clone());
            }
        }
    }
    Ok(values)
}

async fn resolve_deviation_intervention(
    state: AppState,
    novel_id: NovelId,
    deviation_id: &str,
    request: ResolveInterventionRequest,
) -> Response {
    if !matches!(
        request.decision.as_str(),
        "ignore" | "revise_chapter" | "update_outline"
    ) {
        return bad_request("unsupported_deviation_decision");
    }
    let Ok(deviation_id) = Uuid::parse_str(deviation_id) else {
        return bad_request("invalid_intervention_id");
    };

    let deviations =
        match novelforge_store::plotlines::list_deviations_for_novel(&state.pool, novel_id).await {
            Ok(deviations) => deviations,
            Err(error) => {
                tracing::error!(error = %error, "failed to load deviations for resolve");
                return internal_error("intervention_unavailable");
            }
        };
    let Some(deviation) = deviations.into_iter().find(|deviation| {
        deviation.id == deviation_id
            && deviation.resolution == "None"
            && deviation.resolved_at.is_none()
    }) else {
        return bad_request("intervention_not_found");
    };

    let resolution = match request.decision.as_str() {
        "ignore" => "UserOverridden",
        "revise_chapter" => {
            let chapter_revision_instruction =
                chapter_revision_instruction_from_decision(request.decision_note.as_deref());
            if let Err(error) = enqueue_deviation_revision_job(
                &state.pool,
                novel_id,
                &deviation,
                chapter_revision_instruction.as_deref(),
            )
            .await
            {
                tracing::error!(error = %error, "failed to enqueue deviation revision job");
                return internal_error("job_enqueue_failed");
            }
            "ChapterRevised"
        }
        "update_outline" => {
            let outline_update = outline_update_from_decision(request.decision_note.as_deref());
            if let Err(error) =
                record_deviation_outline_update(&state.pool, novel_id, &deviation, &outline_update)
                    .await
            {
                tracing::error!(error = %error, "failed to record deviation outline update");
                return internal_error("outline_update_failed");
            }
            "OutlineUpdated"
        }
        _ => unreachable!("unsupported deviation decision is checked above"),
    };

    if let Err(error) = novelforge_store::plotlines::resolve_deviation_log_with_event(
        &state.pool,
        novel_id,
        deviation_id,
        resolution,
    )
    .await
    {
        tracing::error!(error = %error, "failed to resolve deviation intervention");
        return internal_error("intervention_unavailable");
    }

    (
        StatusCode::OK,
        Json(ResolveInterventionResponse {
            intervention_id: format!("deviation:{deviation_id}"),
            status: "resolved".to_owned(),
            decision: request.decision,
            decision_note: request.decision_note,
        }),
    )
        .into_response()
}

async fn record_deviation_outline_update(
    pool: &SqlitePool,
    novel_id: NovelId,
    deviation: &novelforge_store::plotlines::DeviationLogRow,
    outline_update: &OutlineUpdateDecision,
) -> anyhow::Result<()> {
    let Some(outline) =
        novelforge_store::master_outline::load_active_master_outline(pool, novel_id).await?
    else {
        anyhow::bail!("active master outline not found: {}", novel_id.0);
    };
    let outline = apply_outline_update_decision(pool, novel_id, &outline, outline_update)
        .await?
        .unwrap_or(outline);
    let now = now_rfc3339();
    let outline_json = serde_json::json!({
        "outline": {
            "id": outline.id.to_string(),
            "novel_id": outline.novel_id.0.to_string(),
            "branch_id": outline.branch_id.map(|id| id.to_string()),
            "version": outline.version,
            "title": outline.title,
            "premise": outline.premise,
            "ending_anchor": outline.ending_anchor,
            "status": outline.status,
        },
        "deviation": {
            "id": deviation.id.to_string(),
            "chapter_id": deviation.chapter_id.0.to_string(),
            "beat_id": deviation.beat_id.to_string(),
            "severity": deviation.severity,
            "category": deviation.category,
            "description": deviation.description,
            "resolution": "OutlineUpdated",
        },
        "outline_update_note": outline_update.note,
        "outline_update": {
            "target_node": outline_update.target_node,
            "merge_strategy": outline_update.merge_strategy,
            "dependency_impact": outline_update.dependency_impact,
        },
    });

    novelforge_store::master_outline::insert_master_outline_snapshot_with_event(
        pool,
        novel_id,
        &novelforge_store::master_outline::MasterOutlineSnapshotRow {
            id: Uuid::now_v7(),
            outline_id: outline.id,
            snapshot_type: "auto_post_chapter".to_owned(),
            triggered_by_chapter: Some(deviation.chapter_id),
            outline_json: outline_json.to_string(),
            created_at: now,
        },
    )
    .await?;
    Ok(())
}

async fn apply_outline_update_decision(
    pool: &SqlitePool,
    novel_id: NovelId,
    outline: &novelforge_store::master_outline::MasterOutlineRow,
    outline_update: &OutlineUpdateDecision,
) -> anyhow::Result<Option<novelforge_store::master_outline::MasterOutlineRow>> {
    let Some(target_node) = outline_update.target_node.as_deref() else {
        return Ok(None);
    };
    let Some(title) = outline_update.merge_strategy.as_deref() else {
        return Ok(None);
    };
    let arcs = novelforge_store::master_outline::list_arcs(pool, outline.id).await?;
    let updates_outline_title = matches!(target_node, "总纲标题" | "outline_title" | "title");
    let target_arc = arc_target_from_outline_target(target_node);
    let target_beat = beat_target_from_outline_target(target_node);
    let target_beat_json_path = beat_json_path_target_from_outline_target(target_node);
    let target_arc_range = match target_arc {
        Some((_, ArcUpdateField::ChapterRangeStart | ArcUpdateField::ChapterRangeEnd)) => {
            match title.trim().parse::<u32>() {
                Ok(value) if value > 0 => Some(value),
                _ => return Ok(None),
            }
        }
        _ => None,
    };
    let target_chapter_slot = if matches!(target_beat, Some((_, _, BeatUpdateField::ChapterSlot))) {
        match title.trim().parse::<u32>() {
            Ok(value) if value > 0 => Some(value),
            _ => return Ok(None),
        }
    } else {
        None
    };
    if !updates_outline_title
        && !target_arc
            .map(|(target_index, _)| target_index)
            .is_some_and(|target_index| arcs.iter().any(|arc| arc.arc_index == target_index))
        && !target_beat
            .map(|(target_arc_index, _, _)| target_arc_index)
            .is_some_and(|target_index| arcs.iter().any(|arc| arc.arc_index == target_index))
        && !target_beat_json_path
            .as_ref()
            .is_some_and(|target| arcs.iter().any(|arc| arc.arc_index == target.arc_index))
    {
        return Ok(None);
    }
    let now = now_rfc3339();
    let updated_outline = novelforge_store::master_outline::MasterOutlineRow {
        id: Uuid::now_v7(),
        novel_id,
        branch_id: None,
        version: outline.version + 1,
        title: if updates_outline_title {
            title.to_owned()
        } else {
            outline.title.clone()
        },
        premise: outline.premise.clone(),
        ending_anchor: outline.ending_anchor.clone(),
        status: "Active".to_owned(),
        created_at: now.clone(),
        updated_at: now.clone(),
    };
    let mut arcs_with_beats = Vec::with_capacity(arcs.len());
    for arc in arcs {
        let arc_id = arc.id;
        let arc_index = arc.arc_index;
        let updated_arc = novelforge_store::master_outline::ArcRow {
            id: Uuid::now_v7(),
            outline_id: updated_outline.id,
            arc_index,
            title: if target_arc == Some((arc_index, ArcUpdateField::Title)) {
                title.to_owned()
            } else {
                arc.title
            },
            summary: if target_arc == Some((arc_index, ArcUpdateField::Summary)) {
                title.to_owned()
            } else {
                arc.summary
            },
            chapter_range_start: if target_arc
                == Some((arc_index, ArcUpdateField::ChapterRangeStart))
            {
                target_arc_range
            } else {
                arc.chapter_range_start
            },
            chapter_range_end: if target_arc == Some((arc_index, ArcUpdateField::ChapterRangeEnd)) {
                target_arc_range
            } else {
                arc.chapter_range_end
            },
            status: if target_arc == Some((arc_index, ArcUpdateField::Status)) {
                title.to_owned()
            } else {
                arc.status
            },
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        let source_beats =
            novelforge_store::master_outline::list_master_beats(pool, arc_id).await?;
        let updated_beats = source_beats
            .into_iter()
            .map(|beat| novelforge_store::master_outline::MasterBeatRow {
                id: Uuid::now_v7(),
                arc_id: updated_arc.id,
                beat_type: if target_beat
                    == Some((arc_index, beat.sort_order + 1, BeatUpdateField::BeatType))
                {
                    title.to_owned()
                } else {
                    beat.beat_type
                },
                chapter_slot: if target_beat
                    == Some((arc_index, beat.sort_order + 1, BeatUpdateField::ChapterSlot))
                {
                    target_chapter_slot
                } else {
                    beat.chapter_slot
                },
                anchored: beat.anchored,
                intensity: beat.intensity,
                summary: if target_beat
                    == Some((arc_index, beat.sort_order + 1, BeatUpdateField::Summary))
                {
                    title.to_owned()
                } else {
                    beat.summary
                },
                constraints_json: if let Some(updated) = update_beat_json_path(
                    target_beat_json_path.as_ref(),
                    arc_index,
                    beat.sort_order + 1,
                    BeatUpdateField::Constraints,
                    &beat.constraints_json,
                    title,
                ) {
                    updated
                } else if target_beat
                    == Some((arc_index, beat.sort_order + 1, BeatUpdateField::Constraints))
                {
                    title.to_owned()
                } else {
                    beat.constraints_json
                },
                foreshadowing_json: if let Some(updated) = update_beat_json_path(
                    target_beat_json_path.as_ref(),
                    arc_index,
                    beat.sort_order + 1,
                    BeatUpdateField::Foreshadowing,
                    &beat.foreshadowing_json,
                    title,
                ) {
                    updated
                } else if target_beat
                    == Some((
                        arc_index,
                        beat.sort_order + 1,
                        BeatUpdateField::Foreshadowing,
                    ))
                {
                    title.to_owned()
                } else {
                    beat.foreshadowing_json
                },
                character_refs_json: if let Some(updated) = update_beat_json_path(
                    target_beat_json_path.as_ref(),
                    arc_index,
                    beat.sort_order + 1,
                    BeatUpdateField::CharacterRefs,
                    &beat.character_refs_json,
                    title,
                ) {
                    updated
                } else if target_beat
                    == Some((
                        arc_index,
                        beat.sort_order + 1,
                        BeatUpdateField::CharacterRefs,
                    ))
                {
                    title.to_owned()
                } else {
                    beat.character_refs_json
                },
                plotlines_json: if let Some(updated) = update_beat_json_path(
                    target_beat_json_path.as_ref(),
                    arc_index,
                    beat.sort_order + 1,
                    BeatUpdateField::Plotlines,
                    &beat.plotlines_json,
                    title,
                ) {
                    updated
                } else if target_beat
                    == Some((arc_index, beat.sort_order + 1, BeatUpdateField::Plotlines))
                {
                    title.to_owned()
                } else {
                    beat.plotlines_json
                },
                dependencies_json: beat.dependencies_json,
                sort_order: beat.sort_order,
                created_at: now.clone(),
                updated_at: now.clone(),
            })
            .collect::<Vec<_>>();
        arcs_with_beats.push((updated_arc, updated_beats));
    }

    novelforge_store::master_outline::archive_active_master_outlines(pool, novel_id).await?;
    novelforge_store::master_outline::insert_master_outline_tree_with_event(
        pool,
        &updated_outline,
        &arcs_with_beats,
    )
    .await?;
    Ok(Some(updated_outline))
}

fn arc_index_from_outline_target(target_node: &str) -> Option<u32> {
    let normalized = target_node.trim().to_ascii_lowercase();
    let index = normalized
        .strip_prefix("arc")
        .map(str::trim)
        .and_then(|value| {
            value
                .strip_prefix([' ', ':', '_'])
                .unwrap_or(value)
                .parse()
                .ok()
        })?;
    (index > 0).then_some(index)
}

fn arc_target_from_outline_target(target_node: &str) -> Option<(u32, ArcUpdateField)> {
    let parts = target_node
        .trim()
        .split('/')
        .map(str::trim)
        .collect::<Vec<_>>();
    if !(1..=2).contains(&parts.len()) {
        return None;
    }
    let arc_index = arc_index_from_outline_target(parts[0])?;
    let field = match parts.get(1).map(|value| value.to_ascii_lowercase()) {
        None => ArcUpdateField::Title,
        Some(value) if matches!(value.as_str(), "title" | "标题") => ArcUpdateField::Title,
        Some(value) if matches!(value.as_str(), "summary" | "摘要") => ArcUpdateField::Summary,
        Some(value)
            if matches!(
                value.as_str(),
                "chapter_range_start" | "range_start" | "start" | "起始章节"
            ) =>
        {
            ArcUpdateField::ChapterRangeStart
        }
        Some(value)
            if matches!(
                value.as_str(),
                "chapter_range_end" | "range_end" | "end" | "结束章节"
            ) =>
        {
            ArcUpdateField::ChapterRangeEnd
        }
        Some(value) if matches!(value.as_str(), "status" | "状态") => ArcUpdateField::Status,
        Some(_) => return None,
    };
    Some((arc_index, field))
}

fn beat_target_from_outline_target(target_node: &str) -> Option<(u32, u32, BeatUpdateField)> {
    let parts = target_node
        .trim()
        .split('/')
        .map(str::trim)
        .collect::<Vec<_>>();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let arc_part = parts[0];
    let beat_part = parts[1];
    let arc_index = arc_index_from_outline_target(arc_part)?;
    let normalized_beat = beat_part.trim().to_ascii_lowercase();
    let beat_index = normalized_beat
        .strip_prefix("beat")
        .map(str::trim)
        .and_then(|value| {
            value
                .strip_prefix([' ', ':', '_'])
                .unwrap_or(value)
                .parse()
                .ok()
        })?;
    if beat_index == 0 {
        return None;
    }
    let field = match parts.get(2).map(|value| value.to_ascii_lowercase()) {
        None => BeatUpdateField::Summary,
        Some(value) if matches!(value.as_str(), "summary" | "摘要") => BeatUpdateField::Summary,
        Some(value) if matches!(value.as_str(), "type" | "beat_type" | "类型") => {
            BeatUpdateField::BeatType
        }
        Some(value)
            if matches!(
                value.as_str(),
                "chapter_slot" | "chapter" | "slot" | "章节位" | "章节"
            ) =>
        {
            BeatUpdateField::ChapterSlot
        }
        Some(value) if matches!(value.as_str(), "constraints" | "constraint" | "约束") => {
            BeatUpdateField::Constraints
        }
        Some(value) if matches!(value.as_str(), "foreshadowing" | "foreshadow" | "伏笔") => {
            BeatUpdateField::Foreshadowing
        }
        Some(value)
            if matches!(
                value.as_str(),
                "character_refs" | "characters" | "character_refs_json" | "人物引用" | "人物"
            ) =>
        {
            BeatUpdateField::CharacterRefs
        }
        Some(value)
            if matches!(
                value.as_str(),
                "plotlines" | "plotline" | "plotlines_json" | "主线绑定" | "主线"
            ) =>
        {
            BeatUpdateField::Plotlines
        }
        Some(_) => return None,
    };
    Some((arc_index, beat_index, field))
}

fn beat_json_path_target_from_outline_target(target_node: &str) -> Option<BeatJsonPathTarget> {
    let parts = target_node
        .trim()
        .split('/')
        .map(str::trim)
        .collect::<Vec<_>>();
    if parts.len() != 3 {
        return None;
    }
    let arc_index = arc_index_from_outline_target(parts[0])?;
    let normalized_beat = parts[1].trim().to_ascii_lowercase();
    let beat_index = normalized_beat
        .strip_prefix("beat")
        .map(str::trim)
        .and_then(|value| {
            value
                .strip_prefix([' ', ':', '_'])
                .unwrap_or(value)
                .parse()
                .ok()
        })?;
    if beat_index == 0 {
        return None;
    }

    let (field, suffix) = beat_json_field_and_suffix(parts[2])?;
    let path = parse_json_path_suffix(suffix)?;
    (!path.is_empty()).then_some(BeatJsonPathTarget {
        arc_index,
        beat_index,
        field,
        path,
    })
}

fn beat_json_field_and_suffix(value: &str) -> Option<(BeatUpdateField, &str)> {
    let trimmed = value.trim();
    let normalized = trimmed.to_ascii_lowercase();
    for (prefix, field) in [
        ("constraints", BeatUpdateField::Constraints),
        ("constraint", BeatUpdateField::Constraints),
        ("foreshadowing", BeatUpdateField::Foreshadowing),
        ("foreshadow", BeatUpdateField::Foreshadowing),
        ("character_refs", BeatUpdateField::CharacterRefs),
        ("characters", BeatUpdateField::CharacterRefs),
        ("plotlines", BeatUpdateField::Plotlines),
        ("plotline", BeatUpdateField::Plotlines),
    ] {
        if normalized == prefix {
            return None;
        }
        if normalized.starts_with(prefix) {
            let suffix = &trimmed[prefix.len()..];
            if suffix.starts_with(['[', '.']) {
                return Some((field, suffix));
            }
        }
    }
    None
}

fn parse_json_path_suffix(value: &str) -> Option<Vec<JsonPathSegment>> {
    let mut chars = value.trim().chars().peekable();
    let mut path = Vec::new();
    while let Some(ch) = chars.peek().copied() {
        match ch {
            '.' => {
                chars.next();
                let mut key = String::new();
                while let Some(next) = chars.peek().copied() {
                    if next == '.' || next == '[' {
                        break;
                    }
                    key.push(next);
                    chars.next();
                }
                if key.trim().is_empty() {
                    return None;
                }
                path.push(JsonPathSegment::Key(key.trim().to_owned()));
            }
            '[' => {
                chars.next();
                let mut index = String::new();
                for next in chars.by_ref() {
                    if next == ']' {
                        break;
                    }
                    index.push(next);
                }
                let index = index.trim().parse::<usize>().ok()?;
                path.push(JsonPathSegment::Index(index));
            }
            _ => return None,
        }
    }
    Some(path)
}

fn update_beat_json_path(
    target: Option<&BeatJsonPathTarget>,
    arc_index: u32,
    beat_index: u32,
    field: BeatUpdateField,
    source_json: &str,
    value: &str,
) -> Option<String> {
    let target = target?;
    if target.arc_index != arc_index || target.beat_index != beat_index || target.field != field {
        return None;
    }
    let mut json = serde_json::from_str::<serde_json::Value>(source_json).ok()?;
    let replacement = serde_json::from_str::<serde_json::Value>(value)
        .unwrap_or_else(|_| serde_json::Value::String(value.to_owned()));
    update_json_path_value(&mut json, &target.path, replacement)?;
    serde_json::to_string(&json).ok()
}

fn update_json_path_value(
    value: &mut serde_json::Value,
    path: &[JsonPathSegment],
    replacement: serde_json::Value,
) -> Option<()> {
    let Some((head, tail)) = path.split_first() else {
        *value = replacement;
        return Some(());
    };
    match head {
        JsonPathSegment::Key(key) => {
            let child = value.as_object_mut()?.get_mut(key)?;
            update_json_path_value(child, tail, replacement)
        }
        JsonPathSegment::Index(index) => {
            let child = value.as_array_mut()?.get_mut(*index)?;
            update_json_path_value(child, tail, replacement)
        }
    }
}

fn outline_update_from_decision(decision_note: Option<&str>) -> OutlineUpdateDecision {
    let Some(note) = decision_note.map(str::trim) else {
        return OutlineUpdateDecision::default();
    };
    if note.is_empty() {
        return OutlineUpdateDecision::default();
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(note) else {
        return OutlineUpdateDecision::default();
    };
    OutlineUpdateDecision {
        note: string_field(&value, "outline_update_note"),
        target_node: string_field(&value, "target_node"),
        merge_strategy: string_field(&value, "merge_strategy"),
        dependency_impact: string_field(&value, "dependency_impact"),
    }
}

fn string_field(value: &serde_json::Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn chapter_revision_instruction_from_decision(decision_note: Option<&str>) -> Option<String> {
    let note = decision_note?.trim();
    if note.is_empty() {
        return None;
    }
    let value = serde_json::from_str::<serde_json::Value>(note).ok()?;
    value
        .get("chapter_revision_instruction")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn snapshot_id_from_decision(decision_note: Option<&str>) -> Option<Uuid> {
    let note = decision_note?.trim();
    if note.is_empty() {
        return None;
    }
    let value = serde_json::from_str::<serde_json::Value>(note).ok()?;
    value
        .get("snapshot_id")
        .and_then(|value| value.as_str())
        .and_then(|value| Uuid::parse_str(value).ok())
}

fn branch_id_from_decision(decision_note: Option<&str>) -> Option<Uuid> {
    let note = decision_note?.trim();
    if note.is_empty() {
        return None;
    }
    let value = serde_json::from_str::<serde_json::Value>(note).ok()?;
    value
        .get("branch_id")
        .and_then(|value| value.as_str())
        .and_then(|value| Uuid::parse_str(value).ok())
}

async fn enqueue_deviation_revision_job(
    pool: &SqlitePool,
    novel_id: NovelId,
    deviation: &novelforge_store::plotlines::DeviationLogRow,
    chapter_revision_instruction: Option<&str>,
) -> anyhow::Result<()> {
    let Some(chapter) =
        novelforge_store::chapters::load_chapter_by_chapter_id(pool, deviation.chapter_id).await?
    else {
        anyhow::bail!("deviation chapter not found: {}", deviation.chapter_id.0);
    };
    if chapter.novel_id != novel_id {
        anyhow::bail!("deviation chapter does not belong to novel");
    }

    let content = chapter.content.or(chapter.draft).unwrap_or_default();
    let revision_request_id = Uuid::now_v7();
    let source_job_id = JobId::new();
    let now = now_rfc3339();
    let instruction = chapter_revision_instruction
        .map(str::to_owned)
        .unwrap_or_else(|| format!("按反向校验偏差返修章节：{}", deviation.description));
    novelforge_store::revision_requests::insert_revision_request_with_event(
        pool,
        novel_id,
        &novelforge_store::revision_requests::RevisionRequestRow {
            id: revision_request_id,
            job_id: source_job_id,
            chapter_id: deviation.chapter_id,
            status: "processing".to_owned(),
            decision: "revise_chapter".to_owned(),
            revision_hunk_id: None,
            instruction: instruction.clone(),
            quote_text: content.clone(),
            quote_start_char: 0,
            quote_end_char: content.chars().count() as u32,
            created_at: now.clone(),
            updated_at: now,
        },
    )
    .await?;

    let payload = serde_json::json!({
        "revision_request_id": revision_request_id.to_string(),
        "source_job_id": source_job_id.0.to_string(),
        "deviation_id": deviation.id.to_string(),
        "chapter_id": deviation.chapter_id.0.to_string(),
        "instruction": instruction,
        "quote": {
            "text": content,
            "start_char": 0,
            "end_char": content.chars().count(),
        },
    });
    novelforge_store::job_queue::enqueue_job(pool, Some(novel_id), "revision_repair", payload)
        .await?;

    Ok(())
}

pub async fn list_interventions(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    Query(query): Query<ListInterventionsQuery>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let novel_id = NovelId(novel_uuid);
    let rows =
        match novelforge_store::interventions::list_interventions_for_novel(&state.pool, novel_id)
            .await
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::error!(error = %error, "failed to load interventions");
                return internal_error("intervention_unavailable");
            }
        };
    let interventions = rows
        .into_iter()
        .filter(|row| {
            query
                .status
                .as_deref()
                .map(|status| row.status == status)
                .unwrap_or(true)
        })
        .map(intervention_response)
        .collect::<Result<Vec<_>, _>>();
    let interventions = match interventions {
        Ok(interventions) => interventions,
        Err(error) => {
            tracing::error!(error = %error, "failed to map intervention response");
            return internal_error("intervention_unavailable");
        }
    };
    let mut interventions = interventions;
    if query
        .status
        .as_deref()
        .map(|status| status == "pending")
        .unwrap_or(true)
    {
        let deviations =
            match novelforge_store::plotlines::list_deviations_for_novel(&state.pool, novel_id)
                .await
            {
                Ok(deviations) => deviations,
                Err(error) => {
                    tracing::error!(error = %error, "failed to load deviation interventions");
                    return internal_error("intervention_unavailable");
                }
            };
        interventions.extend(
            deviations
                .into_iter()
                .filter(|deviation| {
                    deviation.resolved_at.is_none() && deviation.resolution == "None"
                })
                .map(deviation_intervention_response),
        );
    }

    (
        StatusCode::OK,
        Json(ListInterventionsResponse { interventions }),
    )
        .into_response()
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
                    context_facts: Vec::new(),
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

pub async fn write_v2_chapter(
    State(state): State<AppState>,
    Path((novel_id, chapter_id)): Path<(String, String)>,
    ExtractJson(request): ExtractJson<StartWriteChapterRequest>,
) -> Response {
    let Ok(novel_uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };
    let Ok(chapter_uuid) = chapter_id.parse() else {
        return bad_request("invalid_chapter_id");
    };
    let novel_id = NovelId(novel_uuid);
    let chapter_id = ChapterId(chapter_uuid);

    match novelforge_store::novels::load_novel(&state.pool, novel_id).await {
        Ok(Some(_)) => {}
        Ok(None) => return not_found("novel_not_found"),
        Err(error) => {
            tracing::error!(error = %error, "failed to load novel for v2 write");
            return internal_error("novel_unavailable");
        }
    }

    let chapter = match novelforge_engine::series::persistence::load_chapter_by_id(
        &state.pool,
        novel_id,
        chapter_id,
    )
    .await
    {
        Ok(Some(chapter)) => chapter,
        Ok(None) => return not_found("chapter_not_found"),
        Err(error) => {
            tracing::error!(error = %error, "failed to load chapter for v2 write");
            return internal_error("chapter_unavailable");
        }
    };

    if request
        .novel_id
        .is_some_and(|request_novel_id| request_novel_id != novel_id)
    {
        return bad_request("novel_id_mismatch");
    }
    if request.scene_drafts.is_empty() {
        return bad_request("empty_scene_drafts");
    }
    if let Err(error) = request.validate() {
        return validation_error(error);
    }
    let submissions = submitted_scene_drafts(request.scene_drafts);
    if submissions.is_empty() {
        return bad_request("empty_scene_drafts");
    }

    let chapter_plan = match build_v2_chapter_plan(&state.pool, novel_id, &chapter).await {
        Ok(plan) => plan,
        Err(error) => {
            tracing::error!(error = %error, "failed to build v2 chapter plan");
            return internal_error("chapter_plan_unavailable");
        }
    };
    let target_chars = chapter_plan["length_target"]["max"]
        .as_u64()
        .or_else(|| chapter_plan["length_target"]["min"].as_u64())
        .unwrap_or(7_000) as u32;
    let command = SubmittedWriteChapterCommand {
        novel_id: Some(novel_id),
        idempotency_key: request.idempotency_key,
        submissions,
        context_facts: chapter_plan_known_facts(&chapter_plan),
    };
    let chapter_plan_for_payload = chapter_plan.clone();
    let outcome = match novelforge_engine::team_runtime::team_pipeline_mode() {
        novelforge_engine::team_runtime::TeamPipelineMode::Off => {
            persist_submitted_write_chapter_command(&state.pool, command).await
        }
        novelforge_engine::team_runtime::TeamPipelineMode::Shadow => {
            run_team_write_chapter_command_with_target(&state.pool, command, false, target_chars)
                .await
        }
        novelforge_engine::team_runtime::TeamPipelineMode::Primary => {
            run_team_write_chapter_command_with_target(&state.pool, command, true, target_chars)
                .await
        }
    };

    match outcome {
        Ok(result) => {
            if let Err(error) = annotate_v2_write_job(
                &state.pool,
                result.job_id,
                chapter_id,
                chapter_plan_for_payload.clone(),
            )
            .await
            {
                tracing::error!(error = %error, "failed to annotate v2 write job");
                return internal_error("write_chapter_failed");
            }
            if let Err(error) = record_v2_post_write_state(
                &state.pool,
                novel_id,
                chapter_id,
                &chapter_plan_for_payload,
            )
            .await
            {
                tracing::error!(error = %error, "failed to record v2 post-write state");
                return internal_error("write_chapter_failed");
            }
            write_chapter_response(Ok(WorkflowResult {
                job_id: result.job_id,
                accepted_scene_count: result.accepted_scene_count,
                blocked_scene_count: result.blocked_scene_count,
            }))
        }
        Err(error) => write_chapter_response(Err(error)),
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
            let repair_pool = state.pool.clone();
            let repair_queue_job_id = job.queue_job_id.clone();
            tokio::spawn(async move {
                if let Err(error) =
                    run_configured_revision_repair_job(&repair_pool, &repair_queue_job_id).await
                {
                    tracing::error!(error = %error, queue_job_id = %repair_queue_job_id, "revision repair job failed");
                }
            });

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

async fn run_configured_revision_repair_job(
    pool: &SqlitePool,
    queue_job_id: &str,
) -> anyhow::Result<String> {
    let settings = novelforge_store::settings::load_provider_settings(pool)
        .await?
        .unwrap_or_else(default_provider_settings);

    match settings.provider_kind.as_str() {
        "mock" => novelforge_engine::job_runner::run_revision_repair_job(pool, queue_job_id).await,
        "openai_compatible"
        | "anthropic_messages"
        | "gemini_generate_content"
        | "ollama_chat"
        | "azure_openai_chat_completions" => {
            let provider = build_provider_from_settings(settings)?;
            novelforge_engine::job_runner::run_revision_repair_job_with_provider(
                pool,
                queue_job_id,
                provider.as_ref(),
            )
            .await
        }
        other => anyhow::bail!("unsupported provider kind: {other}"),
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

async fn annotate_v2_write_job(
    pool: &SqlitePool,
    job_id: JobId,
    chapter_id: ChapterId,
    chapter_plan: serde_json::Value,
) -> anyhow::Result<()> {
    let current_payload: Option<String> =
        sqlx::query_scalar("SELECT payload_json FROM jobs WHERE job_id = ?")
            .bind(job_id.0.to_string())
            .fetch_optional(pool)
            .await?;
    let mut payload = current_payload
        .as_deref()
        .map(serde_json::from_str::<serde_json::Value>)
        .transpose()?
        .unwrap_or_else(|| serde_json::json!({}));
    payload["chapter_id"] = serde_json::json!(chapter_id);
    payload["chapter_plan"] = chapter_plan;

    sqlx::query("UPDATE jobs SET payload_json = ?, updated_at = ? WHERE job_id = ?")
        .bind(serde_json::to_string(&payload)?)
        .bind(now_rfc3339())
        .bind(job_id.0.to_string())
        .execute(pool)
        .await?;

    Ok(())
}

pub(crate) async fn record_v2_post_write_state(
    pool: &SqlitePool,
    novel_id: NovelId,
    chapter_id: ChapterId,
    chapter_plan: &serde_json::Value,
) -> anyhow::Result<()> {
    let chapter_content =
        novelforge_engine::series::persistence::load_chapter_by_id(pool, novel_id, chapter_id)
            .await?
            .and_then(|chapter| chapter.content.or(chapter.draft))
            .unwrap_or_default();
    let mut deviation_count = 0_u32;
    let mut deviation_status = "no_deviation";
    let mut anchor_fidelity = serde_json::Value::Null;

    if let Some(anchor) = chapter_plan.get("anchor").filter(|value| !value.is_null()) {
        if let Some(beat_id) = anchor
            .get("beat_id")
            .and_then(serde_json::Value::as_str)
            .and_then(|value| Uuid::parse_str(value).ok())
        {
            let constraints = anchor
                .get("constraints")
                .cloned()
                .unwrap_or_else(|| serde_json::json!([]));
            let summary = anchor
                .get("summary")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            let beat = novelforge_engine::series::master_outline::MasterBeat {
                id: beat_id,
                arc_id: Uuid::nil(),
                beat_type: novelforge_engine::series::master_outline::BeatType::Setup,
                chapter_slot: chapter_plan["chapter_index"]
                    .as_u64()
                    .map(|value| value as u32),
                anchored: true,
                intensity: 0.0,
                summary: summary.to_owned(),
                constraints: serde_json::from_value(constraints.clone()).unwrap_or_default(),
                foreshadowing: Vec::new(),
                character_refs: Vec::new(),
                plotlines_advanced: Vec::new(),
                dependencies: Vec::new(),
                sort_order: 0,
            };
            let deviation = novelforge_engine::series::validation::reverse_validate_chapter(
                &beat,
                &chapter_content,
            );
            let (was_satisfied, fidelity_score) = if let Some(deviation) = deviation {
                let mapped =
                    novelforge_engine::series::updater::SeriesUpdater::record_deviation(deviation);
                novelforge_store::plotlines::insert_deviation_log_with_event(
                    pool,
                    novel_id,
                    &novelforge_store::plotlines::DeviationLogRow {
                        id: Uuid::now_v7(),
                        chapter_id,
                        beat_id: mapped.beat_id,
                        severity: mapped.severity,
                        category: mapped.category,
                        description: mapped.description,
                        resolution: mapped.resolution,
                        resolved_at: None,
                        created_at: now_rfc3339(),
                    },
                )
                .await?;
                deviation_count = 1;
                deviation_status = "deviation_detected";
                anchor_fidelity = serde_json::json!(mapped.fidelity_score);
                (Some(false), Some(mapped.fidelity_score as f64))
            } else {
                anchor_fidelity = serde_json::json!(1.0);
                (Some(true), Some(1.0))
            };

            novelforge_store::master_outline::insert_chapter_anchor_with_event(
                pool,
                novel_id,
                &novelforge_store::master_outline::ChapterAnchorRow {
                    id: Uuid::now_v7(),
                    chapter_id,
                    beat_id,
                    constraints_json: serde_json::to_string(&constraints)?,
                    was_satisfied,
                    fidelity_score,
                    created_at: now_rfc3339(),
                },
            )
            .await?;
        }
    }

    novelforge_store::series_state::upsert_series_state_with_event(
        pool,
        &novelforge_store::series_state::SeriesStateRow {
            novel_id,
            state_json: serde_json::to_string(&serde_json::json!({
                "last_written_chapter_id": chapter_id,
                "last_written_chapter_index": chapter_plan["chapter_index"],
                "deviation_review": {
                    "status": deviation_status,
                    "deviation_count": deviation_count,
                    "anchor_fidelity_score": anchor_fidelity
                },
                "updated_by": "v2_write_chapter"
            }))?,
            updated_at: now_rfc3339(),
        },
    )
    .await?;

    Ok(())
}

fn submitted_scene_drafts(
    drafts: Vec<novelforge_core::api::SceneDraftSubmission>,
) -> Vec<SubmittedSceneDraft> {
    drafts
        .into_iter()
        .filter(|draft| !draft.text.trim().is_empty())
        .map(|draft| SubmittedSceneDraft {
            scene_id: draft.scene_id,
            text: draft.text,
        })
        .collect()
}

async fn build_v2_chapter_plan(
    pool: &SqlitePool,
    novel_id: NovelId,
    chapter: &novelforge_engine::series::chapter::Chapter,
) -> anyhow::Result<serde_json::Value> {
    let length_target = chapter_length_target(pool, novel_id, chapter).await?;
    let outline =
        novelforge_store::master_outline::load_active_master_outline(pool, novel_id).await?;
    let master_beat = if let Some(outline) = outline.as_ref() {
        load_chapter_master_beat(pool, outline.id, chapter.index).await?
    } else {
        None
    };
    let world_bible = novelforge_store::world_bible::load_world_bible(pool, novel_id).await?;
    let characters = novelforge_store::characters::list_characters(pool, novel_id).await?;
    let plotlines = novelforge_store::plotlines::list_plot_lines(pool, novel_id).await?;

    Ok(serde_json::json!({
        "chapter_id": chapter.id,
        "chapter_index": chapter.index,
        "title": chapter.title,
        "length_target": {
            "min": length_target.0,
            "max": length_target.1
        },
        "master_beat": master_beat,
        "anchor": master_beat.as_ref().map(|beat| serde_json::json!({
            "beat_id": beat["id"],
            "summary": beat["summary"],
            "constraints": beat["constraints"]
        })),
        "rolling_window": {
            "previous_chapter_count": chapter.index.saturating_sub(1),
            "current_chapter": chapter.index
        },
        "world_bible_rules": world_bible
            .as_ref()
            .map(|row| serde_json::from_str::<serde_json::Value>(&row.rules_json))
            .transpose()?
            .unwrap_or_else(|| serde_json::json!([])),
        "character_constraints": characters
            .into_iter()
            .map(|character| serde_json::json!({
                "id": character.id,
                "name": character.name,
                "role": character.role,
                "arc_stage": character.arc_stage,
                "rule_bindings": serde_json::from_str::<serde_json::Value>(&character.rule_bindings_json).unwrap_or_else(|_| serde_json::json!([]))
            }))
            .collect::<Vec<_>>(),
        "plotline_board": plotlines
            .into_iter()
            .map(|plotline| serde_json::json!({
                "id": plotline.id,
                "name": plotline.name,
                "type": plotline.line_type,
                "status": plotline.status,
                "forget_risk_score": plotline.forget_risk_score
            }))
            .collect::<Vec<_>>()
    }))
}

async fn load_novel_length_target(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> anyhow::Result<(u32, u32)> {
    Ok(
        novelforge_store::novel_settings::load_novel_settings(pool, &novel_id.0.to_string())
            .await?
            .map(|settings| {
                (
                    settings.default_length_target_min,
                    settings.default_length_target_max,
                )
            })
            .unwrap_or((1_800, 2_400)),
    )
}

async fn chapter_length_target(
    pool: &SqlitePool,
    novel_id: NovelId,
    chapter: &novelforge_engine::series::chapter::Chapter,
) -> anyhow::Result<(u32, u32)> {
    match (chapter.length_target_min, chapter.length_target_max) {
        (Some(min), Some(max)) => Ok((min, max)),
        (Some(min), None) => Ok((min, min)),
        (None, Some(max)) => Ok((max, max)),
        (None, None) => load_novel_length_target(pool, novel_id).await,
    }
}

async fn load_chapter_master_beat(
    pool: &SqlitePool,
    outline_id: Uuid,
    chapter_index: u32,
) -> anyhow::Result<Option<serde_json::Value>> {
    let row = sqlx::query_as::<
        _,
        (
            String,
            String,
            Option<i64>,
            f64,
            String,
            String,
            String,
            String,
        ),
    >(
        r#"
        SELECT b.id, b.beat_type, b.chapter_slot, b.intensity, b.summary,
               b.constraints_json, b.character_refs_json, b.plotlines_json
        FROM master_beats b
        JOIN arcs a ON a.id = b.arc_id
        WHERE a.outline_id = ?
          AND (b.chapter_slot = ? OR b.chapter_slot IS NULL)
        ORDER BY b.chapter_slot IS NULL ASC, b.sort_order ASC
        LIMIT 1
        "#,
    )
    .bind(outline_id.to_string())
    .bind(chapter_index as i64)
    .fetch_optional(pool)
    .await?;

    row.map(
        |(
            id,
            beat_type,
            chapter_slot,
            intensity,
            summary,
            constraints_json,
            character_refs_json,
            plotlines_json,
        )| {
            anyhow::Ok(serde_json::json!({
                "id": id,
                "beat_type": beat_type,
                "chapter_slot": chapter_slot,
                "intensity": intensity,
                "summary": summary,
                "constraints": serde_json::from_str::<serde_json::Value>(&constraints_json)?,
                "character_refs": serde_json::from_str::<serde_json::Value>(&character_refs_json)?,
                "plotlines": serde_json::from_str::<serde_json::Value>(&plotlines_json)?
            }))
        },
    )
    .transpose()
}

fn chapter_plan_known_facts(chapter_plan: &serde_json::Value) -> Vec<KnowledgeFact> {
    chapter_plan
        .get("world_bible_rules")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(world_rule_known_fact)
        .collect()
}

fn world_rule_known_fact(rule: &serde_json::Value) -> Option<KnowledgeFact> {
    let value = first_string_field(rule, &["description", "content", "value", "text", "rule"])?;
    let key = first_string_field(rule, &["id", "key", "name"])
        .map(|id| format!("world_rule.{id}"))
        .unwrap_or_else(|| "world_rule".to_owned());

    Some(KnowledgeFact {
        key,
        value,
        source: "world_bible".to_owned(),
    })
}

fn first_string_field(value: &serde_json::Value, fields: &[&str]) -> Option<String> {
    fields.iter().find_map(|field| {
        value
            .get(*field)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    })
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
    run_team_write_chapter_command_with_settings(pool, command, primary, settings, target_chars)
        .await
}

async fn run_team_write_chapter_command_with_target(
    pool: &SqlitePool,
    command: SubmittedWriteChapterCommand,
    primary: bool,
    target_chars: u32,
) -> anyhow::Result<novelforge_engine::workflow::SubmittedWorkflowResult> {
    let settings = novelforge_store::settings::load_provider_settings(pool)
        .await?
        .unwrap_or_else(default_provider_settings);
    run_team_write_chapter_command_with_settings(pool, command, primary, settings, target_chars)
        .await
}

async fn run_team_write_chapter_command_with_settings(
    pool: &SqlitePool,
    command: SubmittedWriteChapterCommand,
    primary: bool,
    settings: ProviderSettingsRequest,
    target_chars: u32,
) -> anyhow::Result<novelforge_engine::workflow::SubmittedWorkflowResult> {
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
        "mock" => Ok(Box::new(MockProvider)),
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

fn not_found(error: &'static str) -> Response {
    (StatusCode::NOT_FOUND, Json(ErrorResponse { error })).into_response()
}

fn internal_error(error: &'static str) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse { error }),
    )
        .into_response()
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

fn parse_novel_chapter_ids(novel_id: &str, chapter_id: &str) -> Option<(NovelId, ChapterId)> {
    Some((
        NovelId(novel_id.parse().ok()?),
        ChapterId(chapter_id.parse().ok()?),
    ))
}

fn now_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_owned())
}

fn chapter_response(chapter: novelforge_engine::series::chapter::Chapter) -> ChapterResponse {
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

fn annotation_to_dto(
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

fn annotation_from_dto(
    annotation: ChapterAnnotationDto,
) -> Result<novelforge_engine::series::chapter::ChapterAnnotation, ()> {
    let severity = match annotation.severity.trim() {
        "fatal" => novelforge_engine::series::chapter::ChapterAnnotationSeverity::Fatal,
        "important" => novelforge_engine::series::chapter::ChapterAnnotationSeverity::Important,
        "world_rule" => novelforge_engine::series::chapter::ChapterAnnotationSeverity::WorldRule,
        "suggestion" => novelforge_engine::series::chapter::ChapterAnnotationSeverity::Suggestion,
        _ => return Err(()),
    };

    Ok(novelforge_engine::series::chapter::ChapterAnnotation {
        id: annotation.id,
        start_char: annotation.start_char,
        end_char: annotation.end_char,
        severity,
        agent: annotation.agent,
        category: annotation.category,
        message: annotation.message,
        suggestion: annotation.suggestion,
        created_at: annotation.created_at,
        resolved: annotation.resolved,
    })
}

fn master_outline_response(
    row: novelforge_store::master_outline::MasterOutlineRow,
    arcs: Vec<ArcDto>,
) -> MasterOutlineResponse {
    MasterOutlineResponse {
        outline_id: row.id.to_string(),
        novel_id: row.novel_id,
        title: row.title,
        premise: row.premise,
        ending_anchor: row.ending_anchor,
        version: row.version,
        arcs,
    }
}

fn master_outline_snapshot_response(
    row: novelforge_store::master_outline::MasterOutlineSnapshotRow,
) -> MasterOutlineSnapshotResponse {
    MasterOutlineSnapshotResponse {
        id: row.id.to_string(),
        outline_id: row.outline_id.to_string(),
        snapshot_type: row.snapshot_type,
        triggered_by_chapter: row.triggered_by_chapter,
        created_at: row.created_at,
    }
}

fn master_outline_branch_response(
    row: novelforge_store::master_outline::MasterOutlineBranchRow,
) -> MasterOutlineBranchResponse {
    MasterOutlineBranchResponse {
        id: row.id.to_string(),
        parent_outline_id: row.parent_outline_id.to_string(),
        label: row.label,
        status: row.status,
        merged_from_branch_id: row.merged_from_branch_id.map(|id| id.to_string()),
        parent_label: None,
        diff_summary: None,
        conflict_count: None,
        diff_items: Vec::new(),
        created_at: row.created_at,
    }
}

fn default_master_outline_arcs() -> Vec<ArcDto> {
    vec![
        default_master_outline_arc(1, "第一幕", 1, 15),
        default_master_outline_arc(2, "第二幕", 16, 30),
        default_master_outline_arc(3, "第三幕", 31, 45),
    ]
}

fn default_master_outline_arc(
    index: u32,
    title: &str,
    chapter_range_start: u32,
    chapter_range_end: u32,
) -> ArcDto {
    ArcDto {
        index,
        title: title.to_owned(),
        summary: "待细化".to_owned(),
        chapter_range_start: Some(chapter_range_start),
        chapter_range_end: Some(chapter_range_end),
        status: "Draft".to_owned(),
        beats: default_master_outline_beats(chapter_range_start, chapter_range_end),
    }
}

fn default_master_outline_beats(
    chapter_range_start: u32,
    chapter_range_end: u32,
) -> Vec<MasterBeatDto> {
    let midpoint = chapter_range_start + (chapter_range_end - chapter_range_start) / 2;
    vec![
        default_master_outline_beat("Setup", chapter_range_start, 0),
        default_master_outline_beat("Confrontation", midpoint, 1),
        default_master_outline_beat("Climax", chapter_range_end, 2),
    ]
}

fn default_master_outline_beat(
    beat_type: &str,
    chapter_slot: u32,
    sort_order: u32,
) -> MasterBeatDto {
    MasterBeatDto {
        beat_type: beat_type.to_owned(),
        chapter_slot: Some(chapter_slot),
        anchored: false,
        intensity: 0.5,
        summary: "待细化".to_owned(),
        constraints: Vec::new(),
        foreshadowing: Vec::new(),
        character_refs: Vec::new(),
        plotlines: Vec::new(),
        dependencies: Vec::new(),
        sort_order,
    }
}

fn normalize_master_outline_arcs(arcs: Vec<ArcDto>) -> Vec<ArcDto> {
    let arcs = if arcs.is_empty() {
        default_master_outline_arcs()
    } else {
        arcs
    };

    arcs.into_iter()
        .map(|mut arc| {
            if arc.beats.is_empty() {
                let start = arc.chapter_range_start.unwrap_or(1);
                let end = arc.chapter_range_end.unwrap_or(start + 2).max(start);
                arc.beats = default_master_outline_beats(start, end);
            }
            arc
        })
        .collect()
}

async fn master_outline_branch_response_with_summary(
    pool: &SqlitePool,
    novel_id: NovelId,
    parent: &novelforge_store::master_outline::MasterOutlineRow,
    parent_arcs: &[novelforge_store::master_outline::ArcRow],
    row: novelforge_store::master_outline::MasterOutlineBranchRow,
) -> anyhow::Result<MasterOutlineBranchResponse> {
    let branch_outline =
        novelforge_store::master_outline::load_master_outline_by_branch_id(pool, novel_id, row.id)
            .await
            .ok();
    let (diff_summary, diff_items) = if let Some(branch_outline) = branch_outline {
        let branch_arcs =
            novelforge_store::master_outline::list_arcs(pool, branch_outline.id).await?;
        let diff_items =
            outline_diff_items(pool, parent, &branch_outline, parent_arcs, &branch_arcs).await?;
        let first_arc = branch_arcs
            .first()
            .map(|arc| arc.title.as_str())
            .unwrap_or("暂无 Arc");
        (
            Some(format!(
                "{} → {}；首个 Arc：{}",
                parent.title, branch_outline.title, first_arc
            )),
            diff_items,
        )
    } else {
        (None, Vec::new())
    };
    let conflict_count = diff_items.len() as u32;

    let mut response = master_outline_branch_response(row);
    response.parent_label = Some(parent.title.clone());
    response.diff_summary = diff_summary;
    response.conflict_count = Some(conflict_count);
    response.diff_items = diff_items;
    Ok(response)
}

async fn outline_diff_items(
    pool: &SqlitePool,
    parent: &novelforge_store::master_outline::MasterOutlineRow,
    branch: &novelforge_store::master_outline::MasterOutlineRow,
    parent_arcs: &[novelforge_store::master_outline::ArcRow],
    branch_arcs: &[novelforge_store::master_outline::ArcRow],
) -> anyhow::Result<Vec<MasterOutlineBranchDiffItem>> {
    let mut items = Vec::new();
    if parent.title != branch.title {
        items.push(MasterOutlineBranchDiffItem {
            kind: "outline_title".to_owned(),
            label: "总纲标题".to_owned(),
            before: parent.title.clone(),
            after: branch.title.clone(),
        });
    }

    items.extend(
        parent_arcs
            .iter()
            .zip(branch_arcs.iter())
            .filter(|(parent_arc, branch_arc)| parent_arc.title != branch_arc.title)
            .map(|(parent_arc, branch_arc)| MasterOutlineBranchDiffItem {
                kind: "arc_title".to_owned(),
                label: format!("Arc {}", parent_arc.arc_index),
                before: parent_arc.title.clone(),
                after: branch_arc.title.clone(),
            }),
    );

    items.extend(
        parent_arcs
            .iter()
            .skip(branch_arcs.len())
            .map(|parent_arc| MasterOutlineBranchDiffItem {
                kind: "arc_removed".to_owned(),
                label: format!("Arc {}", parent_arc.arc_index),
                before: parent_arc.title.clone(),
                after: String::new(),
            }),
    );
    items.extend(
        branch_arcs
            .iter()
            .skip(parent_arcs.len())
            .map(|branch_arc| MasterOutlineBranchDiffItem {
                kind: "arc_added".to_owned(),
                label: format!("Arc {}", branch_arc.arc_index),
                before: String::new(),
                after: branch_arc.title.clone(),
            }),
    );

    for (parent_arc, branch_arc) in parent_arcs.iter().zip(branch_arcs.iter()) {
        let parent_beats =
            novelforge_store::master_outline::list_master_beats(pool, parent_arc.id).await?;
        let branch_beats =
            novelforge_store::master_outline::list_master_beats(pool, branch_arc.id).await?;
        for (parent_beat, branch_beat) in parent_beats.iter().zip(branch_beats.iter()) {
            let beat_label = format!(
                "Arc {} / Beat {}",
                parent_arc.arc_index,
                parent_beat.sort_order + 1
            );
            if parent_beat.summary != branch_beat.summary {
                items.push(MasterOutlineBranchDiffItem {
                    kind: "beat_summary".to_owned(),
                    label: beat_label.clone(),
                    before: parent_beat.summary.clone(),
                    after: branch_beat.summary.clone(),
                });
            }
            if parent_beat.beat_type != branch_beat.beat_type {
                items.push(MasterOutlineBranchDiffItem {
                    kind: "beat_type".to_owned(),
                    label: beat_label.clone(),
                    before: parent_beat.beat_type.clone(),
                    after: branch_beat.beat_type.clone(),
                });
            }
            if parent_beat.chapter_slot != branch_beat.chapter_slot {
                items.push(MasterOutlineBranchDiffItem {
                    kind: "beat_chapter_slot".to_owned(),
                    label: beat_label.clone(),
                    before: chapter_slot_diff_value(parent_beat.chapter_slot),
                    after: chapter_slot_diff_value(branch_beat.chapter_slot),
                });
            }
            push_json_array_item_diffs(
                &mut items,
                "beat_constraints",
                "beat_constraints_item",
                &beat_label,
                "constraints",
                &parent_beat.constraints_json,
                &branch_beat.constraints_json,
            );
            push_json_array_item_diffs(
                &mut items,
                "beat_foreshadowing",
                "beat_foreshadowing_item",
                &beat_label,
                "foreshadowing",
                &parent_beat.foreshadowing_json,
                &branch_beat.foreshadowing_json,
            );
            push_json_array_item_diffs(
                &mut items,
                "beat_character_refs",
                "beat_character_refs_item",
                &beat_label,
                "character_refs",
                &parent_beat.character_refs_json,
                &branch_beat.character_refs_json,
            );
            push_json_array_item_diffs(
                &mut items,
                "beat_plotlines",
                "beat_plotlines_item",
                &beat_label,
                "plotlines",
                &parent_beat.plotlines_json,
                &branch_beat.plotlines_json,
            );
        }
    }

    Ok(items)
}

fn push_string_diff(
    items: &mut Vec<MasterOutlineBranchDiffItem>,
    kind: &str,
    label: &str,
    before: &str,
    after: &str,
) {
    if before != after {
        items.push(MasterOutlineBranchDiffItem {
            kind: kind.to_owned(),
            label: label.to_owned(),
            before: before.to_owned(),
            after: after.to_owned(),
        });
    }
}

fn push_json_array_item_diffs(
    items: &mut Vec<MasterOutlineBranchDiffItem>,
    fallback_kind: &str,
    item_kind: &str,
    beat_label: &str,
    field_name: &str,
    before: &str,
    after: &str,
) {
    let Ok(before_items) = serde_json::from_str::<Vec<serde_json::Value>>(before) else {
        push_string_diff(items, fallback_kind, beat_label, before, after);
        return;
    };
    let Ok(after_items) = serde_json::from_str::<Vec<serde_json::Value>>(after) else {
        push_string_diff(items, fallback_kind, beat_label, before, after);
        return;
    };
    for index in 0..before_items.len().max(after_items.len()) {
        let before_item = before_items.get(index);
        let after_item = after_items.get(index);
        if before_item == after_item {
            continue;
        }
        push_json_value_diffs(
            items,
            item_kind,
            &format!("{beat_label} / {field_name}[{index}]"),
            before_item,
            after_item,
        );
    }
}

fn push_json_value_diffs(
    items: &mut Vec<MasterOutlineBranchDiffItem>,
    item_kind: &str,
    label: &str,
    before: Option<&serde_json::Value>,
    after: Option<&serde_json::Value>,
) {
    if before == after {
        return;
    }
    match (
        before.and_then(|value| value.as_object()),
        after.and_then(|value| value.as_object()),
    ) {
        (Some(before_object), Some(after_object)) => {
            let mut keys = before_object
                .keys()
                .chain(after_object.keys())
                .collect::<Vec<_>>();
            keys.sort();
            keys.dedup();
            for key in keys {
                push_json_value_diffs(
                    items,
                    item_kind,
                    &format!("{label}.{key}"),
                    before_object.get(key),
                    after_object.get(key),
                );
            }
        }
        _ => match (
            before.and_then(|value| value.as_array()),
            after.and_then(|value| value.as_array()),
        ) {
            (Some(before_array), Some(after_array)) => {
                for index in 0..before_array.len().max(after_array.len()) {
                    push_json_value_diffs(
                        items,
                        item_kind,
                        &format!("{label}[{index}]"),
                        before_array.get(index),
                        after_array.get(index),
                    );
                }
            }
            _ => items.push(MasterOutlineBranchDiffItem {
                kind: item_kind.to_owned(),
                label: label.to_owned(),
                before: diff_value_display(before),
                after: diff_value_display(after),
            }),
        },
    }
}

fn diff_value_display(value: Option<&serde_json::Value>) -> String {
    value
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| value.map(|value| value.to_string()).unwrap_or_default())
}

fn chapter_slot_diff_value(value: Option<u32>) -> String {
    value.map(|value| value.to_string()).unwrap_or_default()
}

async fn save_master_outline(
    pool: &SqlitePool,
    novel_id: NovelId,
    title: String,
    premise: String,
    ending_anchor: String,
    arcs: Vec<ArcDto>,
) -> anyhow::Result<MasterOutlineResponse> {
    let now = now_rfc3339();
    let arcs = normalize_master_outline_arcs(arcs);
    let current_outline =
        novelforge_store::master_outline::load_active_master_outline(pool, novel_id).await?;
    let version = current_outline
        .as_ref()
        .map(|outline| outline.version + 1)
        .unwrap_or(1);
    if current_outline.is_some() {
        novelforge_store::master_outline::archive_active_master_outlines(pool, novel_id).await?;
    }
    let outline_id = Uuid::now_v7();
    let outline = novelforge_store::master_outline::MasterOutlineRow {
        id: outline_id,
        novel_id,
        branch_id: None,
        version,
        title: title.trim().to_owned(),
        premise: premise.trim().to_owned(),
        ending_anchor: ending_anchor.trim().to_owned(),
        status: "Active".to_owned(),
        created_at: now.clone(),
        updated_at: now.clone(),
    };

    let mut arcs_with_beats = Vec::with_capacity(arcs.len());
    for arc in &arcs {
        let arc_id = Uuid::now_v7();
        let arc_row = novelforge_store::master_outline::ArcRow {
            id: arc_id,
            outline_id,
            arc_index: arc.index,
            title: arc.title.clone(),
            summary: arc.summary.clone(),
            chapter_range_start: arc.chapter_range_start,
            chapter_range_end: arc.chapter_range_end,
            status: arc.status.clone(),
            created_at: now.clone(),
            updated_at: now.clone(),
        };

        let mut beat_rows = Vec::with_capacity(arc.beats.len());
        for beat in &arc.beats {
            let beat_row = beat_row_from_dto(arc_id, beat, &now)?;
            beat_rows.push(beat_row);
        }
        arcs_with_beats.push((arc_row, beat_rows));
    }

    novelforge_store::master_outline::insert_master_outline_tree_with_event(
        pool,
        &outline,
        &arcs_with_beats,
    )
    .await?;

    let response = master_outline_response(outline.clone(), arcs);
    let outline_json = serde_json::json!({
        "outline": response,
        "trigger": "manual_upsert",
    });
    novelforge_store::master_outline::insert_master_outline_snapshot_with_event(
        pool,
        novel_id,
        &novelforge_store::master_outline::MasterOutlineSnapshotRow {
            id: Uuid::now_v7(),
            outline_id: outline.id,
            snapshot_type: "manual".to_owned(),
            triggered_by_chapter: None,
            outline_json: outline_json.to_string(),
            created_at: now,
        },
    )
    .await?;

    Ok(response)
}

async fn restore_master_outline_from_snapshot(
    pool: &SqlitePool,
    novel_id: NovelId,
    request: UpsertMasterOutlineRequest,
) -> anyhow::Result<MasterOutlineResponse> {
    save_master_outline(
        pool,
        novel_id,
        request.title,
        request.premise,
        request.ending_anchor,
        request.arcs,
    )
    .await
}

fn master_outline_request_from_snapshot_json(
    outline_json: &str,
) -> anyhow::Result<UpsertMasterOutlineRequest> {
    let value = serde_json::from_str::<serde_json::Value>(outline_json)?;
    if value.get("title").is_some()
        && value.get("premise").is_some()
        && value.get("ending_anchor").is_some()
    {
        return Ok(serde_json::from_value::<UpsertMasterOutlineRequest>(value)?);
    }

    let Some(outline) = value.get("outline").cloned() else {
        anyhow::bail!("outline snapshot JSON is missing outline payload");
    };
    let response = serde_json::from_value::<MasterOutlineResponse>(outline)?;
    Ok(UpsertMasterOutlineRequest {
        title: response.title,
        premise: response.premise,
        ending_anchor: response.ending_anchor,
        arcs: response.arcs,
    })
}

fn beat_row_from_dto(
    arc_id: Uuid,
    beat: &MasterBeatDto,
    now: &str,
) -> anyhow::Result<novelforge_store::master_outline::MasterBeatRow> {
    Ok(novelforge_store::master_outline::MasterBeatRow {
        id: Uuid::now_v7(),
        arc_id,
        beat_type: beat.beat_type.clone(),
        chapter_slot: beat.chapter_slot,
        anchored: beat.anchored,
        intensity: beat.intensity as f64,
        summary: beat.summary.clone(),
        constraints_json: serde_json::to_string(&beat.constraints)?,
        foreshadowing_json: serde_json::to_string(&beat.foreshadowing)?,
        character_refs_json: serde_json::to_string(&beat.character_refs)?,
        plotlines_json: serde_json::to_string(&beat.plotlines)?,
        dependencies_json: serde_json::to_string(&beat.dependencies)?,
        sort_order: beat.sort_order,
        created_at: now.to_owned(),
        updated_at: now.to_owned(),
    })
}

async fn load_arc_dtos(pool: &SqlitePool, outline_id: Uuid) -> anyhow::Result<Vec<ArcDto>> {
    let arcs = novelforge_store::master_outline::list_arcs(pool, outline_id).await?;
    let mut dtos = Vec::with_capacity(arcs.len());

    for arc in arcs {
        let beats = novelforge_store::master_outline::list_master_beats(pool, arc.id)
            .await?
            .into_iter()
            .map(beat_dto_from_row)
            .collect::<anyhow::Result<Vec<_>>>()?;

        dtos.push(ArcDto {
            index: arc.arc_index,
            title: arc.title,
            summary: arc.summary,
            chapter_range_start: arc.chapter_range_start,
            chapter_range_end: arc.chapter_range_end,
            status: arc.status,
            beats,
        });
    }

    Ok(dtos)
}

fn arc_dtos_from_rows(
    arcs_with_beats: &[(
        novelforge_store::master_outline::ArcRow,
        Vec<novelforge_store::master_outline::MasterBeatRow>,
    )],
) -> anyhow::Result<Vec<ArcDto>> {
    arcs_with_beats
        .iter()
        .map(|(arc, beats)| {
            let beats = beats
                .iter()
                .cloned()
                .map(beat_dto_from_row)
                .collect::<anyhow::Result<Vec<_>>>()?;
            Ok(ArcDto {
                index: arc.arc_index,
                title: arc.title.clone(),
                summary: arc.summary.clone(),
                chapter_range_start: arc.chapter_range_start,
                chapter_range_end: arc.chapter_range_end,
                status: arc.status.clone(),
                beats,
            })
        })
        .collect()
}

fn beat_dto_from_row(
    row: novelforge_store::master_outline::MasterBeatRow,
) -> anyhow::Result<MasterBeatDto> {
    Ok(MasterBeatDto {
        beat_type: row.beat_type,
        chapter_slot: row.chapter_slot,
        anchored: row.anchored,
        intensity: row.intensity as f32,
        summary: row.summary,
        constraints: serde_json::from_str(&row.constraints_json)?,
        foreshadowing: serde_json::from_str(&row.foreshadowing_json)?,
        character_refs: serde_json::from_str(&row.character_refs_json)?,
        plotlines: serde_json::from_str(&row.plotlines_json)?,
        dependencies: serde_json::from_str(&row.dependencies_json)?,
        sort_order: row.sort_order,
    })
}

fn world_bible_row_from_request(
    novel_id: NovelId,
    request: UpsertWorldBibleRequest,
    version: u32,
) -> anyhow::Result<novelforge_store::world_bible::WorldBibleRow> {
    Ok(novelforge_store::world_bible::WorldBibleRow {
        novel_id,
        settings_json: serde_json::to_string(&request.settings)?,
        rules_json: serde_json::to_string(&request.rules)?,
        locations_json: serde_json::to_string(&request.locations)?,
        timeline_json: serde_json::to_string(&request.timeline)?,
        version,
        updated_at: now_rfc3339(),
    })
}

async fn auto_bind_world_rules_to_outline(
    pool: &SqlitePool,
    novel_id: NovelId,
    world_bible: &novelforge_store::world_bible::WorldBibleRow,
) -> anyhow::Result<()> {
    let rules = serde_json::from_str::<Vec<serde_json::Value>>(&world_bible.rules_json)?;
    let auto_bind_rules = rules
        .into_iter()
        .filter(|rule| {
            rule.get("auto_bind_beats")
                .and_then(|value| value.as_bool())
                .unwrap_or(false)
        })
        .filter_map(|mut rule| {
            let id = rule.get("id")?.as_str()?.trim().to_owned();
            let description = rule.get("description")?.as_str()?.trim().to_owned();
            if id.is_empty() || description.is_empty() {
                return None;
            }
            let object = rule.as_object_mut()?;
            object.remove("id");
            object.remove("description");
            object.remove("auto_bind_beats");
            object.insert("auto_bound".to_owned(), serde_json::Value::Bool(true));
            Some(AutoBindWorldRule {
                id,
                description,
                params: object.clone(),
            })
        })
        .collect::<Vec<_>>();
    if auto_bind_rules.is_empty() {
        return Ok(());
    }

    let Some(outline) =
        novelforge_store::master_outline::load_active_master_outline(pool, novel_id).await?
    else {
        return Ok(());
    };
    let now = now_rfc3339();
    let updated_outline = novelforge_store::master_outline::MasterOutlineRow {
        id: Uuid::now_v7(),
        novel_id,
        branch_id: outline.branch_id,
        version: outline.version + 1,
        title: outline.title,
        premise: outline.premise,
        ending_anchor: outline.ending_anchor,
        status: "Active".to_owned(),
        created_at: now.clone(),
        updated_at: now.clone(),
    };

    let mut changed = false;
    let mut arcs_with_beats = Vec::new();
    for arc in novelforge_store::master_outline::list_arcs(pool, outline.id).await? {
        let updated_arc = novelforge_store::master_outline::ArcRow {
            id: Uuid::now_v7(),
            outline_id: updated_outline.id,
            arc_index: arc.arc_index,
            title: arc.title,
            summary: arc.summary,
            chapter_range_start: arc.chapter_range_start,
            chapter_range_end: arc.chapter_range_end,
            status: arc.status,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        let mut updated_beats = Vec::new();
        for beat in novelforge_store::master_outline::list_master_beats(pool, arc.id).await? {
            let (constraints_json, beat_changed) =
                auto_bind_constraints_json(&beat, &auto_bind_rules)?;
            changed |= beat_changed;
            updated_beats.push(novelforge_store::master_outline::MasterBeatRow {
                id: Uuid::now_v7(),
                arc_id: updated_arc.id,
                beat_type: beat.beat_type,
                chapter_slot: beat.chapter_slot,
                anchored: beat.anchored,
                intensity: beat.intensity,
                summary: beat.summary,
                constraints_json,
                foreshadowing_json: beat.foreshadowing_json,
                character_refs_json: beat.character_refs_json,
                plotlines_json: beat.plotlines_json,
                dependencies_json: beat.dependencies_json,
                sort_order: beat.sort_order,
                created_at: now.clone(),
                updated_at: now.clone(),
            });
        }
        arcs_with_beats.push((updated_arc, updated_beats));
    }

    if !changed {
        return Ok(());
    }
    novelforge_store::master_outline::archive_active_master_outlines(pool, novel_id).await?;
    novelforge_store::master_outline::insert_master_outline_tree_with_event(
        pool,
        &updated_outline,
        &arcs_with_beats,
    )
    .await?;

    let outline_json = serde_json::json!({
        "outline": master_outline_response(
            updated_outline.clone(),
            arc_dtos_from_rows(&arcs_with_beats)?,
        ),
        "trigger": "world_rule_auto_bind",
        "world_bible_version": world_bible.version,
    });
    novelforge_store::master_outline::insert_master_outline_snapshot_with_event(
        pool,
        novel_id,
        &novelforge_store::master_outline::MasterOutlineSnapshotRow {
            id: Uuid::now_v7(),
            outline_id: updated_outline.id,
            snapshot_type: "auto_world_rule_bind".to_owned(),
            triggered_by_chapter: None,
            outline_json: outline_json.to_string(),
            created_at: now,
        },
    )
    .await?;
    Ok(())
}

fn auto_bind_constraints_json(
    beat: &novelforge_store::master_outline::MasterBeatRow,
    rules: &[AutoBindWorldRule],
) -> anyhow::Result<(String, bool)> {
    let mut constraints =
        serde_json::from_str::<Vec<serde_json::Value>>(&beat.constraints_json).unwrap_or_default();
    let mut changed = false;
    for rule in rules {
        if !world_rule_matches_beat(&rule.description, &beat.summary) {
            continue;
        }
        let kind = format!("WorldRule({})", rule.id);
        if constraints.iter().any(|constraint| {
            constraint.get("kind").and_then(|value| value.as_str()) == Some(&kind)
        }) {
            continue;
        }
        constraints.push(serde_json::json!({
            "kind": kind,
            "description": rule.description,
            "params": rule.params
        }));
        changed = true;
    }

    Ok((serde_json::to_string(&constraints)?, changed))
}

fn world_rule_matches_beat(description: &str, beat_summary: &str) -> bool {
    if beat_summary.contains(description) {
        return true;
    }
    description
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|token| token.chars().count() >= 2)
        .any(|token| beat_summary.contains(token))
        || description_bigrams(description).any(|token| beat_summary.contains(&token))
}

fn description_bigrams(description: &str) -> impl Iterator<Item = String> + '_ {
    let chars = description.chars().collect::<Vec<_>>();
    (0..chars.len().saturating_sub(1)).map(move |index| chars[index..index + 2].iter().collect())
}

fn world_bible_response(row: novelforge_store::world_bible::WorldBibleRow) -> WorldBibleResponse {
    WorldBibleResponse {
        novel_id: row.novel_id,
        settings: serde_json::from_str(&row.settings_json).unwrap_or_default(),
        rules: serde_json::from_str(&row.rules_json).unwrap_or_default(),
        locations: serde_json::from_str(&row.locations_json).unwrap_or_default(),
        timeline: serde_json::from_str(&row.timeline_json).unwrap_or_default(),
        version: row.version,
    }
}

fn character_row_from_request(
    novel_id: NovelId,
    request: CreateCharacterRequest,
) -> anyhow::Result<novelforge_store::characters::CharacterRow> {
    Ok(novelforge_store::characters::CharacterRow {
        id: Uuid::now_v7(),
        novel_id,
        name: request.name,
        aliases_json: serde_json::to_string(&request.aliases)?,
        role: request.role,
        traits_json: serde_json::to_string(&request.traits)?,
        relationships_json: serde_json::to_string(&request.relationships)?,
        arc_stage: request.arc_stage,
        arc_beats_json: serde_json::to_string(&request.arc_beats)?,
        rule_bindings_json: serde_json::to_string(&request.rule_bindings)?,
        first_appearance_chapter: request.first_appearance_chapter,
        status: request.status,
        died_in_chapter: request.died_in_chapter,
        updated_at: now_rfc3339(),
    })
}

fn character_response(row: novelforge_store::characters::CharacterRow) -> CharacterResponse {
    CharacterResponse {
        id: row.id.to_string(),
        novel_id: row.novel_id,
        name: row.name,
        aliases: serde_json::from_str(&row.aliases_json).unwrap_or_default(),
        role: row.role,
        traits: serde_json::from_str(&row.traits_json).unwrap_or_default(),
        relationships: serde_json::from_str(&row.relationships_json).unwrap_or_default(),
        arc_stage: row.arc_stage,
        arc_beats: serde_json::from_str(&row.arc_beats_json).unwrap_or_default(),
        rule_bindings: serde_json::from_str(&row.rule_bindings_json).unwrap_or_default(),
        first_appearance_chapter: row.first_appearance_chapter,
        status: row.status,
        died_in_chapter: row.died_in_chapter,
    }
}

fn production_mode_str(
    mode: novelforge_engine::series::controller::ProductionMode,
) -> &'static str {
    match mode {
        novelforge_engine::series::controller::ProductionMode::SingleChapterFallback => {
            "single_chapter_fallback"
        }
        novelforge_engine::series::controller::ProductionMode::SeriesClosedLoop => {
            "series_closed_loop"
        }
    }
}

fn production_stage_str(
    stage: novelforge_engine::series::controller::ProductionStage,
) -> &'static str {
    match stage {
        novelforge_engine::series::controller::ProductionStage::Plan => "plan",
        novelforge_engine::series::controller::ProductionStage::Draft => "draft",
        novelforge_engine::series::controller::ProductionStage::Review => "review",
        novelforge_engine::series::controller::ProductionStage::Polish => "polish",
        novelforge_engine::series::controller::ProductionStage::Publish => "publish",
        novelforge_engine::series::controller::ProductionStage::PausedForHuman => {
            "paused_for_human"
        }
    }
}

fn intervention_point_from_str(
    value: &str,
) -> Option<novelforge_engine::series::controller::InterventionPoint> {
    match value {
        "master_outline" => {
            Some(novelforge_engine::series::controller::InterventionPoint::MasterOutline)
        }
        "outline_expansion" => {
            Some(novelforge_engine::series::controller::InterventionPoint::OutlineExpansion)
        }
        "pacing_allocation" => {
            Some(novelforge_engine::series::controller::InterventionPoint::PacingAllocation)
        }
        "plotline_scheduling" => {
            Some(novelforge_engine::series::controller::InterventionPoint::PlotlineScheduling)
        }
        "character_change" => {
            Some(novelforge_engine::series::controller::InterventionPoint::CharacterChange)
        }
        "deviation_review" => {
            Some(novelforge_engine::series::controller::InterventionPoint::DeviationReview)
        }
        "outline_rollback" => {
            Some(novelforge_engine::series::controller::InterventionPoint::OutlineRollback)
        }
        "branch_switch" => {
            Some(novelforge_engine::series::controller::InterventionPoint::BranchSwitch)
        }
        "revision_arbitration" => {
            Some(novelforge_engine::series::controller::InterventionPoint::RevisionArbitration)
        }
        _ => None,
    }
}

fn intervention_point_str(
    point: novelforge_engine::series::controller::InterventionPoint,
) -> &'static str {
    match point {
        novelforge_engine::series::controller::InterventionPoint::MasterOutline => "master_outline",
        novelforge_engine::series::controller::InterventionPoint::OutlineExpansion => {
            "outline_expansion"
        }
        novelforge_engine::series::controller::InterventionPoint::PacingAllocation => {
            "pacing_allocation"
        }
        novelforge_engine::series::controller::InterventionPoint::PlotlineScheduling => {
            "plotline_scheduling"
        }
        novelforge_engine::series::controller::InterventionPoint::CharacterChange => {
            "character_change"
        }
        novelforge_engine::series::controller::InterventionPoint::DeviationReview => {
            "deviation_review"
        }
        novelforge_engine::series::controller::InterventionPoint::OutlineRollback => {
            "outline_rollback"
        }
        novelforge_engine::series::controller::InterventionPoint::BranchSwitch => "branch_switch",
        novelforge_engine::series::controller::InterventionPoint::RevisionArbitration => {
            "revision_arbitration"
        }
    }
}

fn intervention_action_str(
    action: novelforge_engine::series::controller::InterventionAction,
) -> &'static str {
    match action {
        novelforge_engine::series::controller::InterventionAction::Approve => "approve",
        novelforge_engine::series::controller::InterventionAction::Modify => "modify",
        novelforge_engine::series::controller::InterventionAction::Reject => "reject",
        novelforge_engine::series::controller::InterventionAction::ReviseChapter => {
            "revise_chapter"
        }
        novelforge_engine::series::controller::InterventionAction::UpdateOutline => {
            "update_outline"
        }
        novelforge_engine::series::controller::InterventionAction::Ignore => "ignore",
        novelforge_engine::series::controller::InterventionAction::RestoreSnapshot => {
            "restore_snapshot"
        }
        novelforge_engine::series::controller::InterventionAction::SwitchBranch => "switch_branch",
        novelforge_engine::series::controller::InterventionAction::OverrideFalsePositive => {
            "override_false_positive"
        }
    }
}

fn is_valid_intervention_decision(value: &str) -> bool {
    matches!(
        value,
        "approve"
            | "modify"
            | "reject"
            | "revise_chapter"
            | "update_outline"
            | "ignore"
            | "restore_snapshot"
            | "switch_branch"
            | "override_false_positive"
    )
}

fn intervention_response(
    row: novelforge_store::interventions::InterventionRow,
) -> serde_json::Result<InterventionResponse> {
    Ok(InterventionResponse {
        id: row.id.to_string(),
        point: row.point,
        label: row.label,
        description: row.description,
        actions: serde_json::from_str(&row.actions_json)?,
        status: row.status,
        decision: row.decision,
        decision_note: row.decision_note,
    })
}

fn deviation_intervention_response(
    deviation: novelforge_store::plotlines::DeviationLogRow,
) -> InterventionResponse {
    InterventionResponse {
        id: format!("deviation:{}", deviation.id),
        point: "deviation_review".to_owned(),
        label: "反向校验偏差".to_owned(),
        description: format!(
            "{}：{}（{}）",
            deviation.category, deviation.description, deviation.severity
        ),
        actions: vec![
            "revise_chapter".to_owned(),
            "update_outline".to_owned(),
            "ignore".to_owned(),
        ],
        status: "pending".to_owned(),
        decision: None,
        decision_note: None,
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

/// 返回跨语言稳定的只读工作台快照。写操作仍通过既有领域路由完成。
pub async fn novel_workbench_snapshot(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return workbench_error(
            StatusCode::BAD_REQUEST,
            "INVALID_NOVEL_ID",
            "小说 ID 格式无效",
            false,
        );
    };
    let novel_id = NovelId(uuid);
    let Some(read_model) =
        (match novelforge_engine::product_runtime::load_read_model(&state.pool, novel_id).await {
            Ok(model) => model,
            Err(error) => {
                tracing::error!(error = %error, "failed to load novel workbench snapshot");
                return workbench_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "WORKBENCH_UNAVAILABLE",
                    "小说工作台暂时不可用",
                    true,
                );
            }
        })
    else {
        return workbench_error(
            StatusCode::NOT_FOUND,
            "NOVEL_NOT_FOUND",
            "小说不存在",
            false,
        );
    };
    match load_workbench_snapshot(&state.pool, novel_id, read_model).await {
        Ok(snapshot) => (StatusCode::OK, Json(snapshot)).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to aggregate novel workbench snapshot");
            workbench_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "WORKBENCH_UNAVAILABLE",
                "小说工作台暂时不可用",
                true,
            )
        }
    }
}

async fn load_workbench_snapshot(
    pool: &SqlitePool,
    novel_id: NovelId,
    read_model: CurrentReadModel,
) -> anyhow::Result<WorkbenchSnapshot> {
    let event_store = novelforge_store::EventStore::new(pool.clone());
    let (
        stored_chapters,
        guided_setup,
        world_bible,
        characters,
        plotlines,
        interventions,
        events,
        latest_job,
        active_outline,
    ) = tokio::try_join!(
        novelforge_store::chapters::list_chapters(pool, novel_id),
        novelforge_store::guided_setup::load_guided_setup_draft(pool, novel_id),
        novelforge_store::world_bible::load_world_bible(pool, novel_id),
        novelforge_store::characters::list_characters(pool, novel_id),
        novelforge_store::plotlines::list_plot_lines(pool, novel_id),
        novelforge_store::interventions::list_interventions_for_novel(pool, novel_id),
        event_store.load_all(novel_id),
        async {
            let row = sqlx::query_as::<_, (String, String, Option<String>)>(
                r#"
                SELECT job_id, status, payload_json
                FROM jobs
                WHERE novel_id = ?
                ORDER BY updated_at DESC, job_id DESC
                LIMIT 1
                "#,
            )
            .bind(novel_id.0.to_string())
            .fetch_optional(pool)
            .await?;
            Ok::<_, anyhow::Error>(row)
        },
        novelforge_store::master_outline::load_active_master_outline(pool, novel_id),
    )?;

    let pending_intervention = interventions
        .iter()
        .rev()
        .find(|row| row.status == "pending");
    let decision_cards = pending_intervention
        .map(|row| {
            let actions = serde_json::from_str::<Vec<String>>(&row.actions_json)
                .unwrap_or_default()
                .into_iter()
                .enumerate()
                .map(|(index, action)| DecisionAction {
                    id: format!("{}:{action}", row.id),
                    action: action.clone(),
                    label: intervention_action_label(&action),
                    tone: if index == 0 { "primary" } else { "secondary" }.to_owned(),
                })
                .collect();
            DecisionCard {
                id: format!("intervention-card:{}", row.id),
                title: row.label.clone(),
                body: row.description.clone(),
                agent_kind: "director".to_owned(),
                actions,
            }
        })
        .into_iter()
        .collect();

    let chapters = if stored_chapters.is_empty() {
        if read_model.chapter_draft.chapter_text.is_empty() {
            Vec::new()
        } else {
            vec![ChapterSnapshot {
                id: read_model.chapter_draft.chapter_id.0.to_string(),
                number: 1,
                title: "第一章".to_owned(),
                status: if read_model.chapter_draft.chapter_text.is_empty() {
                    "planned"
                } else {
                    "drafted"
                }
                .to_owned(),
                content: (!read_model.chapter_draft.chapter_text.is_empty())
                    .then_some(read_model.chapter_draft.chapter_text.clone()),
            }]
        }
    } else {
        stored_chapters
            .into_iter()
            .map(|chapter| ChapterSnapshot {
                id: chapter.chapter_id.0.to_string(),
                number: chapter.chapter_index,
                title: chapter.title,
                status: chapter.status,
                content: chapter.content.or(chapter.draft),
            })
            .collect()
    };

    let dossier_draft = guided_setup
        .as_ref()
        .and_then(|row| serde_json::from_str::<serde_json::Value>(&row.draft_json).ok())
        .unwrap_or_else(|| default_legacy_dossier_with_premise(""));
    let world = dossier_draft
        .get("legacy_world_bible")
        .cloned()
        .or_else(|| {
            world_bible.map(|row| {
                serde_json::json!({
                    "settings": parse_stored_json(&row.settings_json),
                    "rules": parse_stored_json(&row.rules_json),
                    "locations": parse_stored_json(&row.locations_json),
                    "timeline": parse_stored_json(&row.timeline_json),
                    "version": row.version,
                    "updated_at": row.updated_at,
                })
            })
        })
        .unwrap_or_else(|| serde_json::json!({"rules": [], "locations": [], "timeline": []}));
    let character_values = dossier_draft
        .get("legacy_characters")
        .cloned()
        .unwrap_or_else(|| {
            serde_json::Value::Array(
                characters
                    .into_iter()
                    .map(|row| {
                        serde_json::json!({
                            "id": row.id,
                            "name": row.name,
                            "aliases": parse_stored_json(&row.aliases_json),
                            "role": row.role,
                            "traits": parse_stored_json(&row.traits_json),
                            "relationships": parse_stored_json(&row.relationships_json),
                            "arc_stage": row.arc_stage,
                            "arc_beats": parse_stored_json(&row.arc_beats_json),
                            "rule_bindings": parse_stored_json(&row.rule_bindings_json),
                            "status": row.status,
                        })
                    })
                    .collect::<Vec<_>>(),
            )
        });
    let plotline_values = dossier_draft
        .get("legacy_plotlines")
        .cloned()
        .unwrap_or_else(|| {
            serde_json::Value::Array(
                plotlines
                    .into_iter()
                    .map(|row| {
                        serde_json::json!({
                            "id": row.id,
                            "name": row.name,
                            "type": row.line_type,
                            "priority": row.priority,
                            "status": row.status,
                            "last_chapter_progressed": row.last_chapter_progressed,
                            "forget_risk_score": row.forget_risk_score,
                            "notes": parse_stored_json(&row.notes_json),
                        })
                    })
                    .collect::<Vec<_>>(),
            )
        });

    let outline = if let Some(outline) = dossier_draft.get("legacy_outline").cloned() {
        outline
    } else if let Some(outline) = active_outline {
        let arcs = novelforge_store::master_outline::list_arcs(pool, outline.id).await?;
        let mut arc_values = Vec::with_capacity(arcs.len());
        for arc in arcs {
            let beats = novelforge_store::master_outline::list_master_beats(pool, arc.id).await?;
            let beat_values = beats
                .into_iter()
                .map(|beat| {
                    serde_json::json!({
                        "id": beat.id,
                        "arc_id": beat.arc_id,
                        "beat_type": beat.beat_type,
                        "chapter_slot": beat.chapter_slot,
                        "anchored": beat.anchored,
                        "intensity": beat.intensity,
                        "summary": beat.summary,
                        "constraints": parse_stored_json(&beat.constraints_json),
                        "foreshadowing": parse_stored_json(&beat.foreshadowing_json),
                        "character_refs": parse_stored_json(&beat.character_refs_json),
                        "plotlines": parse_stored_json(&beat.plotlines_json),
                        "dependencies": parse_stored_json(&beat.dependencies_json),
                        "sort_order": beat.sort_order,
                    })
                })
                .collect::<Vec<_>>();
            arc_values.push(serde_json::json!({
                "id": arc.id,
                "outline_id": arc.outline_id,
                "index": arc.arc_index,
                "title": arc.title,
                "summary": arc.summary,
                "chapter_range_start": arc.chapter_range_start,
                "chapter_range_end": arc.chapter_range_end,
                "status": arc.status,
                "beats": beat_values,
            }));
        }
        serde_json::json!({
            "outline_id": outline.id,
            "novel_id": outline.novel_id,
            "branch_id": outline.branch_id,
            "version": outline.version,
            "title": outline.title,
            "premise": outline.premise,
            "ending_anchor": outline.ending_anchor,
            "status": outline.status,
            "arcs": arc_values,
        })
    } else {
        serde_json::json!({
            "status": "empty",
            "premise": "",
            "acts": [],
            "beats": []
        })
    };

    let job = latest_job.map(|(id, status, payload_json)| {
        let payload = payload_json
            .as_deref()
            .map(parse_stored_json)
            .unwrap_or_else(|| serde_json::json!({}));
        JobSnapshot {
            id,
            kind: payload
                .get("workflow")
                .or_else(|| payload.get("job_kind"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("write_chapter")
                .to_owned(),
            idempotency_key: payload
                .get("idempotency_key")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned(),
            progress: job_progress(&status, &payload),
            status,
        }
    });
    let messages = workbench_messages_from_events(&events);
    let revision = workbench_revision_from_events(&events);
    let phase = if guided_setup.is_none() && job.is_none() && chapters.is_empty() {
        "setup_chat"
    } else if pending_intervention.is_some() {
        "paused"
    } else if job
        .as_ref()
        .is_some_and(|job| matches!(job.status.as_str(), "queued" | "running" | "processing"))
    {
        "writing"
    } else {
        match read_model.novel.status {
            novelforge_core::models::NovelStatus::Drafting => "drafting",
            novelforge_core::models::NovelStatus::Paused => "paused",
            novelforge_core::models::NovelStatus::Archived => "archived",
        }
    }
    .to_owned();

    Ok(WorkbenchSnapshot {
        contract_version: NOVEL_WORKBENCH_CONTRACT_VERSION.to_owned(),
        project_id: novel_id.0.to_string(),
        title: read_model.novel.title,
        phase,
        messages,
        decision_cards,
        job,
        chapters,
        dossier: serde_json::json!({
            "target_reader": read_model.author_intent.target_reader,
            "long_term_promise": read_model.author_intent.long_term_promise,
            "current_step": guided_setup.and_then(|row| row.current_step),
            "draft": dossier_draft,
        }),
        context: serde_json::json!({
            "outline": outline,
            "world": world.clone(),
            "world_rules": world.get("rules").cloned().unwrap_or_else(|| serde_json::json!([])),
            "characters": character_values,
            "plotlines": plotline_values,
        }),
        revision,
        intervention: pending_intervention.map(|row| InterventionSnapshot {
            id: row.id.to_string(),
            point: row.point.clone(),
            label: row.label.clone(),
            description: row.description.clone(),
            actions: serde_json::from_str(&row.actions_json).unwrap_or_default(),
            reason: row.description.clone(),
            status: row.status.clone(),
        }),
    })
}

fn parse_stored_json(raw: &str) -> serde_json::Value {
    serde_json::from_str(raw).unwrap_or_else(|_| serde_json::Value::String(raw.to_owned()))
}

fn intervention_action_label(action: &str) -> String {
    match action {
        "approve" => "通过",
        "modify" => "调整",
        "reject" => "拒绝",
        "revise_chapter" => "返修章节",
        "update_outline" => "更新总纲",
        "ignore" => "忽略",
        "restore_snapshot" => "恢复快照",
        "switch_branch" => "切换分支",
        "override_false_positive" => "标记误报",
        value => value,
    }
    .to_owned()
}

fn job_progress(status: &str, payload: &serde_json::Value) -> u8 {
    if let Some(progress) = payload.get("progress").and_then(serde_json::Value::as_u64) {
        return progress.min(100) as u8;
    }
    match status {
        "completed" => 100,
        "running" | "processing" => 50,
        _ => 0,
    }
}

fn workbench_messages_from_events(
    events: &[novelforge_core::events::EventEnvelope],
) -> Vec<AgentMessage> {
    events
        .iter()
        .filter(|event| {
            event.event_type == novelforge_core::events::DomainEventType::LlmCallRecorded
        })
        .map(|event| {
            let operation = event.payload_json["operation"]
                .as_str()
                .unwrap_or("agent:unknown");
            let (role, task) = operation.split_once(':').unwrap_or(("agent", operation));
            let status = event.payload_json["status"].as_str().unwrap_or("completed");
            AgentMessage {
                id: event.event_id.0.to_string(),
                role: role.to_owned(),
                status: status.to_owned(),
                content: event.payload_json["content"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        if status == "error" {
                            format!("{task} 执行失败")
                        } else {
                            format!("{task} 执行完成")
                        }
                    }),
                created_at: event
                    .created_at
                    .format(&time::format_description::well_known::Rfc3339)
                    .unwrap_or_else(|_| event.created_at.to_string()),
                questions: event.payload_json["questions"]
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default(),
                quick_replies: event.payload_json["quick_replies"]
                    .as_array()
                    .or_else(|| event.payload_json["quickReplies"].as_array())
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default(),
            }
        })
        .collect()
}

fn workbench_revision_from_events(
    events: &[novelforge_core::events::EventEnvelope],
) -> Option<RevisionSnapshot> {
    let mut hunks = Vec::<RevisionHunk>::new();
    let mut positions = HashMap::<String, usize>::new();
    let mut revision_id = None;

    for event in events {
        match event.event_type {
            novelforge_core::events::DomainEventType::RevisionHunkCreated => {
                let Some(id) = event.payload_json["hunk_id"].as_str() else {
                    continue;
                };
                revision_id = Some(format!("revision:{}", event.event_id.0));
                positions.insert(id.to_owned(), hunks.len());
                hunks.push(RevisionHunk {
                    id: id.to_owned(),
                    before: event.payload_json["before"]
                        .as_str()
                        .unwrap_or("")
                        .to_owned(),
                    after: event.payload_json["after"]
                        .as_str()
                        .unwrap_or("")
                        .to_owned(),
                    status: "pending".to_owned(),
                });
            }
            novelforge_core::events::DomainEventType::RevisionHunkApplied => {
                if let Some((index, action)) = event.payload_json["hunk_id"]
                    .as_str()
                    .and_then(|id| positions.get(id).copied())
                    .zip(event.payload_json["action"].as_str())
                {
                    hunks[index].status = match action {
                        "accept" => "accepted",
                        "revert" => "reverted",
                        value => value,
                    }
                    .to_owned();
                }
            }
            _ => {}
        }
    }

    revision_id.map(|id| RevisionSnapshot {
        status: if hunks.iter().any(|hunk| hunk.status == "pending") {
            "pending"
        } else {
            "completed"
        }
        .to_owned(),
        id,
        hunks,
    })
}

fn workbench_error(status: StatusCode, code: &str, message: &str, retryable: bool) -> Response {
    (
        status,
        Json(ApiErrorEnvelope {
            error: ContractApiError {
                code: code.to_owned(),
                message: message.to_owned(),
                details: None,
                trace_id: Uuid::now_v7().to_string(),
                retryable,
            },
        }),
    )
        .into_response()
}

fn legacy_api_error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(serde_json::json!({
            "error": {"code": code, "message": message, "details": []}
        })),
    )
        .into_response()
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

    if settings.provider_kind == "mock" {
        return Json(ProviderHealthResponse {
            status: "ready".to_owned(),
            provider_kind: settings.provider_kind,
            model: settings.model,
        })
        .into_response();
    }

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
    writer_provider_prompt_for_range(target_chars, target_chars)
}

fn writer_provider_prompt_for_range(min_chars: u32, max_chars: u32) -> String {
    let min_chars = min_chars.max(1);
    let max_chars = max_chars.max(min_chars);
    let scene_targets = scene_targets_for_chapter(max_chars)
        .into_iter()
        .map(|target| {
            format!(
                "{} {}: {}-{} Chinese characters",
                target.scene_key, target.structural_role, target.min_chars, target.max_chars
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let target_label = if min_chars == max_chars {
        format!("{max_chars}")
    } else {
        format!("{min_chars}-{max_chars}")
    };

    format!(
        r#"Draft one full xuanhuan chapter in three scenes.
Target {target_label} Chinese characters total for the whole chapter.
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

    #[test]
    fn chapter_plan_known_facts_extracts_world_bible_rules() {
        let plan = serde_json::json!({
            "world_bible_rules": [
                {
                    "id": "ember_scar",
                    "description": "火纹禁制只会在雨夜显形"
                },
                {
                    "name": "empty_rule",
                    "description": "  "
                },
                {
                    "key": "sect_rank",
                    "content": "外门弟子不得进入丹阁二层"
                }
            ]
        });

        let facts = chapter_plan_known_facts(&plan);

        assert_eq!(facts.len(), 2);
        assert_eq!(facts[0].key, "world_rule.ember_scar");
        assert_eq!(facts[0].value, "火纹禁制只会在雨夜显形");
        assert_eq!(facts[0].source, "world_bible");
        assert_eq!(facts[1].key, "world_rule.sect_rank");
        assert_eq!(facts[1].value, "外门弟子不得进入丹阁二层");
    }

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

    #[tokio::test]
    async fn v2_post_write_state_marks_satisfied_anchor_without_deviation() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter_id = ChapterId::new();
        let beat_id = Uuid::now_v7();
        novelforge_store::novels::insert_novel(
            &pool,
            novelforge_store::novels::NewNovel {
                novel_id,
                title: "九霄".to_owned(),
                genre: novelforge_core::models::GenreId("xianxia".to_owned()),
                target_reader: "修仙读者".to_owned(),
                long_term_promise: "站上九霄".to_owned(),
            },
        )
        .await
        .unwrap();
        let outline_id = Uuid::now_v7();
        let arc_id = Uuid::now_v7();
        let now = "2026-07-03T00:00:00Z".to_owned();
        novelforge_store::master_outline::insert_master_outline(
            &pool,
            &novelforge_store::master_outline::MasterOutlineRow {
                id: outline_id,
                novel_id,
                branch_id: None,
                version: 1,
                title: "总纲".to_owned(),
                premise: "深渊觉醒".to_owned(),
                ending_anchor: "站上九霄".to_owned(),
                status: "Active".to_owned(),
                created_at: now.clone(),
                updated_at: now.clone(),
            },
        )
        .await
        .unwrap();
        novelforge_store::master_outline::insert_arc(
            &pool,
            &novelforge_store::master_outline::ArcRow {
                id: arc_id,
                outline_id,
                arc_index: 1,
                title: "第一卷".to_owned(),
                summary: "深渊觉醒".to_owned(),
                chapter_range_start: Some(1),
                chapter_range_end: Some(10),
                status: "Draft".to_owned(),
                created_at: now.clone(),
                updated_at: now.clone(),
            },
        )
        .await
        .unwrap();
        novelforge_store::master_outline::insert_master_beat(
            &pool,
            &novelforge_store::master_outline::MasterBeatRow {
                id: beat_id,
                arc_id,
                beat_type: "Setup".to_owned(),
                chapter_slot: Some(1),
                anchored: true,
                intensity: 0.5,
                summary: "深渊传承".to_owned(),
                constraints_json: "[]".to_owned(),
                foreshadowing_json: "[]".to_owned(),
                character_refs_json: "[]".to_owned(),
                plotlines_json: "[]".to_owned(),
                dependencies_json: "[]".to_owned(),
                sort_order: 1,
                created_at: now.clone(),
                updated_at: now,
            },
        )
        .await
        .unwrap();
        novelforge_engine::series::persistence::save_chapter(
            &pool,
            &novelforge_engine::series::chapter::Chapter {
                id: chapter_id,
                novel_id,
                index: 1,
                title: "第一章".to_owned(),
                status: novelforge_engine::series::chapter::ChapterStatus::Writing,
                draft: None,
                content: Some("林越终于完成深渊传承，护住封印灵根。".to_owned()),
                annotations: vec![],
                word_count: 20,
                length_target_min: None,
                length_target_max: None,
                body: None,
                final_verdict: None,
                published_at: None,
            },
        )
        .await
        .unwrap();

        record_v2_post_write_state(
            &pool,
            novel_id,
            chapter_id,
            &serde_json::json!({
                "chapter_index": 1,
                "anchor": {
                    "beat_id": beat_id.to_string(),
                    "summary": "深渊传承",
                    "constraints": []
                }
            }),
        )
        .await
        .unwrap();

        let anchors = novelforge_store::master_outline::list_chapter_anchors(&pool, chapter_id)
            .await
            .unwrap();
        assert_eq!(anchors.len(), 1);
        assert_eq!(anchors[0].was_satisfied, Some(true));
        assert_eq!(anchors[0].fidelity_score, Some(1.0));

        let deviations =
            novelforge_store::plotlines::list_deviations_for_chapter(&pool, chapter_id)
                .await
                .unwrap();
        assert!(deviations.is_empty());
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
    fn writer_provider_prompt_can_describe_shorter_target_range() {
        let prompt = writer_provider_prompt_for_range(5_200, 5_600);

        assert!(prompt.contains("Target 5200-5600 Chinese characters"));
        assert!(prompt.contains("scene_1 setup: 1400-1680 Chinese characters"));
        assert!(prompt.contains("scene_2 escalation: 1960-2240 Chinese characters"));
        assert!(prompt.contains("scene_3 payoff: 1680-1960 Chinese characters"));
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
