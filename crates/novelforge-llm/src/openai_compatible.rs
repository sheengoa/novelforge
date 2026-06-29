use std::{env, time::Instant};

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::time::{timeout, Duration};

use crate::{
    config::{validate_provider_config, ProviderConfig},
    provider::{LlmCallStatus, LlmProvider, LlmRequest, LlmResponse, LlmUsage},
};

const DEFAULT_TIMEOUT_MS: u64 = 30_000;
const PROVIDER_ERROR_BODY_MAX_CHARS: usize = 500;
const RETRY_BASE_DELAY_MS: u64 = 250;
const RETRY_MAX_DELAY_MS: u64 = 2_000;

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
impl LlmProvider for OpenAiCompatibleProvider {
    async fn complete(&self, request: LlmRequest) -> Result<LlmResponse> {
        let prepared = self.prepare_request(&request)?;
        let api_key = self.api_key()?;
        let started = Instant::now();
        let mut last_error = None;

        for attempt in 0..=prepared.max_retries {
            let mut builder = self.client.post(&prepared.url).json(&prepared.body);
            if let Some(api_key) = api_key.as_deref() {
                builder = builder.bearer_auth(api_key);
            }

            let result = timeout(Duration::from_millis(prepared.timeout_ms), builder.send()).await;
            match result {
                Ok(Ok(response)) if response.status().is_success() => {
                    let body = response.text().await?;
                    return parse_chat_completion_response(
                        &body,
                        started.elapsed().as_millis() as u64,
                        attempt,
                    );
                }
                Ok(Ok(response)) => {
                    let status = response.status();
                    let body = response.text().await.unwrap_or_default();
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
                    last_error = Some(error.into());
                }
                Err(_) => {
                    last_error = Some(anyhow!("provider request timed out"));
                }
            }

            if attempt < prepared.max_retries {
                tokio::time::sleep(Duration::from_millis(retry_delay_ms(attempt))).await;
            }
        }

        Err(last_error.unwrap_or_else(|| anyhow!("provider request failed")))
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
