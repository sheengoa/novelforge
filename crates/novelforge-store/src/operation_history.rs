use anyhow::Result;
use novelforge_core::{
    events::{Actor, DomainEventType, EventEnvelope},
    ids::{AggregateId, CorrelationId, EventId, NovelId},
};
use sqlx::{SqliteConnection, SqlitePool};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationHistoryRow {
    pub operation_id: String,
    pub operation_kind: String,
    pub status: String,
    pub message: String,
    pub payload_json: serde_json::Value,
    pub created_at: String,
}

pub async fn record_operation(
    pool: &SqlitePool,
    kind: &str,
    status: &str,
    message: &str,
    payload: serde_json::Value,
) -> Result<()> {
    insert_operation(pool, kind, status, message, payload)
        .await
        .map(|_| ())
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn record_operation_for_novel(
    pool: &SqlitePool,
    novel_id: NovelId,
    kind: &str,
    status: &str,
    message: &str,
    payload: serde_json::Value,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result =
        record_operation_for_novel_in_tx(&mut tx, novel_id, kind, status, message, payload).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`record_operation_for_novel`] 的事务内实现：传入已开启事务的连接
/// （`&mut *tx`），不在内部提交。
pub async fn record_operation_for_novel_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    kind: &str,
    status: &str,
    message: &str,
    payload: serde_json::Value,
) -> Result<()> {
    let operation_id = insert_operation_in_tx(conn, kind, status, message, payload.clone()).await?;
    record_operation_event_in_tx(conn, novel_id, operation_id, kind, status, message, payload).await
}

async fn insert_operation(
    pool: &SqlitePool,
    kind: &str,
    status: &str,
    message: &str,
    payload: serde_json::Value,
) -> Result<Uuid> {
    let mut conn = pool.acquire().await?;
    insert_operation_in_tx(&mut conn, kind, status, message, payload).await
}

async fn insert_operation_in_tx(
    conn: &mut SqliteConnection,
    kind: &str,
    status: &str,
    message: &str,
    payload: serde_json::Value,
) -> Result<Uuid> {
    let operation_id = Uuid::now_v7();
    let now = OffsetDateTime::now_utc().unix_timestamp_nanos().to_string();

    sqlx::query(
        r#"
        INSERT INTO operation_history (
            operation_id,
            operation_kind,
            status,
            message,
            payload_json,
            created_at
        )
        VALUES (?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(operation_id.to_string())
    .bind(kind)
    .bind(status)
    .bind(message)
    .bind(serde_json::to_string(&payload)?)
    .bind(now)
    .execute(&mut *conn)
    .await?;

    Ok(operation_id)
}

async fn record_operation_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    operation_id: Uuid,
    kind: &str,
    status: &str,
    message: &str,
    payload: serde_json::Value,
) -> Result<()> {
    let aggregate_id = AggregateId(operation_id);
    let expected_version = crate::EventStore::aggregate_version_in_tx(conn, aggregate_id).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id,
        aggregate_version: next_version,
        event_type: DomainEventType::OperationRecorded,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "operation_id": operation_id,
            "operation_kind": kind,
            "status": status,
            "message": message,
            "payload": payload,
        }),
        actor: Actor::System,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!("operation-recorded:{operation_id}:event-v{next_version}"),
        created_at: OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

pub async fn list_operations(pool: &SqlitePool, limit: u32) -> Result<Vec<OperationHistoryRow>> {
    let rows = sqlx::query_as::<_, (String, String, String, String, String, String)>(
        r#"
        SELECT
            operation_id,
            operation_kind,
            status,
            message,
            payload_json,
            created_at
        FROM operation_history
        ORDER BY created_at DESC, rowid DESC
        LIMIT ?
        "#,
    )
    .bind(limit as i64)
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(
            |(operation_id, operation_kind, status, message, payload_json, created_at)| {
                Ok(OperationHistoryRow {
                    operation_id,
                    operation_kind,
                    status,
                    message,
                    payload_json: serde_json::from_str(&payload_json)?,
                    created_at,
                })
            },
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::ids::NovelId;

    #[tokio::test]
    async fn records_and_lists_operations_newest_first() {
        let pool = crate::db::connect_memory().await.unwrap();

        record_operation(
            &pool,
            "provider_health",
            "ok",
            "mock provider healthy",
            serde_json::json!({ "model": "mock" }),
        )
        .await
        .unwrap();
        record_operation(
            &pool,
            "backup",
            "ok",
            "backup created",
            serde_json::json!({ "path": "backup-a" }),
        )
        .await
        .unwrap();
        record_operation(
            &pool,
            "restore",
            "ok",
            "restore completed",
            serde_json::json!({ "path": "backup-a" }),
        )
        .await
        .unwrap();
        record_operation(
            &pool,
            "export",
            "ok",
            "export created",
            serde_json::json!({ "format": "json" }),
        )
        .await
        .unwrap();
        record_operation(
            &pool,
            "provider_call",
            "error",
            "provider timeout",
            serde_json::json!({ "error_kind": "timeout" }),
        )
        .await
        .unwrap();

        let operations = list_operations(&pool, 3).await.unwrap();
        assert_eq!(operations.len(), 3);
        assert_eq!(operations[0].operation_kind, "provider_call");
        assert_eq!(operations[0].status, "error");
        assert_eq!(operations[2].operation_kind, "restore");
    }

    #[tokio::test]
    async fn records_operation_domain_event_when_novel_context_is_available() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();

        record_operation_for_novel(
            &pool,
            novel_id,
            "backup",
            "ok",
            "backup created",
            serde_json::json!({ "path": "backup-a" }),
        )
        .await
        .unwrap();

        let event_store = crate::EventStore::new(pool);
        let events = event_store.load_all(novel_id).await.unwrap();

        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].event_type,
            novelforge_core::events::DomainEventType::OperationRecorded
        );
        assert_eq!(events[0].payload_json["operation_kind"], "backup");
        assert_eq!(events[0].payload_json["status"], "ok");
        assert_eq!(events[0].payload_json["message"], "backup created");
        assert_eq!(events[0].payload_json["payload"]["path"], "backup-a");
    }
}
