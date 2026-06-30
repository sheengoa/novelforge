//! 章节实体:连载系统的多章正文单元。

use novelforge_core::ids::{ChapterId, NovelId};
use novelforge_core::models::FinalVerdict;
use serde::{Deserialize, Serialize};

use crate::team::artifacts::DraftScene;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChapterStatus {
    Planned,
    Drafting,
    Verified,
    Published,
    NeedsHumanReview,
}

impl ChapterStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Drafting => "drafting",
            Self::Verified => "verified",
            Self::Published => "published",
            Self::NeedsHumanReview => "needs_human_review",
        }
    }

    pub fn parse_str(value: &str) -> Self {
        match value {
            "drafting" => Self::Drafting,
            "verified" => Self::Verified,
            "published" => Self::Published,
            "needs_human_review" => Self::NeedsHumanReview,
            _ => Self::Planned,
        }
    }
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
    pub body: Option<ChapterBody>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_verdict: Option<FinalVerdict>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_status_str_roundtrips() {
        for status in [
            ChapterStatus::Planned,
            ChapterStatus::Drafting,
            ChapterStatus::Verified,
            ChapterStatus::Published,
            ChapterStatus::NeedsHumanReview,
        ] {
            assert_eq!(ChapterStatus::parse_str(status.as_str()), status);
        }
    }

    #[test]
    fn chapter_serde_roundtrips() {
        let chapter = Chapter {
            id: ChapterId::new(),
            novel_id: NovelId::new(),
            index: 1,
            title: "第一章".to_owned(),
            status: ChapterStatus::Published,
            body: Some(ChapterBody {
                scenes: vec![],
                full_text: "正文".to_owned(),
                char_count: 2,
            }),
            final_verdict: Some(FinalVerdict::Pass),
        };
        let json = serde_json::to_string(&chapter).unwrap();
        let restored: Chapter = serde_json::from_str(&json).unwrap();
        assert_eq!(json, serde_json::to_string(&restored).unwrap());
    }
}
