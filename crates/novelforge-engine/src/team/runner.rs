//! AgentRunner：构建 `LlmRequest`、调用 provider、解析 JSON、记录 telemetry。
//!
//! 合并 registry definition 与用户 `provider_routes`。第一阶段不要求 provider
//! 知道 tier：没有 route override 时不设置 `model_override`，沿用 provider 默认模型。

use anyhow::Result;
use novelforge_core::ids::NovelId;
use novelforge_llm::provider::{LlmProvider, LlmRequest, LlmResponse};
use serde::de::DeserializeOwned;
use sqlx::SqlitePool;

use crate::agent_runtime::{
    parse_structured_provider_json, record_agent_call, AgentCallTelemetry, AgentKind,
    ClassifiedProviderError,
};
use crate::team::registry::AgentRegistry;

/// 单次 Agent 调用结果。
pub struct AgentRunOutput<T> {
    pub parsed: T,
    pub response: LlmResponse,
}

/// AgentRunner 持有 registry 与可选的数据库连接（用于 route 与 telemetry）。
pub struct AgentRunner<'a> {
    registry: AgentRegistry,
    pool: Option<&'a SqlitePool>,
    novel_id: Option<NovelId>,
}

impl<'a> AgentRunner<'a> {
    pub fn new(pool: Option<&'a SqlitePool>, novel_id: Option<NovelId>) -> Self {
        Self {
            registry: AgentRegistry::default(),
            pool,
            novel_id,
        }
    }

    /// 用 registry 默认 timeout/retry 构建请求，并在有 pool + route override 时
    /// 设置 `model_override`。
    pub async fn build_request(
        &self,
        agent_kind: AgentKind,
        operation: &str,
        prompt: &str,
    ) -> Result<LlmRequest> {
        let definition = self.registry.definition(agent_kind);
        let (timeout_ms, max_retries) = definition
            .map(|def| (def.timeout_ms, def.max_retries))
            .unwrap_or((30_000, 2));

        let mut request = LlmRequest::new(operation, prompt)
            .with_timeout_ms(timeout_ms)
            .with_max_retries(max_retries);

        if let Some(pool) = self.pool {
            let route =
                novelforge_store::settings::load_provider_route(pool, agent_kind.as_str()).await?;
            if let Some(route) = route {
                if !route.model.trim().is_empty() {
                    request = request.with_model(route.model);
                }
            }
        }

        Ok(request)
    }

    /// 调用 provider 并解析为结构化输出，同时记录 telemetry。
    pub async fn run<T: DeserializeOwned>(
        &self,
        provider: &dyn LlmProvider,
        agent_kind: AgentKind,
        operation: &str,
        prompt: &str,
        provider_kind: &str,
    ) -> Result<std::result::Result<AgentRunOutput<T>, ClassifiedProviderError>> {
        let request = self.build_request(agent_kind, operation, prompt).await?;
        let model = request
            .model_override
            .clone()
            .unwrap_or_else(|| "provider-default".to_owned());

        let response = provider.complete(request).await?;

        let parse_result = parse_structured_provider_json::<T>(&response.text);
        let (status, error_kind) = match &parse_result {
            Ok(_) => ("ok", None),
            Err(error) => ("error", Some(error.error_kind)),
        };

        if let Some(pool) = self.pool {
            record_agent_call(
                pool,
                AgentCallTelemetry {
                    agent_kind,
                    novel_id: self.novel_id,
                    provider_kind,
                    model: &model,
                    operation,
                    prompt_tokens: response.usage.prompt_tokens as u64,
                    completion_tokens: response.usage.completion_tokens as u64,
                    latency_ms: response.latency_ms,
                    retry_count: response.retry_count as u64,
                    status,
                    error_kind,
                },
            )
            .await?;
        }

        Ok(parse_result.map(|parsed| AgentRunOutput { parsed, response }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::api::{ProviderRouteRequest, ProviderSettingsRequest};
    use novelforge_llm::provider::{LlmCallStatus, LlmUsage};
    use serde::Deserialize;

    struct CannedProvider {
        text: String,
    }

    #[async_trait::async_trait]
    impl LlmProvider for CannedProvider {
        async fn complete(&self, _request: LlmRequest) -> anyhow::Result<LlmResponse> {
            Ok(LlmResponse {
                text: self.text.clone(),
                usage: LlmUsage {
                    prompt_tokens: 5,
                    completion_tokens: 7,
                    total_tokens: 12,
                },
                finish_reason: "stop".to_owned(),
                latency_ms: 11,
                retry_count: 0,
                status: LlmCallStatus::Ok,
                provider_error_kind: None,
            })
        }
    }

    #[derive(Debug, Deserialize, PartialEq, Eq)]
    struct Payload {
        value: String,
    }

    #[tokio::test]
    async fn build_request_uses_registry_defaults_without_route() {
        let runner = AgentRunner::new(None, None);
        let request = runner
            .build_request(AgentKind::Director, "adjudicate", "判定")
            .await
            .unwrap();
        assert_eq!(request.timeout_ms, Some(30_000));
        assert_eq!(request.max_retries, 2);
        assert_eq!(request.model_override, None);
    }

    #[tokio::test]
    async fn build_request_applies_route_override_for_new_role() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        novelforge_store::settings::save_provider_settings(
            &pool,
            &ProviderSettingsRequest {
                provider_kind: "mock".to_owned(),
                base_url: None,
                model: "default-model".to_owned(),
                api_key_env: None,
                allow_local_base_url: false,
            },
        )
        .await
        .unwrap();
        novelforge_store::settings::save_provider_route(
            &pool,
            &ProviderRouteRequest {
                agent_kind: "director".to_owned(),
                provider_id: novelforge_store::settings::DEFAULT_PROVIDER_ID.to_owned(),
                model: "director-model".to_owned(),
            },
        )
        .await
        .unwrap();

        let runner = AgentRunner::new(Some(&pool), None);
        let request = runner
            .build_request(AgentKind::Director, "adjudicate", "判定")
            .await
            .unwrap();
        assert_eq!(request.model_override.as_deref(), Some("director-model"));
    }

    #[tokio::test]
    async fn run_parses_structured_output_and_records_telemetry() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let runner = AgentRunner::new(Some(&pool), None);
        let provider = CannedProvider {
            text: r#"{"value":"ok"}"#.to_owned(),
        };
        let output = runner
            .run::<Payload>(&provider, AgentKind::Auditor, "audit", "prompt", "mock")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(output.parsed.value, "ok");

        let diagnostics = novelforge_store::telemetry::load_diagnostics(&pool)
            .await
            .unwrap();
        assert_eq!(diagnostics.total_llm_calls, 1);
    }

    #[tokio::test]
    async fn run_classifies_invalid_json_without_panicking() {
        let runner = AgentRunner::new(None, None);
        let provider = CannedProvider {
            text: "not json".to_owned(),
        };
        let result = runner
            .run::<Payload>(&provider, AgentKind::Auditor, "audit", "prompt", "mock")
            .await
            .unwrap();
        match result {
            Ok(_) => panic!("expected invalid json to be classified as error"),
            Err(error) => assert_eq!(error.error_kind, "provider_invalid_json"),
        }
    }
}
