use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use anyhow::{bail, Result};
use std::future::Future;
use std::pin::Pin;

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum LlmStreamEvent {
    TextDelta(String),
    Usage(LlmUsage),
    Finished { finish_reason: String },
    ProviderError { message: String },
}

#[derive(Debug, Clone)]
pub struct LlmStreamAccumulator {
    text: String,
    usage: LlmUsage,
    finish_reason: String,
    latency_ms: u64,
    retry_count: u8,
}

impl LlmStreamAccumulator {
    pub fn new(latency_ms: u64, retry_count: u8) -> Self {
        Self {
            text: String::new(),
            usage: LlmUsage {
                prompt_tokens: 0,
                completion_tokens: 0,
                total_tokens: 0,
            },
            finish_reason: "unknown".to_owned(),
            latency_ms,
            retry_count,
        }
    }

    pub fn push(&mut self, event: LlmStreamEvent) {
        match event {
            LlmStreamEvent::TextDelta(delta) => self.text.push_str(&delta),
            LlmStreamEvent::Usage(usage) => self.usage = usage,
            LlmStreamEvent::Finished { finish_reason } => self.finish_reason = finish_reason,
            LlmStreamEvent::ProviderError { .. } => {}
        }
    }

    pub fn finish(self) -> Result<LlmResponse> {
        if self.text.is_empty() {
            bail!("provider stream did not include streamed content");
        }

        Ok(LlmResponse {
            text: self.text,
            usage: self.usage,
            finish_reason: self.finish_reason,
            latency_ms: self.latency_ms,
            retry_count: self.retry_count,
            status: LlmCallStatus::Ok,
            provider_error_kind: None,
        })
    }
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

    async fn stream_complete(&self, request: LlmRequest) -> anyhow::Result<Vec<LlmStreamEvent>> {
        let mut sink = CollectingStreamSink::default();
        self.stream_complete_into(request, &mut sink).await?;
        Ok(sink.events)
    }

    async fn stream_complete_into(
        &self,
        request: LlmRequest,
        sink: &mut dyn LlmStreamSink,
    ) -> anyhow::Result<()> {
        let response = self.complete(request).await?;
        sink.push(LlmStreamEvent::TextDelta(response.text)).await?;
        sink.push(LlmStreamEvent::Usage(response.usage)).await?;
        sink.push(LlmStreamEvent::Finished {
            finish_reason: response.finish_reason,
        })
        .await
    }
}

pub trait LlmStreamSink: Send {
    fn push<'a>(
        &'a mut self,
        event: LlmStreamEvent,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'a>>;
}

#[derive(Debug, Default)]
pub struct CollectingStreamSink {
    pub events: Vec<LlmStreamEvent>,
}

impl LlmStreamSink for CollectingStreamSink {
    fn push<'a>(
        &'a mut self,
        event: LlmStreamEvent,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'a>> {
        Box::pin(async move {
            self.events.push(event);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedProvider;

    #[async_trait::async_trait]
    impl LlmProvider for FixedProvider {
        async fn complete(&self, _request: LlmRequest) -> anyhow::Result<LlmResponse> {
            Ok(LlmResponse {
                text: "正文".to_owned(),
                usage: LlmUsage {
                    prompt_tokens: 1,
                    completion_tokens: 2,
                    total_tokens: 3,
                },
                finish_reason: "stop".to_owned(),
                latency_ms: 4,
                retry_count: 0,
                status: LlmCallStatus::Ok,
                provider_error_kind: None,
            })
        }
    }

    #[derive(Default)]
    struct CountingSink {
        events: Vec<LlmStreamEvent>,
    }

    impl LlmStreamSink for CountingSink {
        fn push<'a>(
            &'a mut self,
            event: LlmStreamEvent,
        ) -> Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'a>> {
            Box::pin(async move {
                self.events.push(event);
                Ok(())
            })
        }
    }

    #[test]
    fn llm_request_defaults_to_single_attempt_without_timeout() {
        let request = LlmRequest::new("draft_scenes", "Draft three scenes.");

        assert_eq!(request.operation, "draft_scenes");
        assert_eq!(request.prompt, "Draft three scenes.");
        assert_eq!(request.model_override, None);
        assert_eq!(request.timeout_ms, None);
        assert_eq!(request.max_retries, 0);
    }

    #[test]
    fn stream_event_text_delta_appends_text() {
        let mut accumulator = LlmStreamAccumulator::new(42, 1);

        accumulator.push(LlmStreamEvent::TextDelta("第一段".to_owned()));
        accumulator.push(LlmStreamEvent::TextDelta("，第二段".to_owned()));
        accumulator.push(LlmStreamEvent::Finished {
            finish_reason: "stop".to_owned(),
        });

        let response = accumulator.finish().unwrap();

        assert_eq!(response.text, "第一段，第二段");
        assert_eq!(response.finish_reason, "stop");
        assert_eq!(response.latency_ms, 42);
        assert_eq!(response.retry_count, 1);
    }

    #[test]
    fn stream_events_fold_into_response_with_usage_finish_and_retry() {
        let mut accumulator = LlmStreamAccumulator::new(123, 2);

        accumulator.push(LlmStreamEvent::TextDelta("正文".to_owned()));
        accumulator.push(LlmStreamEvent::Usage(LlmUsage {
            prompt_tokens: 10,
            completion_tokens: 20,
            total_tokens: 30,
        }));
        accumulator.push(LlmStreamEvent::Finished {
            finish_reason: "length".to_owned(),
        });

        let response = accumulator.finish().unwrap();

        assert_eq!(response.text, "正文");
        assert_eq!(
            response.usage,
            LlmUsage {
                prompt_tokens: 10,
                completion_tokens: 20,
                total_tokens: 30,
            }
        );
        assert_eq!(response.finish_reason, "length");
        assert_eq!(response.retry_count, 2);
    }

    #[test]
    fn stream_events_return_error_without_visible_text() {
        let mut accumulator = LlmStreamAccumulator::new(1, 0);

        accumulator.push(LlmStreamEvent::Usage(LlmUsage {
            prompt_tokens: 1,
            completion_tokens: 0,
            total_tokens: 1,
        }));

        let error = accumulator.finish().unwrap_err();

        assert!(error
            .to_string()
            .contains("did not include streamed content"));
    }

    #[tokio::test]
    async fn default_stream_complete_into_pushes_events_to_sink_in_order() {
        let mut sink = CountingSink::default();

        FixedProvider
            .stream_complete_into(LlmRequest::new("draft_chapter", "写"), &mut sink)
            .await
            .unwrap();

        assert_eq!(
            sink.events,
            vec![
                LlmStreamEvent::TextDelta("正文".to_owned()),
                LlmStreamEvent::Usage(LlmUsage {
                    prompt_tokens: 1,
                    completion_tokens: 2,
                    total_tokens: 3,
                }),
                LlmStreamEvent::Finished {
                    finish_reason: "stop".to_owned(),
                },
            ]
        );
    }
}
