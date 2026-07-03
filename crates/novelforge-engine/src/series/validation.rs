use serde::{Deserialize, Serialize};

use crate::series::chapter::{ChapterAnnotation, ChapterAnnotationSeverity};
use crate::series::master_outline::{Constraint, MasterBeat};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConstraintKind {
    MustHappen,
    MustNotHappen,
    CharacterPresent,
    LocationLocked,
    ToneMatch,
    WordCountRange,
    WorldRule(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationSeverity {
    Fatal,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationFinding {
    pub severity: ValidationSeverity,
    pub category: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviationRecord {
    pub beat_id: uuid::Uuid,
    pub severity: String,
    pub category: String,
    pub description: String,
    pub resolution: String,
    pub fidelity_score: f32,
}

pub fn validate_cross_entity(
    beat: &MasterBeat,
    content: &str,
    present_character_roles: &[String],
) -> Vec<ValidationFinding> {
    let mut findings = Vec::new();

    for constraint in &beat.constraints {
        match parse_constraint_kind(&constraint.kind) {
            Some(ConstraintKind::MustHappen) if !content.contains(&constraint.description) => {
                findings.push(ValidationFinding {
                    severity: ValidationSeverity::Fatal,
                    category: "BeatMissed".to_owned(),
                    message: format!("缺少必须发生事件：{}", constraint.description),
                });
            }
            Some(ConstraintKind::MustNotHappen) if content.contains(&constraint.description) => {
                findings.push(ValidationFinding {
                    severity: ValidationSeverity::Fatal,
                    category: "ConstraintViolated".to_owned(),
                    message: format!("出现禁止事件：{}", constraint.description),
                });
            }
            Some(ConstraintKind::CharacterPresent)
                if !present_character_roles.contains(&constraint.description) =>
            {
                findings.push(ValidationFinding {
                    severity: ValidationSeverity::Warning,
                    category: "CharacterMismatch".to_owned(),
                    message: format!("缺少要求人物：{}", constraint.description),
                });
            }
            Some(ConstraintKind::WorldRule(_)) => {
                append_world_rule_character_findings(&mut findings, constraint);
            }
            _ => {}
        }
    }

    findings
}

fn append_world_rule_character_findings(
    findings: &mut Vec<ValidationFinding>,
    constraint: &Constraint,
) {
    let Some(required_characters) = constraint
        .params
        .get("requires_characters")
        .and_then(|value| value.as_array())
    else {
        return;
    };

    for required in required_characters {
        let must_be_alive = required
            .get("must_be_alive")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        if !must_be_alive {
            continue;
        }

        let status = required
            .get("status")
            .and_then(|value| value.as_str())
            .unwrap_or_default();
        if !status.eq_ignore_ascii_case("dead") {
            continue;
        }

        let name = required
            .get("name")
            .and_then(|value| value.as_str())
            .or_else(|| {
                required
                    .get("role_description")
                    .and_then(|value| value.as_str())
            })
            .unwrap_or("要求角色");
        let died_in_chapter = required
            .get("died_in_chapter")
            .and_then(|value| value.as_u64())
            .map(|chapter| format!("，已在 ch.{chapter} 死亡"))
            .unwrap_or_else(|| "，当前状态为死亡".to_owned());

        findings.push(ValidationFinding {
            severity: ValidationSeverity::Fatal,
            category: "WorldRuleCharacterMismatch".to_owned(),
            message: format!(
                "Beat 绑定的世界规则“{}”要求角色“{}”必须在场且存活{}",
                constraint.description, name, died_in_chapter
            ),
        });
    }
}

pub fn world_rule_annotations(
    content: &str,
    rules: &[Constraint],
    created_at: &str,
) -> Vec<ChapterAnnotation> {
    rules
        .iter()
        .filter(|rule| {
            matches!(
                parse_constraint_kind(&rule.kind),
                Some(ConstraintKind::WorldRule(_))
            )
        })
        .filter(|rule| !is_world_rule_legally_broken(rule))
        .filter_map(|rule| {
            let forbidden = rule
                .params
                .get("forbidden_text")
                .and_then(|value| value.as_str())?;
            let start = content.find(forbidden)? as u32;
            Some(ChapterAnnotation {
                id: format!("world_rule:{start}"),
                start_char: start,
                end_char: start + forbidden.chars().count() as u32,
                severity: ChapterAnnotationSeverity::WorldRule,
                agent: "Auditor".to_owned(),
                category: "world_rule_violation".to_owned(),
                message: rule.description.clone(),
                suggestion: world_rule_suggestion(rule),
                created_at: created_at.to_owned(),
                resolved: false,
            })
        })
        .collect()
}

fn world_rule_suggestion(rule: &Constraint) -> Option<String> {
    if let Some(suggestion) = rule
        .params
        .get("suggestion")
        .and_then(|value| value.as_str())
        .map(str::to_owned)
    {
        return Some(suggestion);
    }

    match rule
        .params
        .get("breakable")
        .and_then(|value| value.as_bool())
    {
        Some(true) => {
            let condition = rule
                .params
                .get("break_condition")
                .and_then(|value| value.as_str())
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("未指定");
            Some(format!("可打破此规则，但需说明代价：{condition}"))
        }
        Some(false) => Some("此规则不可打破，请修改相关情节".to_owned()),
        None => None,
    }
}

fn is_world_rule_legally_broken(rule: &Constraint) -> bool {
    rule.params
        .get("broken_in_chapter")
        .and_then(|value| value.as_u64())
        .is_some()
        && rule
            .params
            .get("broken_description")
            .and_then(|value| value.as_str())
            .is_some_and(|value| !value.trim().is_empty())
}

pub fn reverse_validate_chapter(beat: &MasterBeat, content: &str) -> Option<DeviationRecord> {
    if content.contains(&beat.summary) {
        return None;
    }

    Some(DeviationRecord {
        beat_id: beat.id,
        severity: if beat.anchored { "Major" } else { "Moderate" }.to_owned(),
        category: "BeatMissed".to_owned(),
        description: format!("章节未明显兑现 Beat：{}", beat.summary),
        resolution: "None".to_owned(),
        fidelity_score: 0.4,
    })
}

pub fn parse_constraint_kind(value: &str) -> Option<ConstraintKind> {
    match value {
        "MustHappen" => Some(ConstraintKind::MustHappen),
        "MustNotHappen" => Some(ConstraintKind::MustNotHappen),
        "CharacterPresent" => Some(ConstraintKind::CharacterPresent),
        "LocationLocked" => Some(ConstraintKind::LocationLocked),
        "ToneMatch" => Some(ConstraintKind::ToneMatch),
        "WordCountRange" => Some(ConstraintKind::WordCountRange),
        value if value.starts_with("WorldRule(") && value.ends_with(')') => {
            let id = value.trim_start_matches("WorldRule(").trim_end_matches(')');
            if id.trim().is_empty() {
                None
            } else {
                Some(ConstraintKind::WorldRule(id.to_owned()))
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::master_outline::{BeatType, CharacterRef, MasterBeat};

    fn beat_with_constraints(constraints: Vec<Constraint>) -> MasterBeat {
        MasterBeat {
            id: uuid::Uuid::now_v7(),
            arc_id: uuid::Uuid::now_v7(),
            beat_type: BeatType::Setup,
            chapter_slot: Some(1),
            anchored: true,
            intensity: 0.4,
            summary: "主角觉醒".to_owned(),
            constraints,
            foreshadowing: vec![],
            character_refs: vec![CharacterRef::ByRole("protagonist".to_owned())],
            plotlines_advanced: vec![],
            dependencies: vec![],
            sort_order: 0,
        }
    }

    #[test]
    fn parses_world_rule_constraint_kind() {
        let id = uuid::Uuid::now_v7();
        assert_eq!(
            parse_constraint_kind(&format!("WorldRule({id})")),
            Some(ConstraintKind::WorldRule(id.to_string()))
        );
    }

    #[test]
    fn parses_world_rule_constraint_kind_with_stable_string_id() {
        assert_eq!(
            parse_constraint_kind("WorldRule(rule-1)"),
            Some(ConstraintKind::WorldRule("rule-1".to_owned()))
        );
    }

    #[test]
    fn cross_entity_validation_reports_fatal_and_warning_findings() {
        let beat = beat_with_constraints(vec![
            Constraint {
                kind: "MustHappen".to_owned(),
                description: "主角觉醒".to_owned(),
                params: serde_json::json!({}),
            },
            Constraint {
                kind: "CharacterPresent".to_owned(),
                description: "mentor_figure".to_owned(),
                params: serde_json::json!({}),
            },
        ]);

        let findings = validate_cross_entity(&beat, "主角仍在沉睡", &["protagonist".to_owned()]);

        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].severity, ValidationSeverity::Fatal);
        assert_eq!(findings[1].severity, ValidationSeverity::Warning);
    }

    #[test]
    fn cross_entity_validation_reports_dead_required_world_rule_character() {
        let rule_id = uuid::Uuid::now_v7();
        let beat = beat_with_constraints(vec![Constraint {
            kind: format!("WorldRule({rule_id})"),
            description: "传承必须有护法者见证".to_owned(),
            params: serde_json::json!({
                "requires_characters": [
                    {
                        "role_description": "护法者",
                        "name": "苏长老",
                        "status": "dead",
                        "died_in_chapter": 25,
                        "must_be_alive": true
                    }
                ]
            }),
        }]);

        let findings = validate_cross_entity(&beat, "主角开始传承", &["protagonist".to_owned()]);

        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].severity, ValidationSeverity::Fatal);
        assert_eq!(findings[0].category, "WorldRuleCharacterMismatch");
        assert!(findings[0].message.contains("传承必须有护法者见证"));
        assert!(findings[0].message.contains("苏长老"));
        assert!(findings[0].message.contains("ch.25"));
    }

    #[test]
    fn world_rule_findings_create_purple_annotations() {
        let rule_id = uuid::Uuid::now_v7();
        let annotations = world_rule_annotations(
            "林越无代价突破境界。",
            &[Constraint {
                kind: format!("WorldRule({rule_id})"),
                description: "违反突破代价规则".to_owned(),
                params: serde_json::json!({
                    "forbidden_text": "无代价突破",
                    "suggestion": "补充寿命代价"
                }),
            }],
            "2026-07-01T00:00:00Z",
        );

        assert_eq!(annotations.len(), 1);
        assert_eq!(
            annotations[0].severity,
            ChapterAnnotationSeverity::WorldRule
        );
        assert_eq!(annotations[0].suggestion.as_deref(), Some("补充寿命代价"));
    }

    #[test]
    fn world_rule_annotations_accept_stable_string_rule_ids() {
        let annotations = world_rule_annotations(
            "林越无代价突破境界。",
            &[Constraint {
                kind: "WorldRule(rule-1)".to_owned(),
                description: "违反突破代价规则".to_owned(),
                params: serde_json::json!({
                    "forbidden_text": "无代价突破",
                    "breakable": false
                }),
            }],
            "2026-07-01T00:00:00Z",
        );

        assert_eq!(annotations.len(), 1);
        assert_eq!(
            annotations[0].severity,
            ChapterAnnotationSeverity::WorldRule
        );
    }

    #[test]
    fn legally_broken_world_rules_do_not_create_annotations() {
        let rule_id = uuid::Uuid::now_v7();

        let annotations = world_rule_annotations(
            "林越无代价突破境界。",
            &[Constraint {
                kind: format!("WorldRule({rule_id})"),
                description: "违反突破代价规则".to_owned(),
                params: serde_json::json!({
                    "forbidden_text": "无代价突破",
                    "suggestion": "补充寿命代价",
                    "broken_in_chapter": 12,
                    "broken_description": "主角燃烧寿元后突破"
                }),
            }],
            "2026-07-01T00:00:00Z",
        );

        assert!(annotations.is_empty());
    }

    #[test]
    fn world_rule_annotations_describe_breakable_rule_costs() {
        let rule_id = uuid::Uuid::now_v7();

        let annotations = world_rule_annotations(
            "林越无代价突破境界。",
            &[Constraint {
                kind: format!("WorldRule({rule_id})"),
                description: "突破必须付出代价".to_owned(),
                params: serde_json::json!({
                    "forbidden_text": "无代价突破",
                    "breakable": true,
                    "break_condition": "燃烧十年寿元"
                }),
            }],
            "2026-07-01T00:00:00Z",
        );

        assert_eq!(
            annotations[0].suggestion.as_deref(),
            Some("可打破此规则，但需说明代价：燃烧十年寿元")
        );
    }

    #[test]
    fn world_rule_annotations_describe_unbreakable_rules() {
        let rule_id = uuid::Uuid::now_v7();

        let annotations = world_rule_annotations(
            "林越无代价突破境界。",
            &[Constraint {
                kind: format!("WorldRule({rule_id})"),
                description: "突破必须付出代价".to_owned(),
                params: serde_json::json!({
                    "forbidden_text": "无代价突破",
                    "breakable": false
                }),
            }],
            "2026-07-01T00:00:00Z",
        );

        assert_eq!(
            annotations[0].suggestion.as_deref(),
            Some("此规则不可打破，请修改相关情节")
        );
    }

    #[test]
    fn reverse_validation_records_deviation_when_beat_missing() {
        let beat = beat_with_constraints(vec![]);

        let deviation = reverse_validate_chapter(&beat, "这一章只写了赶路。").unwrap();

        assert_eq!(deviation.beat_id, beat.id);
        assert_eq!(deviation.category, "BeatMissed");
        assert_eq!(deviation.severity, "Major");
    }
}
