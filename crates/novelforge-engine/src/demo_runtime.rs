use anyhow::{anyhow, Context, Result};
use novelforge_core::{
    api::CurrentReadModel,
    events::{Actor, DomainEventType, EventEnvelope, WorkflowEventType},
    ids::{
        AggregateId, CandidateArtifactId, CorrelationId, EventId, JobId, NovelId, ReaderDebtId,
        SceneId,
    },
    models::{PlotLine, Scene},
};
use novelforge_llm::mock::MockProvider;
use novelforge_llm::provider::{LlmProvider, LlmRequest, LlmResponse};
use novelforge_store::{
    event_store::EventStore,
    jobs::{
        create_job_if_absent, find_completed_submitted_job_by_idempotency_key,
        record_workflow_event_if_absent, save_candidate_artifact_if_absent, JobStatus,
    },
    projections::{
        load_current_read_model, projection_is_current, record_projection_status,
        save_current_read_model,
    },
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::collections::HashMap;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::workflow::{
    build_chapter_draft, build_demo_read_model, build_provider_read_model, hydrate_chapter_outputs,
    run_submitted_write_chapter, run_write_chapter_with_target, SubmittedSceneDraft,
    SubmittedWorkflowResult, WorkflowResult, DEFAULT_CONTINUATION_ROUNDS,
};
use novelforge_core::api::ChapterLengthDiagnostics;

pub const READ_MODEL_PROJECTION: &str = "read_model_current";

pub fn demo_novel_id() -> NovelId {
    build_demo_read_model().novel.id
}

pub fn demo_job_id() -> JobId {
    JobId(fixed_uuid(0x301))
}

pub async fn seed_demo(pool: &SqlitePool) -> Result<WorkflowResult> {
    let result = persist_mock_write_chapter(pool).await?;
    ensure_demo_novel_metadata(pool).await?;
    Ok(result)
}

pub async fn reset_demo(pool: &SqlitePool) -> Result<()> {
    let novel_id = demo_novel_id().0.to_string();

    for table in [
        "novels",
        "workflow_events",
        "candidate_artifacts",
        "jobs",
        "read_model_current",
        "projection_status",
        "event_store",
    ] {
        let sql = format!("DELETE FROM {table} WHERE novel_id = ?");
        sqlx::query(&sql).bind(&novel_id).execute(pool).await?;
    }

    Ok(())
}

async fn ensure_demo_novel_metadata(pool: &SqlitePool) -> Result<()> {
    let read_model = load_or_rebuild_demo_read_model(pool)
        .await?
        .unwrap_or_else(build_demo_read_model);
    novelforge_store::novels::ensure_local_user(pool).await?;
    let now = OffsetDateTime::now_utc().unix_timestamp_nanos().to_string();

    sqlx::query(
        r#"
        INSERT INTO novels (
            novel_id,
            owner_id,
            title,
            genre,
            status,
            target_reader,
            long_term_promise,
            created_at,
            updated_at
        )
        VALUES (?, ?, ?, ?, 'drafting', ?, ?, ?, ?)
        ON CONFLICT(novel_id) DO UPDATE SET
            title = excluded.title,
            genre = excluded.genre,
            status = excluded.status,
            target_reader = excluded.target_reader,
            long_term_promise = excluded.long_term_promise,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(read_model.novel.id.0.to_string())
    .bind(novelforge_store::novels::LOCAL_USER_ID)
    .bind(read_model.novel.title)
    .bind(read_model.novel.genre.0)
    .bind(read_model.author_intent.target_reader)
    .bind(read_model.author_intent.long_term_promise)
    .bind(now.clone())
    .bind(now)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn persist_mock_write_chapter(pool: &SqlitePool) -> Result<WorkflowResult> {
    persist_write_chapter_with_provider(
        pool,
        &MockProvider,
        LlmRequest::new("draft_scenes", "Draft three xuanhuan progression scenes."),
    )
    .await
}

pub async fn persist_write_chapter_with_provider(
    pool: &SqlitePool,
    provider: &dyn LlmProvider,
    request: LlmRequest,
) -> Result<WorkflowResult> {
    Ok(
        persist_write_chapter_with_provider_metadata(pool, provider, request)
            .await?
            .workflow_result,
    )
}

#[derive(Debug, Clone)]
pub struct PersistedWriteChapterResult {
    pub workflow_result: WorkflowResult,
    pub provider_response: LlmResponse,
    pub chapter_length: ChapterLengthDiagnostics,
}

pub async fn persist_write_chapter_with_provider_metadata(
    pool: &SqlitePool,
    provider: &dyn LlmProvider,
    request: LlmRequest,
) -> Result<PersistedWriteChapterResult> {
    persist_write_chapter_with_provider_metadata_target(pool, provider, request, 7_000).await
}

pub async fn persist_write_chapter_with_provider_metadata_target(
    pool: &SqlitePool,
    provider: &dyn LlmProvider,
    request: LlmRequest,
    target_chars: u32,
) -> Result<PersistedWriteChapterResult> {
    let result = run_write_chapter_with_target(provider, request, target_chars).await?;
    let mut read_model = build_provider_read_model(&result.scenes, target_chars);
    read_model.chapter_length = result.chapter_length.clone();
    read_model.latest_verdict = build_demo_read_model().latest_verdict;
    read_model.latest_risk = build_demo_read_model().latest_risk;
    let novel_id = read_model.novel.id;
    let job_id = demo_job_id();

    let event_store = EventStore::new(pool.clone());
    for (event, expected_version) in demo_domain_events(&read_model)? {
        event_store
            .append(&event, expected_version)
            .await
            .with_context(|| {
                format!(
                    "append {} with idempotency key {}",
                    event.event_id.0, event.idempotency_key
                )
            })?;
    }

    create_job_if_absent(
        pool,
        job_id,
        novel_id,
        JobStatus::Completed,
        &json!({ "workflow": "phase_1a_mock_write_chapter" }),
    )
    .await?;
    record_workflow_event_if_absent(
        pool,
        "phase-1a-workflow-job-started",
        novel_id,
        job_id,
        WorkflowEventType::JobStarted,
        &json!({ "job_id": job_id, "step": "mock_chapter_started" }),
    )
    .await?;

    for (index, scene) in read_model.scenes.iter().enumerate() {
        let status = if index == 1 { "rejected" } else { "accepted" };
        save_candidate_artifact_if_absent(
            pool,
            fixed_candidate_artifact_id(0x401 + index as u128),
            novel_id,
            job_id,
            "SceneDraft",
            &serde_json::to_value(scene)?,
            status,
        )
        .await?;

        let event_type = if status == "accepted" {
            WorkflowEventType::CandidateArtifactAccepted
        } else {
            WorkflowEventType::CandidateArtifactRejected
        };
        record_workflow_event_if_absent(
            pool,
            &format!("phase-1a-workflow-scene-{}", index + 1),
            novel_id,
            job_id,
            event_type,
            &json!({
                "artifact_type": "SceneDraft",
                "scene_id": scene.id,
                "status": status
            }),
        )
        .await?;
    }

    if let Some(verdict) = read_model.latest_verdict.as_ref() {
        save_candidate_artifact_if_absent(
            pool,
            fixed_candidate_artifact_id(0x421),
            novel_id,
            job_id,
            "AuditReport",
            &serde_json::to_value(verdict)?,
            "accepted",
        )
        .await?;
    }

    let projected = rebuild_demo_projection(pool).await?.ok_or_else(|| {
        anyhow!("demo projection rebuild produced no read model after seeding events")
    })?;
    save_current_read_model(pool, novel_id, &projected).await?;
    record_workflow_event_if_absent(
        pool,
        "phase-1a-workflow-projection-updated",
        novel_id,
        job_id,
        WorkflowEventType::ProjectionUpdated,
        &json!({ "projection": READ_MODEL_PROJECTION }),
    )
    .await?;
    record_workflow_event_if_absent(
        pool,
        "phase-1a-workflow-job-completed",
        novel_id,
        job_id,
        WorkflowEventType::JobCompleted,
        &json!({ "job_id": job_id }),
    )
    .await?;

    Ok(PersistedWriteChapterResult {
        provider_response: result.provider_response,
        chapter_length: result.chapter_length,
        workflow_result: WorkflowResult {
            job_id,
            accepted_scene_count: result.workflow_result.accepted_scene_count,
            blocked_scene_count: result.workflow_result.blocked_scene_count,
        },
    })
}

// Phase 1B submitted drafts are stored as current-projection snapshots plus
// workflow/candidate artifacts, not replayable domain events. Phase 1C should
// event-source submitted drafts so rebuilds can replay submitted changes.
pub async fn persist_submitted_write_chapter(
    pool: &SqlitePool,
    submissions: Vec<SubmittedSceneDraft>,
) -> Result<SubmittedWorkflowResult> {
    persist_submitted_write_chapter_command(
        pool,
        SubmittedWriteChapterCommand {
            novel_id: None,
            idempotency_key: None,
            submissions,
            context_facts: Vec::new(),
        },
    )
    .await
}

#[derive(Debug, Clone)]
pub struct SubmittedWriteChapterCommand {
    pub novel_id: Option<NovelId>,
    pub idempotency_key: Option<String>,
    pub submissions: Vec<SubmittedSceneDraft>,
    pub context_facts: Vec<crate::team::context::KnowledgeFact>,
}

pub async fn persist_submitted_write_chapter_command(
    pool: &SqlitePool,
    command: SubmittedWriteChapterCommand,
) -> Result<SubmittedWorkflowResult> {
    let novel_id = command.novel_id.unwrap_or_else(demo_novel_id);
    let idempotency_key = command
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_owned);

    // 若指定了非 demo novel_id，尝试加载已有 read model 作为基础
    let is_demo_novel = command.novel_id.is_none();
    let base_read_model = if !is_demo_novel {
        crate::product_runtime::load_read_model(pool, novel_id).await?
    } else {
        None
    };

    if let Some(key) = idempotency_key.as_deref() {
        if let Some((job_id, payload)) =
            find_completed_submitted_job_by_idempotency_key(pool, novel_id, key).await?
        {
            let read_model = if is_demo_novel {
                load_or_rebuild_demo_read_model(pool)
                    .await?
                    .ok_or_else(|| anyhow!("submitted duplicate missing read model"))?
            } else {
                crate::product_runtime::load_read_model(pool, novel_id)
                    .await?
                    .ok_or_else(|| anyhow!("submitted duplicate missing read model"))?
            };

            return Ok(SubmittedWorkflowResult {
                job_id,
                accepted_scene_count: payload["accepted_scene_count"].as_u64().unwrap_or(0)
                    as usize,
                blocked_scene_count: payload["blocked_scene_count"].as_u64().unwrap_or(0) as usize,
                read_model,
            });
        }
    }

    let submitted_matches = submitted_scene_matches(&command.submissions);
    let result = run_submitted_write_chapter(command.submissions, base_read_model)?;
    let submitted_scene_indices = submitted_scene_indices(&result.read_model, &submitted_matches)?;
    let job_id = result.job_id;
    let job_key = job_id.0;

    if is_demo_novel {
        ensure_demo_domain_events(pool).await?;
    }

    create_job_if_absent(
        pool,
        job_id,
        novel_id,
        JobStatus::Completed,
        &json!({
            "workflow": "phase_1b_submitted_write_chapter",
            "idempotency_key": idempotency_key,
            "accepted_scene_count": result.accepted_scene_count,
            "blocked_scene_count": result.blocked_scene_count
        }),
    )
    .await?;
    record_workflow_event_if_absent(
        pool,
        &format!("phase-1b-workflow-job-started-{job_key}"),
        novel_id,
        job_id,
        WorkflowEventType::JobStarted,
        &json!({ "job_id": job_id, "step": "submitted_chapter_started" }),
    )
    .await?;

    for (index, scene_index) in submitted_scene_indices.into_iter().enumerate() {
        let scene = &result.read_model.scenes[scene_index];
        let status = if matches!(scene.status, novelforge_core::models::SceneStatus::Audited) {
            "rejected"
        } else {
            "accepted"
        };
        save_candidate_artifact_if_absent(
            pool,
            submitted_candidate_artifact_id(job_id, index),
            novel_id,
            job_id,
            "SceneDraft",
            &serde_json::to_value(scene)?,
            status,
        )
        .await?;
        record_workflow_event_if_absent(
            pool,
            &format!("phase-1b-workflow-scene-{job_key}-{index}"),
            novel_id,
            job_id,
            if status == "accepted" {
                WorkflowEventType::CandidateArtifactAccepted
            } else {
                WorkflowEventType::CandidateArtifactRejected
            },
            &json!({
                "artifact_type": "SceneDraft",
                "scene_id": scene.id,
                "status": status
            }),
        )
        .await?;
    }

    if let Some(verdict) = result.read_model.latest_verdict.as_ref() {
        save_candidate_artifact_if_absent(
            pool,
            submitted_audit_artifact_id(job_id),
            novel_id,
            job_id,
            "AuditReport",
            &serde_json::to_value(verdict)?,
            "accepted",
        )
        .await?;
    }

    if is_demo_novel {
        append_submitted_domain_events(pool, &result, &submitted_matches).await?;

        let projected = rebuild_demo_projection(pool).await?.ok_or_else(|| {
            anyhow!("submitted projection rebuild produced no read model after appending events")
        })?;
        save_current_read_model(pool, novel_id, &projected).await?;
    } else {
        append_submitted_domain_events(pool, &result, &submitted_matches).await?;
        save_current_read_model(pool, novel_id, &result.read_model).await?;
    }
    record_workflow_event_if_absent(
        pool,
        &format!("phase-1b-workflow-projection-updated-{job_key}"),
        novel_id,
        job_id,
        WorkflowEventType::ProjectionUpdated,
        &json!({ "projection": READ_MODEL_PROJECTION }),
    )
    .await?;
    record_workflow_event_if_absent(
        pool,
        &format!("phase-1b-workflow-job-completed-{job_key}"),
        novel_id,
        job_id,
        WorkflowEventType::JobCompleted,
        &json!({ "job_id": job_id }),
    )
    .await?;
    if !is_demo_novel {
        record_read_model_projection_status(pool, novel_id).await?;
    }

    Ok(result)
}

pub(crate) async fn ensure_demo_domain_events(pool: &SqlitePool) -> Result<()> {
    let novel_id = demo_novel_id();
    let event_store = EventStore::new(pool.clone());

    if !event_store.load_all(novel_id).await?.is_empty() {
        return Ok(());
    }

    for (event, expected_version) in demo_domain_events(&build_demo_read_model())? {
        event_store
            .append(&event, expected_version)
            .await
            .with_context(|| {
                format!(
                    "append {} with idempotency key {}",
                    event.event_id.0, event.idempotency_key
                )
            })?;
    }

    Ok(())
}

async fn append_submitted_domain_events(
    pool: &SqlitePool,
    result: &SubmittedWorkflowResult,
    submissions: &[SubmittedSceneMatch],
) -> Result<()> {
    let event_store = EventStore::new(pool.clone());
    let stored_events = event_store.load_all(result.read_model.novel.id).await?;
    let mut aggregate_versions = aggregate_versions(&stored_events);
    let submitted_scene_indices = submitted_scene_indices(&result.read_model, submissions)?;
    let mut events = Vec::new();

    for (index, scene_index) in submitted_scene_indices.into_iter().enumerate() {
        let scene = &result.read_model.scenes[scene_index];
        let event_type = if matches!(scene.status, novelforge_core::models::SceneStatus::Audited) {
            DomainEventType::SceneAudited
        } else {
            DomainEventType::SceneDrafted
        };

        events.push(next_submitted_event(
            SubmittedDomainEvent {
                job_id: result.job_id,
                event_offset: 0x7000 + index as u128,
                novel_id: result.read_model.novel.id,
                aggregate_id: AggregateId(scene.id.0),
                event_type,
                payload_json: json!({ "scene": scene }),
                idempotency_key: format!("phase-1c:{}:scene-{}-submitted", result.job_id.0, index),
            },
            &mut aggregate_versions,
        ));
    }

    if let Some(verdict) = result.read_model.latest_verdict.as_ref() {
        events.push(next_submitted_event(
            SubmittedDomainEvent {
                job_id: result.job_id,
                event_offset: 0x7100,
                novel_id: result.read_model.novel.id,
                aggregate_id: AggregateId(verdict.id.0),
                event_type: DomainEventType::AuditVerdictIssued,
                payload_json: json!({ "verdict": verdict }),
                idempotency_key: format!("phase-1c:{}:audit-verdict-issued", result.job_id.0),
            },
            &mut aggregate_versions,
        ));
    }

    if let Some(risk) = result.read_model.latest_risk.as_ref() {
        events.push(next_submitted_event(
            SubmittedDomainEvent {
                job_id: result.job_id,
                event_offset: 0x7200,
                novel_id: result.read_model.novel.id,
                aggregate_id: AggregateId(result.job_id.0),
                event_type: DomainEventType::RiskScoreCalculated,
                payload_json: json!({ "risk": risk }),
                idempotency_key: format!("phase-1c:{}:risk-score-calculated", result.job_id.0),
            },
            &mut aggregate_versions,
        ));
    }

    for (event, expected_version) in events {
        event_store
            .append(&event, expected_version)
            .await
            .with_context(|| {
                format!(
                    "append {} with idempotency key {}",
                    event.event_id.0, event.idempotency_key
                )
            })?;
    }

    Ok(())
}

fn aggregate_versions(events: &[EventEnvelope]) -> HashMap<AggregateId, u64> {
    let mut versions: HashMap<AggregateId, u64> = HashMap::new();

    for event in events {
        versions
            .entry(event.aggregate_id)
            .and_modify(|version| *version = (*version).max(event.aggregate_version))
            .or_insert(event.aggregate_version);
    }

    versions
}

struct SubmittedDomainEvent {
    job_id: JobId,
    event_offset: u128,
    novel_id: NovelId,
    aggregate_id: AggregateId,
    event_type: DomainEventType,
    payload_json: Value,
    idempotency_key: String,
}

fn next_submitted_event(
    event: SubmittedDomainEvent,
    aggregate_versions: &mut HashMap<AggregateId, u64>,
) -> (EventEnvelope, u64) {
    let expected_version = *aggregate_versions.get(&event.aggregate_id).unwrap_or(&0);
    let aggregate_version = expected_version + 1;
    aggregate_versions.insert(event.aggregate_id, aggregate_version);

    (
        EventEnvelope {
            event_id: submitted_event_id(event.job_id, event.event_offset),
            novel_id: event.novel_id,
            aggregate_id: event.aggregate_id,
            aggregate_version,
            event_type: event.event_type,
            payload_schema_version: 1,
            payload_json: normalize_payload(event.payload_json),
            actor: Actor::System,
            causation_id: None,
            correlation_id: CorrelationId(event.job_id.0),
            idempotency_key: event.idempotency_key,
            created_at: fixed_created_at(),
        },
        expected_version,
    )
}

#[derive(Debug)]
enum SubmittedSceneMatch {
    Existing(SceneId),
    New { text: String },
}

fn submitted_scene_matches(submissions: &[SubmittedSceneDraft]) -> Vec<SubmittedSceneMatch> {
    submissions
        .iter()
        .map(|submission| match submission.scene_id {
            Some(scene_id) => SubmittedSceneMatch::Existing(scene_id),
            None => SubmittedSceneMatch::New {
                text: submission.text.clone(),
            },
        })
        .collect()
}

fn submitted_scene_indices(
    read_model: &CurrentReadModel,
    submissions: &[SubmittedSceneMatch],
) -> Result<Vec<usize>> {
    let mut consumed = vec![false; read_model.scenes.len()];
    let mut scene_indices = Vec::with_capacity(submissions.len());

    for submission in submissions {
        let scene_index = match submission {
            SubmittedSceneMatch::Existing(scene_id) => read_model
                .scenes
                .iter()
                .enumerate()
                .position(|(index, candidate)| !consumed[index] && candidate.id == *scene_id),
            SubmittedSceneMatch::New { text } => {
                read_model
                    .scenes
                    .iter()
                    .enumerate()
                    .position(|(index, candidate)| {
                        !consumed[index]
                            && candidate.purpose == "Submitted scene draft"
                            && candidate.draft.as_deref() == Some(text.as_str())
                    })
            }
        }
        .ok_or_else(|| anyhow!("submitted scene draft missing from read model"))?;

        consumed[scene_index] = true;
        scene_indices.push(scene_index);
    }

    Ok(scene_indices)
}

fn submitted_candidate_artifact_id(job_id: JobId, index: usize) -> CandidateArtifactId {
    CandidateArtifactId(Uuid::from_u128(
        job_id.0.as_u128().wrapping_add(0x5000 + index as u128),
    ))
}

fn submitted_audit_artifact_id(job_id: JobId) -> CandidateArtifactId {
    CandidateArtifactId(Uuid::from_u128(job_id.0.as_u128().wrapping_add(0x5F00)))
}

fn submitted_event_id(job_id: JobId, offset: u128) -> EventId {
    EventId(Uuid::from_u128(job_id.0.as_u128().wrapping_add(offset)))
}

pub async fn load_or_rebuild_demo_read_model(
    pool: &SqlitePool,
) -> Result<Option<CurrentReadModel>> {
    let novel_id = demo_novel_id();

    if projection_is_current(pool, READ_MODEL_PROJECTION, novel_id).await? {
        if let Some(model) = load_current_read_model(pool, novel_id).await? {
            return Ok(Some(model));
        }
    }

    rebuild_demo_projection(pool).await
}

pub async fn demo_projection_is_current(pool: &SqlitePool) -> Result<bool> {
    projection_is_current(pool, READ_MODEL_PROJECTION, demo_novel_id()).await
}

pub async fn rebuild_demo_projection(pool: &SqlitePool) -> Result<Option<CurrentReadModel>> {
    let novel_id = demo_novel_id();
    let events = EventStore::new(pool.clone()).load_all(novel_id).await?;

    if events.is_empty() {
        return Ok(None);
    }

    let projected = project_demo_read_model(&events)?;
    let last_event_id = events.last().map(|event| event.event_id.0.to_string());

    save_current_read_model(pool, novel_id, &projected).await?;
    record_projection_status(
        pool,
        READ_MODEL_PROJECTION,
        novel_id,
        last_event_id.as_deref(),
    )
    .await?;

    Ok(Some(projected))
}

async fn record_read_model_projection_status(pool: &SqlitePool, novel_id: NovelId) -> Result<()> {
    let events = EventStore::new(pool.clone()).load_all(novel_id).await?;
    let last_event_id = events.last().map(|event| event.event_id.0.to_string());

    record_projection_status(
        pool,
        READ_MODEL_PROJECTION,
        novel_id,
        last_event_id.as_deref(),
    )
    .await
}

pub fn project_demo_read_model(events: &[EventEnvelope]) -> Result<CurrentReadModel> {
    let mut novel = None;
    let mut author_intent = None;
    let mut current_focus = None;
    let mut opening_pack = None;
    let mut plotlines = Vec::new();
    let mut scenes = Vec::new();
    let mut chapter_promise: Option<novelforge_core::models::ChapterPromise> = None;
    let mut latest_verdict = None;
    let mut latest_risk = None;
    let mut chapter_length_target_chars = 7_000;
    let mut continuation_rounds_used = 0;

    for event in events {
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
                plotlines.push(payload_field::<PlotLine>(&event.payload_json, "plotline")?);
            }
            DomainEventType::ChapterPromiseCreated => {
                chapter_promise = Some(payload_field(&event.payload_json, "chapter_promise")?);
                chapter_length_target_chars = event
                    .payload_json
                    .get("chapter_length_target_chars")
                    .and_then(Value::as_u64)
                    .and_then(|value| u32::try_from(value).ok())
                    .unwrap_or(7_000);
                continuation_rounds_used = event
                    .payload_json
                    .get("continuation_rounds_used")
                    .and_then(Value::as_u64)
                    .and_then(|value| u8::try_from(value).ok())
                    .unwrap_or(0);
            }
            DomainEventType::ChapterLengthTargetSet => {
                chapter_length_target_chars = event
                    .payload_json
                    .get("target_chars")
                    .and_then(Value::as_u64)
                    .and_then(|value| u32::try_from(value).ok())
                    .unwrap_or(chapter_length_target_chars);
            }
            DomainEventType::ChapterDraftGenerated => {
                for scene in payload_field::<Vec<Scene>>(&event.payload_json, "scenes")? {
                    upsert_scene(&mut scenes, scene);
                }
            }
            DomainEventType::ChapterContinuationRequested => {}
            DomainEventType::ChapterContinuationApplied => {
                for scene in payload_field::<Vec<Scene>>(&event.payload_json, "scenes")? {
                    upsert_scene(&mut scenes, scene);
                }
                continuation_rounds_used = event
                    .payload_json
                    .get("continuation_rounds_used")
                    .and_then(Value::as_u64)
                    .and_then(|value| u8::try_from(value).ok())
                    .unwrap_or(continuation_rounds_used);
            }
            DomainEventType::ScenePlanned
            | DomainEventType::SceneDrafted
            | DomainEventType::SceneAudited => {
                upsert_scene(
                    &mut scenes,
                    payload_field::<Scene>(&event.payload_json, "scene")?,
                );
            }
            DomainEventType::AuditVerdictIssued => {
                latest_verdict = Some(payload_field(&event.payload_json, "verdict")?);
            }
            DomainEventType::RiskScoreCalculated => {
                latest_risk = Some(payload_field(&event.payload_json, "risk")?);
            }
            DomainEventType::SceneAccepted
            | DomainEventType::SceneObserved
            | DomainEventType::KnowledgeFactRecorded
            | DomainEventType::ReaderDebtPlanted
            | DomainEventType::PayoffRecorded
            | DomainEventType::AuditCompleted
            | DomainEventType::AuditFindingRaised
            | DomainEventType::AutomationPolicySet
            | DomainEventType::SeriesStateUpserted
            | DomainEventType::WorldBibleUpserted
            | DomainEventType::MasterOutlineUpserted
            | DomainEventType::CharacterUpserted
            | DomainEventType::ChapterUpserted
            | DomainEventType::ChapterSnapshotUpserted
            | DomainEventType::ChapterAnchorUpserted
            | DomainEventType::MasterOutlineSnapshotUpserted
            | DomainEventType::MasterOutlineBranchUpserted
            | DomainEventType::InterventionUpserted
            | DomainEventType::DeviationLogUpserted
            | DomainEventType::PlotLineUpserted
            | DomainEventType::RevisionRequestUpserted
            | DomainEventType::GuidedSetupDraftUpserted
            | DomainEventType::RevisionHunkCreated
            | DomainEventType::RevisionHunkApplied
            | DomainEventType::SceneDraftRevisionSaved
            | DomainEventType::QualityConfirmationSaved
            | DomainEventType::NovelExported
            | DomainEventType::JobQueued
            | DomainEventType::JobProgressUpdated
            | DomainEventType::JobAttemptRecorded
            | DomainEventType::WorkflowJobCreated
            | DomainEventType::WorkflowJobStatusUpdated
            | DomainEventType::CandidateArtifactSaved
            | DomainEventType::WorkflowEventRecorded
            | DomainEventType::LlmCallRecorded
            | DomainEventType::OperationRecorded => {}
        }
    }

    scenes.sort_by_key(|scene| scene.id.0);
    plotlines.sort_by_key(|plotline| plotline.priority);
    let chapter_promise =
        chapter_promise.ok_or_else(|| anyhow!("projection missing ChapterPromiseCreated event"))?;
    let chapter_draft = build_chapter_draft(chapter_promise.chapter_id, &scenes);

    let read_model = CurrentReadModel {
        novel: novel.ok_or_else(|| anyhow!("projection missing NovelCreated event"))?,
        author_intent: author_intent
            .ok_or_else(|| anyhow!("projection missing AuthorIntentSet event"))?,
        current_focus: current_focus
            .ok_or_else(|| anyhow!("projection missing CurrentFocusSet event"))?,
        opening_pack: opening_pack
            .ok_or_else(|| anyhow!("projection missing OpeningPackCreated event"))?,
        plotlines,
        scenes,
        chapter_draft,
        chapter_length: Default::default(),
        chapter_promise,
        latest_verdict,
        latest_risk,
    };

    let mut read_model = hydrate_chapter_outputs(read_model, chapter_length_target_chars);
    read_model.chapter_length.continuation_rounds_used = continuation_rounds_used;
    read_model.chapter_length.remaining_rounds = if read_model.chapter_length.needs_continuation {
        DEFAULT_CONTINUATION_ROUNDS.saturating_sub(continuation_rounds_used)
    } else {
        0
    };

    Ok(read_model)
}

