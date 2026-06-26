use novelforge_core::ids::AuditVerdictId;
use novelforge_core::models::{AuditFinding, AuditSeverity, AuditVerdict, FinalVerdict};

pub fn arbitrate(findings: Vec<AuditFinding>) -> AuditVerdict {
    let mut accepted_findings = Vec::new();
    let mut suppressed_findings = Vec::new();
    let mut required_actions = Vec::new();

    for mut finding in findings {
        if finding.evidence.is_empty() {
            finding.severity = AuditSeverity::Suggestion;
            finding.blocking = false;
            suppressed_findings.push(finding);
            continue;
        }

        if finding.severity == AuditSeverity::Fatal {
            finding.blocking = true;
            required_actions.push(finding.suggested_action.clone());
        }

        accepted_findings.push(finding);
    }

    let final_verdict = if required_actions.is_empty() {
        FinalVerdict::Pass
    } else {
        FinalVerdict::Blocked
    };

    AuditVerdict {
        id: AuditVerdictId::new(),
        final_verdict,
        accepted_findings,
        suppressed_findings,
        required_actions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::ids::SceneId;
    use novelforge_core::models::{EvidenceRef, FinalVerdict};

    fn fatal_finding(evidence: Vec<EvidenceRef>, blocking: bool) -> AuditFinding {
        AuditFinding {
            id: "fatal".to_owned(),
            severity: AuditSeverity::Fatal,
            category: "continuity".to_owned(),
            evidence,
            confidence: 0.95,
            blocking,
            suggested_action: "Keep the secret hidden.".to_owned(),
        }
    }

    #[test]
    fn arbiter_suppresses_evidence_free_fatal_finding() {
        let verdict = arbitrate(vec![fatal_finding(vec![], true)]);

        assert!(matches!(verdict.final_verdict, FinalVerdict::Pass));
        assert!(verdict.accepted_findings.is_empty());
        assert_eq!(verdict.suppressed_findings.len(), 1);
        assert_eq!(
            verdict.suppressed_findings[0].severity,
            AuditSeverity::Suggestion
        );
        assert!(!verdict.suppressed_findings[0].blocking);
    }

    #[test]
    fn arbiter_blocks_evidence_backed_fatal_finding() {
        let verdict = arbitrate(vec![fatal_finding(
            vec![EvidenceRef {
                scene_id: SceneId::new(),
                quote: "hidden ember secret".to_owned(),
                source_hash: "len:19".to_owned(),
            }],
            true,
        )]);

        assert!(matches!(verdict.final_verdict, FinalVerdict::Blocked));
        assert_eq!(verdict.accepted_findings.len(), 1);
        assert_eq!(verdict.required_actions.len(), 1);
    }

    #[test]
    fn arbiter_blocks_evidence_backed_fatal_even_when_input_is_non_blocking() {
        let verdict = arbitrate(vec![fatal_finding(
            vec![EvidenceRef {
                scene_id: SceneId::new(),
                quote: "hidden ember secret".to_owned(),
                source_hash: "len:19".to_owned(),
            }],
            false,
        )]);

        assert!(matches!(verdict.final_verdict, FinalVerdict::Blocked));
        assert!(verdict.accepted_findings[0].blocking);
        assert_eq!(verdict.required_actions, vec!["Keep the secret hidden."]);
    }
}
