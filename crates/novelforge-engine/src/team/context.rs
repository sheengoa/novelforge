//! 写章任务的控制面上下文与阶段状态。
//!
//! `TeamContext` 不长期保存整章正文的多份副本，大正文进入 artifact payload 或
//! descriptor。

use std::collections::BTreeMap;

use novelforge_core::ids::{ChapterId, JobId, NovelId};
use novelforge_core::models::{AuthorIntent, ChapterPromise, CurrentFocus, OpeningPack, PlotLine};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::team::artifacts::StageArtifact;

/// 流水线阶段名。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageName {
    Plan,
    Draft,
    Verify,
    Adjudicate,
    Revise,
    Polish,
    Publish,
}

impl StageName {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Draft => "draft",
            Self::Verify => "verify",
            Self::Adjudicate => "adjudicate",
            Self::Revise => "revise",
            Self::Polish => "polish",
            Self::Publish => "publish",
        }
    }
}

/// 流水线整体状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelineState {
    NotStarted,
    Planning,
    Drafting,
    Verifying,
    Adjudicating,
    Revising,
    Polishing,
    Publishing,
    Completed,
    HumanReview,
    Blocked,
    Failed,
}

/// 单个阶段运行状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageStatus {
    Pending,
    Running,
    Succeeded,
    Skipped,
    Failed,
}

/// 单次阶段运行记录，支撑历史回放与恢复。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageRun {
    pub stage: StageName,
    pub round: u8,
    pub status: StageStatus,
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub finished_at: Option<OffsetDateTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl StageRun {
    pub fn started(stage: StageName, round: u8) -> Self {
        Self {
            stage,
            round,
            status: StageStatus::Running,
            started_at: OffsetDateTime::now_utc(),
            finished_at: None,
            error: None,
        }
    }

    pub fn succeed(mut self) -> Self {
        self.status = StageStatus::Succeeded;
        self.finished_at = Some(OffsetDateTime::now_utc());
        self
    }

    pub fn skip(mut self) -> Self {
        self.status = StageStatus::Skipped;
        self.finished_at = Some(OffsetDateTime::now_utc());
        self
    }

    pub fn fail(mut self, error: impl Into<String>) -> Self {
        self.status = StageStatus::Failed;
        self.finished_at = Some(OffsetDateTime::now_utc());
        self.error = Some(error.into());
        self
    }
}

/// engine 内部最小化的已知事实结构。第一阶段不进入 `novelforge-core`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeFact {
    pub key: String,
    pub value: String,
    pub source: String,
}

/// 用户提交的场景草稿。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmittedSceneDraft {
    pub scene_id: Option<novelforge_core::ids::SceneId>,
    pub text: String,
}

/// 默认最多两次 Draft 尝试。
pub const DEFAULT_MAX_ROUNDS: u8 = 2;

/// 本次写章任务的控制面上下文。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamContext {
    pub novel_id: NovelId,
    pub job_id: Option<JobId>,
    pub chapter_id: ChapterId,
    pub chapter_idx: u32,

    pub novel_title: String,
    pub author_intent: AuthorIntent,
    pub current_focus: CurrentFocus,
    pub opening_pack: OpeningPack,

    pub previous_promises: Vec<ChapterPromise>,
    pub active_plotlines: Vec<PlotLine>,
    pub known_facts: Vec<KnowledgeFact>,

    pub author_scene_drafts: Vec<SubmittedSceneDraft>,

    pub round: u8,
    pub max_rounds: u8,
    pub state: PipelineState,
    pub stage_history: Vec<StageRun>,
    pub artifacts: BTreeMap<StageName, StageArtifact>,
    pub blocked_reason: Option<String>,
}

impl TeamContext {
    /// 记录一次阶段运行到历史。
    pub fn record_stage(&mut self, run: StageRun) {
        self.stage_history.push(run);
    }

    /// 写入阶段产物，覆盖同阶段旧产物（返修会重跑 Verify/Adjudicate）。
    pub fn put_artifact(&mut self, artifact: StageArtifact) {
        self.artifacts.insert(artifact.stage(), artifact);
    }

    pub fn artifact(&self, stage: StageName) -> Option<&StageArtifact> {
        self.artifacts.get(&stage)
    }

    /// 是否还能再发起一轮 Draft。
    pub fn can_revise(&self) -> bool {
        self.round + 1 < self.max_rounds
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::ids::{NovelId, PlotLineId};
    use novelforge_core::models::{AuthorIntent, CurrentFocus, OpeningPack};

    fn empty_context() -> TeamContext {
        let novel_id = NovelId::new();
        TeamContext {
            novel_id,
            job_id: None,
            chapter_id: ChapterId::new(),
            chapter_idx: 1,
            novel_title: "测试".to_owned(),
            author_intent: AuthorIntent {
                novel_id,
                target_reader: "读者".to_owned(),
                long_term_promise: "承诺".to_owned(),
                must_keep: vec![],
                must_avoid: vec![],
                tone_preference: vec![],
            },
            current_focus: CurrentFocus {
                novel_id,
                chapter_start: 1,
                chapter_end: 1,
                focus_points: vec![],
                priority_plotlines: vec![PlotLineId::new()],
                temporary_constraints: vec![],
            },
            opening_pack: OpeningPack {
                novel_id,
                protagonist_hook: "钩子".to_owned(),
                core_conflict: "冲突".to_owned(),
                power_or_edge: None,
                first_payoff: "兑现".to_owned(),
                long_term_promise: "承诺".to_owned(),
                taboo_checks: vec![],
            },
            previous_promises: vec![],
            active_plotlines: vec![],
            known_facts: vec![],
            author_scene_drafts: vec![],
            round: 0,
            max_rounds: DEFAULT_MAX_ROUNDS,
            state: PipelineState::NotStarted,
            stage_history: vec![],
            artifacts: BTreeMap::new(),
            blocked_reason: None,
        }
    }

    #[test]
    fn context_roundtrips_through_serde() {
        let ctx = empty_context();
        let json = serde_json::to_string(&ctx).unwrap();
        let restored: TeamContext = serde_json::from_str(&json).unwrap();
        assert_eq!(json, serde_json::to_string(&restored).unwrap());
    }

    #[test]
    fn stage_run_lifecycle_marks_terminal_state() {
        let run = StageRun::started(StageName::Draft, 0).succeed();
        assert_eq!(run.status, StageStatus::Succeeded);
        assert!(run.finished_at.is_some());

        let failed = StageRun::started(StageName::Verify, 1).fail("provider error");
        assert_eq!(failed.status, StageStatus::Failed);
        assert_eq!(failed.error.as_deref(), Some("provider error"));
    }

    #[test]
    fn can_revise_respects_max_rounds() {
        let mut ctx = empty_context();
        ctx.max_rounds = 2;
        ctx.round = 0;
        assert!(ctx.can_revise());
        ctx.round = 1;
        assert!(!ctx.can_revise());
    }
}
