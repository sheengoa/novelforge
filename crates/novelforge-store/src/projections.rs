use anyhow::Result;
use novelforge_core::{api::CurrentReadModel, ids::NovelId};
use sqlx::SqlitePool;
use time::OffsetDateTime;

pub async fn save_current_read_model(
    pool: &SqlitePool,
    novel_id: NovelId,
    model: &CurrentReadModel,
) -> Result<()> {
    let model_json = serde_json::to_string(model)?;
    let updated_at = OffsetDateTime::now_utc().unix_timestamp_nanos().to_string();

    sqlx::query(
        r#"
        INSERT INTO read_model_current (novel_id, model_json, updated_at)
        VALUES (?, ?, ?)
        ON CONFLICT(novel_id) DO UPDATE SET
            model_json = excluded.model_json,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(novel_id.0.to_string())
    .bind(model_json)
    .bind(updated_at)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn load_current_read_model(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Option<CurrentReadModel>> {
    let model_json: Option<String> =
        sqlx::query_scalar("SELECT model_json FROM read_model_current WHERE novel_id = ?")
            .bind(novel_id.0.to_string())
            .fetch_optional(pool)
            .await?;

    model_json
        .map(|json| serde_json::from_str(&json).map_err(Into::into))
        .transpose()
}

pub async fn record_projection_status(
    pool: &SqlitePool,
    projection_name: &str,
    novel_id: NovelId,
    last_event_id: Option<&str>,
) -> Result<()> {
    let updated_at = OffsetDateTime::now_utc().unix_timestamp_nanos().to_string();

    sqlx::query(
        r#"
        INSERT INTO projection_status (projection_name, novel_id, last_event_id, updated_at)
        VALUES (?, ?, ?, ?)
        ON CONFLICT(projection_name, novel_id) DO UPDATE SET
            last_event_id = excluded.last_event_id,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(projection_name)
    .bind(novel_id.0.to_string())
    .bind(last_event_id)
    .bind(updated_at)
    .execute(pool)
    .await?;

    Ok(())
}

/// 读取小说事件流中最新一条事件的 ID（按写入序号倒序取一行，避免为取
/// last_event_id 而全量加载事件流）。
pub async fn latest_event_id(pool: &SqlitePool, novel_id: NovelId) -> Result<Option<String>> {
    let latest_event_id: Option<String> = sqlx::query_scalar(
        r#"
        SELECT event_id
        FROM event_store
        WHERE novel_id = ?
        ORDER BY sequence DESC
        LIMIT 1
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_optional(pool)
    .await?;

    Ok(latest_event_id)
}

pub async fn projection_is_current(
    pool: &SqlitePool,
    projection_name: &str,
    novel_id: NovelId,
) -> Result<bool> {
    let projection_last_event_id: Option<String> = sqlx::query_scalar(
        "SELECT last_event_id FROM projection_status WHERE projection_name = ? AND novel_id = ?",
    )
    .bind(projection_name)
    .bind(novel_id.0.to_string())
    .fetch_optional(pool)
    .await?;

    let latest_event_id = latest_event_id(pool, novel_id).await?;

    Ok(projection_last_event_id.is_some() && projection_last_event_id == latest_event_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::{
        events::{Actor, DomainEventType, EventEnvelope},
        ids::{AggregateId, CorrelationId, EventId},
    };
    use serde_json::json;
    use time::OffsetDateTime;

    fn envelope(novel_id: NovelId, aggregate_version: u64, idempotency_key: &str) -> EventEnvelope {
        EventEnvelope {
            event_id: EventId::new(),
            novel_id,
            aggregate_id: AggregateId(novel_id.0),
            aggregate_version,
            event_type: DomainEventType::NovelCreated,
            payload_schema_version: 1,
            payload_json: json!({ "title": "事件流" }),
            actor: Actor::System,
            causation_id: None,
            correlation_id: CorrelationId(novel_id.0),
            idempotency_key: idempotency_key.to_owned(),
            created_at: OffsetDateTime::now_utc(),
        }
    }

    #[tokio::test]
    async fn latest_event_id_returns_none_for_empty_stream() {
        let pool = crate::db::connect_memory().await.unwrap();
        assert_eq!(latest_event_id(&pool, NovelId::new()).await.unwrap(), None);
    }

    #[tokio::test]
    async fn latest_event_id_returns_most_recently_appended_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let store = crate::EventStore::new(pool.clone());
        let first = envelope(novel_id, 1, "event-1");
        let second = envelope(novel_id, 2, "event-2");
        store.append(&first, 0).await.unwrap();
        store.append(&second, 1).await.unwrap();

        assert_eq!(
            latest_event_id(&pool, novel_id).await.unwrap(),
            Some(second.event_id.0.to_string())
        );
    }
}
