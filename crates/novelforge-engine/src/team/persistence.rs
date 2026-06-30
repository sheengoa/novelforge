//! Stage 持久化与恢复：把阶段状态写入 `workflow_events`，较大 artifact 写入
//! `candidate_artifacts`，并支持从事件重建 stage history。
//!
//! 第一阶段实现序列化与状态记录，恢复策略读取最新 stage 状态判断是否已发布。

use anyhow::Result;
use novelforge_core::events::WorkflowEventType;
use novelforge_core::ids::{CandidateArtifactId, JobId, NovelId};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::team::artifacts::StageArtifact;
use crate::team::context::{PipelineState, StageName, StageRun, StageStatus, TeamContext};

/// 写入 `workflow_events` 的 stage 进度 payload。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StageProgressPayload {
    pub pipeline_state: String,
    pub stage: String,
    pub round: u8,
    pub stage_status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_id: Option<String>,
}

fn pipeline_state_str(state: PipelineState) -> &'static str {
    match state {
        PipelineState::NotStarted => "not_started",
        PipelineState::Planning => "planning",
        PipelineState::Drafting => "drafting",
        PipelineState::Verifying => "verifying",
        PipelineState::Adjudicating => "adjudicating",
        PipelineState::Revising => "revising",
        PipelineState::Polishing => "polishing",
        PipelineState::Publishing => "publishing",
        PipelineState::Completed => "completed",
        PipelineState::HumanReview => "human_review",
        PipelineState::Blocked => "blocked",
        PipelineState::Failed => "failed",
    }
}

fn stage_status_str(status: StageStatus) -> &'static str {
    match status {
        StageStatus::Pending => "pending",
        StageStatus::Running => "running",
        StageStatus::Succeeded => "succeeded",
        StageStatus::Skipped => "skipped",
        StageStatus::Failed => "failed",
    }
}

fn artifact_kind_str(artifact: &StageArtifact) -> &'static str {
    match artifact {
        StageArtifact::Outline(_) => "outline",
        StageArtifact::Draft(_) => "draft",
        StageArtifact::Audit(_) => "audit",
        StageArtifact::Continuity(_) => "continuity",
        StageArtifact::Director(_) => "director",
        StageArtifact::Polish(_) => "polish",
        StageArtifact::Publish(_) => "publish",
    }
}

/// 记录一个 stage 运行到 `workflow_events`，并把对应 artifact 存入
/// `candidate_artifacts`（若存在）。`workflow_event_id` 必须稳定以保证幂等。
pub async fn record_stage_progress(
    pool: &SqlitePool,
    novel_id: NovelId,
    job_id: JobId,
    pipeline_state: PipelineState,
    run: &StageRun,
    artifact: Option<&StageArtifact>,
) -> Result<()> {
    let (artifact_kind, artifact_id) = if let Some(artifact) = artifact {
        let kind = artifact_kind_str(artifact);
        let candidate_id = CandidateArtifactId::new();
        let payload = serde_json::to_value(artifact)?;
        novelforge_store::jobs::save_candidate_artifact_if_absent(
            pool,
            candidate_id,
            novel_id,
            job_id,
            kind,
            &payload,
            stage_status_str(run.status),
        )
        .await?;
        (Some(kind.to_owned()), Some(candidate_id.0.to_string()))
    } else {
        (None, None)
    };

    let payload = StageProgressPayload {
        pipeline_state: pipeline_state_str(pipeline_state).to_owned(),
        stage: run.stage.as_str().to_owned(),
        round: run.round,
        stage_status: stage_status_str(run.status).to_owned(),
        artifact_kind,
        artifact_id,
    };

    // 事件 id 由 job / stage / round / status 派生，保证重复写入幂等。
    let workflow_event_id = format!(
        "stage:{}:{}:{}:{}",
        job_id.0,
        run.stage.as_str(),
        run.round,
        stage_status_str(run.status)
    );

    novelforge_store::jobs::record_workflow_event_if_absent(
        pool,
        &workflow_event_id,
        novel_id,
        job_id,
        WorkflowEventType::StageProgress,
        &serde_json::to_value(&payload)?,
    )
    .await?;

    Ok(())
}

/// 将整个 `TeamContext` 的 stage 历史持久化（含每个阶段的最终 artifact）。
pub async fn persist_context(pool: &SqlitePool, ctx: &TeamContext) -> Result<()> {
    let Some(job_id) = ctx.job_id else {
        return Ok(());
    };

    for run in &ctx.stage_history {
        let artifact = ctx.artifact(run.stage);
        record_stage_progress(pool, ctx.novel_id, job_id, ctx.state, run, artifact).await?;
    }
    Ok(())
}

