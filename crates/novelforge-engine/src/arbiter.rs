use novelforge_core::ids::AuditVerdictId;
use novelforge_core::models::{AuditFinding, AuditSeverity, AuditVerdict, FinalVerdict};

pub fn arbitrate(findings: Vec<AuditFinding>) -> AuditVerdict {
    let mut accepted_findings = Vec::new();
    let mut suppressed_findings = Vec::new();
    let mut required_actions = Vec::new();

    for mut finding in findings {
        let has_valid_evidence = !finding.evidence.is_empty()
            && finding
                .evidence
                .iter()
                .all(|evidence| !evidence.quote.is_empty() && !evidence.source_hash.is_empty());

        if !has_valid_evidence {
            finding.severity = AuditSeverity::Suggestion;
            finding.blocking = false;
            suppressed_findings.push(finding);
            continue;
        }

        if finding.severity == AuditSeverity::Fatal {
            finding.blocking = true;
            required_actions.push(finding.suggested_action.clone());
        } else {
            finding.blocking = false;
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

    fn important_finding(evidence: Vec<EvidenceRef>, blocking: bool) -> AuditFinding {
        AuditFinding {
            id: "important".to_owned(),
            severity: AuditSeverity::Important,
            category: "craft".to_owned(),
            evidence,
            confidence: 0.8,
            blocking,
            suggested_action: "Clarify the payoff.".to_owned(),
        }
    }

    fn valid_evidence() -> EvidenceRef {
        EvidenceRef {
            scene_id: SceneId::new(),
            quote: "hidden ember secret".to_owned(),
            source_hash: "len:19".to_owned(),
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
        let verdict = arbitrate(vec![fatal_finding(vec![valid_evidence()], true)]);

        assert!(matches!(verdict.final_verdict, FinalVerdict::Blocked));
        assert_eq!(verdict.accepted_findings.len(), 1);
        assert_eq!(verdict.required_actions.len(), 1);
    }

    #[test]
    fn arbiter_blocks_evidence_backed_fatal_even_when_input_is_non_blocking() {
        let verdict = arbitrate(vec![fatal_finding(vec![valid_evidence()], false)]);

        assert!(matches!(verdict.final_verdict, FinalVerdict::Blocked));
        assert!(verdict.accepted_findings[0].blocking);
        assert_eq!(verdict.required_actions, vec!["Keep the secret hidden."]);
    }

    #[test]
    fn arbiter_normalizes_non_fatal_blocking_finding_to_non_blocking_pass() {
        let verdict = arbitrate(vec![important_finding(vec![valid_evidence()], true)]);

        assert!(matches!(verdict.final_verdict, FinalVerdict::Pass));
        assert_eq!(verdict.accepted_findings.len(), 1);
        assert!(!verdict.accepted_findings[0].blocking);
        assert!(verdict.required_actions.is_empty());
    }

    #[test]
    fn arbiter_suppresses_fatal_finding_with_invalid_evidence_fields() {
        let scene_id = SceneId::new();
        let verdict = arbitrate(vec![
            fatal_finding(
                vec![EvidenceRef {
                    scene_id,
                    quote: String::new(),
                    source_hash: "len:19".to_owned(),
                }],
                true,
            ),
            fatal_finding(
                vec![EvidenceRef {
                    scene_id,
                    quote: "hidden ember secret".to_owned(),
                    source_hash: String::new(),
                }],
                true,
            ),
        ]);

        assert!(matches!(verdict.final_verdict, FinalVerdict::Pass));
        assert!(verdict.accepted_findings.is_empty());
        assert_eq!(verdict.suppressed_findings.len(), 2);
        assert!(verdict
            .suppressed_findings
            .iter()
            .all(|finding| finding.severity == AuditSeverity::Suggestion && !finding.blocking));
    }
}
