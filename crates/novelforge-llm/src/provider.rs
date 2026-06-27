use async_trait::async_trait;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmRequest {
    pub operation: String,
    pub prompt: String,
    pub model_override: Option<String>,
    pub timeout_ms: Option<u64>,
    pub max_retries: u8,
}

impl LlmRequest {
    pub fn new(operation: impl Into<String>, prompt: impl Into<String>) -> Self {
        Self {
            operation: operation.into(),
            prompt: prompt.into(),
            model_override: None,
            timeout_ms: None,
            max_retries: 0,
        }
    }

    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model_override = Some(model.into());
        self
    }

    pub fn with_timeout_ms(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = Some(timeout_ms);
        self
    }

    pub fn with_max_retries(mut self, max_retries: u8) -> Self {
        self.max_retries = max_retries;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmResponse {
    pub text: String,
    pub usage: LlmUsage,
    pub finish_reason: String,
    pub latency_ms: u64,
    pub retry_count: u8,
    pub status: LlmCallStatus,
    pub provider_error_kind: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmUsage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmCallStatus {
    Ok,
    Error,
}

impl LlmCallStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Error => "error",
        }
    }
}

#[async_trait]
pub trait LlmProvider: Send + Sync {
    async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn llm_request_defaults_to_single_attempt_without_timeout() {
        let request = LlmRequest::new("draft_scenes", "Draft three scenes.");

        assert_eq!(request.operation, "draft_scenes");
        assert_eq!(request.prompt, "Draft three scenes.");
        assert_eq!(request.model_override, None);
        assert_eq!(request.timeout_ms, None);
        assert_eq!(request.max_retries, 0);
    }
}
