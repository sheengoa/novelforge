use std::time::Instant;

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
    stream_utils::{bail_if_error_value, parse_json_lines, JsonLineDecoder, Utf8ChunkDecoder},
};

const DEFAULT_TIMEOUT_MS: u64 = 30_000;

#[derive(Debug, Clone, PartialEq)]
pub struct PreparedOllamaRequest {
    pub url: String,
    pub body: Value,
    pub timeout_ms: u64,
    pub max_retries: u8,
}

#[derive(Debug, Clone)]
pub struct OllamaChatProvider {
    config: ProviderConfig,
    client: reqwest::Client,
}

impl OllamaChatProvider {
    pub fn new(config: ProviderConfig) -> Result<Self> {
        let effective_config = ProviderConfig {
            base_url: Some(
                config
                    .base_url
                    .clone()
                    .unwrap_or_else(|| "http://127.0.0.1:11434".to_owned()),
            ),
            ..config.clone()
        };
        validate_provider_config(&effective_config)?;
        if config.provider_kind != "ollama_chat" {
            bail!("unsupported provider kind: {}", config.provider_kind);
        }

        Ok(Self {
            config,
            client: reqwest::Client::new(),
        })
    }

    pub fn prepare_stream_request(&self, request: &LlmRequest) -> Result<PreparedOllamaRequest> {
        let base_url = self
            .config
            .base_url
            .as_deref()
            .unwrap_or("http://127.0.0.1:11434")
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
            "stream": true,
            "options": {
                "temperature": 0.2,
                "num_predict": 12000,
            },
        });
        if request.operation == "draft_scenes" {
            body["format"] = json!("json");
        }

        Ok(PreparedOllamaRequest {
            url: format!("{base_url}/api/chat"),
            body,
            timeout_ms: request.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS),
            max_retries: request.max_retries,
        })
    }
}

