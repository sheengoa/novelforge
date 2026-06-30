//! Artifact Handoff：阶段之间唯一的正式产物。下一阶段只读取它需要的字段。
//!
//! 控制状态保持小，正文与大 JSON 可用 [`ArtifactDescriptor`] 指向持久化内容。

use novelforge_core::api::CurrentReadModel;
use novelforge_core::ids::{ChapterId, PlotLineId, SceneId};
use novelforge_core::models::{AuditFinding, EvidenceRef, FinalVerdict, ForgetRisk};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::agent_runtime::AgentKind;
use crate::team::context::StageName;

/// 大正文或大 JSON 的指针，控制面只存描述符。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactDescriptor {
    pub kind: String,
    pub artifact_id: String,
    pub content_hash: Option<String>,
    pub size_bytes: u64,
    pub producer: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl ArtifactDescriptor {
    pub fn new(kind: impl Into<String>, producer: AgentKind, payload: &str) -> Self {
        Self {
            kind: kind.into(),
            artifact_id: uuid::Uuid::now_v7().to_string(),
            content_hash: Some(format!("len:{}", payload.len())),
            size_bytes: payload.len() as u64,
            producer: producer.as_str().to_owned(),
            created_at: OffsetDateTime::now_utc(),
        }
    }
}

/// 阶段产物的统一封装。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum StageArtifact {
    Outline(OutlineArtifact),
    Draft(DraftArtifact),
    Verify(VerifyArtifact),
    Director(DirectorArtifact),
    Polish(PolishArtifact),
    /// `PublishArtifact` 内嵌完整 `CurrentReadModel`，体积大，装箱避免膨胀枚举。
    Publish(Box<PublishArtifact>),
}

impl StageArtifact {
    /// 该产物归属的阶段，便于写入 `artifacts` map。
    pub fn stage(&self) -> StageName {
        match self {
            Self::Outline(_) => StageName::Plan,
            Self::Draft(_) => StageName::Draft,
            Self::Verify(_) => StageName::Verify,
            Self::Director(_) => StageName::Adjudicate,
            Self::Polish(_) => StageName::Polish,
            Self::Publish(_) => StageName::Publish,
        }
    }
}

// ---------- Outline ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutlineArtifact {
    pub narrative_structure: String,
    pub chapter_target_chars: u32,
    pub conflict_intensity: u8,
    /// 必须 3 个场景分配。
    pub scene_allocations: Vec<SceneAllocation>,
    pub promises_to_make: Vec<String>,
    pub promises_to_payoff: Vec<String>,
    pub constraints: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneAllocation {
    pub scene_index: u8,
    pub purpose: String,
    pub target_chars_min: u32,
    pub target_chars_max: u32,
    pub required_payoff: Vec<String>,
}

// ---------- Draft ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftArtifact {
    pub chapter_id: ChapterId,
    /// 必须 3 个场景。
    pub scenes: Vec<DraftScene>,
    pub delivered_payoffs: Vec<String>,
    pub new_reader_debt: Vec<String>,
    pub ending_hook: String,
    pub full_text_descriptor: Option<ArtifactDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftScene {
    pub scene_id: SceneId,
    pub text: String,
    pub char_count: u32,
    pub conflict_marker: String,
}

// ---------- Audit ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditArtifact {
    pub findings: Vec<AuditFinding>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyArtifact {
    pub audit: AuditArtifact,
    pub continuity: ContinuityArtifact,
}

