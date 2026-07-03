//! 章节实体:连载系统的多章正文单元。

use novelforge_core::ids::{ChapterId, NovelId};
use novelforge_core::models::FinalVerdict;
use serde::{Deserialize, Serialize};

use crate::team::artifacts::DraftScene;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChapterStatus {
    Draft,
    Writing,
    Reviewing,
    Revising,
    Polishing,
    Published,
}

impl ChapterStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Writing => "writing",
            Self::Reviewing => "reviewing",
            Self::Revising => "revising",
            Self::Polishing => "polishing",
            Self::Published => "published",
        }
    }

    pub fn parse_str(value: &str) -> Self {
        match value {
            "writing" | "drafting" => Self::Writing,
            "reviewing" | "verified" | "needs_human_review" => Self::Reviewing,
            "revising" => Self::Revising,
            "polishing" => Self::Polishing,
            "published" => Self::Published,
            _ => Self::Draft,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChapterAnnotationSeverity {
    Fatal,
    Important,
    WorldRule,
    Suggestion,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChapterAnnotation {
    pub id: String,
    pub start_char: u32,
    pub end_char: u32,
    pub severity: ChapterAnnotationSeverity,
    pub agent: String,
    pub category: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    pub created_at: String,
    pub resolved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChapterBody {
    pub scenes: Vec<DraftScene>,
    pub full_text: String,
    pub char_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chapter {
    pub id: ChapterId,
    pub novel_id: NovelId,
    pub index: u32,
    pub title: String,
    pub status: ChapterStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub annotations: Vec<ChapterAnnotation>,
    #[serde(default)]
    pub word_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_target_min: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_target_max: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<ChapterBody>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_verdict: Option<FinalVerdict>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_status_str_roundtrips() {
        for status in [
            ChapterStatus::Draft,
            ChapterStatus::Writing,
            ChapterStatus::Reviewing,
            ChapterStatus::Revising,
            ChapterStatus::Polishing,
            ChapterStatus::Published,
        ] {
            assert_eq!(ChapterStatus::parse_str(status.as_str()), status);
        }
    }

    #[test]
    fn chapter_status_parses_legacy_values() {
        assert_eq!(ChapterStatus::parse_str("planned"), ChapterStatus::Draft);
        assert_eq!(ChapterStatus::parse_str("drafting"), ChapterStatus::Writing);
        assert_eq!(
            ChapterStatus::parse_str("verified"),
            ChapterStatus::Reviewing
        );
        assert_eq!(
            ChapterStatus::parse_str("needs_human_review"),
            ChapterStatus::Reviewing
        );
    }

    #[test]
    fn chapter_annotation_serializes_with_v2_fields() {
        let annotation = ChapterAnnotation {
            id: "ann_1".to_owned(),
            start_char: 10,
            end_char: 24,
            severity: ChapterAnnotationSeverity::WorldRule,
            agent: "Auditor".to_owned(),
            category: "world_rule_violation".to_owned(),
            message: "违反世界规则".to_owned(),
            suggestion: Some("补充代价".to_owned()),
            created_at: "2026-07-01T12:00:00Z".to_owned(),
            resolved: false,
        };

        let json = serde_json::to_value(&annotation).unwrap();

        assert_eq!(json["start_char"], 10);
        assert_eq!(json["end_char"], 24);
        assert_eq!(json["severity"], "world_rule");
        assert_eq!(json["agent"], "Auditor");
        assert_eq!(json["category"], "world_rule_violation");
        assert_eq!(json["message"], "违反世界规则");
        assert_eq!(json["suggestion"], "补充代价");
        assert_eq!(json["created_at"], "2026-07-01T12:00:00Z");
        assert_eq!(json["resolved"], false);
    }

    #[test]
    fn chapter_serde_roundtrips() {
        let chapter = Chapter {
            id: ChapterId::new(),
            novel_id: NovelId::new(),
            index: 1,
            title: "第一章".to_owned(),
            status: ChapterStatus::Published,
            draft: Some("用户草稿".to_owned()),
            content: Some("成品正文".to_owned()),
            annotations: vec![ChapterAnnotation {
                id: "ann_1".to_owned(),
                start_char: 0,
                end_char: 2,
                severity: ChapterAnnotationSeverity::Fatal,
                agent: "Continuity".to_owned(),
                category: "character_mismatch".to_owned(),
                message: "人物关系矛盾".to_owned(),
                suggestion: None,
                created_at: "2026-07-01T12:00:00Z".to_owned(),
                resolved: false,
            }],
            word_count: 4,
            length_target_min: Some(7000),
            length_target_max: Some(10000),
            body: Some(ChapterBody {
                scenes: vec![],
                full_text: "正文".to_owned(),
                char_count: 2,
            }),
            final_verdict: Some(FinalVerdict::Pass),
            published_at: Some("2026-07-01T12:00:00Z".to_owned()),
        };
        let json = serde_json::to_string(&chapter).unwrap();
        let restored: Chapter = serde_json::from_str(&json).unwrap();
        assert_eq!(json, serde_json::to_string(&restored).unwrap());
    }
}
