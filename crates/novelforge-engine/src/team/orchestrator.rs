//! StageController：编排阶段状态、记录 `StageRun`、写入 artifact。
//!
//! 只负责状态机制，不负责具体 Agent 逻辑——后者在 pipeline 内实现。

use crate::team::artifacts::StageArtifact;
use crate::team::context::{PipelineState, StageName, StageRun, TeamContext};

/// 轻量阶段控制器，借用 `TeamContext` 并在阶段进入/结束时记录历史。
pub struct StageController<'a> {
    ctx: &'a mut TeamContext,
}

impl<'a> StageController<'a> {
    pub fn new(ctx: &'a mut TeamContext) -> Self {
        Self { ctx }
    }

    pub fn context(&self) -> &TeamContext {
        self.ctx
    }

    pub fn context_mut(&mut self) -> &mut TeamContext {
        self.ctx
    }

    /// 设置流水线整体状态。
    pub fn set_state(&mut self, state: PipelineState) {
        self.ctx.state = state;
    }

    /// 运行一个阶段：记录开始，执行闭包，按结果记录成功/失败。
    ///
    /// 闭包返回 `Ok(Some(artifact))` 时写入产物；`Ok(None)` 表示无产物的成功；
    /// `Err` 记录失败并向上传播。
    pub fn run_stage<F>(&mut self, stage: StageName, round: u8, run: F) -> anyhow::Result<()>
    where
        F: FnOnce(&mut TeamContext) -> anyhow::Result<Option<StageArtifact>>,
    {
        let started = StageRun::started(stage, round);
        match run(self.ctx) {
            Ok(artifact) => {
                if let Some(artifact) = artifact {
                    debug_assert_eq!(artifact.stage(), stage, "artifact stage mismatch");
                    self.ctx.put_artifact(artifact);
                }
                self.ctx.record_stage(started.succeed());
                Ok(())
            }
            Err(error) => {
                self.ctx.record_stage(started.fail(error.to_string()));
                Err(error)
            }
        }
    }

    /// 记录一个被跳过的阶段（Role Router 决定不运行）。
    pub fn skip_stage(&mut self, stage: StageName, round: u8) {
        self.ctx
            .record_stage(StageRun::started(stage, round).skip());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::artifacts::{OutlineArtifact, SceneAllocation};
    use crate::team::context::{StageStatus, DEFAULT_MAX_ROUNDS};
    use novelforge_core::ids::{ChapterId, NovelId, PlotLineId};
    use novelforge_core::models::{AuthorIntent, CurrentFocus, OpeningPack};
    use std::collections::BTreeMap;

    fn ctx() -> TeamContext {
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

    fn outline() -> StageArtifact {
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

    #[test]
    fn run_stage_records_success_and_stores_artifact() {
        let mut ctx = ctx();
        let mut controller = StageController::new(&mut ctx);
        controller
            .run_stage(StageName::Plan, 0, |_| Ok(Some(outline())))
            .unwrap();
        assert_eq!(ctx.stage_history.len(), 1);
        assert_eq!(ctx.stage_history[0].status, StageStatus::Succeeded);
        assert!(ctx.artifact(StageName::Plan).is_some());
    }

    #[test]
    fn run_stage_records_failure_and_propagates() {
        let mut ctx = ctx();
        let mut controller = StageController::new(&mut ctx);
        let result = controller.run_stage(StageName::Draft, 0, |_| anyhow::bail!("provider down"));
        assert!(result.is_err());
        assert_eq!(ctx.stage_history[0].status, StageStatus::Failed);
        assert_eq!(ctx.stage_history[0].error.as_deref(), Some("provider down"));
    }

    #[test]
    fn skip_stage_records_skipped_run() {
        let mut ctx = ctx();
        let mut controller = StageController::new(&mut ctx);
        controller.skip_stage(StageName::Polish, 0);
        assert_eq!(ctx.stage_history[0].status, StageStatus::Skipped);
    }
}