fn payload_field<T: DeserializeOwned>(payload: &Value, field: &str) -> Result<T> {
    let value = payload
        .get(field)
        .ok_or_else(|| anyhow!("event payload missing field {field}"))?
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

fn demo_domain_events(read_model: &CurrentReadModel) -> Result<Vec<(EventEnvelope, u64)>> {
    let novel_id = read_model.novel.id;
    let chapter_id = read_model.chapter_promise.chapter_id;
    let plotline = read_model
        .plotlines
        .first()
        .ok_or_else(|| anyhow!("demo read model missing plotline"))?;
    let scene_1 = read_model
        .scenes
        .first()
        .ok_or_else(|| anyhow!("demo read model missing scene 1"))?;
    let scene_2 = read_model
        .scenes
        .get(1)
        .ok_or_else(|| anyhow!("demo read model missing scene 2"))?;
    let scene_3 = read_model
        .scenes
        .get(2)
        .ok_or_else(|| anyhow!("demo read model missing scene 3"))?;
    let verdict = read_model
        .latest_verdict
        .as_ref()
        .ok_or_else(|| anyhow!("demo read model missing audit verdict"))?;
    let risk = read_model
        .latest_risk
        .as_ref()
        .ok_or_else(|| anyhow!("demo read model missing risk score"))?;

    let mut events = vec![
        novel_event(
            0x201,
            novel_id,
            1,
            DomainEventType::NovelCreated,
            json!({ "novel": read_model.novel }),
            "phase-1a:novel-created",
        ),
        novel_event(
            0x202,
            novel_id,
            2,
            DomainEventType::AuthorIntentSet,
            json!({ "author_intent": read_model.author_intent }),
            "phase-1a:author-intent-set",
        ),
        novel_event(
            0x203,
            novel_id,
            3,
            DomainEventType::CurrentFocusSet,
            json!({ "current_focus": read_model.current_focus }),
            "phase-1a:current-focus-set",
        ),
        novel_event(
            0x204,
            novel_id,
            4,
            DomainEventType::OpeningPackCreated,
            json!({ "opening_pack": read_model.opening_pack }),
            "phase-1a:opening-pack-created",
        ),
        aggregate_event(
            0x205,
            novel_id,
            AggregateId(plotline.id.0),
            1,
            DomainEventType::PlotLineCreated,
            json!({ "plotline": plotline }),
            "phase-1a:plotline-created",
        ),
        aggregate_event(
            0x206,
            novel_id,
            AggregateId(chapter_id.0),
            1,
            DomainEventType::ChapterPromiseCreated,
            json!({
                "chapter_promise": read_model.chapter_promise,
                "chapter_length_target_chars": read_model.chapter_length.target_chars,
                "continuation_rounds_used": read_model.chapter_length.continuation_rounds_used
            }),
            "phase-1a:chapter-promise-created",
        ),
        aggregate_event(
            0x214,
            novel_id,
            AggregateId(chapter_id.0),
            2,
            DomainEventType::ChapterLengthTargetSet,
            json!({
                "chapter_id": chapter_id,
                "target_chars": read_model.chapter_length.target_chars,
                "min_acceptable_chars": read_model.chapter_length.min_acceptable_chars,
                "max_continuation_rounds": DEFAULT_CONTINUATION_ROUNDS
            }),
            "phase-1a:chapter-length-target-set",
        ),
        aggregate_event(
            0x215,
            novel_id,
            AggregateId(chapter_id.0),
            3,
            DomainEventType::ChapterDraftGenerated,
            json!({
                "chapter_id": chapter_id,
                "scenes": read_model.scenes
            }),
            "phase-1a:chapter-draft-generated",
        ),
        scene_event(
            0x207,
            novel_id,
            scene_1,
            1,
            DomainEventType::ScenePlanned,
            "planned",
        ),
        scene_event(
            0x208,
            novel_id,
            scene_1,
            2,
            DomainEventType::SceneDrafted,
            "drafted",
        ),
        aggregate_event(
            0x209,
            novel_id,
            AggregateId(scene_1.id.0),
            3,
            DomainEventType::SceneAccepted,
            json!({ "scene_id": scene_1.id }),
            "phase-1a:scene-1-accepted",
        ),
        scene_event(
            0x20A,
            novel_id,
            scene_2,
            1,
            DomainEventType::ScenePlanned,
            "planned",
        ),
        scene_event(
            0x20B,
            novel_id,
            scene_2,
            2,
            DomainEventType::SceneDrafted,
            "drafted",
        ),
        scene_event(
            0x20C,
            novel_id,
            scene_2,
            3,
            DomainEventType::SceneAudited,
            "audited",
        ),
        scene_event(
            0x20D,
            novel_id,
            scene_3,
            1,
            DomainEventType::ScenePlanned,
            "planned",
        ),
        scene_event(
            0x20E,
            novel_id,
            scene_3,
            2,
            DomainEventType::SceneDrafted,
            "drafted",
        ),
        aggregate_event(
            0x20F,
            novel_id,
            AggregateId(scene_3.id.0),
            3,
            DomainEventType::SceneAccepted,
            json!({ "scene_id": scene_3.id }),
            "phase-1a:scene-3-accepted",
        ),
        aggregate_event(
            0x210,
            novel_id,
            AggregateId(verdict.id.0),
            1,
            DomainEventType::AuditVerdictIssued,
            json!({ "verdict": verdict }),
            "phase-1a:audit-verdict-issued",
        ),
        aggregate_event(
            0x211,
            novel_id,
            fixed_aggregate_id(0x122),
            1,
            DomainEventType::RiskScoreCalculated,
            json!({ "risk": risk }),
            "phase-1a:risk-score-calculated",
        ),
        aggregate_event(
            0x212,
            novel_id,
            AggregateId(fixed_uuid(0x123)),
            1,
            DomainEventType::ReaderDebtPlanted,
            json!({
                "reader_debt_id": ReaderDebtId(fixed_uuid(0x123)),
                "items": read_model.chapter_promise.new_reader_debt
            }),
            "phase-1a:reader-debt-planted",
        ),
        aggregate_event(
            0x213,
            novel_id,
            AggregateId(fixed_uuid(0x124)),
            1,
            DomainEventType::PayoffRecorded,
            json!({ "items": read_model.chapter_promise.delivered_payoff }),
            "phase-1a:payoff-recorded",
        ),
    ];

    if read_model.chapter_length.continuation_rounds_used > 0 {
        events.push(aggregate_event(
            0x216,
            novel_id,
            AggregateId(chapter_id.0),
            4,
            DomainEventType::ChapterContinuationRequested,
            json!({
                "chapter_id": chapter_id,
                "target_chars": read_model.chapter_length.target_chars,
                "actual_chars": read_model.chapter_length.actual_chars,
                "recommended_scene_id": read_model.chapter_length.recommended_scene_id,
                "rounds_requested": read_model.chapter_length.continuation_rounds_used
            }),
            "phase-1a:chapter-continuation-requested",
        ));
        events.push(aggregate_event(
            0x217,
            novel_id,
            AggregateId(chapter_id.0),
            5,
            DomainEventType::ChapterContinuationApplied,
            json!({
                "chapter_id": chapter_id,
                "scenes": read_model.scenes,
                "continuation_rounds_used": read_model.chapter_length.continuation_rounds_used
            }),
            "phase-1a:chapter-continuation-applied",
        ));
    }

    Ok(events)
}

fn novel_event(
    event_id_suffix: u128,
    novel_id: NovelId,
    aggregate_version: u64,
    event_type: DomainEventType,
    payload_json: Value,
    idempotency_key: &str,
) -> (EventEnvelope, u64) {
    aggregate_event(
        event_id_suffix,
        novel_id,
        AggregateId(novel_id.0),
        aggregate_version,
        event_type,
        payload_json,
        idempotency_key,
    )
}

fn scene_event(
    event_id_suffix: u128,
    novel_id: NovelId,
    scene: &Scene,
    aggregate_version: u64,
    event_type: DomainEventType,
    suffix: &str,
) -> (EventEnvelope, u64) {
    aggregate_event(
        event_id_suffix,
        novel_id,
        AggregateId(scene.id.0),
        aggregate_version,
        event_type,
        json!({ "scene": scene }),
        &format!("phase-1a:scene-{}-{suffix}", scene.id.0),
    )
}

fn aggregate_event(
    event_id_suffix: u128,
    novel_id: NovelId,
    aggregate_id: AggregateId,
    aggregate_version: u64,
    event_type: DomainEventType,
    payload_json: Value,
    idempotency_key: &str,
) -> (EventEnvelope, u64) {
    (
        EventEnvelope {
            event_id: fixed_event_id(event_id_suffix),
            novel_id,
            aggregate_id,
            aggregate_version,
            event_type,
            payload_schema_version: 1,
            payload_json: normalize_payload(payload_json),
            actor: Actor::System,
            causation_id: None,
            correlation_id: fixed_correlation_id(),
            idempotency_key: idempotency_key.to_owned(),
            created_at: fixed_created_at(),
        },
        aggregate_version - 1,
    )
}

fn fixed_candidate_artifact_id(suffix: u128) -> CandidateArtifactId {
    CandidateArtifactId(fixed_uuid(suffix))
}

fn fixed_event_id(suffix: u128) -> EventId {
    EventId(fixed_uuid(suffix))
}

fn fixed_aggregate_id(suffix: u128) -> AggregateId {
    AggregateId(fixed_uuid(suffix))
}

fn fixed_correlation_id() -> CorrelationId {
    CorrelationId(fixed_uuid(0x250))
}

fn fixed_uuid(suffix: u128) -> Uuid {
    Uuid::from_u128(suffix)
}

fn fixed_created_at() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_782_432_000).expect("fixed timestamp is valid")
}

