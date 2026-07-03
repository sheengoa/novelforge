use anyhow::Result;
use novelforge_core::events::{Actor, DomainEventType, EventEnvelope};
use novelforge_core::ids::{AggregateId, CorrelationId, EventId, NovelId};
use sqlx::{Row, SqlitePool};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesStateRow {
    pub novel_id: NovelId,
    pub state_json: String,
    pub updated_at: String,
}

pub async fn upsert_series_state(pool: &SqlitePool, row: &SeriesStateRow) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO series_state (novel_id, state_json, updated_at)
        VALUES (?, ?, ?)
        ON CONFLICT(novel_id) DO UPDATE SET
            state_json = excluded.state_json,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(row.novel_id.0.to_string())
    .bind(&row.state_json)
    .bind(&row.updated_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn upsert_series_state_with_event(pool: &SqlitePool, row: &SeriesStateRow) -> Result<()> {
    upsert_series_state(pool, row).await?;

    let event_store = crate::EventStore::new(pool.clone());
    let expected_version = event_store
        .aggregate_version(AggregateId(row.novel_id.0))
        .await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id: row.novel_id,
        aggregate_id: AggregateId(row.novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::SeriesStateUpserted,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "novel_id": row.novel_id,
            "state": serde_json::from_str::<serde_json::Value>(&row.state_json)?,
            "updated_at": row.updated_at,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "series-state:{}:{}:event-v{}",
            row.novel_id.0, row.updated_at, next_version
        ),
        created_at: time::OffsetDateTime::now_utc(),
    };
    event_store.append(&event, expected_version).await
}

pub async fn load_series_state(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Option<SeriesStateRow>> {
    let row = sqlx::query(
        r#"
        SELECT novel_id, state_json, updated_at
        FROM series_state
        WHERE novel_id = ?
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_optional(pool)
    .await?;
    row.map(row_to_series_state).transpose()
}

fn row_to_series_state(row: sqlx::sqlite::SqliteRow) -> Result<SeriesStateRow> {
    Ok(SeriesStateRow {
        novel_id: NovelId(uuid::Uuid::parse_str(
            &row.try_get::<String, _>("novel_id")?,
        )?),
        state_json: row.try_get("state_json")?,
        updated_at: row.try_get("updated_at")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn series_state_eventized_upsert_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let row = SeriesStateRow {
            novel_id: NovelId::new(),
            state_json: r#"{"current_chapter":2,"mode":"closed_loop"}"#.to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };

        upsert_series_state_with_event(&pool, &row).await.unwrap();

        let events = crate::EventStore::new(pool.clone())
            .load_all(row.novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::SeriesStateUpserted
            })
            .expect("series state upsert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["novel_id"], row.novel_id.0.to_string());
        assert_eq!(event.payload_json["state"]["mode"], "closed_loop");
        assert_eq!(event.payload_json["updated_at"], row.updated_at);
        assert_eq!(
            load_series_state(&pool, row.novel_id).await.unwrap(),
            Some(row)
        );
    }
}
