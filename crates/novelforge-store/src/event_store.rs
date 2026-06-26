use anyhow::{anyhow, Result};
use novelforge_core::{
    events::{Actor, DomainEventType, EventEnvelope},
    ids::{AggregateId, CorrelationId, EventId, NovelId},
};
use sqlx::{sqlite::SqliteRow, Row, SqlitePool};
use uuid::Uuid;

#[derive(Clone)]
pub struct EventStore {
    pool: SqlitePool,
}

impl EventStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn append(&self, envelope: &EventEnvelope, expected_version: u64) -> Result<()> {
        let mut tx = self.pool.begin().await?;

        if idempotency_key_exists(&mut tx, envelope).await? {
            tx.commit().await?;
            return Ok(());
        }

        let current_version: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(aggregate_version), 0) FROM event_store WHERE aggregate_id = ?",
        )
        .bind(envelope.aggregate_id.0.to_string())
        .fetch_one(&mut *tx)
        .await?;

        if current_version as u64 != expected_version {
            tx.rollback().await?;
            return Err(anyhow!(
                "expected aggregate version {}, found {}",
                expected_version,
                current_version
            ));
        }

        let event_type = event_type_to_string(&envelope.event_type)?;
        let actor_json = serde_json::to_string(&envelope.actor)?;
        let payload_json = serde_json::to_string(&envelope.payload_json)?;
        let created_at = envelope.created_at.unix_timestamp_nanos().to_string();

        let insert_result = sqlx::query(
            r#"
            INSERT INTO event_store (
                event_id,
                novel_id,
                aggregate_id,
                aggregate_version,
                event_type,
                payload_schema_version,
                payload_json,
                actor_json,
                causation_id,
                correlation_id,
                idempotency_key,
                created_at
            )
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(envelope.event_id.0.to_string())
        .bind(envelope.novel_id.0.to_string())
        .bind(envelope.aggregate_id.0.to_string())
        .bind(envelope.aggregate_version as i64)
        .bind(event_type)
        .bind(envelope.payload_schema_version as i64)
        .bind(payload_json)
        .bind(actor_json)
        .bind(envelope.causation_id.map(|id| id.0.to_string()))
        .bind(envelope.correlation_id.0.to_string())
        .bind(envelope.idempotency_key.as_deref())
        .bind(created_at)
        .execute(&mut *tx)
        .await;

        match insert_result {
            Ok(_) => {
                tx.commit().await?;
                Ok(())
            }
            Err(error) => {
                if is_unique_violation(&error) && idempotency_key_exists(&mut tx, envelope).await? {
                    tx.commit().await?;
                    Ok(())
                } else {
                    tx.rollback().await?;
                    Err(error.into())
                }
            }
        }
    }

    pub async fn load_all(&self, novel_id: NovelId) -> Result<Vec<EventEnvelope>> {
        let rows = sqlx::query(
            r#"
            SELECT
                event_id,
                novel_id,
                aggregate_id,
                aggregate_version,
                event_type,
                payload_schema_version,
                payload_json,
                actor_json,
                causation_id,
                correlation_id,
                idempotency_key,
                created_at
            FROM event_store
            WHERE novel_id = ?
            ORDER BY rowid ASC
            "#,
        )
        .bind(novel_id.0.to_string())
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter().map(row_to_envelope).collect()
    }
}

async fn idempotency_key_exists(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    envelope: &EventEnvelope,
) -> Result<bool> {
    let Some(idempotency_key) = envelope.idempotency_key.as_deref() else {
        return Ok(false);
    };

    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM event_store WHERE novel_id = ? AND idempotency_key = ?",
    )
    .bind(envelope.novel_id.0.to_string())
    .bind(idempotency_key)
    .fetch_one(&mut **tx)
    .await?;

    Ok(count > 0)
}

