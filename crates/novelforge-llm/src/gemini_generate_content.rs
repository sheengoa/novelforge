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
    stream_utils::{bail_if_error_value, parse_sse_events, SseDecoder, Utf8ChunkDecoder},
};

const DEFAULT_TIMEOUT_MS: u64 = 30_000;

#[derive(Debug, Clone, PartialEq)]
pub struct PreparedGeminiRequest {
    pub url: String,
    pub body: Value,
    pub timeout_ms: u64,
    pub max_retries: u8,
}

#[derive(Debug, Clone)]
pub struct GeminiGenerateContentProvider {
    config: ProviderConfig,
    client: reqwest::Client,
}

impl GeminiGenerateContentProvider {
    pub fn new(config: ProviderConfig) -> Result<Self> {
        validate_provider_config(&config)?;
        if config.provider_kind != "gemini_generate_content" {
            bail!("unsupported provider kind: {}", config.provider_kind);
        }

        Ok(Self {
            config,
            client: reqwest::Client::new(),
        })
    }

    pub fn prepare_stream_request(&self, request: &LlmRequest) -> Result<PreparedGeminiRequest> {
        let base_url = self
            .config
            .base_url
            .as_deref()
            .unwrap_or("https://generativelanguage.googleapis.com/v1beta")
            .trim()
            .trim_end_matches('/');
        let model = request
            .model_override
            .as_deref()
            .unwrap_or(self.config.model.as_str());

        Ok(PreparedGeminiRequest {
            url: format!("{base_url}/models/{model}:streamGenerateContent?alt=sse"),
            body: json!({
                "contents": [
                    {
                        "role": "user",
                        "parts": [{ "text": request.prompt }],
                    }
                ],
                "generationConfig": {
                    "temperature": 0.2,
                    "maxOutputTokens": 12000,
                },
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
impl LlmProvider for GeminiGenerateContentProvider {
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

impl GeminiGenerateContentProvider {
    async fn stream_events(&self, request: LlmRequest) -> Result<(u8, Vec<LlmStreamEvent>)> {
        let prepared = self.prepare_stream_request(&request)?;
        let api_key = self.api_key()?;
        let mut last_error = None;

        for attempt in 0..=prepared.max_retries {
            let mut builder = self.client.post(&prepared.url).json(&prepared.body);
            if let Some(api_key) = api_key.as_deref() {
                builder = builder.header("x-goog-api-key", api_key);
            }

            let result = timeout(Duration::from_millis(prepared.timeout_ms), async {
                let response = builder.send().await?;
                let status = response.status();
                let body = read_stream_body(response).await?;
                Ok((status, body))
            })
            .await;

            match result {
                Ok(Ok((status, body))) if status.is_success() => match parse_gemini_stream(&body) {
                    Ok(events) => return Ok((attempt, events)),
                    Err(error) => last_error = Some(error),
                },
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
            let mut builder = self.client.post(&prepared.url).json(&prepared.body);
            if let Some(api_key) = api_key.as_deref() {
                builder = builder.header("x-goog-api-key", api_key);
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
                stream_gemini_sse_body(response, sink).await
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

async fn stream_gemini_sse_body(
    response: reqwest::Response,
    sink: &mut dyn LlmStreamSink,
) -> Result<()> {
    let mut stream = response.bytes_stream();
    let mut utf8 = Utf8ChunkDecoder::default();
    let mut sse = SseDecoder::default();
    let mut has_text = false;

    while let Some(chunk) = stream.next().await {
        if let Some(text) = utf8.push_bytes(&chunk?)? {
            for event in sse.push_str(&text) {
                for stream_event in parse_gemini_event_data(&event.data)? {
                    if matches!(stream_event, LlmStreamEvent::TextDelta(_)) {
                        has_text = true;
                    }
                    sink.push(stream_event).await?;
                }
            }
        }
    }
    utf8.finish()?;

    if !has_text {
        bail!("provider stream did not include streamed content");
    }

    Ok(())
}

pub fn parse_gemini_stream(raw: &str) -> Result<Vec<LlmStreamEvent>> {
    let mut events = Vec::new();
    let mut has_text = false;

    for event in parse_sse_events(raw) {
        for stream_event in parse_gemini_event_data(&event.data)? {
            if matches!(stream_event, LlmStreamEvent::TextDelta(_)) {
                has_text = true;
            }
            events.push(stream_event);
        }
    }

    if !has_text {
        bail!("provider stream did not include streamed content");
    }

    Ok(events)
}

fn parse_gemini_event_data(data: &str) -> Result<Vec<LlmStreamEvent>> {
    if data == "[DONE]" {
        return Ok(Vec::new());
    }
    let value: Value =
        serde_json::from_str(data).with_context(|| "malformed provider stream chunk")?;
    bail_if_error_value(&value)?;
    let mut events = Vec::new();

    if let Some(usage) = value.get("usageMetadata") {
        let prompt_tokens = usage
            .get("promptTokenCount")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        let completion_tokens = usage
            .get("candidatesTokenCount")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        events.push(LlmStreamEvent::Usage(LlmUsage {
            prompt_tokens,
            completion_tokens,
            total_tokens: usage
                .get("totalTokenCount")
                .and_then(Value::as_u64)
                .unwrap_or((prompt_tokens + completion_tokens) as u64)
                as u32,
        }));
    }

    for candidate in value
        .get("candidates")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(parts) = candidate
            .pointer("/content/parts")
            .and_then(Value::as_array)
        {
            for part in parts {
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    if !text.is_empty() {
                        events.push(LlmStreamEvent::TextDelta(text.to_owned()));
                    }
                }
            }
        }

        if let Some(reason) = candidate.get("finishReason").and_then(Value::as_str) {
            events.push(LlmStreamEvent::Finished {
                finish_reason: reason.to_owned(),
            });
        }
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
    use crate::{
        config::ProviderConfig,
        provider::{LlmRequest, LlmStreamEvent, LlmUsage},
    };

    #[test]
    fn prepare_gemini_stream_request_uses_model_endpoint() {
        let provider = super::GeminiGenerateContentProvider::new(ProviderConfig {
            provider_kind: "gemini_generate_content".to_owned(),
            base_url: Some("https://generativelanguage.googleapis.com/v1beta".to_owned()),
            model: "gemini-2.5-pro".to_owned(),
            api_key_env: Some("NOVELFORGE_TEST_KEY".to_owned()),
            allow_local_base_url: false,
        })
        .unwrap();

        let prepared = provider
            .prepare_stream_request(&LlmRequest::new("draft_chapter", "写一章。"))
            .unwrap();

        assert_eq!(
            prepared.url,
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:streamGenerateContent?alt=sse"
        );
        assert_eq!(prepared.body["contents"][0]["parts"][0]["text"], "写一章。");
        assert_eq!(prepared.body["generationConfig"]["temperature"], 0.2);
        assert_eq!(prepared.body["generationConfig"]["maxOutputTokens"], 12000);
    }

    #[test]
    fn parse_gemini_sse_stream_concatenates_parts_text() {
        let events = super::parse_gemini_stream(
            r#"data: {"candidates":[{"content":{"parts":[{"text":"甲"}]}}]}

data: {"candidates":[{"content":{"parts":[{"text":"乙"}]},"finishReason":"STOP"}]}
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
            "甲乙"
        );
        assert!(events.contains(&LlmStreamEvent::Finished {
            finish_reason: "STOP".to_owned(),
        }));
    }

    #[test]
    fn parse_gemini_sse_stream_maps_usage_metadata() {
        let events = super::parse_gemini_stream(
            r#"data: {"candidates":[{"content":{"parts":[{"text":"正文"}]}}],"usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":20,"totalTokenCount":30}}
"#,
        )
        .unwrap();

        assert!(events.contains(&LlmStreamEvent::Usage(LlmUsage {
            prompt_tokens: 10,
            completion_tokens: 20,
            total_tokens: 30,
        })));
    }

    #[test]
    fn parse_gemini_sse_stream_errors_on_google_error_payload() {
        let error = super::parse_gemini_stream(
            r#"data: {"error":{"code":429,"message":"quota exceeded","status":"RESOURCE_EXHAUSTED"}}
"#,
        )
        .unwrap_err();

        assert!(error.to_string().contains("quota exceeded"));
    }
}
