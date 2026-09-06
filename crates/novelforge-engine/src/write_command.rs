//! 共享的提交式写章命令（`SubmittedWriteChapterCommand`）持久化层。
//!
//! ARCH-07 边界整理：该命令是 routes / team_runtime 等生产路径共用的持久化入口，
//! 此前定义在 demo_runtime 中导致生产链路依赖演示模块；现迁至独立模块。
//! 命令本身兼容两类小说：
//! - `novel_id` 为空：回落 demo 小说（demo-seed 的演示写章路径），
//!   该分支使用的种子/投影能力来自 [`crate::demo_runtime`]；
//! - `novel_id` 指定：走 [`crate::product_runtime`] 的正式读模型。

use anyhow::{anyhow, Context, Result};
use novelforge_core::{
    api::CurrentReadModel,
    events::{Actor, DomainEventType, EventEnvelope, WorkflowEventType},
    ids::{AggregateId, CandidateArtifactId, CorrelationId, EventId, JobId, NovelId, SceneId},
};
use novelforge_store::{
    event_store::EventStore,
    jobs::{
        create_job_if_absent, find_completed_submitted_job_by_idempotency_key,
        record_workflow_event_if_absent, save_candidate_artifact_if_absent, JobStatus,
    },
    projections::{save_current_read_model, READ_MODEL_PROJECTION},
};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::collections::HashMap;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::demo_runtime::{
    demo_novel_id, ensure_demo_domain_events, load_or_rebuild_demo_read_model, normalize_payload,
    rebuild_demo_projection,
};
use crate::product_runtime::{load_read_model, record_read_model_projection_status};
use crate::workflow::{run_submitted_write_chapter, SubmittedSceneDraft, SubmittedWorkflowResult};

#[derive(Debug, Clone)]
pub struct SubmittedWriteChapterCommand {
    pub novel_id: Option<NovelId>,
    pub idempotency_key: Option<String>,
    pub submissions: Vec<SubmittedSceneDraft>,
    pub context_facts: Vec<crate::team::context::KnowledgeFact>,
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
        load_read_model(pool, novel_id).await?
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
                load_read_model(pool, novel_id)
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

fn fixed_created_at() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_782_432_000).expect("fixed timestamp is valid")
}