fn row_to_envelope(row: SqliteRow) -> Result<EventEnvelope> {
    let event_type: String = row.try_get("event_type")?;
    let actor_json: String = row.try_get("actor_json")?;
    let payload_json: String = row.try_get("payload_json")?;
    let causation_id: Option<String> = row.try_get("causation_id")?;
    let created_at: String = row.try_get("created_at")?;

    Ok(EventEnvelope {
        event_id: EventId(parse_uuid(row.try_get::<String, _>("event_id")?)?),
        novel_id: NovelId(parse_uuid(row.try_get::<String, _>("novel_id")?)?),
        aggregate_id: AggregateId(parse_uuid(row.try_get::<String, _>("aggregate_id")?)?),
        aggregate_version: row.try_get::<i64, _>("aggregate_version")? as u64,
        event_type: event_type_from_string(&event_type)?,
        payload_schema_version: row.try_get::<i64, _>("payload_schema_version")? as u16,
        payload_json: serde_json::from_str(&payload_json)?,
        actor: serde_json::from_str::<Actor>(&actor_json)?,
        causation_id: causation_id.map(parse_uuid).transpose()?.map(EventId),
        correlation_id: CorrelationId(parse_uuid(row.try_get::<String, _>("correlation_id")?)?),
        idempotency_key: row.try_get("idempotency_key")?,
        created_at: time::OffsetDateTime::from_unix_timestamp_nanos(created_at.parse()?)?,
    })
}

fn parse_uuid(value: String) -> Result<Uuid> {
    Ok(Uuid::parse_str(&value)?)
}

fn event_type_to_string(event_type: &DomainEventType) -> Result<String> {
    let value = serde_json::to_value(event_type)?;
    value
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| anyhow!("domain event type did not serialize to a string"))
}

fn event_type_from_string(value: &str) -> Result<DomainEventType> {
    Ok(serde_json::from_value(serde_json::Value::String(
        value.to_string(),
    ))?)
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    let sqlx::Error::Database(database_error) = error else {
        return false;
    };

    database_error
        .code()
        .is_some_and(|code| code == "2067" || code == "1555")
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::{
        events::{Actor, DomainEventType},
        ids::{AggregateId, CorrelationId, EventId, NovelId},
    };
    use serde_json::json;
    use time::OffsetDateTime;

    fn envelope(
        novel_id: NovelId,
        aggregate_id: AggregateId,
        aggregate_version: u64,
        idempotency_key: Option<&str>,
    ) -> EventEnvelope {
        EventEnvelope {
            event_id: EventId::new(),
            novel_id,
            aggregate_id,
            aggregate_version,
            event_type: DomainEventType::NovelCreated,
            payload_schema_version: 1,
            payload_json: json!({ "title": "A Test Novel" }),
            actor: Actor::Agent("planner".to_string()),
            causation_id: Some(EventId::new()),
            correlation_id: CorrelationId::new(),
            idempotency_key: idempotency_key.map(str::to_string),
            created_at: OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap(),
        }
    }

    #[tokio::test]
    async fn duplicate_idempotency_key_is_ignored() {
        let pool = crate::db::connect_memory().await.unwrap();
        let store = EventStore::new(pool);
        let novel_id = NovelId::new();
        let aggregate_id = AggregateId::new();
        let event = envelope(novel_id, aggregate_id, 1, Some("create-novel"));
        let duplicate = EventEnvelope {
            event_id: EventId::new(),
            ..event.clone()
        };

        store.append(&event, 0).await.unwrap();
        store.append(&duplicate, 1).await.unwrap();

        let events = store.load_all(novel_id).await.unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_id, event.event_id);
    }

    #[tokio::test]
    async fn wrong_expected_version_errors() {
        let pool = crate::db::connect_memory().await.unwrap();
        let store = EventStore::new(pool);
        let novel_id = NovelId::new();
        let aggregate_id = AggregateId::new();
        let event = envelope(novel_id, aggregate_id, 1, Some("create-novel"));

        store.append(&event, 1).await.unwrap_err();
    }

    #[tokio::test]
    async fn load_all_round_trips_full_envelope() {
        let pool = crate::db::connect_memory().await.unwrap();
        let store = EventStore::new(pool);
        let novel_id = NovelId::new();
        let aggregate_id = AggregateId::new();
        let event = envelope(novel_id, aggregate_id, 1, Some("create-novel"));

        store.append(&event, 0).await.unwrap();

        let events = store.load_all(novel_id).await.unwrap();
        let saved = events.first().unwrap();
        assert_eq!(saved.event_type, DomainEventType::NovelCreated);
        assert!(matches!(saved.actor, Actor::Agent(ref name) if name == "planner"));
        assert_eq!(saved.aggregate_version, 1);
        assert_eq!(saved.payload_json, json!({ "title": "A Test Novel" }));
        assert_eq!(saved.idempotency_key.as_deref(), Some("create-novel"));
    }
}
