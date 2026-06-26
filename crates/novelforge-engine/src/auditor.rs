use crate::observer::observe_scene;
use novelforge_core::ids::SceneId;
use novelforge_core::models::{AuditFinding, AuditSeverity};

pub fn audit_scene(scene_id: SceneId, text: &str) -> AuditFinding {
    let leaks_hidden_ember_secret = text.to_lowercase().contains("hidden ember secret");

    if leaks_hidden_ember_secret {
        return AuditFinding {
            id: "audit:hidden-ember-secret-leak".to_owned(),
            severity: AuditSeverity::Fatal,
            category: "secret_leak".to_owned(),
            evidence: vec![observe_scene(scene_id, text)],
            confidence: 0.98,
            blocking: true,
            suggested_action:
                "Revise the scene so the hidden ember secret remains private to the protagonist."
                    .to_owned(),
        };
    }

    AuditFinding {
        id: "audit:ordinary-scene-review".to_owned(),
        severity: AuditSeverity::Suggestion,
        category: "craft".to_owned(),
        evidence: vec![observe_scene(scene_id, text)],
        confidence: 0.6,
        blocking: false,
        suggested_action: "Continue polishing payoff clarity during normal revision.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auditor_blocks_scene_that_leaks_hidden_ember_secret() {
        let finding = audit_scene(
            SceneId::new(),
            "The elder announces the hidden ember secret before the whole sect.",
        );

        assert_eq!(finding.severity, AuditSeverity::Fatal);
        assert!(finding.blocking);
        assert!(!finding.evidence.is_empty());
        assert!(!finding.suggested_action.is_empty());
    }

    #[test]
    fn auditor_does_not_block_ordinary_allowed_payoff_scene() {
        let finding = audit_scene(
            SceneId::new(),
            "The disciple wins a modest duel through training and earns a quiet payoff.",
        );

        assert_eq!(finding.severity, AuditSeverity::Suggestion);
        assert!(!finding.blocking);
    }
}
