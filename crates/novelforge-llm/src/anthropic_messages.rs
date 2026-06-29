use std::{env, time::Instant};

use anyhow::{bail, Context, Result};
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio::time::{timeout, Duration};

use crate::{
    config::{validate_provider_config, ProviderConfig},
    openai_compatible::{repair_structured_json, retry_delay_ms, sanitize_provider_error_body},
    provider::{
        LlmProvider, LlmRequest, LlmResponse, LlmStreamAccumulator, LlmStreamEvent, LlmStreamSink,
        LlmUsage,
    },
    stream_utils::{
        bail_if_error_value, parse_sse_events, provider_error_message,
        sanitize_stream_error_message, SseDecoder, Utf8ChunkDecoder,
    },
};

const DEFAULT_TIMEOUT_MS: u64 = 30_000;
const DEFAULT_MAX_TOKENS: u32 = 12000;
const ANTHROPIC_VERSION: &str = "2023-06-01";

#[derive(Debug, Clone, PartialEq)]
pub struct PreparedAnthropicRequest {
    pub url: String,
    pub body: Value,
    pub timeout_ms: u64,
    pub max_retries: u8,
}

#[derive(Debug, Clone)]
pub struct AnthropicMessagesProvider {
    config: ProviderConfig,
    client: reqwest::Client,
}

impl AnthropicMessagesProvider {
    pub fn new(config: ProviderConfig) -> Result<Self> {
        validate_provider_config(&config)?;
        if config.provider_kind != "anthropic_messages" {
            bail!("unsupported provider kind: {}", config.provider_kind);
        }

        Ok(Self {
            config,
            client: reqwest::Client::new(),
        })
    }

    pub fn prepare_stream_request(&self, request: &LlmRequest) -> Result<PreparedAnthropicRequest> {
        let base_url = self
            .config
            .base_url
            .as_deref()
            .unwrap_or("https://api.anthropic.com/v1")
            .trim()
            .trim_end_matches('/');
        let model = request
            .model_override
            .as_deref()
            .unwrap_or(self.config.model.as_str());

        Ok(PreparedAnthropicRequest {
            url: format!("{base_url}/messages"),
            body: json!({
                "model": model,
                "max_tokens": DEFAULT_MAX_TOKENS,
                "messages": [
                    {
                        "role": "user",
                        "content": request.prompt,
                    }
                ],
                "stream": true,
            }),
            timeout_ms: request.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS),
            max_retries: request.max_retries,
        })
    }

    fn api_key(&self) -> Result<Option<String>> {
        let Some(env_name) = self.config.api_key_env.as_deref() else {
            return Ok(None);
        };
        if env_name.trim().is_empty() {
            return Ok(None);
        }
        Ok(Some(env::var(env_name).with_context(|| {
            format!("provider API key env var {env_name} is not set")
        })?))
    }
}

#[async_trait::async_trait]
impl LlmProvider for AnthropicMessagesProvider {
    async fn complete(&self, request: LlmRequest) -> Result<LlmResponse> {
        let started = Instant::now();
        let (retry_count, events) = self.stream_events(request).await?;
        let mut accumulator =
            LlmStreamAccumulator::new(started.elapsed().as_millis() as u64, retry_count);
        for event in events {
            accumulator.push(event);
        }
        let mut response = accumulator.finish()?;
        response.text = repair_structured_json(&response.text);
        Ok(response)
    }

    async fn stream_complete(&self, request: LlmRequest) -> Result<Vec<LlmStreamEvent>> {
        self.stream_events(request).await.map(|(_, events)| events)
    }

    async fn stream_complete_into(
        &self,
        request: LlmRequest,
        sink: &mut dyn LlmStreamSink,
    ) -> Result<()> {
        self.stream_into(request, sink).await.map(|_| ())
    }
}

