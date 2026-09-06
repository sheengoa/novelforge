//! 工作台快照、引导设置、世界圣经、角色等面向 v2 工作台的领域端点。

use crate::app::AppState;
use axum::extract::Json as ExtractJson;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use novelforge_core::api::CharacterResponse;
use novelforge_core::api::CreateCharacterRequest;
use novelforge_core::api::CrossEntityFindingDto;
use novelforge_core::api::CrossEntityValidationReport;
use novelforge_core::api::CurrentReadModel;
use novelforge_core::api::DeferGuidedSetupCrossValidationRequest;
use novelforge_core::api::GuidedSetupDraftRequest;
use novelforge_core::api::GuidedSetupDraftResponse;
use novelforge_core::api::GuidedSetupRequest;
use novelforge_core::api::GuidedSetupResponse;
use novelforge_core::api::ListCharactersResponse;
use novelforge_core::api::PendingInterventionDto;
use novelforge_core::api::ProduceNextChapterRequest;
use novelforge_core::api::ProduceNextChapterResponse;
use novelforge_core::api::StageHistoryDto;
use novelforge_core::api::UpsertWorldBibleRequest;
use novelforge_core::api::WorldBibleResponse;
use novelforge_core::contracts::AgentMessage;
use novelforge_core::contracts::ApiError as ContractApiError;
use novelforge_core::contracts::ApiErrorEnvelope;
use novelforge_core::contracts::ChapterSnapshot;
use novelforge_core::contracts::DecisionAction;
use novelforge_core::contracts::DecisionCard;
use novelforge_core::contracts::InterventionSnapshot;
use novelforge_core::contracts::JobSnapshot;
use novelforge_core::contracts::RevisionHunk;
use novelforge_core::contracts::RevisionSnapshot;
use novelforge_core::contracts::WorkbenchSnapshot;
use novelforge_core::contracts::NOVEL_WORKBENCH_CONTRACT_VERSION;
use novelforge_core::ids::NovelId;
use novelforge_engine::series::master_outline::BeatType;
use novelforge_engine::series::master_outline::Constraint;
use novelforge_engine::series::master_outline::MasterBeat;
use novelforge_engine::series::validation::validate_cross_entity;
use novelforge_engine::series::validation::ValidationSeverity;
use sqlx::SqlitePool;
use std::collections::HashMap;
use uuid::Uuid;

use super::auto_bind_world_rules_to_outline;
use super::bad_request;
use super::broadcast_pending_intervention;
use super::default_legacy_dossier_with_premise;
use super::internal_error;
use super::intervention_action_str;
use super::intervention_point_from_str;
use super::intervention_point_str;
use super::intervention_response;
use super::not_found;
use super::now_rfc3339;
use super::parse_stored_json;
use super::save_master_outline;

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

pub(crate) fn world_bible_row_from_request(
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

pub(crate) async fn load_workbench_snapshot(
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
        let arc_ids = arcs.iter().map(|arc| arc.id).collect::<Vec<_>>();
        // 一条 IN 查询取回全部节拍后在内存按 arc 分组，替代循环内逐 arc 查询。
        let mut beats_by_arc =
            HashMap::<uuid::Uuid, Vec<novelforge_store::master_outline::MasterBeatRow>>::new();
        for beat in novelforge_store::master_outline::list_beats_for_arcs(pool, &arc_ids).await? {
            beats_by_arc.entry(beat.arc_id).or_default().push(beat);
        }
        let mut arc_values = Vec::with_capacity(arcs.len());
        for arc in arcs {
            let beat_values = beats_by_arc
                .get(&arc.id)
                .into_iter()
                .flatten()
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

pub(crate) fn workbench_messages_from_events(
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

pub(crate) fn workbench_error(
    status: StatusCode,
    code: &str,
    message: &str,
    retryable: bool,
) -> Response {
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
