pub mod mock;
pub mod provider;

#[cfg(test)]
mod tests {
    use crate::mock::MockProvider;
    use crate::provider::{LlmProvider, LlmRequest};

    #[tokio::test]
    async fn mock_provider_returns_three_scene_payloads() {
        let provider = MockProvider;
        let response = provider
            .complete(LlmRequest {
                operation: "draft_scenes".to_owned(),
                prompt: "Draft three cultivation scenes.".to_owned(),
            })
            .await
            .expect("draft_scenes should return fixture payload");

        assert!(response.text.contains("scene_1"));
        assert_eq!(response.usage.total_tokens, 1200);
    }

    #[tokio::test]
    async fn mock_provider_rejects_unknown_operation() {
        let provider = MockProvider;
        let result = provider
            .complete(LlmRequest {
                operation: "outline_arc".to_owned(),
                prompt: "Build an outline.".to_owned(),
            })
            .await;

        assert!(result.is_err());
    }
}
