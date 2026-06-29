use anyhow::bail;
use async_trait::async_trait;

use crate::provider::{LlmCallStatus, LlmProvider, LlmRequest, LlmResponse, LlmUsage};

const MOCK_THREE_SCENES: &str = include_str!("../fixtures/mock_three_scenes.json");

#[derive(Debug, Default, Clone)]
pub struct MockProvider;

#[async_trait]
impl LlmProvider for MockProvider {
    async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
        match request.operation.as_str() {
            "draft_scenes" => {
                serde_json::from_str::<serde_json::Value>(MOCK_THREE_SCENES)?;

                Ok(LlmResponse {
                    text: MOCK_THREE_SCENES.to_owned(),
                    usage: LlmUsage {
                        prompt_tokens: 400,
                        completion_tokens: 8000,
                        total_tokens: 8400,
                    },
                    finish_reason: "stop".to_owned(),
                    latency_ms: 0,
                    retry_count: 0,
                    status: LlmCallStatus::Ok,
                    provider_error_kind: None,
                })
            }
            operation => bail!("unsupported mock LLM operation: {operation}"),
        }
    }
}
