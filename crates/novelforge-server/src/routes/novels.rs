//! 小说/章节/场景草稿的 CRUD、发布、快照与修订应用等核心领域端点。

use crate::app::AppState;
use crate::ws::V2WsFrame;
use axum::extract::Json as ExtractJson;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use novelforge_core::api::ApplyRevisionHunkRequest;
use novelforge_core::api::ApplyRevisionHunkResponse;
use novelforge_core::api::ChapterAnnotationDto;
use novelforge_core::api::ChapterSnapshotResponse;
use novelforge_core::api::CreateChapterRequest;
use novelforge_core::api::CreateNovelRequest;
use novelforge_core::api::ListChapterSnapshotsResponse;
use novelforge_core::api::ListChaptersResponse;
use novelforge_core::api::ListNovelsResponse;
use novelforge_core::api::SaveSceneDraftRequest;
use novelforge_core::api::SceneDraftResponse;
use novelforge_core::api::UpdateChapterRequest;
use novelforge_core::api::UpsertNovelSettingsRequest;
use novelforge_core::ids::ChapterId;
use novelforge_core::ids::NovelId;
use novelforge_core::ids::SceneId;
use sqlx::SqlitePool;
use uuid::Uuid;

use super::bad_request;
use super::broadcast_pending_intervention;
use super::chapter_response;
use super::internal_error;
use super::not_found;
use super::now_rfc3339;
use super::parse_novel_chapter_ids;
use super::validation_error;
use super::ErrorResponse;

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

pub(crate) async fn create_chapter_internal(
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

pub(crate) async fn persist_character_change_interventions(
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

pub(crate) fn broadcast_revision_hunk(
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

pub(crate) async fn load_novel_length_target(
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
