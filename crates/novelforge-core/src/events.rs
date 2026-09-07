use crate::ids::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EventEnvelope {
    pub event_id: EventId,
    pub novel_id: NovelId,
    pub aggregate_id: AggregateId,
    pub aggregate_version: u64,
    pub event_type: DomainEventType,
    pub payload_schema_version: u16,
    pub payload_json: Value,
    pub actor: Actor,
    pub causation_id: Option<EventId>,
    pub correlation_id: CorrelationId,
    pub idempotency_key: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Actor {
    User,
    System,
    Agent(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DomainEventType {
    NovelCreated,
    AuthorIntentSet,
    CurrentFocusSet,
    OpeningPackCreated,
    PlotLineCreated,
    ChapterPromiseCreated,
    ChapterLengthTargetSet,
    ChapterDraftGenerated,
    ChapterContinuationRequested,
    ChapterContinuationApplied,
    ScenePlanned,
    SceneDrafted,
    SceneObserved,
    SceneAudited,
    SceneAccepted,
    KnowledgeFactRecorded,
    ReaderDebtPlanted,
    PayoffRecorded,
    AuditCompleted,
    AuditFindingRaised,
    AuditVerdictIssued,
    AutomationPolicySet,
    RiskScoreCalculated,
    SeriesStateUpserted,
    WorldBibleUpserted,
    MasterOutlineUpserted,
    CharacterUpserted,
    ChapterUpserted,
    ChapterDeleted,
    ChapterSnapshotUpserted,
    ChapterAnchorUpserted,
    MasterOutlineSnapshotUpserted,
    MasterOutlineBranchUpserted,
    InterventionUpserted,
    DeviationLogUpserted,
    PlotLineUpserted,
    RevisionRequestUpserted,
    GuidedSetupDraftUpserted,
    RevisionHunkCreated,
    RevisionHunkApplied,
    SceneDraftRevisionSaved,
    QualityConfirmationSaved,
    NovelExported,
    JobQueued,
    JobProgressUpdated,
    JobAttemptRecorded,
    WorkflowJobCreated,
    WorkflowJobStatusUpdated,
    CandidateArtifactSaved,
    WorkflowEventRecorded,
    LlmCallRecorded,
    OperationRecorded,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowEventType {
    JobStarted,
    JobPaused,
    JobResumed,
    JobCompleted,
    CandidateArtifactCreated,
    CandidateArtifactRejected,
    CandidateArtifactAccepted,
    ProjectionUpdated,
    ProviderTextDelta,
    ProviderTextCompleted,
    ProviderTextFailed,
    /// Agent Team 流水线阶段状态快照（plan/draft/verify/adjudicate/polish/publish）。
    StageProgress,
}