// ---------- Continuity ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContinuityArtifact {
    pub promise_statuses: Vec<PromiseStatus>,
    pub plotline_progress: Vec<PlotlineProgress>,
    pub forget_risks: Vec<ForgetRiskFinding>,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromiseState {
    Kept,
    Progressed,
    Deferred,
    Broken,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromiseStatus {
    pub promise: String,
    pub state: PromiseState,
    pub evidence: Vec<EvidenceRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlotlineProgress {
    pub plotline_id: PlotLineId,
    pub moved: bool,
    pub movement_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgetRiskFinding {
    pub plotline_id: Option<PlotLineId>,
    pub risk: ForgetRisk,
    pub reason: String,
}

// ---------- Director ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectorArtifact {
    pub decision: DirectorDecision,
    pub revise_focus: Vec<ReviseFocus>,
    pub accepted_findings: Vec<AuditFinding>,
    pub suppressed_findings: Vec<AuditFinding>,
    pub required_actions: Vec<String>,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectorDecision {
    Pass,
    Revise,
    HumanReview,
    Blocked,
    Failed,
}

impl DirectorDecision {
    /// 映射回对外的 `FinalVerdict`。`Failed` 与 `Blocked` 都以阻塞对外呈现。
    pub fn to_final_verdict(self) -> FinalVerdict {
        match self {
            Self::Pass => FinalVerdict::Pass,
            Self::Revise => FinalVerdict::Revise,
            Self::HumanReview => FinalVerdict::HumanReview,
            Self::Blocked | Self::Failed => FinalVerdict::Blocked,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviseFocus {
    pub category: String,
    pub instruction: String,
    pub evidence: Vec<EvidenceRef>,
}

// ---------- Polish ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolishArtifact {
    pub final_text: String,
    pub changes_summary: Vec<String>,
    pub preserved_payoffs: Vec<String>,
}

// ---------- Publish ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishArtifact {
    pub read_model: CurrentReadModel,
    pub final_verdict: FinalVerdict,
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::ids::ChapterId;

    fn sample_outline() -> OutlineArtifact {
        OutlineArtifact {
            narrative_structure: "三幕递进".to_owned(),
            chapter_target_chars: 7_000,
            conflict_intensity: 7,
            scene_allocations: vec![
                SceneAllocation {
                    scene_index: 0,
                    purpose: "公开羞辱".to_owned(),
                    target_chars_min: 1_800,
                    target_chars_max: 2_200,
                    required_payoff: vec!["主角隐忍".to_owned()],
                },
                SceneAllocation {
                    scene_index: 1,
                    purpose: "试炼压力".to_owned(),
                    target_chars_min: 2_400,
                    target_chars_max: 2_800,
                    required_payoff: vec!["展示克制实力".to_owned()],
                },
                SceneAllocation {
                    scene_index: 2,
                    purpose: "私下钩子".to_owned(),
                    target_chars_min: 2_000,
                    target_chars_max: 2_400,
                    required_payoff: vec!["残页线索".to_owned()],
                },
            ],
            promises_to_make: vec!["残页之谜".to_owned()],
            promises_to_payoff: vec!["一场可见的胜利".to_owned()],
            constraints: vec!["不得公开炼火秘密".to_owned()],
        }
    }

    #[test]
    fn stage_artifact_roundtrips_through_serde() {
        let artifact = StageArtifact::Outline(sample_outline());
        let json = serde_json::to_string(&artifact).unwrap();
        let restored: StageArtifact = serde_json::from_str(&json).unwrap();
        assert_eq!(json, serde_json::to_string(&restored).unwrap());
        assert_eq!(restored.stage(), StageName::Plan);
    }

    #[test]
    fn director_artifact_roundtrips_and_maps_decision() {
        let artifact = StageArtifact::Director(DirectorArtifact {
            decision: DirectorDecision::Revise,
            revise_focus: vec![ReviseFocus {
                category: "secret_leak".to_owned(),
                instruction: "隐藏炼火秘密".to_owned(),
                evidence: vec![],
            }],
            accepted_findings: vec![],
            suppressed_findings: vec![],
            required_actions: vec![],
            summary: "需要定向返修".to_owned(),
        });
        let json = serde_json::to_string(&artifact).unwrap();
        let restored: StageArtifact = serde_json::from_str(&json).unwrap();
        assert_eq!(json, serde_json::to_string(&restored).unwrap());
        assert_eq!(restored.stage(), StageName::Adjudicate);
    }

    #[test]
    fn director_decision_maps_to_final_verdict() {
        assert!(matches!(
            DirectorDecision::Pass.to_final_verdict(),
            FinalVerdict::Pass
        ));
        assert!(matches!(
            DirectorDecision::Revise.to_final_verdict(),
            FinalVerdict::Revise
        ));
        assert!(matches!(
            DirectorDecision::HumanReview.to_final_verdict(),
            FinalVerdict::HumanReview
        ));
        assert!(matches!(
            DirectorDecision::Blocked.to_final_verdict(),
            FinalVerdict::Blocked
        ));
        assert!(matches!(
            DirectorDecision::Failed.to_final_verdict(),
            FinalVerdict::Blocked
        ));
    }

    #[test]
    fn descriptor_records_size_and_producer() {
        let descriptor = ArtifactDescriptor::new("draft_full_text", AgentKind::Writer, "正文内容");
        assert_eq!(descriptor.producer, "writer");
        assert_eq!(descriptor.size_bytes, "正文内容".len() as u64);
        assert_eq!(
            descriptor.content_hash.as_deref(),
            Some(format!("len:{}", "正文内容".len()).as_str())
        );
    }

    #[test]
    fn draft_artifact_roundtrips() {
        let artifact = StageArtifact::Draft(DraftArtifact {
            chapter_id: ChapterId::new(),
            scenes: vec![DraftScene {
                scene_id: SceneId::new(),
                text: "场景正文".to_owned(),
                char_count: 4,
                conflict_marker: "high".to_owned(),
            }],
            delivered_payoffs: vec!["payoff".to_owned()],
            new_reader_debt: vec!["debt".to_owned()],
            ending_hook: "钩子".to_owned(),
            full_text_descriptor: None,
        });
        let json = serde_json::to_string(&artifact).unwrap();
        let restored: StageArtifact = serde_json::from_str(&json).unwrap();
        assert_eq!(json, serde_json::to_string(&restored).unwrap());
    }

    #[test]
    fn verify_artifact_roundtrips_and_maps_to_verify_stage() {
        let artifact = StageArtifact::Verify(VerifyArtifact {
            audit: AuditArtifact {
                findings: vec![],
                summary: "audit ok".to_owned(),
            },
            continuity: ContinuityArtifact {
                promise_statuses: vec![],
                plotline_progress: vec![],
                forget_risks: vec![],
                summary: "continuity ok".to_owned(),
            },
        });
        let json = serde_json::to_string(&artifact).unwrap();
        let restored: StageArtifact = serde_json::from_str(&json).unwrap();
        assert_eq!(json, serde_json::to_string(&restored).unwrap());
        assert_eq!(restored.stage(), StageName::Verify);
    }
}
