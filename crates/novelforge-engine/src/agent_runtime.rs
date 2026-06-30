use anyhow::Result;
use novelforge_core::ids::NovelId;
use novelforge_llm::provider::LlmRequest;
use serde::de::DeserializeOwned;
use sqlx::SqlitePool;

pub const LLM_TIMEOUT_MS_ENV: &str = "NOVELFORGE_LLM_TIMEOUT_MS";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentKind {
    Outliner,
    Writer,
    Auditor,
    Continuity,
    Polisher,
    Director,
    Reviewer, // 兼容旧 route/telemetry，迁移完成后再评估删除
}

impl AgentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Outliner => "outliner",
            Self::Writer => "writer",
            Self::Auditor => "auditor",
            Self::Continuity => "continuity",
            Self::Polisher => "polisher",
            Self::Director => "director",
            Self::Reviewer => "reviewer",
        }
    }

    /// 所有角色，注册表和路由用于穷举遍历。
    pub fn all() -> [AgentKind; 7] {
        [
            Self::Outliner,
            Self::Writer,
            Self::Auditor,
            Self::Continuity,
            Self::Polisher,
            Self::Director,
            Self::Reviewer,
        ]
    }
}

pub async fn build_agent_request(
    pool: &SqlitePool,
    agent_kind: AgentKind,
    operation: &str,
    prompt: &str,
) -> Result<LlmRequest> {
    let route = novelforge_store::settings::load_provider_route(pool, agent_kind.as_str()).await?;
    let request = LlmRequest::new(operation, prompt)
        .with_timeout_ms(configured_timeout_ms(30_000))
        .with_max_retries(2);

    Ok(match route {
        Some(route) if !route.model.trim().is_empty() => request.with_model(route.model),
        _ => request,
    })
}

pub fn configured_timeout_ms(default_timeout_ms: u64) -> u64 {
    std::env::var(LLM_TIMEOUT_MS_ENV)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| (1_000..=600_000).contains(value))
        .unwrap_or(default_timeout_ms)
}

pub struct AgentCallTelemetry<'a> {
    pub agent_kind: AgentKind,
    pub novel_id: Option<NovelId>,
    pub provider_kind: &'a str,
    pub model: &'a str,
    pub operation: &'a str,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub latency_ms: u64,
    pub retry_count: u64,
    pub status: &'a str,
    pub error_kind: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifiedProviderError {
    pub error_kind: &'static str,
    pub message: String,
}

pub fn parse_structured_provider_json<T: DeserializeOwned>(
    text: &str,
) -> std::result::Result<T, ClassifiedProviderError> {
    let value = serde_json::from_str::<serde_json::Value>(text).map_err(|error| {
        ClassifiedProviderError {
            error_kind: "provider_invalid_json",
            message: error.to_string(),
        }
    })?;

    serde_json::from_value(value).map_err(|error| ClassifiedProviderError {
        error_kind: "provider_schema_mismatch",
        message: error.to_string(),
    })
}

