use anyhow::{anyhow, Result};
use novelforge_core::{
    events::{Actor, DomainEventType, EventEnvelope},
    ids::{AggregateId, CorrelationId, EventId, NovelId},
};
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection, SqlitePool};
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
        // Single-writer assumption: this store uses one SQLite connection; DB uniqueness
        // constraints are still the backstop for duplicate aggregate/idempotency writes.
        let mut tx = self.pool.begin().await?;
        match Self::append_in_tx(&mut tx, envelope, expected_version).await {
            Ok(()) => tx.commit().await?,
            Err(error) => {
                if let Err(rollback_error) = tx.rollback().await {
                    tracing::warn!(error = %rollback_error, "event append rollback failed");
                }
                return Err(error);
            }
        }
        Ok(())
    }

    /// 在调用方持有的事务所在连接上追加领域事件（传入 `&mut *tx`）。
    ///
    /// 校验逻辑与 [`EventStore::append`] 完全一致：幂等键查重、聚合版本
    /// 连续性、唯一约束兜底；区别在于不在内部开启/提交事务。这样业务行
    /// 写入与事件追加可以共享同一个 SQLite 事务——事件追加失败时业务行
    /// 写入一并回滚，消除"业务行已写、事件缺失"的不一致窗口（ARCH-04）。
    pub async fn append_in_tx(
        conn: &mut SqliteConnection,
        envelope: &EventEnvelope,
        expected_version: u64,
    ) -> Result<()> {
        if envelope.idempotency_key.trim().is_empty() {
            return Err(anyhow!("idempotency key is required"));
        }

        if let Some(stored) = load_by_idempotency_key(conn, envelope).await? {
            if envelopes_match(&stored, envelope) {
                return Ok(());
            }

            return Err(anyhow!(
                "idempotency key already used for a different event"
            ));
        }

        let current_version: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(aggregate_version), 0) FROM event_store WHERE aggregate_id = ?",
        )
        .bind(envelope.aggregate_id.0.to_string())
        .fetch_one(&mut *conn)
        .await?;

        if current_version as u64 != expected_version {
            return Err(anyhow!(
                "expected aggregate version {}, found {}",
                expected_version,
                current_version
            ));
        }

        let next_version = expected_version
            .checked_add(1)
            .ok_or_else(|| anyhow!("expected aggregate version overflow"))?;
        if envelope.aggregate_version != next_version {
            return Err(anyhow!(
                "event aggregate version {} must be next version {}",
                envelope.aggregate_version,
                next_version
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
        .bind(envelope.idempotency_key.as_str())
        .bind(created_at)
        .execute(&mut *conn)
        .await;

        match insert_result {
            Ok(_) => Ok(()),
            Err(error) => {
                if is_unique_violation(&error)
                    && load_by_idempotency_key(conn, envelope)
                        .await?
                        .is_some_and(|stored| envelopes_match(&stored, envelope))
                {
                    Ok(())
                } else {
                    Err(error.into())
                }
            }
        }
    }

    pub async fn load_all(&self, novel_id: NovelId) -> Result<Vec<EventEnvelope>> {
        self.load_paginated(novel_id, None, None).await
    }

    pub async fn load_paginated(
        &self,
        novel_id: NovelId,
        limit: Option<u32>,
        offset: Option<u32>,
    ) -> Result<Vec<EventEnvelope>> {
        let limit = limit.unwrap_or(u32::MAX);
        let offset = offset.unwrap_or(0);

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
            ORDER BY sequence ASC
            LIMIT ? OFFSET ?
            "#,
        )
        .bind(novel_id.0.to_string())
        .bind(limit as i64)
        .bind(offset as i64)
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter().map(row_to_envelope).collect()
    }

    pub async fn count_events(&self, novel_id: NovelId) -> Result<u64> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM event_store WHERE novel_id = ?")
            .bind(novel_id.0.to_string())
            .fetch_one(&self.pool)
            .await?;

        Ok(count as u64)
    }

    pub async fn aggregate_version(&self, aggregate_id: AggregateId) -> Result<u64> {
        let mut conn = self.pool.acquire().await?;
        Self::aggregate_version_in_tx(&mut conn, aggregate_id).await
    }

    /// 在调用方持有的事务所在连接上读取聚合当前版本（`MAX(aggregate_version)`）。
    ///
    /// 供"业务行写入 + 事件追加"同事务的函数使用：版本读取与事件追加落在
    /// 同一事务内，避免读到事务外的旧版本快照。
    pub async fn aggregate_version_in_tx(
        conn: &mut SqliteConnection,
        aggregate_id: AggregateId,
    ) -> Result<u64> {
        let version: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(aggregate_version), 0) FROM event_store WHERE aggregate_id = ?",
        )
        .bind(aggregate_id.0.to_string())
        .fetch_one(&mut *conn)
        .await?;

        Ok(version as u64)
    }
}

