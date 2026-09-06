use std::{env, time::Instant};

use anyhow::{anyhow, bail, Context, Result};
use futures_util::{Stream, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::time::{timeout, Duration};

use crate::{
    config::{validate_provider_config, ProviderConfig},
    provider::{
        LlmCallStatus, LlmProvider, LlmRequest, LlmResponse, LlmStreamAccumulator, LlmStreamEvent,
        LlmStreamSink, LlmUsage,
    },
    stream_utils::{parse_sse_events_lossy_line_endings, SseDecoder, Utf8ChunkDecoder},
};

const DEFAULT_TIMEOUT_MS: u64 = 30_000;
const PROVIDER_ERROR_BODY_MAX_CHARS: usize = 500;
const RETRY_BASE_DELAY_MS: u64 = 250;
const RETRY_MAX_DELAY_MS: u64 = 2_000;

/// 流式请求发送阶段的产物：HTTP 错误单独携带状态码与响应体供重试判定。
enum SendOutcome {
    Response(reqwest::Response),
    HttpError(reqwest::StatusCode, String),
}

#[derive(Debug, Clone)]
pub struct OpenAiCompatibleProvider {
    config: ProviderConfig,
    client: reqwest::Client,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PreparedOpenAiRequest {
    pub url: String,
    pub body: Value,
    pub timeout_ms: u64,
    pub max_retries: u8,
}

impl OpenAiCompatibleProvider {
    pub fn new(config: ProviderConfig) -> Result<Self> {
        validate_provider_config(&config)?;
        if config.provider_kind != "openai_compatible" {
            bail!("unsupported provider kind: {}", config.provider_kind);
        }
        if config
            .base_url
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
        {
            bail!("openai-compatible provider requires base_url");
        }

        Ok(Self {
            config,
            client: reqwest::Client::new(),
        })
    }

    pub fn prepare_request(&self, request: &LlmRequest) -> Result<PreparedOpenAiRequest> {
        let base_url = self
            .config
            .base_url
            .as_deref()
            .context("openai-compatible provider requires base_url")?
            .trim()
            .trim_end_matches('/');
        let model = request
            .model_override
            .as_deref()
            .unwrap_or(self.config.model.as_str());

        Ok(PreparedOpenAiRequest {
            url: format!("{base_url}/chat/completions"),
            body: json!({
                "model": model,
                "messages": [
                    {
                        "role": "user",
                        "content": request.prompt,
                    }
                ],
                "temperature": 0.2,
                "response_format": { "type": "json_object" },
                "max_tokens": 12000,
            }),
            timeout_ms: request.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS),
            max_retries: request.max_retries,
        })
    }

    pub fn prepare_stream_request(&self, request: &LlmRequest) -> Result<PreparedOpenAiRequest> {
        let base_url = self
            .config
            .base_url
            .as_deref()
            .context("openai-compatible provider requires base_url")?
            .trim()
            .trim_end_matches('/');
        let model = request
            .model_override
            .as_deref()
            .unwrap_or(self.config.model.as_str());

        let mut body = json!({
            "model": model,
            "messages": [
                {
                    "role": "user",
                    "content": request.prompt,
                }
            ],
            "temperature": 0.2,
            "stream": true,
            "max_tokens": 12000,
        });
        if request.operation == "draft_scenes" {
            body["response_format"] = json!({ "type": "json_object" });
        }

        Ok(PreparedOpenAiRequest {
            url: format!("{base_url}/chat/completions"),
            body,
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
impl LlmProvider for OpenAiCompatibleProvider {
    async fn complete(&self, request: LlmRequest) -> Result<LlmResponse> {
        self.complete_streaming(request).await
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

impl OpenAiCompatibleProvider {
    pub async fn complete_streaming(&self, request: LlmRequest) -> Result<LlmResponse> {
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

    pub async fn stream_events(&self, request: LlmRequest) -> Result<(u8, Vec<LlmStreamEvent>)> {
        let prepared = self.prepare_stream_request(&request)?;
        let api_key = self.api_key()?;
        let mut last_error = None;

        for attempt in 0..=prepared.max_retries {
            let mut builder = self.client.post(&prepared.url).json(&prepared.body);
            if let Some(api_key) = api_key.as_deref() {
                builder = builder.bearer_auth(api_key);
            }

            // 首字节超时只约束发起请求到拿到响应头；正文读取由
            // read_stream_body 内的 chunk 空闲超时保护。
            let send_result = timeout(Duration::from_millis(prepared.timeout_ms), async {
                let response = builder.send().await?;
                let status = response.status();
                if !status.is_success() {
                    let body = response.text().await.unwrap_or_default();
                    return Ok(SendOutcome::HttpError(status, body));
                }
                Ok(SendOutcome::Response(response))
            })
            .await;
            match send_result {
                Ok(Ok(SendOutcome::Response(response))) => {
                    match read_stream_body(response, prepared.timeout_ms).await {
                        Ok(body) => match parse_chat_completion_stream_events(&body) {
                            Ok(events) => {
                                let mut accumulator = LlmStreamAccumulator::new(0, attempt);
                                for event in events.clone() {
                                    accumulator.push(event);
                                }
                                if let Err(error) = accumulator.finish() {
                                    last_error = Some(error);
                                } else {
                                    return Ok((attempt, events));
                                }
                            }
                            Err(error) => last_error = Some(error),
                        },
                        Err(error) => last_error = Some(error),
                    }
                }
                Ok(Ok(SendOutcome::HttpError(status, body))) => {
                    let is_client_error = status.is_client_error();
                    last_error = Some(anyhow!(
                        "provider HTTP {status}: {}",
                        sanitize_provider_error_body(&body)
                    ));
                    // Do not retry client errors (4xx) — they indicate a
                    // permanent problem (bad auth, bad request, etc.)
                    if is_client_error {
                        break;
                    }
                }
                Ok(Err(error)) => {
                    last_error = Some(error);
                }
                Err(_) => {
                    last_error = Some(anyhow!("provider stream timed out"));
                }
            }

            if attempt < prepared.max_retries {
                tokio::time::sleep(Duration::from_millis(retry_delay_ms(attempt))).await;
            }
        }

        Err(last_error.unwrap_or_else(|| anyhow!("provider request failed")))
    }

    async fn stream_into(&self, request: LlmRequest, sink: &mut dyn LlmStreamSink) -> Result<u8> {
        let prepared = self.prepare_stream_request(&request)?;
        let api_key = self.api_key()?;
        let mut last_error = None;

        for attempt in 0..=prepared.max_retries {
            let mut builder = self.client.post(&prepared.url).json(&prepared.body);
            if let Some(api_key) = api_key.as_deref() {
                builder = builder.bearer_auth(api_key);
            }

            // 首字节超时只约束发起请求到拿到响应头；SSE 逐 chunk 消费由
            // stream_openai_sse_body 内的空闲超时保护。
            let send_result = timeout(Duration::from_millis(prepared.timeout_ms), async {
                let response = builder.send().await?;
                let status = response.status();
                if !status.is_success() {
                    let body = response.text().await.unwrap_or_default();
                    return Err(anyhow!(
                        "provider HTTP {status}: {}",
                        sanitize_provider_error_body(&body)
                    ));
                }
                Ok(response)
            })
            .await;

            match send_result {
                Ok(Ok(response)) => {
                    match stream_openai_sse_body(response, sink, prepared.timeout_ms).await {
                        Ok(()) => return Ok(attempt),
                        Err(error) => last_error = Some(error),
                    }
                }
                Ok(Err(error)) => last_error = Some(error),
                Err(_) => last_error = Some(anyhow!("provider stream timed out")),
            }

            if attempt < prepared.max_retries {
                tokio::time::sleep(Duration::from_millis(retry_delay_ms(attempt))).await;
            }
        }

        Err(last_error.unwrap_or_else(|| anyhow!("provider request failed")))
    }
}

pub(crate) async fn stream_openai_sse_body(
    response: reqwest::Response,
    sink: &mut dyn LlmStreamSink,
    idle_timeout_ms: u64,
) -> Result<()> {
    let mut stream = response.bytes_stream();
    let mut utf8 = Utf8ChunkDecoder::default();
    let mut sse = SseDecoder::default();
    let mut has_text = false;

    loop {
        // 空闲超时按 chunk 间隔计：本地慢速模型生成长章可能远超单次请求
        // 的首字节超时，只要还在持续产出内容就不该被总超时掐断。
        let Some(chunk) = next_stream_chunk(&mut stream, idle_timeout_ms).await? else {
            break;
        };
        if let Some(text) = utf8.push_bytes(&chunk)? {
            for event in sse.push_str(&text) {
                if event.data == "[DONE]" {
                    continue;
                }
                for stream_event in
                    parse_chat_completion_stream_events(&format!("data: {}\n\n", event.data))?
                {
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

/// 读取下一个流式 chunk；`idle_timeout_ms` 只约束两次 chunk 之间的等待。
/// 返回 None 表示流正常结束。
async fn next_stream_chunk<S, T>(stream: &mut S, idle_timeout_ms: u64) -> Result<Option<T>>
where
    S: Stream<Item = reqwest::Result<T>> + Unpin,
{
    match timeout(Duration::from_millis(idle_timeout_ms), stream.next()).await {
        Ok(Some(chunk)) => Ok(Some(chunk?)),
        Ok(None) => Ok(None),
        Err(_) => bail!("provider stream idle timeout after {idle_timeout_ms} ms"),
    }
}

pub fn retry_delay_ms(attempt: u8) -> u64 {
    let multiplier = 1_u64.checked_shl(attempt as u32).unwrap_or(u64::MAX);
    let base = RETRY_BASE_DELAY_MS
        .saturating_mul(multiplier)
        .min(RETRY_MAX_DELAY_MS);
    // Add jitter: ±25% of base delay to avoid thundering herd
    let jitter = (base as f64 * 0.25) as u64;
    let min = base.saturating_sub(jitter).max(50);
    let max = base.saturating_add(jitter);
    // Use attempt and base as a deterministic-but-varied seed
    let mixed = base
        .wrapping_add(attempt as u64)
        .wrapping_mul(6364136223846793005);
    min + (mixed % (max - min + 1))
}

pub fn sanitize_provider_error_body(body: &str) -> String {
    let redacted = redact_secret_tokens(body);
    redacted
        .chars()
        .take(PROVIDER_ERROR_BODY_MAX_CHARS)
        .collect()
}

pub(crate) async fn read_stream_body(
    response: reqwest::Response,
    idle_timeout_ms: u64,
) -> Result<String> {
    let mut stream = response.bytes_stream();
    let mut body = Vec::new();

    loop {
        let Some(chunk) = next_stream_chunk(&mut stream, idle_timeout_ms).await? else {
            break;
        };
        body.extend_from_slice(&chunk);
    }

    String::from_utf8(body).context("provider stream returned non-UTF-8 data")
}

fn redact_secret_tokens(body: &str) -> String {
    let mut output = String::with_capacity(body.len());
    let mut rest = body;

    while let Some(index) = rest.find("sk-") {
        output.push_str(&rest[..index]);
        output.push_str("sk-<redacted>");
        let secret = &rest[index + 3..];
        let end = secret
            .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'))
            .unwrap_or(secret.len());
        rest = &secret[end..];
    }

    output.push_str(rest);
    output
}

#[derive(Debug, Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<ChatChoice>,
    usage: Option<ChatUsage>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatMessage,
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ChatMessage {
    content: String,
}

#[derive(Debug, Deserialize)]
struct ChatUsage {
    prompt_tokens: Option<u32>,
    completion_tokens: Option<u32>,
    total_tokens: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct ChatCompletionChunk {
    choices: Option<Vec<ChatChunkChoice>>,
    usage: Option<ChatUsage>,
}

#[derive(Debug, Deserialize)]
struct ChatChunkChoice {
    delta: Option<Value>,
    finish_reason: Option<String>,
}

pub fn parse_chat_completion_response(
    raw: &str,
    latency_ms: u64,
    retry_count: u8,
) -> Result<LlmResponse> {
    let parsed: ChatCompletionResponse = serde_json::from_str(raw)?;
    let choice = parsed
        .choices
        .into_iter()
        .next()
        .context("provider response did not include choices")?;
    let usage = parsed.usage.unwrap_or(ChatUsage {
        prompt_tokens: Some(0),
        completion_tokens: Some(0),
        total_tokens: None,
    });
    let prompt_tokens = usage.prompt_tokens.unwrap_or(0);
    let completion_tokens = usage.completion_tokens.unwrap_or(0);

    Ok(LlmResponse {
        text: repair_structured_json(&choice.message.content),
        usage: LlmUsage {
            prompt_tokens,
            completion_tokens,
            total_tokens: usage
                .total_tokens
                .unwrap_or(prompt_tokens + completion_tokens),
        },
        finish_reason: choice.finish_reason.unwrap_or_else(|| "unknown".to_owned()),
        latency_ms,
        retry_count,
        status: LlmCallStatus::Ok,
        provider_error_kind: None,
    })
}

pub fn parse_chat_completion_stream(
    raw: &str,
    latency_ms: u64,
    retry_count: u8,
) -> Result<LlmResponse> {
    let events = parse_chat_completion_stream_events(raw)?;
    let mut accumulator = LlmStreamAccumulator::new(latency_ms, retry_count);
    for event in events {
        accumulator.push(event);
    }
    let mut response = accumulator.finish()?;
    response.text = repair_structured_json(&response.text);
    Ok(response)
}

pub fn parse_chat_completion_stream_events(raw: &str) -> Result<Vec<LlmStreamEvent>> {
    let mut text = String::new();
    let mut events = Vec::new();

    for event in parse_sse_events_lossy_line_endings(raw) {
        let data = event.data;
        let data = data.trim();
        if data.is_empty() || data == "[DONE]" {
            continue;
        }

        let value: Value =
            serde_json::from_str(data).with_context(|| "malformed provider stream chunk")?;
        if let Some(error) = value.get("error") {
            bail!("provider stream error: {}", summarize_provider_error(error));
        }
        let chunk: ChatCompletionChunk =
            serde_json::from_value(value).with_context(|| "malformed provider stream chunk")?;

        if let Some(usage) = chunk.usage {
            let prompt_tokens = usage.prompt_tokens.unwrap_or(0);
            let completion_tokens = usage.completion_tokens.unwrap_or(0);
            events.push(LlmStreamEvent::Usage(LlmUsage {
                prompt_tokens,
                completion_tokens,
                total_tokens: usage
                    .total_tokens
                    .unwrap_or(prompt_tokens + completion_tokens),
            }));
        }

        let Some(choices) = chunk.choices else {
            continue;
        };
        for choice in choices {
            if let Some(reason) = choice.finish_reason {
                events.push(LlmStreamEvent::Finished {
                    finish_reason: reason,
                });
            }
            if let Some(delta) = choice.delta {
                let before = text.len();
                append_delta_content(&mut text, &delta);
                if text.len() > before {
                    events.push(LlmStreamEvent::TextDelta(text[before..].to_owned()));
                }
            }
        }
    }

    if text.is_empty() {
        bail!("provider stream did not include streamed content");
    }

    Ok(events)
}

fn append_delta_content(output: &mut String, delta: &Value) {
    append_content_value(output, delta.get("content"));
    append_content_value(output, delta.get("text"));
}

fn summarize_provider_error(error: &Value) -> String {
    if let Some(message) = error.get("message").and_then(Value::as_str) {
        return sanitize_provider_error_body(message);
    }
    sanitize_provider_error_body(&error.to_string())
}

fn append_content_value(output: &mut String, value: Option<&Value>) {
    let Some(value) = value else {
        return;
    };

    match value {
        Value::String(text) => output.push_str(text),
        Value::Array(parts) => {
            for part in parts {
                match part {
                    Value::String(text) => output.push_str(text),
                    Value::Object(object) => {
                        if let Some(Value::String(text)) = object.get("text") {
                            output.push_str(text);
                        } else if let Some(Value::String(text)) = object.get("content") {
                            output.push_str(text);
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

pub fn repair_structured_json(content: &str) -> String {
    let trimmed = content.trim();
    let unfenced = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|value| value.trim())
        .and_then(|value| value.strip_suffix("```").map(str::trim))
        .unwrap_or(trimmed);

    if let Ok(value) = serde_json::from_str::<Value>(unfenced) {
        return value.to_string();
    }

    for (open, close) in [('{', '}'), ('[', ']')] {
        if let (Some(start), Some(end)) = (unfenced.find(open), unfenced.rfind(close)) {
            if start < end {
                let candidate = &unfenced[start..=end];
                if let Ok(value) = serde_json::from_str::<Value>(candidate) {
                    return value.to_string();
                }
            }
        }
    }

    unfenced.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::ProviderConfig,
        provider::{LlmRequest, LlmUsage},
    };

    #[test]
    fn builds_chat_completion_request_with_model_override_and_timeout() {
        let provider = OpenAiCompatibleProvider::new(ProviderConfig {
            provider_kind: "openai_compatible".to_owned(),
            base_url: Some("https://api.example.com/v1/".to_owned()),
            model: "default-model".to_owned(),
            api_key_env: Some("NOVELFORGE_TEST_KEY".to_owned()),
            allow_local_base_url: false,
        })
        .unwrap();
        let request = LlmRequest::new("draft_scenes", "Draft three scenes.")
            .with_model("writer-model")
            .with_timeout_ms(2_500)
            .with_max_retries(2);

        let prepared = provider.prepare_request(&request).unwrap();

        assert_eq!(prepared.url, "https://api.example.com/v1/chat/completions");
        assert_eq!(prepared.timeout_ms, 2_500);
        assert_eq!(prepared.max_retries, 2);
        assert_eq!(prepared.body["model"], "writer-model");
        assert_eq!(prepared.body["messages"][0]["role"], "user");
        assert_eq!(
            prepared.body["messages"][0]["content"],
            "Draft three scenes."
        );
    }

    #[test]
    fn prepare_stream_request_sets_stream_true_without_json_response_format() {
        let provider = OpenAiCompatibleProvider::new(ProviderConfig {
            provider_kind: "openai_compatible".to_owned(),
            base_url: Some("https://api.example.com/v1/".to_owned()),
            model: "default-model".to_owned(),
            api_key_env: Some("NOVELFORGE_TEST_KEY".to_owned()),
            allow_local_base_url: false,
        })
        .unwrap();
        let request = LlmRequest::new("draft_chapter", "写一章玄幻小说。")
            .with_model("writer-model")
            .with_timeout_ms(90_000)
            .with_max_retries(1);

        let prepared = provider.prepare_stream_request(&request).unwrap();

        assert_eq!(prepared.url, "https://api.example.com/v1/chat/completions");
        assert_eq!(prepared.timeout_ms, 90_000);
        assert_eq!(prepared.max_retries, 1);
        assert_eq!(prepared.body["model"], "writer-model");
        assert_eq!(prepared.body["stream"], true);
        assert_eq!(prepared.body["max_tokens"], 12000);
        assert!(prepared.body.get("stream_options").is_none());
        assert!(prepared.body.get("response_format").is_none());
    }

    #[test]
    fn prepare_stream_request_keeps_json_response_format_for_scene_drafts() {
        let provider = OpenAiCompatibleProvider::new(ProviderConfig {
            provider_kind: "openai_compatible".to_owned(),
            base_url: Some("https://api.example.com/v1/".to_owned()),
            model: "default-model".to_owned(),
            api_key_env: None,
            allow_local_base_url: false,
        })
        .unwrap();

        let prepared = provider
            .prepare_stream_request(&LlmRequest::new("draft_scenes", "Draft scene JSON."))
            .unwrap();

        assert_eq!(prepared.body["stream"], true);
        assert_eq!(prepared.body["response_format"]["type"], "json_object");
    }

    #[test]
    fn parses_openai_compatible_sse_chunks_from_mainstream_providers() {
        let response = parse_chat_completion_stream(
            r#": keep-alive

data: {"choices":[{"delta":{"role":"assistant","reasoning_content":"hidden"},"finish_reason":null}]}

data: {"choices":[{"delta":{"content":"第一段"},"finish_reason":null}]}

data: {"choices":[{"delta":{"reasoning":"skip","content":"，第二段"},"finish_reason":"stop"}]}

data: {"choices":[],"usage":{"prompt_tokens":11,"completion_tokens":22,"total_tokens":33}}

data: [DONE]
"#,
            456,
            2,
        )
        .unwrap();

        assert_eq!(response.text, "第一段，第二段");
        assert_eq!(
            response.usage,
            LlmUsage {
                prompt_tokens: 11,
                completion_tokens: 22,
                total_tokens: 33,
            }
        );
        assert_eq!(response.finish_reason, "stop");
        assert_eq!(response.latency_ms, 456);
        assert_eq!(response.retry_count, 2);
        assert_eq!(response.status.as_str(), "ok");
    }

    #[test]
    fn parses_string_and_array_delta_content() {
        let response = parse_chat_completion_stream(
            r#"data: {"choices":[{"delta":{"content":[{"type":"text","text":"甲"},{"type":"output_text","text":"乙"},{"type":"image_url","image_url":{"url":"ignored"}}]},"finish_reason":null}]}

data: {"choices":[{"delta":{"content":"丙"},"finish_reason":"stop"}]}

data: [DONE]
"#,
            10,
            0,
        )
        .unwrap();

        assert_eq!(response.text, "甲乙丙");
        assert_eq!(response.finish_reason, "stop");
    }

    #[test]
    fn parses_multiline_sse_data_event() {
        let response = parse_chat_completion_stream(
            r#"data: {"choices":[{"delta":{"content":
data: "多行"},"finish_reason":"stop"}]}

data: [DONE]
"#,
            10,
            0,
        )
        .unwrap();

        assert_eq!(response.text, "多行");
    }

    #[test]
    fn errors_on_malformed_data_chunk() {
        let error = parse_chat_completion_stream(
            r#"event: completion
data: not-json

data: [DONE]
"#,
            10,
            0,
        )
        .unwrap_err();

        assert!(error
            .to_string()
            .contains("malformed provider stream chunk"));
    }

    #[test]
    fn errors_on_provider_error_stream_chunk() {
        let error = parse_chat_completion_stream(
            r#"data: {"error":{"message":"model overloaded","type":"server_error"}}

data: [DONE]
"#,
            10,
            0,
        )
        .unwrap_err();

        assert!(error.to_string().contains("model overloaded"));
    }

    #[test]
    fn errors_when_stream_has_no_visible_content() {
        let error = parse_chat_completion_stream(
            r#"event: completion

data: {"choices":[{"delta":{"reasoning_content":"hidden"},"finish_reason":"stop"}]}

data: [DONE]
"#,
            10,
            0,
        )
        .unwrap_err();

        assert!(error
            .to_string()
            .contains("did not include streamed content"));
    }

    #[tokio::test]
    async fn complete_streaming_accepts_utf8_split_across_http_chunks() {
        use axum::{body::Body, http::StatusCode, response::Response, routing::post, Router};
        use bytes::Bytes;
        use std::convert::Infallible;
        use tokio::net::TcpListener;

        async fn stream_response() -> Response {
            let character = "中".as_bytes();
            let chunks = vec![
                Ok::<_, Infallible>(Bytes::from_static(
                    b"data: {\"choices\":[{\"delta\":{\"content\":\"",
                )),
                Ok(Bytes::copy_from_slice(&character[..1])),
                Ok(Bytes::copy_from_slice(&character[1..])),
                Ok(Bytes::from_static(b"\"},\"finish_reason\":\"stop\"}]}")),
                Ok(Bytes::from_static("\n\n".as_bytes())),
                Ok(Bytes::from_static("data: [DONE]\n\n".as_bytes())),
            ];
            Response::builder()
                .status(StatusCode::OK)
                .body(Body::from_stream(futures_util::stream::iter(chunks)))
                .unwrap()
        }

        let app = Router::new().route("/chat/completions", post(stream_response));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let provider = OpenAiCompatibleProvider::new(ProviderConfig {
            provider_kind: "openai_compatible".to_owned(),
            base_url: Some(format!("http://{address}")),
            model: "test-model".to_owned(),
            api_key_env: None,
            allow_local_base_url: true,
        })
        .unwrap();

        let response = provider
            .complete_streaming(LlmRequest::new("draft_chapter", "写中文。"))
            .await
            .unwrap();

        assert_eq!(response.text, "中");
    }

    #[tokio::test]
    async fn complete_streaming_retries_provider_error_chunks() {
        use axum::{body::Body, extract::State, response::Response, routing::post, Router};
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        use tokio::net::TcpListener;

        #[derive(Clone)]
        struct TestState {
            calls: Arc<AtomicUsize>,
        }

        async fn stream_response(State(state): State<TestState>) -> Response {
            let call = state.calls.fetch_add(1, Ordering::SeqCst);
            let body = if call == 0 {
                r#"data: {"error":{"message":"overloaded","type":"server_error"}}

data: [DONE]
"#
            } else {
                r#"data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}

data: [DONE]
"#
            };
            Response::new(Body::from(body))
        }

        let state = TestState {
            calls: Arc::new(AtomicUsize::new(0)),
        };
        let app = Router::new()
            .route("/chat/completions", post(stream_response))
            .with_state(state.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let provider = OpenAiCompatibleProvider::new(ProviderConfig {
            provider_kind: "openai_compatible".to_owned(),
            base_url: Some(format!("http://{address}")),
            model: "test-model".to_owned(),
            api_key_env: None,
            allow_local_base_url: true,
        })
        .unwrap();

        let response = provider
            .complete_streaming(LlmRequest::new("draft_chapter", "写中文。").with_max_retries(1))
            .await
            .unwrap();

        assert_eq!(response.text, "ok");
        assert_eq!(response.retry_count, 1);
        assert_eq!(state.calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn parses_chat_completion_response_and_repairs_json_fence() {
        let response = parse_chat_completion_response(
            r#"{
                "choices": [{
                    "message": {
                        "content": "```json\n{\"scene_1\":\"clean\"}\n```"
                    },
                    "finish_reason": "stop"
                }],
                "usage": {
                    "prompt_tokens": 10,
                    "completion_tokens": 20,
                    "total_tokens": 30
                }
            }"#,
            123,
            1,
        )
        .unwrap();

        assert_eq!(response.text, r#"{"scene_1":"clean"}"#);
        assert_eq!(
            response.usage,
            LlmUsage {
                prompt_tokens: 10,
                completion_tokens: 20,
                total_tokens: 30,
            }
        );
        assert_eq!(response.finish_reason, "stop");
        assert_eq!(response.latency_ms, 123);
        assert_eq!(response.retry_count, 1);
        assert_eq!(response.status.as_str(), "ok");
    }

    #[test]
    fn retry_delays_increase_and_are_bounded() {
        // Delays include ±25% jitter, so we check approximate ranges
        let d0 = retry_delay_ms(0);
        assert!(
            (180..=320).contains(&d0),
            "attempt 0: {d0} not in [180, 320]"
        );
        let d1 = retry_delay_ms(1);
        assert!(
            (370..=630).contains(&d1),
            "attempt 1: {d1} not in [370, 630]"
        );
        let d2 = retry_delay_ms(2);
        assert!(
            (750..=1_250).contains(&d2),
            "attempt 2: {d2} not in [750, 1250]"
        );
        let d3 = retry_delay_ms(3);
        assert!(
            (1_500..=2_500).contains(&d3),
            "attempt 3: {d3} not in [1500, 2500]"
        );
        let d8 = retry_delay_ms(8);
        assert!(
            (1_500..=2_500).contains(&d8),
            "attempt 8: {d8} not in [1500, 2500]"
        );
    }

    #[test]
    fn sanitizes_provider_error_bodies() {
        let body = format!("failure token sk-secret_123 {}", "x".repeat(1_000));
        let sanitized = sanitize_provider_error_body(&body);

        assert!(sanitized.contains("sk-<redacted>"));
        assert!(!sanitized.contains("sk-secret_123"));
        assert_eq!(sanitized.chars().count(), 500);
    }
}
