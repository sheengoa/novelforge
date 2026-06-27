use anyhow::Result;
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
}
