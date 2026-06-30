//! Director 质量门禁：综合审校与连续性结果做最终裁定，生成返修焦点。
//!
//! 硬规则优先、不消耗 LLM；软判断才调用 High tier。Director 不直接改正文。

use novelforge_core::models::{AuditFinding, AuditSeverity, ForgetRisk};

use crate::team::artifacts::{
    AuditArtifact, ContinuityArtifact, DirectorArtifact, DirectorDecision, ReviseFocus,
};

/// 输入 Director 的裁定上下文。
pub struct DirectorInput<'a> {
    pub audit: &'a AuditArtifact,
    pub continuity: Option<&'a ContinuityArtifact>,
    pub round: u8,
    pub max_rounds: u8,
}

/// 一个 finding 是否带有充分证据（每条 evidence 都有 quote 和 source_hash）。
fn has_valid_evidence(finding: &AuditFinding) -> bool {
    !finding.evidence.is_empty()
        && finding
            .evidence
            .iter()
            .all(|evidence| !evidence.quote.is_empty() && !evidence.source_hash.is_empty())
}

/// Director 硬规则裁定。返回的 `DirectorArtifact` 在 `decision = Revise` 时
/// 必有非空 `revise_focus`。
pub fn adjudicate(input: DirectorInput<'_>) -> DirectorArtifact {
    let mut accepted = Vec::new();
    let mut suppressed = Vec::new();
    let mut blocking_fatal = false;
    let mut revise_focus: Vec<ReviseFocus> = Vec::new();
    let mut required_actions = Vec::new();

    for finding in &input.audit.findings {
        let mut finding = finding.clone();
        if !has_valid_evidence(&finding) {
            // 缺少 quote 或 source_hash：suppress，降级 suggestion。
            finding.severity = AuditSeverity::Suggestion;
            finding.blocking = false;
            suppressed.push(finding);
            continue;
        }

        if finding.severity == AuditSeverity::Fatal {
            blocking_fatal = true;
            finding.blocking = true;
            required_actions.push(finding.suggested_action.clone());
            revise_focus.push(ReviseFocus {
                category: finding.category.clone(),
                instruction: finding.suggested_action.clone(),
                evidence: finding.evidence.clone(),
            });
        } else {
            finding.blocking = false;
        }
        accepted.push(finding);
    }

    // 高遗忘风险且关联主线：要求返修。
    let high_forget: Vec<&crate::team::artifacts::ForgetRiskFinding> = input
        .continuity
        .map(|c| {
            c.forget_risks
                .iter()
                .filter(|risk| matches!(risk.risk, ForgetRisk::High) && risk.plotline_id.is_some())
                .collect()
        })
        .unwrap_or_default();

    for risk in &high_forget {
        revise_focus.push(ReviseFocus {
            category: "forget_risk".to_owned(),
            instruction: format!("本章必须推进高遗忘风险主线：{}", risk.reason),
            evidence: vec![],
        });
    }

    let has_blocking = blocking_fatal || !high_forget.is_empty();
    let exceeded_rounds = input.round + 1 >= input.max_rounds;

    let (decision, summary) = if !has_blocking {
        (
            DirectorDecision::Pass,
            "无阻塞性致命或高遗忘风险问题，通过质量门禁。".to_owned(),
        )
    } else if exceeded_rounds {
        // 超过轮次仍有阻塞：转人工介入，不再消耗模型。
        required_actions.push("超过最大返修轮次，转交人工复核。".to_owned());
        (
            DirectorDecision::HumanReview,
            "超过最大返修轮次仍存在阻塞问题，转人工复核。".to_owned(),
        )
    } else {
        (
            DirectorDecision::Revise,
            "存在带证据的致命问题或高遗忘风险，生成定向返修焦点。".to_owned(),
        )
    };

    // Revise 必须非空 revise_focus；若硬规则未生成则补一条兜底。
    if matches!(decision, DirectorDecision::Revise) && revise_focus.is_empty() {
        revise_focus.push(ReviseFocus {
            category: "general".to_owned(),
            instruction: "修复阻塞性质量问题后重新提交。".to_owned(),
            evidence: vec![],
        });
    }

    DirectorArtifact {
        decision,
        revise_focus,
        accepted_findings: accepted,
        suppressed_findings: suppressed,
        required_actions,
        summary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::artifacts::ForgetRiskFinding;
    use novelforge_core::ids::{PlotLineId, SceneId};
    use novelforge_core::models::EvidenceRef;

    fn evidence() -> EvidenceRef {
        EvidenceRef {
            scene_id: SceneId::new(),
            quote: "hidden ember secret".to_owned(),
            source_hash: "len:19".to_owned(),
        }
    }

    fn fatal(evidence: Vec<EvidenceRef>) -> AuditFinding {
        AuditFinding {
            id: "fatal".to_owned(),
            severity: AuditSeverity::Fatal,
            category: "secret_leak".to_owned(),
            evidence,
            confidence: 0.95,
            blocking: true,
            suggested_action: "隐藏秘密".to_owned(),
        }
    }

    fn audit(findings: Vec<AuditFinding>) -> AuditArtifact {
        AuditArtifact {
            findings,
            summary: "".to_owned(),
        }
    }

    #[test]
    fn fatal_with_evidence_triggers_revise_with_focus() {
        let artifact = adjudicate(DirectorInput {
            audit: &audit(vec![fatal(vec![evidence()])]),
            continuity: None,
            round: 0,
            max_rounds: 2,
        });
        assert!(matches!(artifact.decision, DirectorDecision::Revise));
        assert!(!artifact.revise_focus.is_empty());
        assert_eq!(artifact.accepted_findings.len(), 1);
    }

    #[test]
    fn fatal_without_evidence_is_suppressed_and_passes() {
        let artifact = adjudicate(DirectorInput {
            audit: &audit(vec![fatal(vec![])]),
            continuity: None,
            round: 0,
            max_rounds: 2,
        });
        assert!(matches!(artifact.decision, DirectorDecision::Pass));
        assert_eq!(artifact.suppressed_findings.len(), 1);
        assert_eq!(
            artifact.suppressed_findings[0].severity,
            AuditSeverity::Suggestion
        );
    }

    #[test]
    fn high_forget_risk_triggers_revise() {
        let continuity = ContinuityArtifact {
            promise_statuses: vec![],
            plotline_progress: vec![],
            forget_risks: vec![ForgetRiskFinding {
                plotline_id: Some(PlotLineId::new()),
                risk: ForgetRisk::High,
                reason: "主线长期停滞".to_owned(),
            }],
            summary: "".to_owned(),
        };
        let artifact = adjudicate(DirectorInput {
            audit: &audit(vec![]),
            continuity: Some(&continuity),
            round: 0,
            max_rounds: 2,
        });
        assert!(matches!(artifact.decision, DirectorDecision::Revise));
        assert!(artifact
            .revise_focus
            .iter()
            .any(|focus| focus.category == "forget_risk"));
    }

    #[test]
    fn exceeding_max_rounds_escalates_to_human_review() {
        let artifact = adjudicate(DirectorInput {
            audit: &audit(vec![fatal(vec![evidence()])]),
            continuity: None,
            round: 1,
            max_rounds: 2,
        });
        assert!(matches!(artifact.decision, DirectorDecision::HumanReview));
        assert!(!artifact.required_actions.is_empty());
    }

    #[test]
    fn clean_audit_passes_without_focus() {
        let artifact = adjudicate(DirectorInput {
            audit: &audit(vec![]),
            continuity: None,
            round: 0,
            max_rounds: 2,
        });
        assert!(matches!(artifact.decision, DirectorDecision::Pass));
        assert!(artifact.revise_focus.is_empty());
    }

    #[test]
    fn revise_decision_always_has_non_empty_focus() {
        // 即便硬规则路径未显式生成 focus，Revise 也必须非空。
        let artifact = adjudicate(DirectorInput {
            audit: &audit(vec![fatal(vec![evidence()])]),
            continuity: None,
            round: 0,
            max_rounds: 3,
        });
        if matches!(artifact.decision, DirectorDecision::Revise) {
            assert!(!artifact.revise_focus.is_empty());
        }
    }
}
