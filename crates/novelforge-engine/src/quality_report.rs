use novelforge_core::{
    api::{CurrentReadModel, QualityExplanation, QualityReportResponse},
    models::{AuditSeverity, FinalVerdict},
};

pub fn build_quality_report(read_model: &CurrentReadModel) -> QualityReportResponse {
    let Some(verdict) = read_model.latest_verdict.as_ref() else {
        return QualityReportResponse {
            final_verdict: "pass".to_owned(),
            fatal_count: 0,
            important_count: 0,
            suggestion_count: 0,
            human_confirmation_required: false,
            false_positive_state: "not_applicable".to_owned(),
            human_confirmation_state: "not_required".to_owned(),
            explanations: Vec::new(),
        };
    };

    let mut fatal_count = 0;
    let mut important_count = 0;
    let mut suggestion_count = 0;
    let mut explanations = Vec::with_capacity(verdict.accepted_findings.len());

    for finding in &verdict.accepted_findings {
        match finding.severity {
            AuditSeverity::Fatal => fatal_count += 1,
            AuditSeverity::Important => important_count += 1,
            AuditSeverity::Suggestion => suggestion_count += 1,
        }

        explanations.push(QualityExplanation {
            severity: severity_label(&finding.severity).to_owned(),
            category: finding.category.clone(),
            evidence_quote: finding
                .evidence
                .first()
                .map(|evidence| evidence.quote.clone())
                .unwrap_or_default(),
            suggested_action: finding.suggested_action.clone(),
        });
    }

    let human_confirmation_required = matches!(
        verdict.final_verdict,
        FinalVerdict::Blocked | FinalVerdict::HumanReview
    ) || fatal_count > 0;

    QualityReportResponse {
        final_verdict: verdict_label(&verdict.final_verdict).to_owned(),
        fatal_count,
        important_count,
        suggestion_count,
        human_confirmation_required,
        false_positive_state: if fatal_count > 0 {
            "unreviewed".to_owned()
        } else {
            "not_applicable".to_owned()
        },
        human_confirmation_state: if human_confirmation_required {
            "required".to_owned()
        } else {
            "not_required".to_owned()
        },
        explanations,
    }
}

fn severity_label(severity: &AuditSeverity) -> &'static str {
    match severity {
        AuditSeverity::Fatal => "fatal",
        AuditSeverity::Important => "important",
        AuditSeverity::Suggestion => "suggestion",
    }
}

fn verdict_label(verdict: &FinalVerdict) -> &'static str {
    match verdict {
        FinalVerdict::Pass => "pass",
        FinalVerdict::Revise => "revise",
        FinalVerdict::HumanReview => "human_review",
        FinalVerdict::Blocked => "blocked",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_counts_findings_and_requires_human_confirmation_for_blocked_verdict() {
        let read_model = crate::workflow::build_demo_read_model();

        let report = build_quality_report(&read_model);

        assert_eq!(report.final_verdict, "blocked");
        assert_eq!(report.fatal_count, 1);
        assert!(report.human_confirmation_required);
        assert_eq!(report.explanations[0].severity, "fatal");
    }

    #[test]
    fn blocked_report_exposes_false_positive_and_human_confirmation_state() {
        let read_model = crate::workflow::build_demo_read_model();

        let report = build_quality_report(&read_model);

        assert_eq!(report.false_positive_state, "unreviewed");
        assert_eq!(report.human_confirmation_state, "required");
    }
}
