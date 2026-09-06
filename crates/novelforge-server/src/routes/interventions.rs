//! 干预（intervention）的列表、裁决与偏差修复执行，含总纲更新决策解析。

use crate::app::AppState;
use axum::extract::Json as ExtractJson;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use novelforge_core::api::InterventionResponse;
use novelforge_core::api::ListInterventionsResponse;
use novelforge_core::api::ResolveInterventionRequest;
use novelforge_core::api::ResolveInterventionResponse;
use novelforge_core::ids::JobId;
use novelforge_core::ids::NovelId;
use sqlx::SqlitePool;
use uuid::Uuid;

use super::bad_request;
use super::internal_error;
use super::master_outline_request_from_snapshot_json;
use super::now_rfc3339;
use super::restore_master_outline_from_snapshot;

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

#[derive(Debug, serde::Deserialize)]
pub struct ListInterventionsQuery {
    status: Option<String>,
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

pub(crate) fn intervention_point_from_str(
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

pub(crate) fn intervention_point_str(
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

pub(crate) fn intervention_action_str(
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

pub(crate) fn intervention_response(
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