impl AnthropicMessagesProvider {
    async fn stream_events(&self, request: LlmRequest) -> Result<(u8, Vec<LlmStreamEvent>)> {
        let prepared = self.prepare_stream_request(&request)?;
        let api_key = self.api_key()?;
        let mut last_error = None;

        for attempt in 0..=prepared.max_retries {
            let mut builder = self
                .client
                .post(&prepared.url)
                .header("anthropic-version", ANTHROPIC_VERSION)
                .json(&prepared.body);
            if let Some(api_key) = api_key.as_deref() {
                builder = builder.header("x-api-key", api_key);
            }

            let result = timeout(Duration::from_millis(prepared.timeout_ms), async {
                let response = builder.send().await?;
                let status = response.status();
                let body = read_stream_body(response).await?;
                Ok((status, body))
            })
            .await;

            match result {
                Ok(Ok((status, body))) if status.is_success() => {
                    match parse_anthropic_messages_stream(&body) {
                        Ok(events) => return Ok((attempt, events)),
                        Err(error) => last_error = Some(error),
                    }
                }
                Ok(Ok((status, body))) => {
                    last_error = Some(anyhow::anyhow!(
                        "provider HTTP {status}: {}",
                        sanitize_provider_error_body(&body)
                    ));
                    if status.is_client_error() {
                        break;
                    }
                }
                Ok(Err(error)) => last_error = Some(error),
                Err(_) => last_error = Some(anyhow::anyhow!("provider stream timed out")),
            }

            if attempt < prepared.max_retries {
                tokio::time::sleep(Duration::from_millis(retry_delay_ms(attempt))).await;
            }
        }

        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("provider request failed")))
    }

    async fn stream_into(&self, request: LlmRequest, sink: &mut dyn LlmStreamSink) -> Result<u8> {
        let prepared = self.prepare_stream_request(&request)?;
        let api_key = self.api_key()?;
        let mut last_error = None;

        for attempt in 0..=prepared.max_retries {
            let mut builder = self
                .client
                .post(&prepared.url)
                .header("anthropic-version", ANTHROPIC_VERSION)
                .json(&prepared.body);
            if let Some(api_key) = api_key.as_deref() {
                builder = builder.header("x-api-key", api_key);
            }

            let result = timeout(Duration::from_millis(prepared.timeout_ms), async {
                let response = builder.send().await?;
                let status = response.status();
                if !status.is_success() {
                    let body = response.text().await.unwrap_or_default();
                    return Err(anyhow::anyhow!(
                        "provider HTTP {status}: {}",
                        sanitize_provider_error_body(&body)
                    ));
                }
                stream_anthropic_sse_body(response, sink).await
            })
            .await;

            match result {
                Ok(Ok(())) => return Ok(attempt),
                Ok(Err(error)) => last_error = Some(error),
                Err(_) => last_error = Some(anyhow::anyhow!("provider stream timed out")),
            }

            if attempt < prepared.max_retries {
                tokio::time::sleep(Duration::from_millis(retry_delay_ms(attempt))).await;
            }
        }

        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("provider request failed")))
    }
}

async fn stream_anthropic_sse_body(
    response: reqwest::Response,
    sink: &mut dyn LlmStreamSink,
) -> Result<()> {
    let mut stream = response.bytes_stream();
    let mut utf8 = Utf8ChunkDecoder::default();
    let mut sse = SseDecoder::default();
    let mut state = AnthropicStreamState::default();

    while let Some(chunk) = stream.next().await {
        if let Some(text) = utf8.push_bytes(&chunk?)? {
            for event in sse.push_str(&text) {
                for stream_event in parse_anthropic_event(&event, &mut state)? {
                    sink.push(stream_event).await?;
                }
            }
        }
    }
    utf8.finish()?;
    state.ensure_text()
}

#[derive(Default)]
struct AnthropicStreamState {
    input_tokens: u32,
    output_tokens: u32,
    has_text: bool,
}

impl AnthropicStreamState {
    fn ensure_text(self) -> Result<()> {
        if self.has_text {
            Ok(())
        } else {
            bail!("provider stream did not include streamed content")
        }
    }
}

pub fn parse_anthropic_messages_stream(raw: &str) -> Result<Vec<LlmStreamEvent>> {
    let mut events = Vec::new();
    let mut state = AnthropicStreamState::default();

    for event in parse_sse_events(raw) {
        events.extend(parse_anthropic_event(&event, &mut state)?);
    }

    state.ensure_text()?;
    Ok(events)
}

