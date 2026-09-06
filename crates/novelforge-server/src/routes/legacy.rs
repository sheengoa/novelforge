//! legacy 兼容边界：事件流、agent 会话/导演指令、上下文与工作台快照，及全部 Legacy 请求结构体。

use crate::app::AppState;
use axum::extract::Json as ExtractJson;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::Request;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use novelforge_core::contracts::AgentMessage;
use novelforge_core::contracts::WorkbenchSnapshot;
use novelforge_core::ids::AggregateId;
use novelforge_core::ids::CorrelationId;
use novelforge_core::ids::EventId;
use novelforge_core::ids::NovelId;
use serde::Deserialize;
use sqlx::SqlitePool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::bad_request;
use super::build_provider_from_settings;
use super::default_provider_settings;
use super::internal_error;
use super::legacy_queue_job_json;
use super::load_workbench_snapshot;
use super::not_found;
use super::parse_stored_json;
use super::workbench_error;
use super::workbench_messages_from_events;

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

/// 导入材料长度上限（字符数）：导入文本会进入提示词与持久化草稿，
/// 限制长度以约束提示词注入面与资源占用（SEC-02）。
pub(crate) const MAX_IMPORT_CONTENT_CHARS: usize = 200_000;

/// 校验 legacy 导入请求：start_mode 合法、content 非空且不超过长度上限。
pub(crate) fn validate_legacy_import_request(
    request: &LegacyImportRequest,
) -> Result<(), &'static str> {
    if !matches!(
        request.start_mode.as_str(),
        "continue_existing" | "import_material"
    ) || request.content.trim().is_empty()
    {
        return Err("invalid_import_request");
    }
    if request.content.chars().count() > MAX_IMPORT_CONTENT_CHARS {
        return Err("import_too_large");
    }
    Ok(())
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

pub(crate) async fn load_legacy_snapshot(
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

pub(crate) async fn load_legacy_activity(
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

pub(crate) async fn append_legacy_agent_message_with_key(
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

pub(crate) async fn load_legacy_agent_messages(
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

pub(crate) async fn persist_legacy_flow_choice_messages(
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

pub(crate) fn legacy_agent_message_json(message: &AgentMessage) -> serde_json::Value {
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

fn legacy_api_error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(serde_json::json!({
            "error": {"code": code, "message": message, "details": []}
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn import_request(start_mode: &str, content: &str) -> LegacyImportRequest {
        LegacyImportRequest {
            start_mode: start_mode.to_owned(),
            content: content.to_owned(),
        }
    }

    #[test]
    fn import_request_accepts_valid_material() {
        let request = import_request("import_material", "第一章\n\n正文内容");
        assert_eq!(validate_legacy_import_request(&request), Ok(()));
    }

    #[test]
    fn import_request_rejects_invalid_start_mode() {
        let request = import_request("unknown_mode", "正文内容");
        assert_eq!(
            validate_legacy_import_request(&request),
            Err("invalid_import_request")
        );
    }

    #[test]
    fn import_request_rejects_blank_content() {
        let request = import_request("import_material", "   \n\t ");
        assert_eq!(
            validate_legacy_import_request(&request),
            Err("invalid_import_request")
        );
    }

    #[test]
    fn import_request_allows_content_at_limit() {
        let content = "字".repeat(MAX_IMPORT_CONTENT_CHARS);
        let request = import_request("import_material", &content);
        assert_eq!(validate_legacy_import_request(&request), Ok(()));
    }

    #[test]
    fn import_request_rejects_oversized_content() {
        let content = "字".repeat(MAX_IMPORT_CONTENT_CHARS + 1);
        let request = import_request("import_material", &content);
        assert_eq!(
            validate_legacy_import_request(&request),
            Err("import_too_large")
        );
    }

    #[test]
    fn import_request_limit_counts_characters_not_bytes() {
        // 200_000 个汉字超出字节上限但未超字符上限，应按字符数放行。
        let content = "汉".repeat(MAX_IMPORT_CONTENT_CHARS);
        let request = import_request("continue_existing", &content);
        assert!(content.len() > MAX_IMPORT_CONTENT_CHARS);
        assert_eq!(validate_legacy_import_request(&request), Ok(()));
    }
}
