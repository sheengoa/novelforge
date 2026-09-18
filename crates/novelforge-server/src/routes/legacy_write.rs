//! legacy 兼容边界：写作流、引导设置、导入导出、修订、连写与队列任务等端点。

use crate::app::AppState;
use axum::extract::Json as ExtractJson;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use novelforge_core::api::CreateChapterRequest;
use novelforge_core::api::ResolveInterventionRequest;
use novelforge_core::api::UpsertWorldBibleRequest;
use novelforge_core::ids::ChapterId;
use novelforge_core::ids::JobId;
use novelforge_core::ids::NovelId;
use novelforge_engine::workflow::SubmittedSceneDraft;
use novelforge_engine::write_command::SubmittedWriteChapterCommand;
use sqlx::SqlitePool;
use uuid::Uuid;

use super::annotation_to_dto;
use super::append_legacy_agent_message_with_key;
use super::bad_request;
use super::chapter_response;
use super::create_chapter_internal;
use super::default_legacy_dossier_with_premise;
use super::internal_error;
use super::legacy_agent_message_json;
use super::load_legacy_activity;
use super::load_legacy_agent_messages;
use super::load_legacy_snapshot;
use super::load_workbench_snapshot;
use super::not_found;
use super::now_rfc3339;
use super::parse_novel_chapter_ids;
use super::parse_stored_json;
use super::persist_legacy_flow_choice_messages;
use super::resolve_intervention;
use super::validate_legacy_import_request;
use super::workbench_error;
use super::world_bible_row_from_request;
use super::LegacyDecisionActionRequest;
use super::LegacyExportRequest;
use super::LegacyImportRequest;
use super::LegacyInterventionResolveRequest;
use super::LegacyPaginationQuery;
use super::LegacyPlanRequest;
use super::LegacyQuoteRevisionRequest;
use super::LegacyRevisionBatchRequest;
use super::LegacyRevisionDecisionRequest;
use super::LegacySetupRequest;
use super::LegacyWriteChapterRequest;
use super::LegacyWriteSeriesRequest;
use super::LegacyWritingFlowUpdateRequest;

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
    if let Err(error) = validate_legacy_import_request(&request) {
        return bad_request(error);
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
    let result =
        novelforge_engine::orchestration::dispatch_write_chapter_command(&state.pool, command)
            .await;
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
    // 幂等键来自迁移 0017 的生成列，由 idx_job_queue_novel_kind_idempotency_key
    // 等值命中，替代原先 json_extract 的无索引过滤。
    let existing_job = sqlx::query_as::<_, (String, String, String)>(
        "SELECT queue_job_id, status, payload_json FROM job_queue WHERE novel_id = ? AND job_kind = 'write_series' AND idempotency_key = ? ORDER BY created_at DESC LIMIT 1",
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
        let mut job_json = legacy_queue_job_json(&job);
        // 失败详情只在 attempt 记录里：终态 failed 时回填最新一次失败原因，
        // 否则前端只能看到"任务失败"而拿不到 error 字段。
        if job.status == "failed" {
            match novelforge_store::job_queue::latest_failed_attempt_error(
                &state.pool,
                &job.queue_job_id,
            )
            .await
            {
                Ok(Some(error)) => job_json["error"] = serde_json::Value::String(error),
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(error = %error, "failed to load job attempt error");
                }
            }
        }
        return (StatusCode::OK, Json(job_json)).into_response();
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

pub(crate) fn legacy_queue_job_json(
    job: &novelforge_store::job_queue::QueueJob,
) -> serde_json::Value {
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

pub async fn legacy_create_chapter(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<CreateChapterRequest>,
) -> Response {
    create_chapter_internal(state, novel_id, request, true).await
}
