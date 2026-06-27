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
pub struct CreateNovelResponse {
    pub novel_id: NovelId,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NovelSummary {
    pub novel_id: NovelId,
    pub title: String,
    pub genre: GenreId,
    pub status: NovelStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ListNovelsResponse {
    pub novels: Vec<NovelSummary>,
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
pub struct StartWriteChapterRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    pub scene_drafts: Vec<SceneDraftSubmission>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SceneDraftSubmission {
    pub scene_id: Option<SceneId>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct StartWriteChapterResponse {
    pub job_id: JobId,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SaveSceneDraftRequest {
    pub base_revision: Option<u64>,
    pub draft_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SceneDraftResponse {
    pub scene_id: SceneId,
    pub revision: u64,
    pub draft_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ProviderSettingsRequest {
    pub provider_kind: String,
    pub base_url: Option<String>,
    pub model: String,
    pub api_key_env: Option<String>,
    pub allow_local_base_url: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SettingsResponse {
    pub provider_kind: String,
    pub base_url: Option<String>,
    pub model: String,
    pub api_key_env: Option<String>,
    pub api_key_configured: bool,
    pub allow_local_base_url: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ProviderHealthResponse {
    pub status: String,
    pub provider_kind: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ProviderRouteRequest {
    pub agent_kind: String,
    pub provider_id: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DiagnosticsResponse {
    pub total_llm_calls: u64,
    pub total_tokens: u64,
    pub average_latency_ms: u64,
    pub error_count: u64,
    pub blocked_call_count: u64,
    pub human_intervention_count: u64,
    pub blocker_rate_percent: u64,
    pub human_intervention_rate_percent: u64,
    pub trace_id_count: u64,
    pub latency_buckets: Vec<LatencyBucketSummary>,
    pub failure_classes: Vec<FailureClassSummary>,
    pub cost_by_novel: Vec<CostSummary>,
    pub cost_by_agent: Vec<CostSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LatencyBucketSummary {
    pub bucket: String,
    pub call_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FailureClassSummary {
    pub error_kind: String,
    pub call_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CostSummary {
    pub scope: String,
    pub total_calls: u64,
    pub total_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QualityReportResponse {
    pub final_verdict: String,
    pub fatal_count: u64,
    pub important_count: u64,
    pub suggestion_count: u64,
    pub human_confirmation_required: bool,
    pub false_positive_state: String,
    pub human_confirmation_state: String,
    pub explanations: Vec<QualityExplanation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QualityConfirmationRequest {
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QualityConfirmationResponse {
    pub false_positive_state: String,
    pub human_confirmation_state: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QualityExplanation {
    pub severity: String,
    pub category: String,
    pub evidence_quote: String,
    pub suggested_action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RecoveryActionResponse {
    pub action: String,
    pub status: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct JobRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub novel_id: Option<NovelId>,
    pub job_kind: String,
    #[serde(default)]
    pub payload_json: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct JobResponse {
    pub queue_job_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct JobStatusResponse {
    pub queue_job_id: String,
    pub status: String,
    pub progress_step: String,
    pub progress_percent: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NovelExportResponse {
    pub novel_id: NovelId,
    pub title: String,
    pub chapters: Vec<ExportedChapter>,
    pub audit_records: Vec<AuditVerdict>,
    pub plotlines: Vec<PlotLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ExportedChapter {
    pub chapter_id: ChapterId,
    pub scenes: Vec<Scene>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_write_chapter_request_round_trips_scene_drafts() {
        let request = StartWriteChapterRequest {
            idempotency_key: Some("editor-submit-scene-three-v1".to_owned()),
            scene_drafts: vec![SceneDraftSubmission {
                scene_id: None,
                text: "Lin Chen keeps the ember clue private.".to_owned(),
            }],
        };

        let json = serde_json::to_value(&request).expect("request should serialize");
        assert_eq!(
            json["scene_drafts"][0]["text"],
            "Lin Chen keeps the ember clue private."
        );
        assert_eq!(json["idempotency_key"], "editor-submit-scene-three-v1");

        let round_trip: StartWriteChapterRequest =
            serde_json::from_value(json).expect("request should deserialize");
        assert_eq!(
            round_trip.idempotency_key.as_deref(),
            Some("editor-submit-scene-three-v1")
        );
        assert_eq!(round_trip.scene_drafts.len(), 1);
        assert_eq!(round_trip.scene_drafts[0].scene_id, None);
    }

    #[test]
    fn create_novel_response_round_trips() {
        let response = CreateNovelResponse {
            novel_id: NovelId::new(),
            title: "Ash Crown".to_owned(),
        };

        let json = serde_json::to_value(&response).unwrap();
        assert_eq!(json["title"], "Ash Crown");

        let round_trip: CreateNovelResponse = serde_json::from_value(json).unwrap();
        assert_eq!(round_trip.title, "Ash Crown");
    }

    #[test]
    fn scene_draft_response_round_trips() {
        let response = SceneDraftResponse {
            scene_id: SceneId::new(),
            revision: 2,
            draft_text: "Lin Chen hides the ember clue.".to_owned(),
        };

        let json = serde_json::to_value(&response).unwrap();
        assert_eq!(json["revision"], 2);

        let round_trip: SceneDraftResponse = serde_json::from_value(json).unwrap();
        assert_eq!(round_trip.revision, 2);
        assert_eq!(round_trip.draft_text, "Lin Chen hides the ember clue.");
    }
}
