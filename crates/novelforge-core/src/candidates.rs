use crate::ids::*;
use crate::models::EvidenceRef;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CandidateArtifact {
    pub id: CandidateArtifactId,
    pub novel_id: NovelId,
    pub job_id: JobId,
    pub kind: CandidateKind,
    pub source_agent: AgentRole,
    pub source_scene_id: Option<SceneId>,
    pub payload_schema_version: u16,
    pub payload_json: Value,
    pub evidence: Vec<EvidenceRef>,
    pub confidence: f32,
    pub status: CandidateStatus,
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CandidateKind {
    SceneDraft,
    ObservedFact,
    AuditReport,
    RevisionPlan,
    ChapterPromiseDraft,
    PayoffUpdate,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AgentRole {
    PlotArchitect,
    Writer,
    Observer,
    Auditor,
    AuditArbiter,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CandidateStatus {
    PendingValidation,
    Rejected,
    Accepted,
}
