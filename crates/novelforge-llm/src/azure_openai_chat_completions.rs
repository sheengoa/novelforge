use std::{env, time::Instant};

use anyhow::{bail, Context, Result};
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio::time::{timeout, Duration};

use crate::{
    config::{validate_provider_config, ProviderConfig},
    openai_compatible::{
        parse_chat_completion_stream_events, repair_structured_json, retry_delay_ms,
        sanitize_provider_error_body, stream_openai_sse_body,
    },
    provider::{
        LlmProvider, LlmRequest, LlmResponse, LlmStreamAccumulator, LlmStreamEvent, LlmStreamSink,
    },
};

const DEFAULT_TIMEOUT_MS: u64 = 30_000;
const DEFAULT_API_VERSION: &str = "2024-06-01";

#[derive(Debug, Clone, PartialEq)]
pub struct PreparedAzureOpenAiRequest {
    pub url: String,
    pub body: Value,
    pub timeout_ms: u64,
    pub max_retries: u8,
}

#[derive(Debug, Clone)]
pub struct AzureOpenAiChatCompletionsProvider {
    config: ProviderConfig,
    client: reqwest::Client,
}

impl AzureOpenAiChatCompletionsProvider {
    pub fn new(config: ProviderConfig) -> Result<Self> {
        validate_provider_config(&config)?;
        if config.provider_kind != "azure_openai_chat_completions" {
            bail!("unsupported provider kind: {}", config.provider_kind);
        }

        Ok(Self {
            config,
            client: reqwest::Client::new(),
        })
    }

    pub fn prepare_stream_request(
        &self,
        request: &LlmRequest,
    ) -> Result<PreparedAzureOpenAiRequest> {
        let base_url = self
            .config
            .base_url
            .as_deref()
            .context("azure provider requires base_url")?
            .trim()
            .trim_end_matches('/');
        let deployment = request
            .model_override
            .as_deref()
            .unwrap_or(self.config.model.as_str());

        let mut body = json!({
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

        Ok(PreparedAzureOpenAiRequest {
            url: format!(
                "{base_url}/openai/deployments/{deployment}/chat/completions?api-version={DEFAULT_API_VERSION}"
            ),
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
impl LlmProvider for AzureOpenAiChatCompletionsProvider {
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

impl AzureOpenAiChatCompletionsProvider {
    async fn stream_events(&self, request: LlmRequest) -> Result<(u8, Vec<LlmStreamEvent>)> {
        let prepared = self.prepare_stream_request(&request)?;
        let api_key = self.api_key()?;
        let mut last_error = None;

        for attempt in 0..=prepared.max_retries {
            let mut builder = self.client.post(&prepared.url).json(&prepared.body);
            if let Some(api_key) = api_key.as_deref() {
                builder = builder.header("api-key", api_key);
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
                    match parse_azure_openai_stream(&body) {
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
            let mut builder = self.client.post(&prepared.url).json(&prepared.body);
            if let Some(api_key) = api_key.as_deref() {
                builder = builder.header("api-key", api_key);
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
                stream_openai_sse_body(response, sink).await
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

pub fn parse_azure_openai_stream(raw: &str) -> Result<Vec<LlmStreamEvent>> {
    parse_chat_completion_stream_events(raw)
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
        provider::{LlmRequest, LlmStreamEvent},
    };

    #[test]
    fn prepare_azure_classic_stream_request_builds_deployment_url_with_api_version() {
        let provider = super::AzureOpenAiChatCompletionsProvider::new(ProviderConfig {
            provider_kind: "azure_openai_chat_completions".to_owned(),
            base_url: Some("https://example-resource.openai.azure.com".to_owned()),
            model: "writer-deployment".to_owned(),
            api_key_env: Some("NOVELFORGE_TEST_KEY".to_owned()),
            allow_local_base_url: false,
        })
        .unwrap();

        let prepared = provider
            .prepare_stream_request(&LlmRequest::new("draft_chapter", "写一章。"))
            .unwrap();

        assert_eq!(
            prepared.url,
            "https://example-resource.openai.azure.com/openai/deployments/writer-deployment/chat/completions?api-version=2024-06-01"
        );
        assert_eq!(prepared.body["stream"], true);
        assert_eq!(prepared.body["max_tokens"], 12000);
        assert!(prepared.body.get("model").is_none());
    }

    #[test]
    fn parse_azure_stream_reuses_openai_delta_usage_finish() {
        let events = super::parse_azure_openai_stream(
            r#"data: {"choices":[{"delta":{"content":"甲"},"finish_reason":null}]}

data: {"choices":[{"delta":{"content":"乙"},"finish_reason":"content_filter"}]}

data: {"choices":[],"usage":{"prompt_tokens":3,"completion_tokens":4,"total_tokens":7}}

data: [DONE]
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
            finish_reason: "content_filter".to_owned(),
        }));
    }
}