fn parse_anthropic_event(
    event: &crate::stream_utils::SseEvent,
    state: &mut AnthropicStreamState,
) -> Result<Vec<LlmStreamEvent>> {
    if event.data == "[DONE]" {
        return Ok(Vec::new());
    }
    let value: Value =
        serde_json::from_str(&event.data).with_context(|| "malformed provider stream chunk")?;
    if event.event.as_deref() == Some("error")
        || value.get("type").and_then(Value::as_str) == Some("error")
    {
        let message = value
            .get("error")
            .map(provider_error_message)
            .unwrap_or_else(|| value.to_string());
        bail!(
            "provider stream error: {}",
            sanitize_stream_error_message(&message)
        );
    }
    bail_if_error_value(&value)?;

    let mut events = Vec::new();
    match value.get("type").and_then(Value::as_str) {
        Some("message_start") => {
            state.input_tokens = value
                .pointer("/message/usage/input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(state.input_tokens as u64) as u32;
        }
        Some("content_block_delta") => {
            if value.pointer("/delta/type").and_then(Value::as_str) == Some("text_delta") {
                if let Some(text) = value.pointer("/delta/text").and_then(Value::as_str) {
                    if !text.is_empty() {
                        state.has_text = true;
                        events.push(LlmStreamEvent::TextDelta(text.to_owned()));
                    }
                }
            }
        }
        Some("message_delta") => {
            state.output_tokens = value
                .pointer("/usage/output_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(state.output_tokens as u64) as u32;
            events.push(LlmStreamEvent::Usage(LlmUsage {
                prompt_tokens: state.input_tokens,
                completion_tokens: state.output_tokens,
                total_tokens: state.input_tokens + state.output_tokens,
            }));
            if let Some(reason) = value.pointer("/delta/stop_reason").and_then(Value::as_str) {
                events.push(LlmStreamEvent::Finished {
                    finish_reason: reason.to_owned(),
                });
            }
        }
        _ => {}
    }

    Ok(events)
}

async fn read_stream_body(response: reqwest::Response) -> Result<String> {
    let mut stream = response.bytes_stream();
    let mut body = Vec::new();

    while let Some(chunk) = stream.next().await {
        body.extend_from_slice(&chunk?);
    }

    String::from_utf8(body).context("provider stream returned non-UTF-8 data")
}

#[cfg(test)]
mod tests {
    use crate::config::ProviderConfig;
    use crate::provider::{LlmStreamEvent, LlmUsage};

    #[test]
    fn prepare_anthropic_stream_request_sets_chapter_length_output_cap() {
        let provider = super::AnthropicMessagesProvider::new(ProviderConfig {
            provider_kind: "anthropic_messages".to_owned(),
            base_url: Some("https://api.anthropic.com/v1".to_owned()),
            model: "claude-test".to_owned(),
            api_key_env: None,
            allow_local_base_url: false,
        })
        .expect("anthropic provider config should be valid");
        let prepared = provider
            .prepare_stream_request(&crate::provider::LlmRequest::new(
                "draft_scenes",
                "写一章。",
            ))
            .expect("request should prepare");

        assert_eq!(prepared.body["max_tokens"], 12000);
    }

    #[test]
    fn parse_anthropic_messages_stream_concatenates_text_delta() {
        let events = super::parse_anthropic_messages_stream(
            r#"event: message_start
data: {"type":"message_start","message":{"usage":{"input_tokens":25}}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hello"}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"!"}}

event: message_stop
data: {"type":"message_stop"}
"#,
        )
        .unwrap();

        assert_eq!(
            events
                .iter()
                .filter_map(|event| match event {
                    LlmStreamEvent::TextDelta(delta) => Some(delta.as_str()),
                    _ => None,
                })
                .collect::<String>(),
            "Hello!"
        );
    }

    #[test]
    fn parse_anthropic_messages_stream_maps_usage_and_finish() {
        let events = super::parse_anthropic_messages_stream(
            r#"event: message_start
data: {"type":"message_start","message":{"usage":{"input_tokens":25}}}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":15}}

event: content_block_delta
data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"正文"}}
"#,
        )
        .unwrap();

        assert!(events.contains(&LlmStreamEvent::Usage(LlmUsage {
            prompt_tokens: 25,
            completion_tokens: 15,
            total_tokens: 40,
        })));
        assert!(events.contains(&LlmStreamEvent::Finished {
            finish_reason: "end_turn".to_owned(),
        }));
    }

    #[test]
    fn parse_anthropic_messages_stream_errors_on_error_event() {
        let error = super::parse_anthropic_messages_stream(
            r#"event: error
data: {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}
"#,
        )
        .unwrap_err();

        assert!(error.to_string().contains("Overloaded"));
    }
}
