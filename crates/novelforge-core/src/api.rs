use crate::ids::*;
use crate::models::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CreateNovelRequest {
    pub title: String,
    pub target_reader: String,
    pub long_term_promise: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CurrentReadModel {
    pub novel: Novel,
    pub author_intent: AuthorIntent,
    pub current_focus: CurrentFocus,
    pub opening_pack: OpeningPack,
    pub plotlines: Vec<PlotLine>,
    pub scenes: Vec<Scene>,
    pub chapter_promise: ChapterPromise,
    pub latest_verdict: Option<AuditVerdict>,
    pub latest_risk: Option<RiskScore>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct StartWriteChapterResponse {
    pub job_id: JobId,
}
