use anyhow::Result;
use sqlx::SqlitePool;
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
    .bind(Uuid::now_v7().to_string())
    .bind(kind)
    .bind(status)
    .bind(message)
    .bind(serde_json::to_string(&payload)?)
    .bind(now)
    .execute(pool)
    .await?;

    Ok(())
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
}
