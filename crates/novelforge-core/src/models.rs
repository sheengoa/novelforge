use crate::ids::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Novel {
    pub id: NovelId,
    pub title: String,
    pub genre: GenreId,
    pub status: NovelStatus,
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct GenreId(pub String);

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NovelStatus {
    Drafting,
    Paused,
    Archived,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AuthorIntent {
    pub novel_id: NovelId,
    pub target_reader: String,
    pub long_term_promise: String,
    pub must_keep: Vec<String>,
    pub must_avoid: Vec<String>,
    pub tone_preference: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CurrentFocus {
    pub novel_id: NovelId,
    pub chapter_start: u32,
    pub chapter_end: u32,
    pub focus_points: Vec<String>,
    pub priority_plotlines: Vec<PlotLineId>,
    pub temporary_constraints: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OpeningPack {
    pub novel_id: NovelId,
    pub protagonist_hook: String,
    pub core_conflict: String,
    pub power_or_edge: Option<String>,
    pub first_payoff: String,
    pub long_term_promise: String,
    pub taboo_checks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PlotLine {
    pub id: PlotLineId,
    pub novel_id: NovelId,
    pub name: String,
    pub kind: PlotLineKind,
    pub priority: u8,
    pub status: PlotLineStatus,
    pub last_progressed_chapter: Option<u32>,
    pub reader_forget_risk: ForgetRisk,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlotLineKind {
    Main,
    Side,
    Hidden,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlotLineStatus {
    Active,
    Paused,
    Completed,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ForgetRisk {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Scene {
    pub id: SceneId,
    pub novel_id: NovelId,
    pub chapter_id: ChapterId,
    pub plotline_id: PlotLineId,
    pub pov_character_id: Option<CharacterId>,
    pub purpose: String,
    pub conflict_intensity: u8,
    pub target_words_min: u32,
    pub target_words_max: u32,
    pub status: SceneStatus,
    pub draft: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SceneStatus {
    Planned,
    Drafting,
    Drafted,
    Observed,
    Audited,
    Revising,
    Accepted,
    Published,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ChapterPromise {
    pub chapter_id: ChapterId,
    pub opening_hook: String,
    pub reader_expectation: String,
    pub promised_payoff: Vec<String>,
    pub delivered_payoff: Vec<String>,
    pub new_reader_debt: Vec<String>,
    pub ending_hook: String,
    pub next_chapter_pull: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AuditFinding {
    pub id: String,
    pub severity: AuditSeverity,
    pub category: String,
    pub evidence: Vec<EvidenceRef>,
    pub confidence: f32,
    pub blocking: bool,
    pub suggested_action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AuditSeverity {
    Fatal,
    Important,
    Suggestion,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceRef {
    pub scene_id: SceneId,
    pub quote: String,
    pub source_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AuditVerdict {
    pub id: AuditVerdictId,
    pub final_verdict: FinalVerdict,
    pub accepted_findings: Vec<AuditFinding>,
    pub suppressed_findings: Vec<AuditFinding>,
    pub required_actions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FinalVerdict {
    Pass,
    Revise,
    HumanReview,
    Blocked,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RiskScore {
    pub score: u8,
    pub action: RiskAction,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RiskAction {
    AutoContinue,
    AutoReview,
    EscalateAudit,
    PauseForHuman,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn novel_created_at_serializes_as_rfc3339_string() {
        let timestamp = OffsetDateTime::from_unix_timestamp(0).unwrap();
        let novel = Novel {
            id: NovelId::new(),
            title: "Test".to_string(),
            genre: GenreId("xianxia".to_string()),
            status: NovelStatus::Drafting,
            created_at: timestamp,
            updated_at: timestamp,
        };

        let json = serde_json::to_value(novel).unwrap();
        let Value::String(created_at) = &json["created_at"] else {
            panic!("created_at must serialize as a JSON string");
        };

        assert!(created_at.contains('T'));
        assert!(created_at.ends_with('Z'));
    }
}
