//! v2 写章执行管线：写章端点、章节计划构建、provider 调用与写后状态落库。

use crate::app::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::Json as ExtractJson;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use novelforge_core::api::ProviderSettingsRequest;
use novelforge_core::api::StartWriteChapterRequest;
use novelforge_core::ids::ChapterId;
use novelforge_core::ids::JobId;
use novelforge_core::ids::NovelId;
use novelforge_engine::agent_runtime::build_agent_request;
use novelforge_engine::agent_runtime::record_agent_call;
use novelforge_engine::agent_runtime::AgentCallTelemetry;
use novelforge_engine::agent_runtime::AgentKind;
use novelforge_engine::demo_runtime::load_or_rebuild_demo_read_model;
use novelforge_engine::demo_runtime::persist_write_chapter_with_provider_metadata_target;
use novelforge_engine::demo_runtime::PersistedWriteChapterResult;
use novelforge_engine::team::context::KnowledgeFact;
use novelforge_engine::workflow::SubmittedSceneDraft;
use novelforge_engine::workflow::WorkflowResult;
use novelforge_engine::write_command::persist_submitted_write_chapter_command;
use novelforge_engine::write_command::SubmittedWriteChapterCommand;
use novelforge_llm::mock::MockProvider;
use serde::Serialize;
use sqlx::SqlitePool;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;
use uuid::Uuid;

use super::bad_request;
use super::build_provider_from_settings;
use super::default_provider_settings;
use super::internal_error;
use super::load_novel_length_target;
use super::not_found;
use super::now_rfc3339;
use super::validation_error;

#[derive(Debug, Serialize)]
pub struct WriteChapterResponse {
    job_id: JobId,
    accepted_scene_count: usize,
    blocked_scene_count: usize,
}

#[derive(Debug, Serialize)]
pub struct WriteChapterErrorResponse {
    error: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    retryable: Option<bool>,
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
pub(crate) async fn run_team_write_chapter_command(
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
