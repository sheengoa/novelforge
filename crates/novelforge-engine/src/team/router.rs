//! Role Router：集中决定每个阶段启用哪些 Agent、模型层级与是否允许确定性兜底。
//!
//! 把"是否需要昂贵模型调用"的判断集中在此，避免散落到各 Agent。

use novelforge_core::models::ForgetRisk;
use serde::{Deserialize, Serialize};

use crate::agent_runtime::AgentKind;
use crate::team::artifacts::{AuditArtifact, ContinuityArtifact};
use crate::team::context::TeamContext;
use crate::team::registry::{AgentRegistry, ModelTier};

/// 单个角色的路由决策。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteDecision {
    pub agent_kind: String,
    pub model_tier: String,
    pub required: bool,
    pub reason: String,
}

impl RouteDecision {
    fn new(kind: AgentKind, tier: ModelTier, required: bool, reason: impl Into<String>) -> Self {
        Self {
            agent_kind: kind.as_str().to_owned(),
            model_tier: tier.as_str().to_owned(),
            required,
            reason: reason.into(),
        }
    }
}

/// 是否处于 Mock/确定性模式。Mock 模式下所有角色走 deterministic 路径。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RouterMode {
    pub provider_is_mock: bool,
    pub cost_saver: bool,
}

#[derive(Default)]
pub struct RoleRouter {
    registry: AgentRegistry,
}

impl RoleRouter {
    fn tier(&self, kind: AgentKind) -> ModelTier {
        self.registry.model_tier(kind).unwrap_or(ModelTier::Medium)
    }

    /// Plan 阶段：没有 outline 必须运行 Outliner。
    pub fn route_outliner(&self, ctx: &TeamContext) -> RouteDecision {
        let has_outline = ctx
            .artifact(crate::team::context::StageName::Plan)
            .is_some();
        RouteDecision::new(
            AgentKind::Outliner,
            self.tier(AgentKind::Outliner),
            !has_outline,
            if has_outline {
                "已有大纲产物，可复用"
            } else {
                "缺少大纲产物，必须运行 Outliner"
            },
        )
    }

    /// Draft 阶段：Writer 总是必须运行；有用户草稿时 prompt 优先保留其意图。
    pub fn route_writer(&self, ctx: &TeamContext) -> RouteDecision {
        let has_author_drafts = !ctx.author_scene_drafts.is_empty();
        RouteDecision::new(
            AgentKind::Writer,
            self.tier(AgentKind::Writer),
            true,
            if has_author_drafts {
                "用户提交了场景草稿，Writer 必须保留其意图"
            } else {
                "Writer 必须运行以生成章节草稿"
            },
        )
    }

    /// Verify 阶段：有禁忌/必须避免/上一轮致命问题时 Auditor 必须运行。
    pub fn route_auditor(&self, ctx: &TeamContext, had_previous_fatal: bool) -> RouteDecision {
        let has_taboo =
            !ctx.author_intent.must_avoid.is_empty() || !ctx.opening_pack.taboo_checks.is_empty();
        let required = has_taboo || had_previous_fatal;
        RouteDecision::new(
            AgentKind::Auditor,
            self.tier(AgentKind::Auditor),
            required,
            if required {
                "存在禁忌约束或上一轮致命问题，Auditor 必须运行"
            } else {
                "无显式禁忌，Auditor 可选"
            },
        )
    }

    /// Verify 阶段：有活跃故事线或历史承诺时 Continuity 必须运行。
    pub fn route_continuity(&self, ctx: &TeamContext) -> RouteDecision {
        let required = !ctx.active_plotlines.is_empty() || !ctx.previous_promises.is_empty();
        RouteDecision::new(
            AgentKind::Continuity,
            self.tier(AgentKind::Continuity),
            required,
            if required {
                "存在活跃故事线或历史承诺，Continuity 必须运行"
            } else {
                "无活跃故事线与历史承诺，Continuity 可选"
            },
        )
    }

    /// Adjudicate 阶段：Director 总是运行；致命/高遗忘风险时走硬规则不必先消耗 LLM。
    pub fn route_director(
        &self,
        audit: &AuditArtifact,
        continuity: Option<&ContinuityArtifact>,
    ) -> RouteDecision {
        let has_fatal = audit
            .findings
            .iter()
            .any(|finding| finding.severity == novelforge_core::models::AuditSeverity::Fatal);
        let high_forget = continuity
            .map(|c| {
                c.forget_risks
                    .iter()
                    .any(|risk| matches!(risk.risk, ForgetRisk::High))
            })
            .unwrap_or(false);

        // 硬规则可裁定时不需要 High tier 的软判断。
        let needs_soft_judgement = !has_fatal && !high_forget;
        let tier = if needs_soft_judgement {
            self.tier(AgentKind::Director)
        } else {
            ModelTier::Low
        };
        RouteDecision::new(
            AgentKind::Director,
            tier,
            true,
            if needs_soft_judgement {
                "无致命问题，Director 可用 High tier 做软判断"
            } else {
                "存在致命或高遗忘风险，Director 走硬规则"
            },
        )
    }

