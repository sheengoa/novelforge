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
pub struct StartWriteChapterRequest {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_write_chapter_request_round_trips_scene_drafts() {
        let request = StartWriteChapterRequest {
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

        let round_trip: StartWriteChapterRequest =
            serde_json::from_value(json).expect("request should deserialize");
        assert_eq!(round_trip.scene_drafts.len(), 1);
        assert_eq!(round_trip.scene_drafts[0].scene_id, None);
    }
}
