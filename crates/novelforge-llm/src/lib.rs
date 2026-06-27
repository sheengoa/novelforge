pub mod config;
pub mod mock;
pub mod openai_compatible;
pub mod provider;

#[cfg(test)]
mod tests {
    use crate::mock::MockProvider;
    use crate::provider::{LlmProvider, LlmRequest};

    #[tokio::test]
    async fn mock_provider_returns_three_scene_payloads() {
        let provider = MockProvider;
        let response = provider
            .complete(LlmRequest::new(
                "draft_scenes",
                "Draft three cultivation scenes.",
            ))
            .await
            .expect("draft_scenes should return fixture payload");

        assert!(response.text.contains("scene_1"));
        assert_eq!(response.usage.total_tokens, 1200);
        assert_eq!(response.latency_ms, 0);
        assert_eq!(response.retry_count, 0);
        assert_eq!(response.status.as_str(), "ok");
        assert_eq!(response.provider_error_kind, None);
    }

    #[tokio::test]
    async fn mock_provider_rejects_unknown_operation() {
        let provider = MockProvider;
        let result = provider
            .complete(LlmRequest::new("outline_arc", "Build an outline."))
            .await;

        assert!(result.is_err());
    }
}