    /// Polish 阶段：Director 通过后可运行；成本保护模式可跳过。
    pub fn route_polisher(&self, director_passed: bool, mode: RouterMode) -> RouteDecision {
        let required = director_passed && !mode.cost_saver;
        RouteDecision::new(
            AgentKind::Polisher,
            self.tier(AgentKind::Polisher),
            required,
            if !director_passed {
                "Director 未通过，跳过润色"
            } else if mode.cost_saver {
                "成本保护模式，跳过润色"
            } else {
                "Director 通过，可运行润色"
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::artifacts::ForgetRiskFinding;
    use crate::team::context::{
        KnowledgeFact, PipelineState, StageName, SubmittedSceneDraft, TeamContext,
        DEFAULT_MAX_ROUNDS,
    };
    use novelforge_core::ids::{NovelId, PlotLineId};
    use novelforge_core::models::{
        AuditFinding, AuditSeverity, AuthorIntent, CurrentFocus, ForgetRisk, OpeningPack, PlotLine,
        PlotLineKind, PlotLineStatus,
    };
    use std::collections::BTreeMap;

    fn ctx() -> TeamContext {
        let novel_id = NovelId::new();
        TeamContext {
            novel_id,
            job_id: None,
            chapter_id: novelforge_core::ids::ChapterId::new(),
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
                priority_plotlines: vec![],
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
            known_facts: Vec::<KnowledgeFact>::new(),
            author_scene_drafts: vec![],
            round: 0,
            max_rounds: DEFAULT_MAX_ROUNDS,
            state: PipelineState::NotStarted,
            stage_history: vec![],
            artifacts: BTreeMap::new(),
            blocked_reason: None,
        }
    }

    fn plotline() -> PlotLine {
        PlotLine {
            id: PlotLineId::new(),
            novel_id: NovelId::new(),
            name: "主线".to_owned(),
            kind: PlotLineKind::Main,
            priority: 1,
            status: PlotLineStatus::Active,
            last_progressed_chapter: Some(1),
            reader_forget_risk: ForgetRisk::Low,
        }
    }

    #[test]
    fn outliner_required_when_no_outline_artifact() {
        let router = RoleRouter::default();
        let decision = router.route_outliner(&ctx());
        assert!(decision.required);
        assert_eq!(decision.agent_kind, "outliner");
    }

    #[test]
    fn continuity_required_with_active_plotlines() {
        let router = RoleRouter::default();
        let mut ctx = ctx();
        ctx.active_plotlines.push(plotline());
        assert!(router.route_continuity(&ctx).required);
    }

    #[test]
    fn continuity_optional_without_plotlines_or_promises() {
        let router = RoleRouter::default();
        assert!(!router.route_continuity(&ctx()).required);
    }

    #[test]
    fn auditor_required_when_taboo_checks_present() {
        let router = RoleRouter::default();
        let mut ctx = ctx();
        ctx.opening_pack.taboo_checks.push("不得泄密".to_owned());
        assert!(router.route_auditor(&ctx, false).required);
    }

    #[test]
    fn director_uses_hard_rule_tier_when_fatal_present() {
        let router = RoleRouter::default();
        let audit = AuditArtifact {
            findings: vec![AuditFinding {
                id: "f".to_owned(),
                severity: AuditSeverity::Fatal,
                category: "secret_leak".to_owned(),
                evidence: vec![],
                confidence: 0.9,
                blocking: true,
                suggested_action: "修".to_owned(),
            }],
            summary: "".to_owned(),
        };
        let decision = router.route_director(&audit, None);
        assert!(decision.required);
        assert_eq!(decision.model_tier, "low");
    }

    #[test]
    fn director_uses_high_tier_for_soft_judgement() {
        let router = RoleRouter::default();
        let audit = AuditArtifact {
            findings: vec![],
            summary: "".to_owned(),
        };
        let decision = router.route_director(&audit, None);
        assert_eq!(decision.model_tier, "high");
    }

    #[test]
    fn director_hard_rule_tier_on_high_forget_risk() {
        let router = RoleRouter::default();
        let audit = AuditArtifact {
            findings: vec![],
            summary: "".to_owned(),
        };
        let continuity = ContinuityArtifact {
            promise_statuses: vec![],
            plotline_progress: vec![],
            forget_risks: vec![ForgetRiskFinding {
                plotline_id: Some(PlotLineId::new()),
                risk: ForgetRisk::High,
                reason: "主线停滞".to_owned(),
            }],
            summary: "".to_owned(),
        };
        let decision = router.route_director(&audit, Some(&continuity));
        assert_eq!(decision.model_tier, "low");
    }

    #[test]
    fn polisher_skipped_in_cost_saver_mode() {
        let router = RoleRouter::default();
        let mode = RouterMode {
            provider_is_mock: false,
            cost_saver: true,
        };
        assert!(!router.route_polisher(true, mode).required);
        assert!(router.route_polisher(true, RouterMode::default()).required);
        assert!(!router.route_polisher(false, RouterMode::default()).required);
    }

    #[test]
    fn writer_always_required() {
        let router = RoleRouter::default();
        let mut ctx = ctx();
        assert!(router.route_writer(&ctx).required);
        ctx.author_scene_drafts.push(SubmittedSceneDraft {
            scene_id: None,
            text: "草稿".to_owned(),
        });
        let decision = router.route_writer(&ctx);
        assert!(decision.required);
        assert!(decision.reason.contains("用户"));
    }

    #[test]
    fn outliner_not_required_when_outline_exists() {
        use crate::team::artifacts::{OutlineArtifact, SceneAllocation, StageArtifact};
        let router = RoleRouter::default();
        let mut ctx = ctx();
        ctx.put_artifact(StageArtifact::Outline(OutlineArtifact {
            narrative_structure: "x".to_owned(),
            chapter_target_chars: 7000,
            conflict_intensity: 5,
            scene_allocations: vec![SceneAllocation {
                scene_index: 0,
                purpose: "p".to_owned(),
                target_chars_min: 1,
                target_chars_max: 2,
                required_payoff: vec![],
            }],
            promises_to_make: vec![],
            promises_to_payoff: vec![],
            constraints: vec![],
        }));
        assert!(!router.route_outliner(&ctx).required);
        assert!(ctx.artifact(StageName::Plan).is_some());
    }
}
