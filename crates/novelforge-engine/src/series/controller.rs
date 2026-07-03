use crate::series::master_outline::MasterOutline;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductionMode {
    SingleChapterFallback,
    SeriesClosedLoop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductionStage {
    Plan,
    Draft,
    Review,
    Polish,
    Publish,
    PausedForHuman,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterventionPoint {
    MasterOutline,
    OutlineExpansion,
    PacingAllocation,
    PlotlineScheduling,
    CharacterChange,
    DeviationReview,
    OutlineRollback,
    BranchSwitch,
    RevisionArbitration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterventionAction {
    Approve,
    Modify,
    Reject,
    ReviseChapter,
    UpdateOutline,
    Ignore,
    RestoreSnapshot,
    SwitchBranch,
    OverrideFalsePositive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingIntervention {
    pub point: InterventionPoint,
    pub label: String,
    pub description: String,
    pub actions: Vec<InterventionAction>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageHistoryEntry {
    pub stage: ProductionStage,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProduceNextChapterPlan {
    pub mode: ProductionMode,
    pub stages: Vec<ProductionStage>,
    pub history: Vec<StageHistoryEntry>,
    pub pending_intervention: Option<PendingIntervention>,
}

pub struct SeriesController;

impl SeriesController {
    pub fn production_mode(outline: Option<&MasterOutline>) -> ProductionMode {
        match outline
            .map(|outline| outline.ending_anchor.trim())
            .filter(|value| !value.is_empty())
        {
            Some(_) => ProductionMode::SeriesClosedLoop,
            None => ProductionMode::SingleChapterFallback,
        }
    }

    pub fn produce_next_chapter_plan(
        outline: Option<&MasterOutline>,
        human_intervention_required: bool,
        intervention_point: Option<InterventionPoint>,
    ) -> ProduceNextChapterPlan {
        if human_intervention_required {
            let point = intervention_point.unwrap_or(InterventionPoint::OutlineExpansion);
            return ProduceNextChapterPlan {
                mode: Self::production_mode(outline),
                stages: vec![ProductionStage::PausedForHuman],
                history: vec![StageHistoryEntry {
                    stage: ProductionStage::PausedForHuman,
                    status: "waiting".to_owned(),
                }],
                pending_intervention: Some(Self::pending_intervention(point)),
            };
        }

        let stages = match Self::production_mode(outline) {
            ProductionMode::SingleChapterFallback => vec![
                ProductionStage::Draft,
                ProductionStage::Review,
                ProductionStage::Polish,
                ProductionStage::Publish,
            ],
            ProductionMode::SeriesClosedLoop => vec![
                ProductionStage::Plan,
                ProductionStage::Draft,
                ProductionStage::Review,
                ProductionStage::Polish,
                ProductionStage::Publish,
            ],
        };
        let history = stages
            .iter()
            .copied()
            .map(|stage| StageHistoryEntry {
                stage,
                status: "pending".to_owned(),
            })
            .collect();

        ProduceNextChapterPlan {
            mode: Self::production_mode(outline),
            stages,
            history,
            pending_intervention: None,
        }
    }

    pub fn pending_intervention(point: InterventionPoint) -> PendingIntervention {
        let (label, description, actions) = match point {
            InterventionPoint::MasterOutline => (
                "总纲创建/编辑",
                "审阅弧、Beat、约束和结局锚点。",
                vec![
                    InterventionAction::Approve,
                    InterventionAction::Modify,
                    InterventionAction::Reject,
                ],
            ),
            InterventionPoint::OutlineExpansion => (
                "大纲延展",
                "审阅本章大纲是否符合总纲窗口。",
                vec![
                    InterventionAction::Approve,
                    InterventionAction::Modify,
                    InterventionAction::Reject,
                ],
            ),
            InterventionPoint::PacingAllocation => (
                "节奏分配",
                "审阅本章节奏强度和篇幅分配。",
                vec![
                    InterventionAction::Approve,
                    InterventionAction::Modify,
                    InterventionAction::Reject,
                ],
            ),
            InterventionPoint::PlotlineScheduling => (
                "主线调度",
                "审阅本章推进的主线选择。",
                vec![
                    InterventionAction::Approve,
                    InterventionAction::Modify,
                    InterventionAction::Reject,
                ],
            ),
            InterventionPoint::CharacterChange => (
                "人物变更",
                "审阅人物库抽取和状态更新建议。",
                vec![InterventionAction::Approve, InterventionAction::Reject],
            ),
            InterventionPoint::DeviationReview => (
                "反向校验偏差",
                "章节偏离总纲约束超阈值，需要裁定处理方式。",
                vec![
                    InterventionAction::ReviseChapter,
                    InterventionAction::UpdateOutline,
                    InterventionAction::Ignore,
                ],
            ),
            InterventionPoint::OutlineRollback => (
                "总纲回滚",
                "从快照恢复总纲版本。",
                vec![
                    InterventionAction::RestoreSnapshot,
                    InterventionAction::Reject,
                ],
            ),
            InterventionPoint::BranchSwitch => (
                "分支切换",
                "切换当前 active branch。",
                vec![InterventionAction::SwitchBranch, InterventionAction::Reject],
            ),
            InterventionPoint::RevisionArbitration => (
                "返修裁定",
                "确认审查结果或覆盖误报。",
                vec![
                    InterventionAction::Approve,
                    InterventionAction::Modify,
                    InterventionAction::OverrideFalsePositive,
                ],
            ),
        };

        PendingIntervention {
            point,
            label: label.to_owned(),
            description: description.to_owned(),
            actions,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::master_outline::MasterOutline;
    use novelforge_core::ids::NovelId;

    fn outline(ending_anchor: &str) -> MasterOutline {
        MasterOutline {
            id: uuid::Uuid::now_v7(),
            novel_id: NovelId::new(),
            branch_id: None,
            version: 1,
            title: "总纲".to_owned(),
            premise: "前提".to_owned(),
            ending_anchor: ending_anchor.to_owned(),
            arcs: vec![],
        }
    }

    #[test]
    fn falls_back_to_single_chapter_when_no_ending_anchor_exists() {
        assert_eq!(
            SeriesController::production_mode(None),
            ProductionMode::SingleChapterFallback
        );
        assert_eq!(
            SeriesController::production_mode(Some(&outline(""))),
            ProductionMode::SingleChapterFallback
        );
    }

    #[test]
    fn produce_next_chapter_uses_five_stage_closed_loop() {
        let plan = SeriesController::produce_next_chapter_plan(Some(&outline("结局")), false, None);

        assert_eq!(plan.mode, ProductionMode::SeriesClosedLoop);
        assert_eq!(
            plan.stages,
            vec![
                ProductionStage::Plan,
                ProductionStage::Draft,
                ProductionStage::Review,
                ProductionStage::Polish,
                ProductionStage::Publish
            ]
        );
        assert_eq!(plan.history.len(), 5);
    }

    #[test]
    fn ten_chapter_generation_keeps_closed_loop_plan() {
        let outline = outline("第十章完成结局锚点");

        let plans = (1..=10)
            .map(|_| SeriesController::produce_next_chapter_plan(Some(&outline), false, None))
            .collect::<Vec<_>>();

        assert_eq!(plans.len(), 10);
        assert!(plans
            .iter()
            .all(|plan| plan.mode == ProductionMode::SeriesClosedLoop));
        assert!(plans.iter().all(|plan| {
            plan.stages
                == vec![
                    ProductionStage::Plan,
                    ProductionStage::Draft,
                    ProductionStage::Review,
                    ProductionStage::Polish,
                    ProductionStage::Publish,
                ]
        }));
    }

    #[test]
    fn human_intervention_pauses_and_records_history() {
        let plan = SeriesController::produce_next_chapter_plan(Some(&outline("结局")), true, None);

        assert_eq!(plan.stages, vec![ProductionStage::PausedForHuman]);
        assert_eq!(plan.history[0].status, "waiting");
    }

    #[test]
    fn human_intervention_can_pause_at_a_specific_planning_decision() {
        let plan = SeriesController::produce_next_chapter_plan(
            Some(&outline("结局")),
            true,
            Some(InterventionPoint::PacingAllocation),
        );

        let intervention = plan
            .pending_intervention
            .expect("plan should include the pending intervention");
        assert_eq!(intervention.point, InterventionPoint::PacingAllocation);
        assert_eq!(intervention.label, "节奏分配");
        assert_eq!(
            intervention.actions,
            vec![
                InterventionAction::Approve,
                InterventionAction::Modify,
                InterventionAction::Reject
            ]
        );
    }

    #[test]
    fn all_spec_intervention_points_have_approval_metadata() {
        let points = [
            InterventionPoint::MasterOutline,
            InterventionPoint::OutlineExpansion,
            InterventionPoint::PacingAllocation,
            InterventionPoint::PlotlineScheduling,
            InterventionPoint::CharacterChange,
            InterventionPoint::DeviationReview,
            InterventionPoint::OutlineRollback,
            InterventionPoint::BranchSwitch,
            InterventionPoint::RevisionArbitration,
        ];

        let labels = points
            .iter()
            .map(|point| SeriesController::pending_intervention(*point).label)
            .collect::<Vec<_>>();

        assert_eq!(
            labels,
            vec![
                "总纲创建/编辑",
                "大纲延展",
                "节奏分配",
                "主线调度",
                "人物变更",
                "反向校验偏差",
                "总纲回滚",
                "分支切换",
                "返修裁定",
            ]
        );
        assert!(points.iter().all(|point| {
            !SeriesController::pending_intervention(*point)
                .actions
                .is_empty()
        }));
    }
}
