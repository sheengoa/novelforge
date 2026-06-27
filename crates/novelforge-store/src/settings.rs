//! Provider configuration and routing storage.

use anyhow::Result;
use novelforge_core::api::{ProviderRouteRequest, ProviderSettingsRequest};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::novels::{ensure_local_user, LOCAL_USER_ID};

pub const DEFAULT_PROVIDER_ID: &str = "local-default-provider";

pub async fn save_provider_settings(
    pool: &SqlitePool,
    settings: &ProviderSettingsRequest,
) -> Result<()> {
    ensure_local_user(pool).await?;
    let now = OffsetDateTime::now_utc().unix_timestamp_nanos().to_string();

    sqlx::query(
        r#"
        INSERT INTO provider_configs (
            provider_id,
            owner_id,
            provider_kind,
            base_url,
            model,
            api_key_env,
            enabled,
            allow_local_base_url,
            created_at,
            updated_at
        )
        VALUES (?, ?, ?, ?, ?, ?, 1, ?, ?, ?)
        ON CONFLICT(provider_id) DO UPDATE SET
            provider_kind = excluded.provider_kind,
            base_url = excluded.base_url,
            model = excluded.model,
            api_key_env = excluded.api_key_env,
            enabled = excluded.enabled,
            allow_local_base_url = excluded.allow_local_base_url,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(DEFAULT_PROVIDER_ID)
    .bind(LOCAL_USER_ID)
    .bind(&settings.provider_kind)
    .bind(&settings.base_url)
    .bind(&settings.model)
    .bind(&settings.api_key_env)
    .bind(settings.allow_local_base_url)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn load_provider_settings(pool: &SqlitePool) -> Result<Option<ProviderSettingsRequest>> {
    let row = sqlx::query_as::<_, (String, Option<String>, String, Option<String>, bool)>(
        r#"
        SELECT provider_kind, base_url, model, api_key_env, allow_local_base_url
        FROM provider_configs
        WHERE provider_id = ?
        "#,
    )
    .bind(DEFAULT_PROVIDER_ID)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(
        |(provider_kind, base_url, model, api_key_env, allow_local_base_url)| {
            ProviderSettingsRequest {
                provider_kind,
                base_url,
                model,
                api_key_env,
                allow_local_base_url,
            }
        },
    ))
}

pub async fn save_provider_route(pool: &SqlitePool, route: &ProviderRouteRequest) -> Result<()> {
    ensure_local_user(pool).await?;
    let now = OffsetDateTime::now_utc().unix_timestamp_nanos().to_string();

    sqlx::query(
        r#"
        INSERT INTO provider_routes (
            route_id,
            owner_id,
            agent_kind,
            provider_id,
            model,
            created_at,
            updated_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(owner_id, agent_kind) DO UPDATE SET
            provider_id = excluded.provider_id,
            model = excluded.model,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(Uuid::now_v7().to_string())
    .bind(LOCAL_USER_ID)
    .bind(&route.agent_kind)
    .bind(&route.provider_id)
    .bind(&route.model)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn load_provider_route(
    pool: &SqlitePool,
    agent_kind: &str,
) -> Result<Option<ProviderRouteRequest>> {
    let row = sqlx::query_as::<_, (String, String, String)>(
        r#"
        SELECT agent_kind, provider_id, model
        FROM provider_routes
        WHERE owner_id = ? AND agent_kind = ?
        "#,
    )
    .bind(LOCAL_USER_ID)
    .bind(agent_kind)
    .fetch_optional(pool)
    .await?;

    Ok(
        row.map(|(agent_kind, provider_id, model)| ProviderRouteRequest {
            agent_kind,
            provider_id,
            model,
        }),
    )
}

pub async fn list_provider_routes(pool: &SqlitePool) -> Result<Vec<ProviderRouteRequest>> {
    let rows = sqlx::query_as::<_, (String, String, String)>(
        r#"
        SELECT agent_kind, provider_id, model
        FROM provider_routes
        WHERE owner_id = ?
        ORDER BY agent_kind
        "#,
    )
    .bind(LOCAL_USER_ID)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|(agent_kind, provider_id, model)| ProviderRouteRequest {
            agent_kind,
            provider_id,
            model,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn provider_settings_preserve_local_base_url_override() {
        let pool = crate::db::connect_memory().await.unwrap();
        let settings = ProviderSettingsRequest {
            provider_kind: "openai_compatible".to_owned(),
            base_url: Some("http://127.0.0.1:11434/v1".to_owned()),
            model: "local-model".to_owned(),
            api_key_env: None,
            allow_local_base_url: true,
        };

        save_provider_settings(&pool, &settings).await.unwrap();

        let loaded = load_provider_settings(&pool).await.unwrap().unwrap();
        assert!(loaded.allow_local_base_url);
    }

    #[tokio::test]
    async fn saves_and_loads_provider_routes_by_agent() {
        let pool = crate::db::connect_memory().await.unwrap();
        let settings = ProviderSettingsRequest {
            provider_kind: "openai_compatible".to_owned(),
            base_url: Some("https://api.example.com/v1".to_owned()),
            model: "writer-model".to_owned(),
            api_key_env: None,
            allow_local_base_url: false,
        };
        save_provider_settings(&pool, &settings).await.unwrap();

        save_provider_route(
            &pool,
            &ProviderRouteRequest {
                agent_kind: "writer".to_owned(),
                provider_id: DEFAULT_PROVIDER_ID.to_owned(),
                model: "writer-model".to_owned(),
            },
        )
        .await
        .unwrap();
        save_provider_route(
            &pool,
            &ProviderRouteRequest {
                agent_kind: "auditor".to_owned(),
                provider_id: DEFAULT_PROVIDER_ID.to_owned(),
                model: "auditor-model".to_owned(),
            },
        )
        .await
        .unwrap();

        let writer = load_provider_route(&pool, "writer").await.unwrap().unwrap();
        let auditor = load_provider_route(&pool, "auditor")
            .await
            .unwrap()
            .unwrap();

        assert_eq!(writer.model, "writer-model");
        assert_eq!(auditor.model, "auditor-model");
    }
}
