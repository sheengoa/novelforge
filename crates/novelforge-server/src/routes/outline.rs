//! 总纲（master outline）的读写、快照、分支、差异比较与世界规则自动绑定。

use crate::app::AppState;
use axum::extract::Json as ExtractJson;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use novelforge_core::api::ArcDto;
use novelforge_core::api::CreateMasterOutlineBranchRequest;
use novelforge_core::api::ListMasterOutlineBranchesResponse;
use novelforge_core::api::ListMasterOutlineSnapshotsResponse;
use novelforge_core::api::MasterBeatDto;
use novelforge_core::api::MasterOutlineBranchDiffItem;
use novelforge_core::api::MasterOutlineBranchMergeDecision;
use novelforge_core::api::MasterOutlineBranchResponse;
use novelforge_core::api::MasterOutlineResponse;
use novelforge_core::api::MasterOutlineSnapshotResponse;
use novelforge_core::api::MergeMasterOutlineBranchRequest;
use novelforge_core::api::UpsertMasterOutlineRequest;
use novelforge_core::ids::NovelId;
use sqlx::SqlitePool;
use uuid::Uuid;

use super::bad_request;
use super::internal_error;
use super::not_found;
use super::now_rfc3339;
use super::validation_error;

#[derive(Clone, Debug)]
struct AutoBindWorldRule {
    id: String,
    description: String,
    params: serde_json::Map<String, serde_json::Value>,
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

pub(crate) async fn save_master_outline(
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

pub(crate) async fn restore_master_outline_from_snapshot(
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

pub(crate) fn master_outline_request_from_snapshot_json(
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

pub(crate) async fn auto_bind_world_rules_to_outline(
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