#[async_trait::async_trait]
impl LlmProvider for OllamaChatProvider {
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

impl OllamaChatProvider {
    async fn stream_events(&self, request: LlmRequest) -> Result<(u8, Vec<LlmStreamEvent>)> {
        let prepared = self.prepare_stream_request(&request)?;
        let mut last_error = None;

        for attempt in 0..=prepared.max_retries {
            let result = timeout(Duration::from_millis(prepared.timeout_ms), async {
                let response = self
                    .client
                    .post(&prepared.url)
                    .json(&prepared.body)
                    .send()
                    .await?;
                let status = response.status();
                let body = read_stream_body(response).await?;
                Ok((status, body))
            })
            .await;

            match result {
                Ok(Ok((status, body))) if status.is_success() => {
                    match parse_ollama_chat_stream(&body) {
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
        let mut last_error = None;

        for attempt in 0..=prepared.max_retries {
            let result = timeout(Duration::from_millis(prepared.timeout_ms), async {
                let response = self
                    .client
                    .post(&prepared.url)
                    .json(&prepared.body)
                    .send()
                    .await?;
                let status = response.status();
                if !status.is_success() {
                    let body = response.text().await.unwrap_or_default();
                    return Err(anyhow::anyhow!(
                        "provider HTTP {status}: {}",
                        sanitize_provider_error_body(&body)
                    ));
                }
                stream_ollama_jsonl_body(response, sink).await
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

async fn stream_ollama_jsonl_body(
    response: reqwest::Response,
    sink: &mut dyn LlmStreamSink,
) -> Result<()> {
    let mut stream = response.bytes_stream();
    let mut utf8 = Utf8ChunkDecoder::default();
    let mut lines = JsonLineDecoder::default();
    let mut has_text = false;

    while let Some(chunk) = stream.next().await {
        if let Some(text) = utf8.push_bytes(&chunk?)? {
            for value in lines.push_str(&text)? {
                for stream_event in parse_ollama_value(&value)? {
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

pub fn parse_ollama_chat_stream(raw: &str) -> Result<Vec<LlmStreamEvent>> {
    let mut events = Vec::new();
    let mut has_text = false;

    for value in parse_json_lines(raw)? {
        for stream_event in parse_ollama_value(&value)? {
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

fn parse_ollama_value(value: &Value) -> Result<Vec<LlmStreamEvent>> {
    bail_if_error_value(value)?;
    let mut events = Vec::new();

    if let Some(text) = value.pointer("/message/content").and_then(Value::as_str) {
        if !text.is_empty() {
            events.push(LlmStreamEvent::TextDelta(text.to_owned()));
        }
    }

    if value.get("done").and_then(Value::as_bool) == Some(true) {
        let prompt_tokens = value
            .get("prompt_eval_count")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        let completion_tokens = value.get("eval_count").and_then(Value::as_u64).unwrap_or(0) as u32;
        if prompt_tokens > 0 || completion_tokens > 0 {
            events.push(LlmStreamEvent::Usage(LlmUsage {
                prompt_tokens,
                completion_tokens,
                total_tokens: prompt_tokens + completion_tokens,
            }));
        }
        events.push(LlmStreamEvent::Finished {
            finish_reason: value
                .get("done_reason")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_owned(),
        });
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
    fn prepare_ollama_chat_request_uses_api_chat_and_stream_true() {
        let provider = super::OllamaChatProvider::new(ProviderConfig {
            provider_kind: "ollama_chat".to_owned(),
            base_url: Some("http://127.0.0.1:11434".to_owned()),
            model: "qwen3:8b".to_owned(),
            api_key_env: None,
            allow_local_base_url: true,
        })
        .unwrap();

        let prepared = provider
            .prepare_stream_request(&LlmRequest::new("draft_chapter", "写一章。"))
            .unwrap();

        assert_eq!(prepared.url, "http://127.0.0.1:11434/api/chat");
        assert_eq!(prepared.body["model"], "qwen3:8b");
        assert_eq!(prepared.body["stream"], true);
        assert_eq!(prepared.body["options"]["num_predict"], 12000);
        assert_eq!(prepared.body["messages"][0]["content"], "写一章。");
    }

    #[test]
    fn rejects_default_local_ollama_url_without_local_override() {
        let error = super::OllamaChatProvider::new(ProviderConfig {
            provider_kind: "ollama_chat".to_owned(),
            base_url: None,
            model: "qwen3:8b".to_owned(),
            api_key_env: None,
            allow_local_base_url: false,
        })
        .unwrap_err();

        assert!(error
            .to_string()
            .contains("local provider URL is not allowed"));
    }

    #[test]
    fn prepare_ollama_chat_request_uses_json_format_for_scene_drafts() {
        let provider = super::OllamaChatProvider::new(ProviderConfig {
            provider_kind: "ollama_chat".to_owned(),
            base_url: Some("http://127.0.0.1:11434".to_owned()),
            model: "qwen3:8b".to_owned(),
            api_key_env: None,
            allow_local_base_url: true,
        })
        .unwrap();

        let prepared = provider
            .prepare_stream_request(&LlmRequest::new("draft_scenes", "Draft JSON."))
            .unwrap();

        assert_eq!(prepared.body["format"], "json");
    }

    #[test]
    fn parse_ollama_chat_stream_concatenates_json_lines() {
        let events = super::parse_ollama_chat_stream(
            r#"{"message":{"role":"assistant","content":"甲"},"done":false}
{"message":{"role":"assistant","content":"乙"},"done":false}
{"message":{"role":"assistant","content":""},"done":true,"done_reason":"stop"}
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
            finish_reason: "stop".to_owned(),
        }));
    }

    #[test]
    fn parse_ollama_chat_stream_maps_final_token_counts() {
        let events = super::parse_ollama_chat_stream(
            r#"{"message":{"content":"正文"},"done":false}
{"done":true,"done_reason":"stop","prompt_eval_count":26,"eval_count":282}
"#,
        )
        .unwrap();

        assert!(events.contains(&LlmStreamEvent::Usage(LlmUsage {
            prompt_tokens: 26,
            completion_tokens: 282,
            total_tokens: 308,
        })));
    }

    #[test]
    fn parse_ollama_chat_stream_errors_on_error_json() {
        let error = super::parse_ollama_chat_stream(r#"{"error":"model not found"}"#).unwrap_err();

        assert!(error.to_string().contains("model not found"));
    }
}
