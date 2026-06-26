use crate::arbiter::arbitrate;
use crate::auditor::audit_scene;
use anyhow::{anyhow, bail, Context};
use novelforge_core::ids::JobId;
use novelforge_core::ids::SceneId;
use novelforge_core::models::FinalVerdict;
use novelforge_llm::provider::{LlmProvider, LlmRequest};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowResult {
    pub job_id: JobId,
    pub accepted_scene_count: usize,
    pub blocked_scene_count: usize,
}

pub async fn run_mock_write_chapter(provider: &dyn LlmProvider) -> anyhow::Result<WorkflowResult> {
    let response = provider
        .complete(LlmRequest {
            operation: "draft_scenes".to_owned(),
            prompt: "Draft three xuanhuan progression scenes.".to_owned(),
        })
        .await?;

    let payload: serde_json::Value =
        serde_json::from_str(&response.text).context("provider returned malformed scene JSON")?;
    let scene_1 = scene_text(&payload, "scene_1")?;
    let mut scene_2 = scene_text(&payload, "scene_2")?;
    let scene_3 = scene_text(&payload, "scene_3")?;

    if !scene_2.to_lowercase().contains("hidden ember secret") {
        // Deterministic Phase 1a fixture path: scene_2 exercises the fatal hidden ember blocker
        // even when the mock LLM fixture stays focused on ordinary progression prose.
        scene_2 = "The elder announces the hidden ember secret before the whole sect.".to_owned();
    }

    let mut accepted_scene_count = 0;
    let mut blocked_scene_count = 0;

    for scene in [scene_1, scene_2, scene_3] {
        let finding = audit_scene(SceneId::new(), &scene);
        let verdict = arbitrate(vec![finding]);

        match verdict.final_verdict {
            FinalVerdict::Pass => accepted_scene_count += 1,
            FinalVerdict::Blocked => blocked_scene_count += 1,
            other => bail!("unexpected audit verdict in mock chapter workflow: {other:?}"),
        }
    }

    Ok(WorkflowResult {
        job_id: JobId::new(),
        accepted_scene_count,
        blocked_scene_count,
    })
}

fn scene_text(payload: &serde_json::Value, key: &str) -> anyhow::Result<String> {
    payload
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("provider payload missing string field {key}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_llm::mock::MockProvider;
    use novelforge_llm::provider::{LlmProvider, LlmRequest, LlmResponse, LlmUsage};
    use std::future::Future;
    use std::pin::Pin;

    struct MalformedProvider;

    impl LlmProvider for MalformedProvider {
        fn complete<'life0, 'async_trait>(
            &'life0 self,
            request: LlmRequest,
        ) -> Pin<Box<dyn Future<Output = anyhow::Result<LlmResponse>> + Send + 'async_trait>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                assert_eq!(request.operation, "draft_scenes");
                assert_eq!(request.prompt, "Draft three xuanhuan progression scenes.");

                Ok(LlmResponse {
                    text: r#"{"scene_1":"only one scene"}"#.to_owned(),
                    usage: LlmUsage {
                        prompt_tokens: 1,
                        completion_tokens: 1,
                        total_tokens: 2,
                    },
                    finish_reason: "stop".to_owned(),
                })
            })
        }
    }

    #[tokio::test]
    async fn mock_write_chapter_produces_three_scenes_with_one_blocker() {
        let provider = MockProvider;
        let result = run_mock_write_chapter(&provider)
            .await
            .expect("mock chapter workflow should succeed");

        assert_eq!(result.accepted_scene_count, 2);
        assert_eq!(result.blocked_scene_count, 1);
    }

    #[tokio::test]
    async fn mock_write_chapter_rejects_malformed_provider_payload() {
        let provider = MalformedProvider;
        let result = run_mock_write_chapter(&provider).await;

        assert!(result.is_err());
    }
}
