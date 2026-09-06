use std::collections::{BTreeMap, HashMap};

use anyhow::Result;
use novelforge_core::{
    api::{
        ChapterLengthDiagnostics, CreateNovelRequest, CreateNovelResponse, CurrentReadModel,
        ExportedChapter, NovelExportResponse,
    },
    events::{Actor, DomainEventType, EventEnvelope},
    ids::{AggregateId, ChapterId, CorrelationId, EventId, NovelId, PlotLineId, SceneId},
    models::{
        AuthorIntent, ChapterPromise, CurrentFocus, ForgetRisk, GenreId, Novel, NovelStatus,
        OpeningPack, PlotLine, PlotLineKind, PlotLineStatus, Scene, SceneStatus,
    },
};
use novelforge_store::{
    chapters::{ChapterRow, ChapterSnapshotRow},
    master_outline::MasterBeatRow,
    novel_settings::{upsert_novel_settings, NovelSettingsRow},
    novels::{insert_novel, NewNovel},
    plotlines::DeviationLogRow,
    projections::{
        latest_event_id, load_current_read_model, projection_is_current, record_projection_status,
        save_current_read_model, READ_MODEL_PROJECTION,
    },
    EventStore,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::workflow::{build_chapter_draft, hydrate_chapter_outputs};

pub async fn create_novel(
    pool: &SqlitePool,
    request: CreateNovelRequest,
) -> Result<CreateNovelResponse> {
    if let Err(error) = request.validate() {
        // ARCH-05：不再把错误码当消息抛出，改产 CoreError 保留错误类别，
        // server 侧经统一映射返回 400/413。
        return Err(novelforge_core::errors::CoreError::from(error).into());
    }

    let novel_id = NovelId::new();
    let now = OffsetDateTime::now_utc();
    let genre = GenreId("xuanhuan".to_owned());

    insert_novel(
        pool,
        NewNovel {
            novel_id,
            title: request.title.clone(),
            genre: genre.clone(),
            target_reader: request.target_reader.clone(),
            long_term_promise: request.long_term_promise.clone(),
        },
    )
    .await?;

    upsert_novel_settings(
        pool,
        &NovelSettingsRow {
            novel_id: novel_id.0.to_string(),
            default_length_target_min: 1_800,
            default_length_target_max: 2_400,
            updated_at: now.format(&time::format_description::well_known::Rfc3339)?,
        },
    )
    .await?;

    let read_model = build_initial_read_model(
        novel_id,
        now,
        request.title.clone(),
        genre,
        request.target_reader.clone(),
        request.long_term_promise.clone(),
    );

    append_initial_novel_events(pool, &read_model, now).await?;
    save_current_read_model(pool, novel_id, &read_model).await?;
    record_read_model_projection_status(pool, novel_id).await?;

    Ok(CreateNovelResponse {
        novel_id,
        title: request.title,
    })
}

async fn append_initial_novel_events(
    pool: &SqlitePool,
    read_model: &CurrentReadModel,
    created_at: OffsetDateTime,
) -> Result<()> {
    let event_store = EventStore::new(pool.clone());
    let novel_id = read_model.novel.id;
    let chapter_id = read_model.chapter_promise.chapter_id;
    let plotline = read_model
        .plotlines
        .first()
        .ok_or_else(|| anyhow::anyhow!("initial read model missing plotline"))?;
    let mut events = vec![
        initial_event(
            novel_id,
            AggregateId(novel_id.0),
            1,
            DomainEventType::NovelCreated,
            json!({ "novel": read_model.novel }),
            "novel-created",
            created_at,
        ),
        initial_event(
            novel_id,
            AggregateId(novel_id.0),
            2,
            DomainEventType::AuthorIntentSet,
            json!({ "author_intent": read_model.author_intent }),
            "author-intent-set",
            created_at,
        ),
        initial_event(
            novel_id,
            AggregateId(novel_id.0),
            3,
            DomainEventType::CurrentFocusSet,
            json!({ "current_focus": read_model.current_focus }),
            "current-focus-set",
            created_at,
        ),
        initial_event(
            novel_id,
            AggregateId(novel_id.0),
            4,
            DomainEventType::OpeningPackCreated,
            json!({ "opening_pack": read_model.opening_pack }),
            "opening-pack-created",
            created_at,
        ),
        initial_event(
            novel_id,
            AggregateId(plotline.id.0),
            1,
            DomainEventType::PlotLineCreated,
            json!({ "plotline": plotline }),
            "plotline-created",
            created_at,
        ),
        initial_event(
            novel_id,
            AggregateId(chapter_id.0),
            1,
            DomainEventType::ChapterPromiseCreated,
            json!({
                "chapter_promise": read_model.chapter_promise,
                "chapter_length_target_chars": read_model.chapter_length.target_chars,
                "continuation_rounds_used": read_model.chapter_length.continuation_rounds_used
            }),
            "chapter-promise-created",
            created_at,
        ),
        initial_event(
            novel_id,
            AggregateId(chapter_id.0),
            2,
            DomainEventType::ChapterLengthTargetSet,
            json!({
                "chapter_id": chapter_id,
                "target_chars": read_model.chapter_length.target_chars,
                "min_acceptable_chars": read_model.chapter_length.min_acceptable_chars
            }),
            "chapter-length-target-set",
            created_at,
        ),
    ];

    for (index, scene) in read_model.scenes.iter().enumerate() {
        events.push(initial_event(
            novel_id,
            AggregateId(scene.id.0),
            1,
            DomainEventType::ScenePlanned,
            json!({ "scene": scene }),
            &format!("scene-{}-planned", index + 1),
            created_at,
        ));
    }

    for (event, expected_version) in events {
        event_store.append(&event, expected_version).await?;
    }

    Ok(())
}

fn initial_event(
    novel_id: NovelId,
    aggregate_id: AggregateId,
    aggregate_version: u64,
    event_type: DomainEventType,
    payload_json: Value,
    idempotency_suffix: &str,
    created_at: OffsetDateTime,
) -> (EventEnvelope, u64) {
    (
        EventEnvelope {
            event_id: EventId(Uuid::now_v7()),
            novel_id,
            aggregate_id,
            aggregate_version,
            event_type,
            payload_schema_version: 1,
            payload_json,
            actor: Actor::System,
            causation_id: None,
            correlation_id: CorrelationId(novel_id.0),
            idempotency_key: format!("create-novel:{}:{idempotency_suffix}", novel_id.0),
            created_at,
        },
        aggregate_version - 1,
    )
}

/// 刷新读模型投影状态到最新事件（含 write_command 在内的共用入口）。
pub(crate) async fn record_read_model_projection_status(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<()> {
    // 仅需 last_event_id：单行倒序查询，不再为它全量加载事件流。
    let last_event_id = latest_event_id(pool, novel_id).await?;

    record_projection_status(
        pool,
        READ_MODEL_PROJECTION,
        novel_id,
        last_event_id.as_deref(),
    )
    .await
}

fn build_initial_read_model(
    novel_id: NovelId,
    now: OffsetDateTime,
    title: String,
    genre: GenreId,
    target_reader: String,
    long_term_promise: String,
) -> CurrentReadModel {
    let chapter_id = ChapterId::new();
    let plotline_id = PlotLineId::new();
    let scenes: Vec<Scene> = (1..=3)
        .map(|index| Scene {
            id: SceneId::new(),
            novel_id,
            chapter_id,
            plotline_id,
            pov_character_id: None,
            purpose: format!("Draft opening scene {index} for {title}."),
            conflict_intensity: 5,
            target_words_min: 2300,
            target_words_max: 2700,
            status: SceneStatus::Planned,
            draft: None,
        })
        .collect();
    let chapter_draft = build_chapter_draft(chapter_id, &scenes);

    let read_model = CurrentReadModel {
        novel: Novel {
            id: novel_id,
            title: title.clone(),
            genre,
            status: NovelStatus::Drafting,
            created_at: now,
            updated_at: now,
        },
        author_intent: AuthorIntent {
            novel_id,
            target_reader,
            long_term_promise: long_term_promise.clone(),
            must_keep: Vec::new(),
            must_avoid: Vec::new(),
            tone_preference: Vec::new(),
        },
        current_focus: CurrentFocus {
            novel_id,
            chapter_start: 1,
            chapter_end: 1,
            focus_points: vec![
                "Establish the opening situation and protagonist pressure.".to_owned(),
                "Turn the long-term promise into concrete scene stakes.".to_owned(),
            ],
            priority_plotlines: vec![plotline_id],
            temporary_constraints: Vec::new(),
        },
        opening_pack: OpeningPack {
            novel_id,
            protagonist_hook: "Define the protagonist hook before drafting.".to_owned(),
            core_conflict: "Define the central conflict before drafting.".to_owned(),
            power_or_edge: None,
            first_payoff: "Define the first reader payoff before drafting.".to_owned(),
            long_term_promise,
            taboo_checks: Vec::new(),
        },
        plotlines: vec![PlotLine {
            id: plotline_id,
            novel_id,
            name: format!("{title} main arc"),
            kind: PlotLineKind::Main,
            priority: 1,
            status: PlotLineStatus::Active,
            last_progressed_chapter: None,
            reader_forget_risk: ForgetRisk::Low,
        }],
        scenes,
        chapter_draft,
        chapter_length: Default::default(),
        chapter_promise: ChapterPromise {
            chapter_id,
            opening_hook: "Define the opening hook before drafting.".to_owned(),
            reader_expectation: "Define the reader expectation before drafting.".to_owned(),
            promised_payoff: Vec::new(),
            delivered_payoff: Vec::new(),
            new_reader_debt: Vec::new(),
            ending_hook: "Define the ending hook before drafting.".to_owned(),
            next_chapter_pull: "Define the next chapter pull before drafting.".to_owned(),
        },
        latest_verdict: None,
        latest_risk: None,
    };

    hydrate_chapter_outputs(read_model, 2_400)
}

pub async fn load_read_model(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Option<CurrentReadModel>> {
    if projection_is_current(pool, READ_MODEL_PROJECTION, novel_id).await? {
        if let Some(model) = load_current_read_model(pool, novel_id).await? {
            return Ok(Some(hydrate_read_model(model)));
        }
    }

    rebuild_read_model_projection(pool, novel_id).await
}

pub async fn rebuild_read_model_projection(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Option<CurrentReadModel>> {
    let events = EventStore::new(pool.clone()).load_all(novel_id).await?;
    if events.is_empty() {
        return Ok(None);
    }

    let mut novel = None;
    let mut author_intent = None;
    let mut current_focus = None;
    let mut opening_pack = None;
    let mut plotlines = Vec::new();
    let mut chapter_promise: Option<ChapterPromise> = None;
    let mut chapter_length = ChapterLengthDiagnostics::default();
    let mut scenes = Vec::new();
    let mut latest_verdict = None;
    let mut latest_risk = None;

    for event in &events {
        match event.event_type {
            DomainEventType::NovelCreated => {
                novel = Some(payload_field(&event.payload_json, "novel")?);
            }
            DomainEventType::AuthorIntentSet => {
                author_intent = Some(payload_field(&event.payload_json, "author_intent")?);
            }
            DomainEventType::CurrentFocusSet => {
                current_focus = Some(payload_field(&event.payload_json, "current_focus")?);
            }
            DomainEventType::OpeningPackCreated => {
                opening_pack = Some(payload_field(&event.payload_json, "opening_pack")?);
            }
            DomainEventType::PlotLineCreated => {
                plotlines.push(payload_field(&event.payload_json, "plotline")?);
            }
            DomainEventType::ChapterPromiseCreated => {
                chapter_promise = Some(payload_field(&event.payload_json, "chapter_promise")?);
                if let Some(target_chars) = event
                    .payload_json
                    .get("chapter_length_target_chars")
                    .and_then(Value::as_u64)
                    .and_then(|value| u32::try_from(value).ok())
                {
                    chapter_length.target_chars = target_chars;
                }
                chapter_length.continuation_rounds_used = event
                    .payload_json
                    .get("continuation_rounds_used")
                    .and_then(Value::as_u64)
                    .and_then(|value| u8::try_from(value).ok())
                    .unwrap_or(chapter_length.continuation_rounds_used);
            }
            DomainEventType::ChapterLengthTargetSet => {
                if let Some(target_chars) = event
                    .payload_json
                    .get("target_chars")
                    .and_then(Value::as_u64)
                    .and_then(|value| u32::try_from(value).ok())
                {
                    chapter_length.target_chars = target_chars;
                }
                if let Some(min_acceptable_chars) = event
                    .payload_json
                    .get("min_acceptable_chars")
                    .and_then(Value::as_u64)
                    .and_then(|value| u32::try_from(value).ok())
                {
                    chapter_length.min_acceptable_chars = min_acceptable_chars;
                }
            }
            DomainEventType::ScenePlanned => {
                upsert_scene(&mut scenes, payload_field(&event.payload_json, "scene")?);
            }
            DomainEventType::SceneDrafted | DomainEventType::SceneAudited => {
                upsert_scene(&mut scenes, payload_field(&event.payload_json, "scene")?);
            }
            DomainEventType::AuditVerdictIssued => {
                latest_verdict = Some(payload_field(&event.payload_json, "verdict")?);
            }
            DomainEventType::RiskScoreCalculated => {
                latest_risk = Some(payload_field(&event.payload_json, "risk")?);
            }
            _ => {}
        }
    }

    let chapter_promise =
        chapter_promise.ok_or_else(|| anyhow::anyhow!("projection missing chapter promise"))?;
    let read_model = hydrate_read_model(CurrentReadModel {
        novel: novel.ok_or_else(|| anyhow::anyhow!("projection missing novel"))?,
        author_intent: author_intent
            .ok_or_else(|| anyhow::anyhow!("projection missing author intent"))?,
        current_focus: current_focus
            .ok_or_else(|| anyhow::anyhow!("projection missing current focus"))?,
        opening_pack: opening_pack
            .ok_or_else(|| anyhow::anyhow!("projection missing opening pack"))?,
        plotlines,
        chapter_draft: build_chapter_draft(chapter_promise.chapter_id, &scenes),
        scenes,
        chapter_length,
        chapter_promise,
        latest_verdict,
        latest_risk,
    });

    save_current_read_model(pool, novel_id, &read_model).await?;
    record_read_model_projection_status(pool, novel_id).await?;

    Ok(Some(read_model))
}

fn payload_field<T: DeserializeOwned>(payload: &Value, field: &str) -> Result<T> {
    let value = payload
        .get(field)
        .ok_or_else(|| anyhow::anyhow!("event payload missing field {field}"))?
        .clone();

    Ok(serde_json::from_value(value)?)
}

fn upsert_scene(scenes: &mut Vec<Scene>, scene: Scene) {
    if let Some(existing) = scenes.iter_mut().find(|existing| existing.id == scene.id) {
        *existing = scene;
    } else {
        scenes.push(scene);
    }
}

pub async fn export_novel(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Option<NovelExportResponse>> {
    let Some(read_model) = load_read_model(pool, novel_id).await? else {
        return Ok(None);
    };

    let mut chapters_by_id = BTreeMap::<String, (ChapterId, Vec<_>)>::new();
    for scene in read_model.scenes {
        let key = scene.chapter_id.0.to_string();
        chapters_by_id
            .entry(key)
            .or_insert_with(|| (scene.chapter_id, Vec::new()))
            .1
            .push(scene);
    }

    // 同一次导出内复用一份章节列表，避免 chapter_records / snapshots / deviations
    // 各自重复执行 list_chapters。
    let stored_chapters = novelforge_store::chapters::list_chapters(pool, novel_id).await?;

    let export = NovelExportResponse {
        novel_id,
        title: read_model.novel.title,
        chapters: chapters_by_id
            .into_values()
            .map(|(chapter_id, scenes)| ExportedChapter {
                chapter_text: build_chapter_draft(chapter_id, &scenes).chapter_text,
                chapter_id,
                scenes,
            })
            .collect(),
        audit_records: read_model.latest_verdict.into_iter().collect(),
        plotlines: read_model.plotlines,
        chapter_records: export_chapter_records(&stored_chapters),
        chapter_snapshots: export_chapter_snapshots(pool, &stored_chapters).await?,
        series_state: export_series_state(pool, novel_id).await?,
        master_outline: export_master_outline(pool, novel_id).await?,
        world_bible: export_world_bible(pool, novel_id).await?,
        characters: export_characters(pool, novel_id).await?,
        plotline_records: export_plotline_records(pool, novel_id).await?,
        deviations: export_deviations(pool, &stored_chapters).await?,
    };

    record_export_manifest(pool, novel_id, &export).await?;
    record_novel_exported_event(pool, novel_id, &export).await?;

    Ok(Some(export))
}

fn export_chapter_records(chapters: &[ChapterRow]) -> Vec<Value> {
    chapters
        .iter()
        .map(|chapter| {
            json!({
                "chapter_id": chapter.chapter_id,
                "novel_id": chapter.novel_id,
                "chapter_index": chapter.chapter_index,
                "title": chapter.title.clone(),
                "status": chapter.status.clone(),
                "plan_json": chapter.plan_json.clone(),
                "body_json": chapter.body_json.clone(),
                "final_verdict": chapter.final_verdict.clone(),
                "draft": chapter.draft.clone(),
                "content": chapter.content.clone(),
                "annotations_json": chapter.annotations_json.clone(),
                "word_count": chapter.word_count,
                "length_target_min": chapter.length_target_min,
                "length_target_max": chapter.length_target_max,
                "published_at": chapter.published_at.clone(),
            })
        })
        .collect()
}

async fn export_chapter_snapshots(
    pool: &SqlitePool,
    chapters: &[ChapterRow],
) -> Result<Vec<Value>> {
    let chapter_ids = chapters
        .iter()
        .map(|chapter| chapter.chapter_id)
        .collect::<Vec<_>>();
    // 一条 IN 查询取回全部快照后在内存按章节分组，替代逐章查询。
    let mut snapshots_by_chapter = HashMap::<ChapterId, Vec<ChapterSnapshotRow>>::new();
    for snapshot in
        novelforge_store::chapters::list_chapter_snapshots_for_chapters(pool, &chapter_ids).await?
    {
        snapshots_by_chapter
            .entry(snapshot.chapter_id)
            .or_default()
            .push(snapshot);
    }

    let mut snapshots = Vec::new();
    for chapter in chapters {
        for snapshot in snapshots_by_chapter
            .remove(&chapter.chapter_id)
            .unwrap_or_default()
        {
            snapshots.push(json!({
                "id": snapshot.id,
                "chapter_id": snapshot.chapter_id,
                "snapshot_type": snapshot.snapshot_type,
                "content": snapshot.content,
                "created_at": snapshot.created_at,
            }));
        }
    }
    Ok(snapshots)
}

async fn export_series_state(pool: &SqlitePool, novel_id: NovelId) -> Result<Value> {
    let Some(row) =
        sqlx::query("SELECT state_json, updated_at FROM series_state WHERE novel_id = ?")
            .bind(novel_id.0.to_string())
            .fetch_optional(pool)
            .await?
    else {
        return Ok(Value::Null);
    };

    let state_json: String = row.try_get("state_json")?;
    Ok(json!({
        "state": parse_json_or_string(&state_json),
        "updated_at": row.try_get::<String, _>("updated_at")?,
    }))
}

async fn export_master_outline(pool: &SqlitePool, novel_id: NovelId) -> Result<Value> {
    let Some(outline) =
        novelforge_store::master_outline::load_active_master_outline(pool, novel_id).await?
    else {
        return Ok(Value::Null);
    };
    let arcs = novelforge_store::master_outline::list_arcs(pool, outline.id).await?;
    let arc_ids = arcs.iter().map(|arc| arc.id).collect::<Vec<_>>();
    // 一条 IN 查询取回全部节拍后在内存按 arc 分组，替代循环内逐 arc 查询。
    let mut beats_by_arc = HashMap::<Uuid, Vec<MasterBeatRow>>::new();
    for beat in novelforge_store::master_outline::list_beats_for_arcs(pool, &arc_ids).await? {
        beats_by_arc.entry(beat.arc_id).or_default().push(beat);
    }
    let mut arcs_json = Vec::new();
    for arc in arcs {
        let beats = beats_by_arc
            .remove(&arc.id)
            .unwrap_or_default()
            .into_iter()
            .map(|beat| {
                json!({
                    "id": beat.id,
                    "arc_id": beat.arc_id,
                    "beat_type": beat.beat_type,
                    "chapter_slot": beat.chapter_slot,
                    "anchored": beat.anchored,
                    "intensity": beat.intensity,
                    "summary": beat.summary,
                    "constraints": parse_json_or_string(&beat.constraints_json),
                    "foreshadowing": parse_json_or_string(&beat.foreshadowing_json),
                    "character_refs": parse_json_or_string(&beat.character_refs_json),
                    "plotlines": parse_json_or_string(&beat.plotlines_json),
                    "dependencies": parse_json_or_string(&beat.dependencies_json),
                    "sort_order": beat.sort_order,
                    "created_at": beat.created_at,
                    "updated_at": beat.updated_at,
                })
            })
            .collect::<Vec<_>>();
        arcs_json.push(json!({
            "id": arc.id,
            "outline_id": arc.outline_id,
            "arc_index": arc.arc_index,
            "title": arc.title,
            "summary": arc.summary,
            "chapter_range_start": arc.chapter_range_start,
            "chapter_range_end": arc.chapter_range_end,
            "status": arc.status,
            "created_at": arc.created_at,
            "updated_at": arc.updated_at,
            "beats": beats,
        }));
    }

    Ok(json!({
        "id": outline.id,
        "novel_id": outline.novel_id,
        "branch_id": outline.branch_id,
        "version": outline.version,
        "title": outline.title,
        "premise": outline.premise,
        "ending_anchor": outline.ending_anchor,
        "status": outline.status,
        "created_at": outline.created_at,
        "updated_at": outline.updated_at,
        "arcs": arcs_json,
    }))
}

async fn export_world_bible(pool: &SqlitePool, novel_id: NovelId) -> Result<Value> {
    Ok(
        match novelforge_store::world_bible::load_world_bible(pool, novel_id).await? {
            Some(world) => json!({
                "novel_id": world.novel_id,
                "settings": parse_json_or_string(&world.settings_json),
                "rules": parse_json_or_string(&world.rules_json),
                "locations": parse_json_or_string(&world.locations_json),
                "timeline": parse_json_or_string(&world.timeline_json),
                "version": world.version,
                "updated_at": world.updated_at,
            }),
            None => Value::Null,
        },
    )
}

async fn export_characters(pool: &SqlitePool, novel_id: NovelId) -> Result<Vec<Value>> {
    Ok(
        novelforge_store::characters::list_characters(pool, novel_id)
            .await?
            .into_iter()
            .map(|character| {
                json!({
                    "id": character.id,
                    "novel_id": character.novel_id,
                    "name": character.name,
                    "aliases": parse_json_or_string(&character.aliases_json),
                    "role": character.role,
                    "traits": parse_json_or_string(&character.traits_json),
                    "relationships": parse_json_or_string(&character.relationships_json),
                    "arc_stage": character.arc_stage,
                    "arc_beats": parse_json_or_string(&character.arc_beats_json),
                    "rule_bindings": parse_json_or_string(&character.rule_bindings_json),
                    "first_appearance_chapter": character.first_appearance_chapter,
                    "status": character.status,
                    "died_in_chapter": character.died_in_chapter,
                    "updated_at": character.updated_at,
                })
            })
            .collect(),
    )
}

async fn export_plotline_records(pool: &SqlitePool, novel_id: NovelId) -> Result<Vec<Value>> {
    Ok(novelforge_store::plotlines::list_plot_lines(pool, novel_id)
        .await?
        .into_iter()
        .map(|plotline| {
            json!({
                "id": plotline.id,
                "novel_id": plotline.novel_id,
                "name": plotline.name,
                "type": plotline.line_type,
                "priority": plotline.priority,
                "status": plotline.status,
                "last_chapter_progressed": plotline.last_chapter_progressed,
                "forget_risk_score": plotline.forget_risk_score,
                "notes": parse_json_or_string(&plotline.notes_json),
            })
        })
        .collect())
}

async fn export_deviations(pool: &SqlitePool, chapters: &[ChapterRow]) -> Result<Vec<Value>> {
    let chapter_ids = chapters
        .iter()
        .map(|chapter| chapter.chapter_id)
        .collect::<Vec<_>>();
    // 一条 IN 查询取回全部偏差后在内存按章节分组，替代逐章查询。
    let mut deviations_by_chapter = HashMap::<ChapterId, Vec<DeviationLogRow>>::new();
    for deviation in
        novelforge_store::plotlines::list_deviations_for_chapters(pool, &chapter_ids).await?
    {
        deviations_by_chapter
            .entry(deviation.chapter_id)
            .or_default()
            .push(deviation);
    }

    let mut deviations = Vec::new();
    for chapter in chapters {
        for deviation in deviations_by_chapter
            .remove(&chapter.chapter_id)
            .unwrap_or_default()
        {
            deviations.push(json!({
                "id": deviation.id,
                "chapter_id": deviation.chapter_id,
                "beat_id": deviation.beat_id,
                "severity": deviation.severity,
                "category": deviation.category,
                "description": deviation.description,
                "resolution": deviation.resolution,
                "resolved_at": deviation.resolved_at,
                "created_at": deviation.created_at,
            }));
        }
    }
    Ok(deviations)
}

fn parse_json_or_string(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_owned()))
}

pub fn render_novel_export_txt(export: &NovelExportResponse) -> String {
    let mut output = String::new();

    output.push_str(&format!("{}\n", export.title));
    output.push('\n');

    for (index, chapter) in export.chapters.iter().enumerate() {
        output.push_str(&format!("第 {} 章\n", index + 1));
        output.push_str(&chapter.chapter_text);
        output.push('\n');
        output.push('\n');
    }

    output.trim_end().to_owned()
}

pub fn render_novel_export_md(export: &NovelExportResponse) -> String {
    let mut output = String::new();

    output.push_str(&format!("# {}\n\n", export.title));

    for (index, chapter) in export.chapters.iter().enumerate() {
        output.push_str(&format!("## 第 {} 章\n\n", index + 1));
        output.push_str(&chapter.chapter_text);
        output.push_str("\n\n");
    }

    output.trim_end().to_owned()
}

fn hydrate_read_model(mut read_model: CurrentReadModel) -> CurrentReadModel {
    read_model.chapter_draft =
        build_chapter_draft(read_model.chapter_promise.chapter_id, &read_model.scenes);
    hydrate_chapter_outputs(read_model, 2_400)
}

async fn record_export_manifest(
    pool: &SqlitePool,
    novel_id: NovelId,
    export: &NovelExportResponse,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO export_manifests (
            export_id,
            novel_id,
            export_kind,
            payload_json,
            created_at
        )
        VALUES (?, ?, 'novel_json', ?, ?)
        "#,
    )
    .bind(Uuid::now_v7().to_string())
    .bind(novel_id.0.to_string())
    .bind(serde_json::to_string(export)?)
    .bind(OffsetDateTime::now_utc().unix_timestamp_nanos().to_string())
    .execute(pool)
    .await?;

    Ok(())
}

async fn record_novel_exported_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    export: &NovelExportResponse,
) -> Result<()> {
    let event_store = EventStore::new(pool.clone());
    let aggregate_id = AggregateId(novel_id.0);
    let expected_version = event_store.aggregate_version(aggregate_id).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id,
        aggregate_version: next_version,
        event_type: DomainEventType::NovelExported,
        payload_schema_version: 1,
        payload_json: json!({
            "export_kind": "novel_json",
            "title": export.title,
            "chapter_count": export.chapters.len(),
            "audit_record_count": export.audit_records.len(),
            "plotline_count": export.plotlines.len(),
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!("novel-export:{}:event-v{}", novel_id.0, next_version),
        created_at: OffsetDateTime::now_utc(),
    };
    event_store.append(&event, expected_version).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::api::CreateNovelRequest;

    #[tokio::test]
    async fn rejects_invalid_novel_metadata() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let err = create_novel(
            &pool,
            CreateNovelRequest {
                title: " ".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap_err();

        assert!(err.to_string().contains("invalid_novel_title"));
    }

    #[tokio::test]
    async fn creates_novel_and_loads_its_read_model() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let created = create_novel(
            &pool,
            CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();

        let read_model = load_read_model(&pool, created.novel_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(read_model.novel.title, "Ash Crown");
        assert_eq!(
            read_model.author_intent.long_term_promise,
            "A fallen heir rebuilds a flame empire."
        );
        assert!(read_model
            .plotlines
            .iter()
            .all(|plotline| plotline.name != "Hidden ember path"));
        assert!(read_model.scenes.iter().all(|scene| {
            let draft = scene.draft.as_deref().unwrap_or_default();
            !scene.purpose.contains("hidden ember") && !draft.contains("Lin Chen")
        }));
        assert!(read_model.chapter_draft.chapter_text.is_empty());
        assert_eq!(read_model.chapter_draft.sections.len(), 3);
        assert_eq!(read_model.chapter_length.target_chars, 2_400);
        assert!(read_model.chapter_length.needs_continuation);
        assert!(read_model.latest_verdict.is_none());
    }

    #[tokio::test]
    async fn create_novel_records_initial_domain_events_and_projection_status() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let created = create_novel(
            &pool,
            CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();

        let event_store = novelforge_store::EventStore::new(pool.clone());
        let events = event_store.load_all(created.novel_id).await.unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::NovelCreated
        }));
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::AuthorIntentSet
        }));
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::OpeningPackCreated
        }));
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::ChapterPromiseCreated
        }));
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::ScenePlanned
        }));

        let last_event_id = events
            .last()
            .map(|event| event.event_id.0.to_string())
            .expect("create_novel should append initial events");
        let projection_last_event_id: Option<String> = sqlx::query_scalar(
            r#"
            SELECT last_event_id
            FROM projection_status
            WHERE novel_id = ? AND projection_name = 'read_model_current'
            "#,
        )
        .bind(created.novel_id.0.to_string())
        .fetch_optional(&pool)
        .await
        .unwrap();

        assert_eq!(
            projection_last_event_id.as_deref(),
            Some(last_event_id.as_str())
        );
    }

    #[tokio::test]
    async fn load_read_model_rebuilds_created_novel_projection_from_events() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let created = create_novel(
            &pool,
            CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();

        sqlx::query("DELETE FROM read_model_current WHERE novel_id = ?")
            .bind(created.novel_id.0.to_string())
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM projection_status WHERE novel_id = ?")
            .bind(created.novel_id.0.to_string())
            .execute(&pool)
            .await
            .unwrap();

        let rebuilt = load_read_model(&pool, created.novel_id)
            .await
            .unwrap()
            .expect("created novel read model should rebuild from initial events");

        assert_eq!(rebuilt.novel.title, "Ash Crown");
        assert_eq!(rebuilt.scenes.len(), 3);
        assert_eq!(
            rebuilt.chapter_promise.opening_hook,
            "Define the opening hook before drafting."
        );
        let projection_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM projection_status WHERE novel_id = ? AND projection_name = 'read_model_current'",
        )
        .bind(created.novel_id.0.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(projection_count, 1);
    }

    #[tokio::test]
    async fn load_read_model_rebuilds_when_projection_status_lags_event_stream() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let created = create_novel(
            &pool,
            CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();
        let current = load_read_model(&pool, created.novel_id)
            .await
            .unwrap()
            .expect("created novel read model should exist");
        let mut drafted_scene = current.scenes[0].clone();
        drafted_scene.draft = Some("林辰把火种线索藏进袖中。".to_owned());

        let event_store = novelforge_store::EventStore::new(pool.clone());
        let expected_version = event_store
            .aggregate_version(AggregateId(created.novel_id.0))
            .await
            .unwrap();
        let event = EventEnvelope {
            event_id: EventId::new(),
            novel_id: created.novel_id,
            aggregate_id: AggregateId(created.novel_id.0),
            aggregate_version: expected_version + 1,
            event_type: DomainEventType::SceneDrafted,
            payload_schema_version: 1,
            payload_json: json!({ "scene": drafted_scene }),
            actor: Actor::Agent("writer".to_owned()),
            causation_id: None,
            correlation_id: CorrelationId::new(),
            idempotency_key: "test-stale-read-model-scene-drafted".to_owned(),
            created_at: OffsetDateTime::now_utc(),
        };
        event_store.append(&event, expected_version).await.unwrap();

        let rebuilt = load_read_model(&pool, created.novel_id)
            .await
            .unwrap()
            .expect("stale projection should rebuild from events");

        assert!(rebuilt.scenes.iter().any(|scene| {
            scene
                .draft
                .as_deref()
                .is_some_and(|draft| draft.contains("火种线索"))
        }));
        assert!(rebuilt.chapter_draft.chapter_text.contains("火种线索"));
    }

    #[tokio::test]
    async fn load_read_model_rebuilds_submitted_projection_from_events() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let created = create_novel(
            &pool,
            CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();
        crate::write_command::persist_submitted_write_chapter_command(
            &pool,
            crate::write_command::SubmittedWriteChapterCommand {
                novel_id: Some(created.novel_id),
                idempotency_key: Some("created-submitted-rebuild".to_owned()),
                submissions: vec![crate::workflow::SubmittedSceneDraft {
                    scene_id: None,
                    text: "林辰把火种线索藏在心底，没有向旁人透露。".to_owned(),
                }],
                context_facts: Vec::new(),
            },
        )
        .await
        .unwrap();

        sqlx::query("DELETE FROM read_model_current WHERE novel_id = ?")
            .bind(created.novel_id.0.to_string())
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM projection_status WHERE novel_id = ?")
            .bind(created.novel_id.0.to_string())
            .execute(&pool)
            .await
            .unwrap();

        let rebuilt = load_read_model(&pool, created.novel_id)
            .await
            .unwrap()
            .expect("submitted read model should rebuild from event stream");

        assert_eq!(rebuilt.novel.title, "Ash Crown");
        assert!(rebuilt.latest_verdict.is_some());
        assert!(rebuilt.latest_risk.is_some());
        assert!(rebuilt.scenes.iter().any(|scene| scene.draft.is_some()));
    }

    #[tokio::test]
    async fn exports_novel_chapters_audit_records_and_plotlines() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let created = create_novel(
            &pool,
            CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();

        let exported = export_novel(&pool, created.novel_id)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(exported.novel_id, created.novel_id);
        assert_eq!(exported.title, "Ash Crown");
        assert!(!exported.chapters.is_empty());
        assert!(!exported.chapters[0].scenes.is_empty());
        assert!(exported.chapters[0].chapter_text.is_empty());
        assert!(exported.audit_records.is_empty());
        assert!(!exported.plotlines.is_empty());

        let manifest_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM export_manifests WHERE novel_id = ?")
                .bind(created.novel_id.0.to_string())
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(manifest_count, 1);

        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(created.novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::NovelExported
            })
            .expect("export should write a domain event");
        assert_eq!(event.aggregate_id.0, created.novel_id.0);
        assert_eq!(event.payload_json["export_kind"], "novel_json");
        assert_eq!(event.payload_json["title"], "Ash Crown");
        assert_eq!(event.payload_json["chapter_count"], exported.chapters.len());
    }

    #[tokio::test]
    async fn export_rebuilds_read_model_projection_from_events() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let created = create_novel(
            &pool,
            CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();
        crate::write_command::persist_submitted_write_chapter_command(
            &pool,
            crate::write_command::SubmittedWriteChapterCommand {
                novel_id: Some(created.novel_id),
                idempotency_key: Some("export-rebuild-submitted".to_owned()),
                submissions: vec![crate::workflow::SubmittedSceneDraft {
                    scene_id: None,
                    text: "林辰把火种线索藏在心底，没有向旁人透露。".to_owned(),
                }],
                context_facts: Vec::new(),
            },
        )
        .await
        .unwrap();

        sqlx::query("DELETE FROM read_model_current WHERE novel_id = ?")
            .bind(created.novel_id.0.to_string())
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM projection_status WHERE novel_id = ?")
            .bind(created.novel_id.0.to_string())
            .execute(&pool)
            .await
            .unwrap();

        let exported = export_novel(&pool, created.novel_id)
            .await
            .unwrap()
            .expect("export should rebuild read model projection from events");

        assert_eq!(exported.title, "Ash Crown");
        assert!(!exported.chapters.is_empty());
        assert!(exported
            .chapters
            .iter()
            .flat_map(|chapter| chapter.scenes.iter())
            .any(|scene| scene.draft.is_some()));
        assert!(!exported.audit_records.is_empty());

        let manifest_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM export_manifests WHERE novel_id = ?")
                .bind(created.novel_id.0.to_string())
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(manifest_count, 1);
    }

    #[tokio::test]
    async fn export_includes_v2_series_state_for_restore() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let created = create_novel(
            &pool,
            CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();
        let novel_id = created.novel_id;
        let chapter_id = ChapterId::new();
        let outline_id = uuid::Uuid::now_v7();
        let arc_id = uuid::Uuid::now_v7();
        let beat_id = uuid::Uuid::now_v7();

        novelforge_store::series_state::upsert_series_state_with_event(
            &pool,
            &novelforge_store::series_state::SeriesStateRow {
                novel_id,
                state_json: r#"{"current_chapter":2,"mode":"closed_loop"}"#.to_owned(),
                updated_at: "2026-07-01T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        novelforge_store::chapters::upsert_chapter_with_event(
            &pool,
            &novelforge_store::chapters::ChapterRow {
                chapter_id,
                novel_id,
                chapter_index: 2,
                title: "第二章".to_owned(),
                status: "published".to_owned(),
                plan_json: Some(r#"{"goal":"兑现伏笔"}"#.to_owned()),
                body_json: None,
                final_verdict: None,
                draft: Some("草稿".to_owned()),
                content: Some("正文".to_owned()),
                annotations_json: r#"[{"id":"ann-1","severity":"world_rule"}]"#.to_owned(),
                word_count: 2,
                length_target_min: Some(7000),
                length_target_max: Some(10000),
                published_at: Some("2026-07-01T00:10:00Z".to_owned()),
            },
        )
        .await
        .unwrap();
        novelforge_store::chapters::insert_chapter_snapshot_with_event(
            &pool,
            novel_id,
            &novelforge_store::chapters::ChapterSnapshotRow {
                id: uuid::Uuid::now_v7(),
                chapter_id,
                snapshot_type: "post_revise".to_owned(),
                content: "修订后正文".to_owned(),
                created_at: "2026-07-01T00:11:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let outline = novelforge_store::master_outline::MasterOutlineRow {
            id: outline_id,
            novel_id,
            branch_id: None,
            version: 1,
            title: "总纲".to_owned(),
            premise: "前提".to_owned(),
            ending_anchor: "结局锚点".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        let arc = novelforge_store::master_outline::ArcRow {
            id: arc_id,
            outline_id,
            arc_index: 1,
            title: "第一卷".to_owned(),
            summary: "卷概要".to_owned(),
            chapter_range_start: Some(1),
            chapter_range_end: Some(10),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:01:00Z".to_owned(),
            updated_at: "2026-07-01T00:01:00Z".to_owned(),
        };
        let beat = novelforge_store::master_outline::MasterBeatRow {
            id: beat_id,
            arc_id,
            beat_type: "Setup".to_owned(),
            chapter_slot: Some(2),
            anchored: true,
            intensity: 0.8,
            summary: "关键情节点".to_owned(),
            constraints_json: "[]".to_owned(),
            foreshadowing_json: "[]".to_owned(),
            character_refs_json: "[]".to_owned(),
            plotlines_json: "[]".to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 0,
            created_at: "2026-07-01T00:02:00Z".to_owned(),
            updated_at: "2026-07-01T00:02:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline_tree_with_event(
            &pool,
            &outline,
            &[(arc, vec![beat])],
        )
        .await
        .unwrap();
        novelforge_store::world_bible::upsert_world_bible_with_event(
            &pool,
            &novelforge_store::world_bible::WorldBibleRow {
                novel_id,
                settings_json: r#"[{"name":"九霄大陆"}]"#.to_owned(),
                rules_json: r#"[{"id":"rule-1","description":"禁术有代价"}]"#.to_owned(),
                locations_json: "[]".to_owned(),
                timeline_json: "[]".to_owned(),
                version: 1,
                updated_at: "2026-07-01T00:03:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        novelforge_store::characters::upsert_character_with_event(
            &pool,
            &novelforge_store::characters::CharacterRow {
                id: uuid::Uuid::now_v7(),
                novel_id,
                name: "林越".to_owned(),
                aliases_json: r#"["林少"]"#.to_owned(),
                role: "protagonist".to_owned(),
                traits_json: "[]".to_owned(),
                relationships_json: "[]".to_owned(),
                arc_stage: "awakening".to_owned(),
                arc_beats_json: "[]".to_owned(),
                rule_bindings_json: "[]".to_owned(),
                first_appearance_chapter: Some(1),
                status: "active".to_owned(),
                died_in_chapter: None,
                updated_at: "2026-07-01T00:04:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        novelforge_store::plotlines::upsert_plot_line_with_event(
            &pool,
            &novelforge_store::plotlines::PlotLineRow {
                id: uuid::Uuid::now_v7(),
                novel_id,
                name: "主线推进".to_owned(),
                line_type: "main".to_owned(),
                priority: 9,
                status: "active".to_owned(),
                last_chapter_progressed: Some(2),
                forget_risk_score: 0.2,
                notes_json: "[]".to_owned(),
            },
        )
        .await
        .unwrap();
        novelforge_store::plotlines::insert_deviation_log_with_event(
            &pool,
            novel_id,
            &novelforge_store::plotlines::DeviationLogRow {
                id: uuid::Uuid::now_v7(),
                chapter_id,
                beat_id,
                severity: "Minor".to_owned(),
                category: "BeatDrift".to_owned(),
                description: "节奏轻微偏移".to_owned(),
                resolution: "Accepted".to_owned(),
                resolved_at: None,
                created_at: "2026-07-01T00:12:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let exported = export_novel(&pool, novel_id).await.unwrap().unwrap();

        assert_eq!(exported.series_state["state"]["mode"], "closed_loop");
        assert_eq!(exported.chapter_records[0]["title"], "第二章");
        assert_eq!(
            exported.chapter_snapshots[0]["snapshot_type"],
            "post_revise"
        );
        assert_eq!(exported.master_outline["title"], "总纲");
        assert_eq!(
            exported.master_outline["arcs"][0]["beats"][0]["summary"],
            "关键情节点"
        );
        assert_eq!(exported.world_bible["rules"][0]["id"], "rule-1");
        assert_eq!(exported.characters[0]["name"], "林越");
        assert_eq!(exported.plotline_records[0]["name"], "主线推进");
        assert_eq!(exported.deviations[0]["category"], "BeatDrift");

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::SeriesStateUpserted
        }));
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::PlotLineUpserted
        }));
    }

    #[test]
    fn renders_novel_export_txt_with_chapter_numbering() {
        let export = NovelExportResponse {
            novel_id: NovelId::new(),
            title: "Ash Crown".to_owned(),
            chapters: vec![ExportedChapter {
                chapter_id: ChapterId::new(),
                chapter_text: "第一段".to_owned(),
                scenes: Vec::new(),
            }],
            audit_records: Vec::new(),
            plotlines: Vec::new(),
            chapter_records: Vec::new(),
            chapter_snapshots: Vec::new(),
            series_state: serde_json::Value::Null,
            master_outline: serde_json::Value::Null,
            world_bible: serde_json::Value::Null,
            characters: Vec::new(),
            plotline_records: Vec::new(),
            deviations: Vec::new(),
        };

        let text = render_novel_export_txt(&export);
        assert!(text.contains("Ash Crown"));
        assert!(text.contains("第 1 章"));
        assert!(text.contains("第一段"));
    }

    #[test]
    fn renders_novel_export_md_with_heading_structure() {
        let export = NovelExportResponse {
            novel_id: NovelId::new(),
            title: "Ash Crown".to_owned(),
            chapters: vec![ExportedChapter {
                chapter_id: ChapterId::new(),
                chapter_text: "第一段".to_owned(),
                scenes: Vec::new(),
            }],
            audit_records: Vec::new(),
            plotlines: Vec::new(),
            chapter_records: Vec::new(),
            chapter_snapshots: Vec::new(),
            series_state: serde_json::Value::Null,
            master_outline: serde_json::Value::Null,
            world_bible: serde_json::Value::Null,
            characters: Vec::new(),
            plotline_records: Vec::new(),
            deviations: Vec::new(),
        };

        let text = render_novel_export_md(&export);
        assert!(text.contains("# Ash Crown"));
        assert!(text.contains("## 第 1 章"));
        assert!(text.contains("第一段"));
    }
}