async fn load_by_idempotency_key(
    conn: &mut SqliteConnection,
    envelope: &EventEnvelope,
) -> Result<Option<EventEnvelope>> {
    let row = sqlx::query(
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
        WHERE novel_id = ? AND idempotency_key = ?
        "#,
    )
    .bind(envelope.novel_id.0.to_string())
    .bind(envelope.idempotency_key.as_str())
    .fetch_optional(&mut *conn)
    .await?;

    row.map(row_to_envelope).transpose()
}

fn envelopes_match(stored: &EventEnvelope, incoming: &EventEnvelope) -> bool {
    stored.event_id == incoming.event_id
        && stored.novel_id == incoming.novel_id
        && stored.aggregate_id == incoming.aggregate_id
        && stored.aggregate_version == incoming.aggregate_version
        && stored.event_type == incoming.event_type
        && stored.payload_schema_version == incoming.payload_schema_version
        && stored.payload_json == incoming.payload_json
        && actor_json_matches(&stored.actor, &incoming.actor)
        && stored.causation_id == incoming.causation_id
        && stored.correlation_id == incoming.correlation_id
        && stored.idempotency_key == incoming.idempotency_key
        && stored.created_at == incoming.created_at
}

fn actor_json_matches(stored: &Actor, incoming: &Actor) -> bool {
    serde_json::to_value(stored).ok() == serde_json::to_value(incoming).ok()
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
        idempotency_key: &str,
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
            idempotency_key: idempotency_key.to_owned(),
            created_at: OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap(),
        }
    }

    #[tokio::test]
    async fn migration_adds_explicit_sequence_column() {
        let pool = crate::db::connect_memory().await.unwrap();

        let columns = sqlx::query("PRAGMA table_info(event_store)")
            .fetch_all(&pool)
            .await
            .unwrap();

        assert!(columns
            .iter()
            .any(|row| row.get::<String, _>("name") == "sequence"));
        assert!(columns.iter().any(|row| {
            row.get::<String, _>("name") == "idempotency_key" && row.get::<i64, _>("notnull") == 1
        }));
    }

    #[tokio::test]
    async fn exact_idempotency_replay_is_ignored() {
        let pool = crate::db::connect_memory().await.unwrap();
        let store = EventStore::new(pool);
        let novel_id = NovelId::new();
        let aggregate_id = AggregateId::new();
        let event = envelope(novel_id, aggregate_id, 1, "create-novel");

        store.append(&event, 0).await.unwrap();
        store.append(&event, 0).await.unwrap();

        let events = store.load_all(novel_id).await.unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_id, event.event_id);
    }

    #[tokio::test]
    async fn conflicting_idempotency_replay_errors() {
        for mutate in [
            |event: &mut EventEnvelope| event.event_type = DomainEventType::AuthorIntentSet,
            |event: &mut EventEnvelope| event.aggregate_id = AggregateId::new(),
            |event: &mut EventEnvelope| event.aggregate_version = 2,
            |event: &mut EventEnvelope| event.payload_json = json!({ "title": "Different" }),
        ] {
            let pool = crate::db::connect_memory().await.unwrap();
            let store = EventStore::new(pool);
            let original = envelope(NovelId::new(), AggregateId::new(), 1, "create-novel");
            store.append(&original, 0).await.unwrap();

            let mut replay = original.clone();
            mutate(&mut replay);

            store.append(&replay, 0).await.unwrap_err();
        }
    }

    #[tokio::test]
    async fn wrong_expected_version_errors() {
        let pool = crate::db::connect_memory().await.unwrap();
        let store = EventStore::new(pool);
        let novel_id = NovelId::new();
        let aggregate_id = AggregateId::new();
        let event = envelope(novel_id, aggregate_id, 1, "create-novel");

        store.append(&event, 1).await.unwrap_err();
    }

    #[tokio::test]
    async fn missing_idempotency_key_errors() {
        let pool = crate::db::connect_memory().await.unwrap();
        let store = EventStore::new(pool);
        let event = envelope(NovelId::new(), AggregateId::new(), 1, "");

        let error = store.append(&event, 0).await.unwrap_err();

        assert_eq!(error.to_string(), "idempotency key is required");
    }

    #[tokio::test]
    async fn aggregate_version_zero_on_empty_aggregate_errors() {
        let pool = crate::db::connect_memory().await.unwrap();
        let store = EventStore::new(pool);
        let event = envelope(NovelId::new(), AggregateId::new(), 0, "bad-version");

        store.append(&event, 0).await.unwrap_err();
    }

    #[tokio::test]
    async fn aggregate_version_gap_on_empty_aggregate_errors() {
        let pool = crate::db::connect_memory().await.unwrap();
        let store = EventStore::new(pool);
        let event = envelope(NovelId::new(), AggregateId::new(), 99, "bad-version");

        store.append(&event, 0).await.unwrap_err();
    }

    #[tokio::test]
    async fn appends_normal_aggregate_version_sequence_in_order() {
        let pool = crate::db::connect_memory().await.unwrap();
        let store = EventStore::new(pool);
        let novel_id = NovelId::new();
        let aggregate_id = AggregateId::new();
        let first = envelope(novel_id, aggregate_id, 1, "event-1");
        let mut second = envelope(novel_id, aggregate_id, 2, "event-2");
        second.event_type = DomainEventType::AuthorIntentSet;
        second.created_at = OffsetDateTime::from_unix_timestamp(1_600_000_000).unwrap();

        store.append(&first, 0).await.unwrap();
        store.append(&second, 1).await.unwrap();

        let events = store.load_all(novel_id).await.unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_id, first.event_id);
        assert_eq!(events[1].event_id, second.event_id);
        assert_eq!(
            events
                .iter()
                .map(|event| event.aggregate_version)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
    }

    #[tokio::test]
    async fn load_all_round_trips_full_envelope() {
        let pool = crate::db::connect_memory().await.unwrap();
        let store = EventStore::new(pool);
        let novel_id = NovelId::new();
        let aggregate_id = AggregateId::new();
        let event = envelope(novel_id, aggregate_id, 1, "create-novel");

        store.append(&event, 0).await.unwrap();

        let events = store.load_all(novel_id).await.unwrap();
        let saved = events.first().unwrap();
        assert_eq!(saved.event_id, event.event_id);
        assert_eq!(saved.novel_id, event.novel_id);
        assert_eq!(saved.aggregate_id, event.aggregate_id);
        assert_eq!(saved.payload_schema_version, event.payload_schema_version);
        assert_eq!(saved.causation_id, event.causation_id);
        assert_eq!(saved.correlation_id, event.correlation_id);
        assert_eq!(saved.created_at, event.created_at);
        assert_eq!(saved.event_type, DomainEventType::NovelCreated);
        assert!(matches!(saved.actor, Actor::Agent(ref name) if name == "planner"));
        assert_eq!(saved.aggregate_version, 1);
        assert_eq!(saved.payload_json, json!({ "title": "A Test Novel" }));
        assert_eq!(saved.idempotency_key, "create-novel");
    }

    #[tokio::test]
    async fn concurrent_writes_to_same_expected_version_allow_only_one_commit() {
        let pool = crate::db::connect_memory().await.unwrap();
        let store = EventStore::new(pool);
        let novel_id = NovelId::new();
        let aggregate_id = AggregateId::new();
        let first = envelope(novel_id, aggregate_id, 1, "concurrent-1");
        let mut second = envelope(novel_id, aggregate_id, 1, "concurrent-2");
        second.payload_json = json!({ "title": "Concurrent Loser" });

        let first_store = store.clone();
        let second_store = store.clone();
        let (first_result, second_result) = tokio::join!(
            first_store.append(&first, 0),
            second_store.append(&second, 0)
        );

        let success_count = [first_result.is_ok(), second_result.is_ok()]
            .into_iter()
            .filter(|result| *result)
            .count();
        assert_eq!(success_count, 1);

        let events = store.load_all(novel_id).await.unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].aggregate_version, 1);
    }
}