/// 从 `workflow_events` 重建的 stage 概览，用于恢复判断。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageHistorySnapshot {
    pub progress: Vec<StageProgressPayload>,
}

impl StageHistorySnapshot {
    /// 是否已发布完成（存在 publish 阶段的 succeeded 事件）。
    pub fn is_published(&self) -> bool {
        self.progress
            .iter()
            .any(|p| p.stage == StageName::Publish.as_str() && p.stage_status == "succeeded")
    }

    /// 最新阶段进度。
    pub fn latest(&self) -> Option<&StageProgressPayload> {
        self.progress.last()
    }
}

/// 从 `workflow_events` 读取并重建 stage 历史快照。
pub async fn load_stage_history(pool: &SqlitePool, job_id: JobId) -> Result<StageHistorySnapshot> {
    let events = novelforge_store::jobs::load_workflow_events_for_job(pool, job_id).await?;
    let progress = events
        .into_iter()
        .filter(|event| event.event_type == WorkflowEventType::StageProgress)
        .filter_map(|event| serde_json::from_value::<StageProgressPayload>(event.payload).ok())
        .collect();
    Ok(StageHistorySnapshot { progress })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::artifacts::{OutlineArtifact, SceneAllocation};

    fn outline_artifact() -> StageArtifact {
        StageArtifact::Outline(OutlineArtifact {
            narrative_structure: "三幕".to_owned(),
            chapter_target_chars: 7000,
            conflict_intensity: 6,
            scene_allocations: vec![SceneAllocation {
                scene_index: 0,
                purpose: "开场".to_owned(),
                target_chars_min: 1,
                target_chars_max: 2,
                required_payoff: vec![],
            }],
            promises_to_make: vec![],
            promises_to_payoff: vec![],
            constraints: vec![],
        })
    }

    #[tokio::test]
    async fn records_stage_progress_and_artifact() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let job_id = JobId::new();
        let run = StageRun::started(StageName::Plan, 0).succeed();

        record_stage_progress(
            &pool,
            novel_id,
            job_id,
            PipelineState::Planning,
            &run,
            Some(&outline_artifact()),
        )
        .await
        .unwrap();

        let snapshot = load_stage_history(&pool, job_id).await.unwrap();
        assert_eq!(snapshot.progress.len(), 1);
        assert_eq!(snapshot.progress[0].stage, "plan");
        assert_eq!(snapshot.progress[0].stage_status, "succeeded");
        assert_eq!(
            snapshot.progress[0].artifact_kind.as_deref(),
            Some("outline")
        );
        assert!(snapshot.progress[0].artifact_id.is_some());
    }

    #[tokio::test]
    async fn recording_same_stage_twice_is_idempotent() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let job_id = JobId::new();
        let run = StageRun::started(StageName::Publish, 0).succeed();

        record_stage_progress(
            &pool,
            novel_id,
            job_id,
            PipelineState::Publishing,
            &run,
            None,
        )
        .await
        .unwrap();
        record_stage_progress(
            &pool,
            novel_id,
            job_id,
            PipelineState::Publishing,
            &run,
            None,
        )
        .await
        .unwrap();

        let snapshot = load_stage_history(&pool, job_id).await.unwrap();
        assert_eq!(snapshot.progress.len(), 1);
        assert!(snapshot.is_published());
    }

    #[tokio::test]
    async fn snapshot_reports_not_published_without_publish_event() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let job_id = JobId::new();
        let run = StageRun::started(StageName::Draft, 0).succeed();

        record_stage_progress(&pool, novel_id, job_id, PipelineState::Drafting, &run, None)
            .await
            .unwrap();

        let snapshot = load_stage_history(&pool, job_id).await.unwrap();
        assert!(!snapshot.is_published());
        assert_eq!(snapshot.latest().unwrap().stage, "draft");
    }

    #[test]
    fn stage_progress_payload_roundtrips() {
        let payload = StageProgressPayload {
            pipeline_state: "verifying".to_owned(),
            stage: "verify".to_owned(),
            round: 1,
            stage_status: "succeeded".to_owned(),
            artifact_kind: Some("audit".to_owned()),
            artifact_id: Some("abc".to_owned()),
        };
        let json = serde_json::to_string(&payload).unwrap();
        let restored: StageProgressPayload = serde_json::from_str(&json).unwrap();
        assert_eq!(payload, restored);
    }
}
