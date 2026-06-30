use crate::observer::observe_scene;
use novelforge_core::ids::SceneId;
use novelforge_core::models::{AuditFinding, AuditSeverity};

pub fn audit_scene(scene_id: SceneId, text: &str) -> AuditFinding {
    let leaks_hidden_ember_secret = text.to_lowercase().contains("hidden ember secret");
    let contains_ascii_sentence = contains_ascii_sentence(text);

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

    if contains_ascii_sentence {
        return AuditFinding {
            id: "audit:non-chinese-prose".to_owned(),
            severity: AuditSeverity::Fatal,
            category: "language_consistency".to_owned(),
            evidence: vec![observe_scene(scene_id, text)],
            confidence: 0.9,
            blocking: true,
            suggested_action: "Rewrite the scene as Chinese prose only; do not leave English draft text in the chapter."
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

fn contains_ascii_sentence(text: &str) -> bool {
    let ascii_letters = text.chars().filter(|ch| ch.is_ascii_alphabetic()).count();
    ascii_letters >= 24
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
            "弟子没有公开秘密，只凭训练赢下一场克制的小胜。",
        );

        assert_eq!(finding.severity, AuditSeverity::Suggestion);
        assert!(!finding.blocking);
    }

    #[test]
    fn auditor_blocks_english_draft_text_left_in_chinese_scene() {
        let finding = audit_scene(
            SceneId::new(),
            "这一段本应是中文正文。The elder says this draft line should not remain.",
        );

        assert_eq!(finding.severity, AuditSeverity::Fatal);
        assert!(finding.blocking);
        assert_eq!(finding.category, "language_consistency");
    }
}
