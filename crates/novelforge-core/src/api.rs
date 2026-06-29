use crate::ids::*;
use crate::models::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NOVEL_TITLE_MAX_CHARS: usize = 120;
pub const TARGET_READER_MAX_CHARS: usize = 500;
pub const LONG_TERM_PROMISE_MAX_CHARS: usize = 1000;
pub const DRAFT_TEXT_MAX_BYTES: usize = 200_000;
pub const PROVIDER_MODEL_MAX_CHARS: usize = 160;
pub const PROVIDER_API_KEY_ENV_MAX_CHARS: usize = 128;
pub const JOB_PAYLOAD_MAX_BYTES: usize = 64 * 1024;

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
    #[serde(default)]
    pub chapter_draft: ChapterDraft,
    #[serde(default)]
    pub chapter_length: ChapterLengthDiagnostics,
    pub chapter_promise: ChapterPromise,
    pub latest_verdict: Option<AuditVerdict>,
    pub latest_risk: Option<RiskScore>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct ChapterDraft {
    pub chapter_id: ChapterId,
    pub chapter_text: String,
    pub sections: Vec<ChapterDraftSection>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct ChapterDraftSection {
    pub scene_id: SceneId,
    pub purpose: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct ChapterLengthDiagnostics {
    pub target_chars: u32,
    pub min_acceptable_chars: u32,
    pub actual_chars: u32,
    pub needs_continuation: bool,
    pub continuation_reason: Option<String>,
    pub continuation_rounds_used: u8,
    pub remaining_rounds: u8,
    pub recommended_scene_id: Option<SceneId>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct StartWriteChapterRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub novel_id: Option<NovelId>,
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
    pub quality_metrics: BusinessQualityMetrics,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct BusinessQualityMetrics {
    pub current_read_model_count: u64,
    pub chapter_length_ok_count: u64,
    pub chapter_length_ok_rate_percent: u64,
    pub chapter_continuation_count: u64,
    pub average_continuation_rounds: u64,
    pub blocked_verdict_count: u64,
    pub blocked_verdict_rate_percent: u64,
    pub quality_confirmation_count: u64,
    pub false_positive_confirmation_count: u64,
    pub human_confirmation_count: u64,
    pub human_confirmation_rate_percent: u64,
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
pub struct GeneratePreviewRequest {
    pub prompt: String,
    #[serde(default)]
    pub operation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub novel_id: Option<NovelId>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GeneratePreviewResponse {
    pub job_id: JobId,
}

impl CreateNovelRequest {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_trimmed_chars(&self.title, NOVEL_TITLE_MAX_CHARS, "invalid_novel_title")?;
        validate_trimmed_chars(
            &self.target_reader,
            TARGET_READER_MAX_CHARS,
            "invalid_target_reader",
        )?;
        validate_trimmed_chars(
            &self.long_term_promise,
            LONG_TERM_PROMISE_MAX_CHARS,
            "invalid_long_term_promise",
        )?;

        Ok(())
    }
}

impl SaveSceneDraftRequest {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_draft_text(&self.draft_text)
    }
}

impl StartWriteChapterRequest {
    pub fn validate(&self) -> Result<(), ValidationError> {
        for draft in &self.scene_drafts {
            if draft.text.len() > DRAFT_TEXT_MAX_BYTES {
                return Err(ValidationError::PayloadTooLarge("draft_too_large"));
            }
        }

        Ok(())
    }
}

impl ProviderSettingsRequest {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_trimmed_chars(
            &self.model,
            PROVIDER_MODEL_MAX_CHARS,
            "invalid_provider_model",
        )?;

        if let Some(api_key_env) = self.api_key_env.as_deref() {
            let trimmed = api_key_env.trim();
            if !trimmed.is_empty() && !valid_api_key_env_name(trimmed) {
                return Err(ValidationError::BadRequest("invalid_api_key_env"));
            }
        }

        Ok(())
    }
}

impl JobRequest {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let payload_size = serde_json::to_vec(&self.payload_json)
            .map_err(|_| ValidationError::BadRequest("invalid_job_payload"))?
            .len();

        if payload_size > JOB_PAYLOAD_MAX_BYTES {
            return Err(ValidationError::PayloadTooLarge("job_payload_too_large"));
        }

        Ok(())
    }
}

impl GeneratePreviewRequest {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_trimmed_chars(
            &self.prompt,
            DRAFT_TEXT_MAX_BYTES,
            "invalid_generation_prompt",
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationError {
    BadRequest(&'static str),
    PayloadTooLarge(&'static str),
}

impl ValidationError {
    pub fn code(self) -> &'static str {
        match self {
            Self::BadRequest(code) | Self::PayloadTooLarge(code) => code,
        }
    }
}

pub fn validate_draft_text(text: &str) -> Result<(), ValidationError> {
    if text.trim().is_empty() {
        return Err(ValidationError::BadRequest("empty_draft_text"));
    }

    if text.len() > DRAFT_TEXT_MAX_BYTES {
        return Err(ValidationError::PayloadTooLarge("draft_too_large"));
    }

    Ok(())
}

fn validate_trimmed_chars(
    value: &str,
    max_chars: usize,
    error_code: &'static str,
) -> Result<(), ValidationError> {
    let trimmed = value.trim();

    if trimmed.is_empty() || trimmed.chars().count() > max_chars {
        return Err(ValidationError::BadRequest(error_code));
    }

    Ok(())
}

fn valid_api_key_env_name(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };

    if value.chars().count() > PROVIDER_API_KEY_ENV_MAX_CHARS {
        return false;
    }

    (first == '_' || first.is_ascii_uppercase())
        && chars.all(|ch| ch == '_' || ch.is_ascii_uppercase() || ch.is_ascii_digit())
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NovelExportResponse {
    pub novel_id: NovelId,
    pub title: String,
    pub chapters: Vec<ExportedChapter>,
    pub audit_records: Vec<AuditVerdict>,
    pub plotlines: Vec<PlotLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NovelExportFormat {
    Json,
    Txt,
    Md,
}

impl NovelExportFormat {
    pub fn from_query(value: Option<&str>) -> Self {
        match value.unwrap_or("json").trim().to_ascii_lowercase().as_str() {
            "txt" => Self::Txt,
            "md" => Self::Md,
            _ => Self::Json,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ExportedChapter {
    pub chapter_id: ChapterId,
    pub chapter_text: String,
    pub scenes: Vec<Scene>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_write_chapter_request_round_trips_scene_drafts() {
        let request = StartWriteChapterRequest {
            idempotency_key: Some("editor-submit-scene-three-v1".to_owned()),
            novel_id: None,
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

    #[test]
    fn current_read_model_accepts_legacy_json_without_chapter_draft() {
        let timestamp = time::OffsetDateTime::from_unix_timestamp(0).unwrap();
        let novel_id = NovelId::new();
        let chapter_id = ChapterId::new();
        let plotline_id = PlotLineId::new();
        let read_model = CurrentReadModel {
            novel: Novel {
                id: novel_id,
                title: "Legacy".to_owned(),
                genre: GenreId("xuanhuan".to_owned()),
                status: NovelStatus::Drafting,
                created_at: timestamp,
                updated_at: timestamp,
            },
            author_intent: AuthorIntent {
                novel_id,
                target_reader: "Readers".to_owned(),
                long_term_promise: "Promise".to_owned(),
                must_keep: Vec::new(),
                must_avoid: Vec::new(),
                tone_preference: Vec::new(),
            },
            current_focus: CurrentFocus {
                novel_id,
                chapter_start: 1,
                chapter_end: 1,
                focus_points: Vec::new(),
                priority_plotlines: vec![plotline_id],
                temporary_constraints: Vec::new(),
            },
            opening_pack: OpeningPack {
                novel_id,
                protagonist_hook: "Hook".to_owned(),
                core_conflict: "Conflict".to_owned(),
                power_or_edge: None,
                first_payoff: "Payoff".to_owned(),
                long_term_promise: "Promise".to_owned(),
                taboo_checks: Vec::new(),
            },
            plotlines: Vec::new(),
            scenes: Vec::new(),
            chapter_draft: ChapterDraft {
                chapter_id,
                chapter_text: "legacy text".to_owned(),
                sections: Vec::new(),
            },
            chapter_length: ChapterLengthDiagnostics::default(),
            chapter_promise: ChapterPromise {
                chapter_id,
                opening_hook: "Open".to_owned(),
                reader_expectation: "Expect".to_owned(),
                promised_payoff: Vec::new(),
                delivered_payoff: Vec::new(),
                new_reader_debt: Vec::new(),
                ending_hook: "End".to_owned(),
                next_chapter_pull: "Next".to_owned(),
            },
            latest_verdict: None,
            latest_risk: None,
        };
        let mut json = serde_json::to_value(read_model).unwrap();
        json.as_object_mut().unwrap().remove("chapter_draft");
        json.as_object_mut().unwrap().remove("chapter_length");

        let round_trip: CurrentReadModel = serde_json::from_value(json).unwrap();

        assert!(round_trip.chapter_draft.chapter_text.is_empty());
        assert!(round_trip.chapter_draft.sections.is_empty());
        assert_eq!(
            round_trip.chapter_length,
            ChapterLengthDiagnostics::default()
        );
    }
}
