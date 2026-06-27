use anyhow::Result;
use novelforge_core::ids::NovelId;
use novelforge_llm::provider::LlmRequest;
use sqlx::SqlitePool;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentKind {
    Writer,
    Auditor,
    Reviewer,
}

impl AgentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Writer => "writer",
            Self::Auditor => "auditor",
            Self::Reviewer => "reviewer",
        }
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
        .with_timeout_ms(30_000)
        .with_max_retries(2);

    Ok(match route {
        Some(route) if !route.model.trim().is_empty() => request.with_model(route.model),
        _ => request,
    })
}

pub async fn record_agent_call(
    pool: &SqlitePool,
    agent_kind: AgentKind,
    novel_id: Option<NovelId>,
    provider_kind: &str,
    model: &str,
    operation: &str,
    prompt_tokens: u64,
    completion_tokens: u64,
    latency_ms: u64,
    retry_count: u64,
    status: &str,
    error_kind: Option<&str>,
) -> Result<()> {
    novelforge_store::telemetry::record_llm_call(
        pool,
        novelforge_store::telemetry::NewLlmCall {
            novel_id,
            provider_kind: provider_kind.to_owned(),
            model: model.to_owned(),
            operation: format!("{}:{operation}", agent_kind.as_str()),
            prompt_tokens,
            completion_tokens,
            latency_ms,
            retry_count,
            status: status.to_owned(),
            error_kind: error_kind.map(str::to_owned),
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::api::{ProviderRouteRequest, ProviderSettingsRequest};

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

    #[tokio::test]
    async fn records_provider_call_telemetry_for_agent_run() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        record_agent_call(
            &pool,
            AgentKind::Writer,
            None,
            "mock",
            "writer-model",
            "draft_scenes",
            10,
            20,
            123,
            1,
            "ok",
            None,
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
}