pub async fn record_agent_call(pool: &SqlitePool, call: AgentCallTelemetry<'_>) -> Result<()> {
    novelforge_store::telemetry::record_llm_call(
        pool,
        novelforge_store::telemetry::NewLlmCall {
            novel_id: call.novel_id,
            provider_kind: call.provider_kind.to_owned(),
            model: call.model.to_owned(),
            operation: format!("{}:{}", call.agent_kind.as_str(), call.operation),
            prompt_tokens: call.prompt_tokens,
            completion_tokens: call.completion_tokens,
            latency_ms: call.latency_ms,
            retry_count: call.retry_count,
            status: call.status.to_owned(),
            error_kind: call.error_kind.map(str::to_owned),
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::api::{ProviderRouteRequest, ProviderSettingsRequest};
    use serde::Deserialize;

    #[tokio::test]
    async fn writer_agent_uses_writer_route_model_override() {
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
                agent_kind: "writer".to_owned(),
                provider_id: novelforge_store::settings::DEFAULT_PROVIDER_ID.to_owned(),
                model: "writer-model".to_owned(),
            },
        )
        .await
        .unwrap();

        let request = build_agent_request(
            &pool,
            AgentKind::Writer,
            "draft_scenes",
            "Draft three scenes.",
        )
        .await
        .unwrap();

        assert_eq!(request.model_override.as_deref(), Some("writer-model"));
        assert_eq!(request.timeout_ms, Some(30_000));
        assert_eq!(request.max_retries, 2);
    }

    #[test]
    fn configured_timeout_ms_uses_env_override_and_ignores_invalid_values() {
        std::env::set_var("NOVELFORGE_LLM_TIMEOUT_MS", "180000");
        assert_eq!(configured_timeout_ms(30_000), 180_000);
        std::env::set_var("NOVELFORGE_LLM_TIMEOUT_MS", "0");
        assert_eq!(configured_timeout_ms(30_000), 30_000);
        std::env::set_var("NOVELFORGE_LLM_TIMEOUT_MS", "not-a-number");
        assert_eq!(configured_timeout_ms(30_000), 30_000);
        std::env::remove_var("NOVELFORGE_LLM_TIMEOUT_MS");
    }

    #[tokio::test]
    async fn agent_route_model_override_applies_to_writer_auditor_and_reviewer() {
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

        for (agent_kind, route_name, model) in [
            (AgentKind::Writer, "writer", "writer-model"),
            (AgentKind::Auditor, "auditor", "auditor-model"),
            (AgentKind::Reviewer, "reviewer", "reviewer-model"),
        ] {
            novelforge_store::settings::save_provider_route(
                &pool,
                &ProviderRouteRequest {
                    agent_kind: route_name.to_owned(),
                    provider_id: novelforge_store::settings::DEFAULT_PROVIDER_ID.to_owned(),
                    model: model.to_owned(),
                },
            )
            .await
            .unwrap();

            let request = build_agent_request(&pool, agent_kind, "agent_operation", "Run agent.")
                .await
                .unwrap();

            assert_eq!(request.model_override.as_deref(), Some(model));
            assert_eq!(request.timeout_ms, Some(30_000));
            assert_eq!(request.max_retries, 2);
        }
    }

    #[tokio::test]
    async fn records_provider_call_telemetry_for_agent_run() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        record_agent_call(
            &pool,
            AgentCallTelemetry {
                agent_kind: AgentKind::Writer,
                novel_id: None,
                provider_kind: "mock",
                model: "writer-model",
                operation: "draft_scenes",
                prompt_tokens: 10,
                completion_tokens: 20,
                latency_ms: 123,
                retry_count: 1,
                status: "ok",
                error_kind: None,
            },
        )
        .await
        .unwrap();

        let diagnostics = novelforge_store::telemetry::load_diagnostics(&pool)
            .await
            .unwrap();
        assert_eq!(diagnostics.total_llm_calls, 1);
        assert_eq!(diagnostics.total_tokens, 30);
        assert_eq!(diagnostics.average_latency_ms, 123);
    }

    #[test]
    fn agent_kind_as_str_is_stable_for_all_roles() {
        assert_eq!(AgentKind::Outliner.as_str(), "outliner");
        assert_eq!(AgentKind::Writer.as_str(), "writer");
        assert_eq!(AgentKind::Auditor.as_str(), "auditor");
        assert_eq!(AgentKind::Continuity.as_str(), "continuity");
        assert_eq!(AgentKind::Polisher.as_str(), "polisher");
        assert_eq!(AgentKind::Director.as_str(), "director");
        assert_eq!(AgentKind::Reviewer.as_str(), "reviewer");
        assert_eq!(AgentKind::all().len(), 7);
    }

    #[derive(Debug, Deserialize, PartialEq, Eq)]
    struct ProviderScenes {
        scene_1: String,
        scene_2: String,
    }

    #[test]
    fn parse_structured_provider_json_classifies_invalid_json() {
        let error = parse_structured_provider_json::<ProviderScenes>("not json").unwrap_err();

        assert_eq!(error.error_kind, "provider_invalid_json");
    }

    #[test]
    fn parse_structured_provider_json_classifies_schema_mismatch() {
        let error = parse_structured_provider_json::<ProviderScenes>(r#"{"scene_1":"only one"}"#)
            .unwrap_err();

        assert_eq!(error.error_kind, "provider_schema_mismatch");
    }

    #[test]
    fn parse_structured_provider_json_accepts_expected_shape() {
        let scenes = parse_structured_provider_json::<ProviderScenes>(
            r#"{"scene_1":"one","scene_2":"two"}"#,
        )
        .unwrap();

        assert_eq!(
            scenes,
            ProviderScenes {
                scene_1: "one".to_owned(),
                scene_2: "two".to_owned(),
            }
        );
    }
}