fn normalize_payload(payload: Value) -> Value {
    match serde_json::to_string(&payload) {
        Ok(serialized) => {
            match serde_json::from_str(&serialized) {
                Ok(value) => value,
                Err(err) => {
                    eprintln!("WARN: normalize_payload deserialization failed ({err}), returning original");
                    payload
                }
            }
        }
        Err(err) => {
            eprintln!("WARN: normalize_payload serialization failed ({err}), returning original");
            payload
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::SubmittedSceneDraft;
    use novelforge_core::events::WorkflowEventType;
    use novelforge_core::models::FinalVerdict;

    fn assert_provider_chapter_invariants(model: &CurrentReadModel) {
        assert_eq!(
            model.chapter_draft.chapter_id,
            model.chapter_promise.chapter_id
        );
        assert_eq!(
            model.chapter_length.actual_chars,
            crate::workflow::count_chinese_chapter_chars(&model.chapter_draft.chapter_text)
        );
        assert!(model.chapter_draft.sections.iter().all(|section| {
            model.scenes.iter().any(|scene| {
                scene.id == section.scene_id && scene.chapter_id == model.chapter_promise.chapter_id
            })
        }));
    }

    #[test]
    fn demo_projection_rebuilds_full_current_read_model_from_events() {
        let model = build_demo_read_model();
        let events = demo_domain_events(&model)
            .expect("demo domain events should be generated")
            .into_iter()
            .map(|(event, _)| event)
            .collect::<Vec<_>>();

        let projected =
            project_demo_read_model(&events).expect("demo read model should project from events");

        assert_eq!(
            serde_json::to_value(&projected).unwrap(),
            serde_json::to_value(&model).unwrap()
        );
    }

    #[tokio::test]
    async fn reset_seed_and_rebuild_demo_projection_round_trip() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        assert!(load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .is_none());

        seed_demo(&pool).await.unwrap();
        reset_demo(&pool).await.unwrap();
        assert!(load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .is_none());

        seed_demo(&pool).await.unwrap();
        let projected = load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .expect("seed should create a projection");

        assert_eq!(projected.novel.title, "Ember Ascendant");
        assert!(demo_projection_is_current(&pool).await.unwrap());
    }

    #[tokio::test]
    async fn provider_write_persists_requested_chapter_length_target() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let provider = MockProvider;

        let result = persist_write_chapter_with_provider_metadata_target(
            &pool,
            &provider,
            LlmRequest::new("draft_scenes", "Draft three xuanhuan progression scenes."),
            8_400,
        )
        .await
        .expect("provider write should persist");

        assert_eq!(result.chapter_length.target_chars, 8_400);
        assert!(result.chapter_length.continuation_rounds_used > 0);
        let projected = load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .expect("projection should be saved");
        assert_eq!(projected.chapter_length.target_chars, 8_400);
        assert_eq!(
            projected.chapter_length.continuation_rounds_used,
            result.chapter_length.continuation_rounds_used
        );
        assert_provider_chapter_invariants(&projected);
        assert!(projected
            .chapter_draft
            .chapter_text
            .contains("夜雨落在青岚城外"));
        assert_eq!(projected.scenes[0].target_words_min, 2_100);

        sqlx::query("DELETE FROM read_model_current WHERE novel_id = ?")
            .bind(demo_novel_id().0.to_string())
            .execute(&pool)
            .await
            .unwrap();
        let rebuilt = load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .expect("projection should rebuild from events");
        assert_eq!(rebuilt.chapter_length.target_chars, 8_400);
        assert_eq!(
            rebuilt.chapter_length.continuation_rounds_used,
            result.chapter_length.continuation_rounds_used
        );
        assert_provider_chapter_invariants(&rebuilt);
        assert!(rebuilt
            .chapter_draft
            .chapter_text
            .contains("夜雨落在青岚城外"));
    }

    #[tokio::test]
    async fn provider_projection_rebuilds_after_projection_rows_are_lost() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let provider = MockProvider;

        let result = persist_write_chapter_with_provider_metadata_target(
            &pool,
            &provider,
            LlmRequest::new("draft_scenes", "Draft three xuanhuan progression scenes."),
            8_400,
        )
        .await
        .expect("provider write should persist");

        sqlx::query("DELETE FROM read_model_current WHERE novel_id = ?")
            .bind(demo_novel_id().0.to_string())
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM projection_status WHERE novel_id = ?")
            .bind(demo_novel_id().0.to_string())
            .execute(&pool)
            .await
            .unwrap();

        let rebuilt = load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .expect("projection should rebuild from events");

        assert_eq!(rebuilt.chapter_length.target_chars, 8_400);
        assert_eq!(
            rebuilt.chapter_length.continuation_rounds_used,
            result.chapter_length.continuation_rounds_used
        );
        assert_eq!(
            rebuilt.chapter_draft.chapter_id,
            rebuilt.chapter_promise.chapter_id
        );
        assert_eq!(
            rebuilt.chapter_length.actual_chars,
            crate::workflow::count_chinese_chapter_chars(&rebuilt.chapter_draft.chapter_text)
        );
    }

    #[tokio::test]
    async fn demo_projection_rebuilds_when_projection_status_lags_event_stream() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        seed_demo(&pool).await.unwrap();
        let current = load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .expect("demo read model should exist");
        let mut drafted_scene = current.scenes[0].clone();
        drafted_scene.draft = Some("林辰在雨夜藏起星陨暗号。".to_owned());

        let event_store = EventStore::new(pool.clone());
        let expected_version = event_store
            .aggregate_version(AggregateId(demo_novel_id().0))
            .await
            .unwrap();
        event_store
            .append(
                &EventEnvelope {
                    event_id: EventId::new(),
                    novel_id: demo_novel_id(),
                    aggregate_id: AggregateId(demo_novel_id().0),
                    aggregate_version: expected_version + 1,
                    event_type: DomainEventType::SceneDrafted,
                    payload_schema_version: 1,
                    payload_json: json!({ "scene": drafted_scene }),
                    actor: Actor::Agent("writer".to_owned()),
                    causation_id: None,
                    correlation_id: CorrelationId::new(),
                    idempotency_key: "test-demo-stale-projection-scene-drafted".to_owned(),
                    created_at: OffsetDateTime::now_utc(),
                },
                expected_version,
            )
            .await
            .unwrap();

        let rebuilt = load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .expect("stale demo projection should rebuild from events");

        assert!(rebuilt.scenes.iter().any(|scene| {
            scene
                .draft
                .as_deref()
                .is_some_and(|draft| draft.contains("星陨暗号"))
        }));
        assert!(rebuilt.chapter_draft.chapter_text.contains("星陨暗号"));
        assert!(demo_projection_is_current(&pool).await.unwrap());
    }

    #[tokio::test]
    async fn duplicate_provider_write_does_not_append_domain_events() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let provider = MockProvider;
        let event_store = EventStore::new(pool.clone());

        persist_write_chapter_with_provider_metadata_target(
            &pool,
            &provider,
            LlmRequest::new("draft_scenes", "Draft three xuanhuan progression scenes."),
            8_400,
        )
        .await
        .expect("first provider write should persist");
        let first_count = event_store.count_events(demo_novel_id()).await.unwrap();

        persist_write_chapter_with_provider_metadata_target(
            &pool,
            &provider,
            LlmRequest::new("draft_scenes", "Draft three xuanhuan progression scenes."),
            8_400,
        )
        .await
        .expect("duplicate provider write should be idempotent");
        let second_count = event_store.count_events(demo_novel_id()).await.unwrap();

        assert_eq!(second_count, first_count);
    }

    #[tokio::test]
    async fn provider_write_emits_explicit_chapter_generation_events() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let provider = MockProvider;

        persist_write_chapter_with_provider_metadata_target(
            &pool,
            &provider,
            LlmRequest::new("draft_scenes", "Draft three xuanhuan progression scenes."),
            8_400,
        )
        .await
        .expect("provider write should persist");

        let events = EventStore::new(pool.clone())
            .load_all(demo_novel_id())
            .await
            .unwrap();
        let event_types = events
            .iter()
            .map(|event| serde_json::to_value(&event.event_type).unwrap())
            .collect::<Vec<_>>();

        assert!(event_types.contains(&json!("chapter_length_target_set")));
        assert!(event_types.contains(&json!("chapter_draft_generated")));
        assert!(event_types.contains(&json!("chapter_continuation_requested")));
        assert!(event_types.contains(&json!("chapter_continuation_applied")));
    }

    #[tokio::test]
    async fn explicit_chapter_events_rebuild_provider_projection_without_legacy_payload_fields() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let provider = MockProvider;

        let result = persist_write_chapter_with_provider_metadata_target(
            &pool,
            &provider,
            LlmRequest::new("draft_scenes", "Draft three xuanhuan progression scenes."),
            8_400,
        )
        .await
        .expect("provider write should persist");
        let expected = load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .expect("projection should exist");

        let mut events = EventStore::new(pool.clone())
            .load_all(demo_novel_id())
            .await
            .unwrap();
        for event in events.iter_mut() {
            if event.event_type == DomainEventType::ChapterPromiseCreated {
                event
                    .payload_json
                    .as_object_mut()
                    .unwrap()
                    .remove("chapter_length_target_chars");
                event
                    .payload_json
                    .as_object_mut()
                    .unwrap()
                    .remove("continuation_rounds_used");
            }
        }

        let projected = project_demo_read_model(&events).unwrap();

        assert_eq!(projected.chapter_length.target_chars, 8_400);
        assert_eq!(
            projected.chapter_length.continuation_rounds_used,
            result.chapter_length.continuation_rounds_used
        );
        assert_eq!(
            projected.chapter_draft.chapter_text,
            expected.chapter_draft.chapter_text
        );
    }

    #[tokio::test]
    async fn legacy_chapter_promise_payload_still_rebuilds_provider_projection() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let provider = MockProvider;

        let result = persist_write_chapter_with_provider_metadata_target(
            &pool,
            &provider,
            LlmRequest::new("draft_scenes", "Draft three xuanhuan progression scenes."),
            8_400,
        )
        .await
        .expect("provider write should persist");

        let events = EventStore::new(pool.clone())
            .load_all(demo_novel_id())
            .await
            .unwrap()
            .into_iter()
            .filter(|event| {
                !matches!(
                    event.event_type,
                    DomainEventType::ChapterLengthTargetSet
                        | DomainEventType::ChapterDraftGenerated
                        | DomainEventType::ChapterContinuationRequested
                        | DomainEventType::ChapterContinuationApplied
                )
            })
            .collect::<Vec<_>>();

        let projected = project_demo_read_model(&events).unwrap();

        assert_eq!(projected.chapter_length.target_chars, 8_400);
        assert_eq!(
            projected.chapter_length.continuation_rounds_used,
            result.chapter_length.continuation_rounds_used
        );
        assert_provider_chapter_invariants(&projected);
    }

    #[tokio::test]
    async fn submitted_draft_persists_projection_and_workflow_events() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let result = persist_submitted_write_chapter(
            &pool,
            vec![SubmittedSceneDraft {
                scene_id: None,
                text: "林辰把火种线索藏在心底，没有向旁人透露。".to_owned(),
            }],
        )
        .await
        .unwrap();

        assert_eq!(result.accepted_scene_count, 1);
        assert_eq!(result.blocked_scene_count, 0);

        let projected = load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .expect("projection should exist");
        assert!(matches!(
            projected.latest_verdict.unwrap().final_verdict,
            FinalVerdict::Pass
        ));

        let events = novelforge_store::jobs::load_workflow_events_for_job(&pool, result.job_id)
            .await
            .unwrap();
        let accepted_scene_events = events
            .iter()
            .filter(|event| event.event_type == WorkflowEventType::CandidateArtifactAccepted)
            .count();
        let rejected_scene_events = events
            .iter()
            .filter(|event| event.event_type == WorkflowEventType::CandidateArtifactRejected)
            .count();
        let scene_artifact_count: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*)
            FROM candidate_artifacts
            WHERE job_id = ? AND artifact_type = 'SceneDraft'
            "#,
        )
        .bind(result.job_id.0.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(accepted_scene_events, 1);
        assert_eq!(rejected_scene_events, 0);
        assert_eq!(scene_artifact_count, 1);
        assert!(events
            .iter()
            .any(|event| event.event_type == WorkflowEventType::JobCompleted));
    }

    #[tokio::test]
    async fn submitted_draft_persists_audit_report_artifact() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let result = persist_submitted_write_chapter(
            &pool,
            vec![SubmittedSceneDraft {
                scene_id: None,
                text: "林辰把火种线索藏在心底，没有向旁人透露。".to_owned(),
            }],
        )
        .await
        .unwrap();

        let audit_report_count: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*)
            FROM candidate_artifacts
            WHERE job_id = ? AND artifact_type = 'AuditReport' AND status = 'accepted'
            "#,
        )
        .bind(result.job_id.0.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(audit_report_count, 1);
    }

    #[tokio::test]
    async fn submitted_projection_rebuilds_from_event_store() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        seed_demo(&pool).await.unwrap();
        let result = persist_submitted_write_chapter(
            &pool,
            vec![SubmittedSceneDraft {
                scene_id: None,
                text: "林辰把火种线索藏在心底，没有向旁人透露。".to_owned(),
            }],
        )
        .await
        .unwrap();

        assert_eq!(result.accepted_scene_count, 1);

        let submitted_snapshot = load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .expect("submitted snapshot should exist");
        assert!(matches!(
            submitted_snapshot.latest_verdict.unwrap().final_verdict,
            FinalVerdict::Pass
        ));

        sqlx::query("DELETE FROM read_model_current WHERE novel_id = ?")
            .bind(demo_novel_id().0.to_string())
            .execute(&pool)
            .await
            .unwrap();

        let rebuilt = load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .expect("submitted domain events should rebuild a projection");

        assert!(matches!(
            rebuilt.latest_verdict.unwrap().final_verdict,
            FinalVerdict::Pass
        ));

        let domain_events = EventStore::new(pool.clone())
            .load_all(demo_novel_id())
            .await
            .unwrap();
        assert!(domain_events
            .iter()
            .any(|event| event.event_type == DomainEventType::SceneDrafted
                && event.idempotency_key.starts_with("phase-1c:")));
        assert!(domain_events.iter().any(|event| event.event_type
            == DomainEventType::AuditVerdictIssued
            && event.idempotency_key.starts_with("phase-1c:")));
        assert!(domain_events.iter().any(|event| event.event_type
            == DomainEventType::RiskScoreCalculated
            && event.idempotency_key.starts_with("phase-1c:")));
    }

    #[tokio::test]
    async fn blocked_submitted_projection_rebuilds_audited_event_from_event_store() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        seed_demo(&pool).await.unwrap();
        persist_submitted_write_chapter(
            &pool,
            vec![SubmittedSceneDraft {
                scene_id: None,
                text: "The elder announces the hidden ember secret before the whole sect."
                    .to_owned(),
            }],
        )
        .await
        .unwrap();

        sqlx::query("DELETE FROM read_model_current WHERE novel_id = ?")
            .bind(demo_novel_id().0.to_string())
            .execute(&pool)
            .await
            .unwrap();

        let rebuilt = load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .expect("blocked submitted domain events should rebuild a projection");

        assert!(matches!(
            rebuilt.latest_verdict.unwrap().final_verdict,
            FinalVerdict::Blocked
        ));

        let domain_events = EventStore::new(pool.clone())
            .load_all(demo_novel_id())
            .await
            .unwrap();
        assert!(domain_events
            .iter()
            .any(|event| event.event_type == DomainEventType::SceneAudited
                && event.idempotency_key.starts_with("phase-1c:")));
    }

    #[tokio::test]
    async fn submitted_domain_events_recover_projection_after_projection_rows_are_lost() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        persist_submitted_write_chapter(
            &pool,
            vec![SubmittedSceneDraft {
                scene_id: None,
                text: "林辰把火种线索藏在心底，没有向旁人透露。".to_owned(),
            }],
        )
        .await
        .unwrap();

        sqlx::query("DELETE FROM read_model_current WHERE novel_id = ?")
            .bind(demo_novel_id().0.to_string())
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM projection_status WHERE novel_id = ?")
            .bind(demo_novel_id().0.to_string())
            .execute(&pool)
            .await
            .unwrap();

        let recovered = load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .expect("projection should recover from submitted domain events");

        assert!(matches!(
            recovered.latest_verdict.unwrap().final_verdict,
            FinalVerdict::Pass
        ));
        assert!(demo_projection_is_current(&pool).await.unwrap());
    }

    #[tokio::test]
    async fn created_novel_submitted_command_records_domain_events_and_projection_status() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        for index in 1..=2 {
            let created = crate::product_runtime::create_novel(
                &pool,
                novelforge_core::api::CreateNovelRequest {
                    title: format!("Ash Crown {index}"),
                    target_reader: "Progression readers".to_owned(),
                    long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
                },
            )
            .await
            .unwrap();
            let result = persist_submitted_write_chapter_command(
                &pool,
                SubmittedWriteChapterCommand {
                    novel_id: Some(created.novel_id),
                    idempotency_key: Some(format!("created-compatible-{index}")),
                    submissions: vec![SubmittedSceneDraft {
                        scene_id: None,
                        text: "林辰把火种线索藏在心底，没有向旁人透露。".to_owned(),
                    }],
                    context_facts: Vec::new(),
                },
            )
            .await
            .unwrap();

            assert_eq!(result.accepted_scene_count, 1);

            let last_event_id: String = sqlx::query_scalar(
                r#"
                SELECT event_id
                FROM event_store
                WHERE novel_id = ?
                ORDER BY sequence DESC
                LIMIT 1
                "#,
            )
            .bind(created.novel_id.0.to_string())
            .fetch_one(&pool)
            .await
            .unwrap();
            let projection_last_event_id: Option<String> = sqlx::query_scalar(
                r#"
                SELECT last_event_id
                FROM projection_status
                WHERE novel_id = ? AND projection_name = ?
                "#,
            )
            .bind(created.novel_id.0.to_string())
            .bind(READ_MODEL_PROJECTION)
            .fetch_optional(&pool)
            .await
            .unwrap();

            assert_eq!(
                projection_last_event_id.as_deref(),
                Some(last_event_id.as_str())
            );
        }
    }

    #[tokio::test]
    async fn created_novel_submitted_duplicate_rebuilds_stale_read_model_from_events() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let created = crate::product_runtime::create_novel(
            &pool,
            novelforge_core::api::CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();
        let first = persist_submitted_write_chapter_command(
            &pool,
            SubmittedWriteChapterCommand {
                novel_id: Some(created.novel_id),
                idempotency_key: Some("created-compatible-stale-duplicate".to_owned()),
                submissions: vec![SubmittedSceneDraft {
                    scene_id: None,
                    text: "林辰把火种线索藏在心底，没有向旁人透露。".to_owned(),
                }],
                context_facts: Vec::new(),
            },
        )
        .await
        .unwrap();
        let mut drafted_scene = first.read_model.scenes[0].clone();
        drafted_scene.draft = Some("林辰在雨夜藏起星陨暗号。".to_owned());

        let event_store = EventStore::new(pool.clone());
        let expected_version = event_store
            .aggregate_version(AggregateId(created.novel_id.0))
            .await
            .unwrap();
        event_store
            .append(
                &EventEnvelope {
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
                    idempotency_key: "test-created-compatible-stale-duplicate".to_owned(),
                    created_at: OffsetDateTime::now_utc(),
                },
                expected_version,
            )
            .await
            .unwrap();

        let second = persist_submitted_write_chapter_command(
            &pool,
            SubmittedWriteChapterCommand {
                novel_id: Some(created.novel_id),
                idempotency_key: Some("created-compatible-stale-duplicate".to_owned()),
                submissions: vec![SubmittedSceneDraft {
                    scene_id: None,
                    text: "重复提交文本不同，但应复用已完成 job 和重放后的投影。".to_owned(),
                }],
                context_facts: Vec::new(),
            },
        )
        .await
        .unwrap();

        assert_eq!(second.job_id, first.job_id);
        assert!(second.read_model.scenes.iter().any(|scene| {
            scene
                .draft
                .as_deref()
                .is_some_and(|draft| draft.contains("星陨暗号"))
        }));
    }
}
