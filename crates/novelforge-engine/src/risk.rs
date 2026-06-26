use novelforge_core::models::{RiskAction, RiskScore};

pub fn calculate_risk(has_fatal: bool, low_confidence_key_fact: bool) -> RiskScore {
    if has_fatal {
        return RiskScore {
            score: 90,
            action: RiskAction::PauseForHuman,
            reasons: vec!["fatal audit finding requires human review".to_owned()],
        };
    }

    if low_confidence_key_fact {
        return RiskScore {
            score: 70,
            action: RiskAction::EscalateAudit,
            reasons: vec!["low confidence key fact needs audit escalation".to_owned()],
        };
    }

    RiskScore {
        score: 20,
        action: RiskAction::AutoContinue,
        reasons: vec!["no fatal audit finding or low confidence key fact".to_owned()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risk_mapping_covers_fatal_low_confidence_and_low_risk() {
        let fatal = calculate_risk(true, false);
        assert_eq!(fatal.score, 90);
        assert!(matches!(fatal.action, RiskAction::PauseForHuman));
        assert!(fatal
            .reasons
            .iter()
            .any(|reason| reason.contains("fatal audit finding")));

        let low_confidence = calculate_risk(false, true);
        assert_eq!(low_confidence.score, 70);
        assert!(matches!(low_confidence.action, RiskAction::EscalateAudit));

        let low = calculate_risk(false, false);
        assert_eq!(low.score, 20);
        assert!(matches!(low.action, RiskAction::AutoContinue));
    }
}
