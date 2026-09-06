use anyhow::Result;
use novelforge_core::events::{Actor, DomainEventType, EventEnvelope};
use novelforge_core::ids::{AggregateId, ChapterId, CorrelationId, EventId, JobId, NovelId};
use sqlx::{Row, SqliteConnection, SqlitePool};
use time::OffsetDateTime;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionRequestRow {
    pub id: uuid::Uuid,
    pub job_id: JobId,
    pub chapter_id: ChapterId,
    pub status: String,
    pub decision: String,
    pub revision_hunk_id: Option<String>,
    pub instruction: String,
    pub quote_text: String,
    pub quote_start_char: u32,
    pub quote_end_char: u32,
    pub created_at: String,
    pub updated_at: String,
}

pub async fn insert_revision_request(pool: &SqlitePool, row: &RevisionRequestRow) -> Result<()> {
    let mut conn = pool.acquire().await?;
    insert_revision_request_in_tx(&mut conn, row).await
}

async fn insert_revision_request_in_tx(
    conn: &mut SqliteConnection,
    row: &RevisionRequestRow,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT OR IGNORE INTO revision_requests (
            id, job_id, chapter_id, status, decision, revision_hunk_id, instruction,
            quote_text, quote_start_char, quote_end_char, created_at, updated_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(row.id.to_string())
    .bind(row.job_id.0.to_string())
    .bind(row.chapter_id.0.to_string())
    .bind(&row.status)
    .bind(&row.decision)
    .bind(&row.revision_hunk_id)
    .bind(&row.instruction)
    .bind(&row.quote_text)
    .bind(row.quote_start_char as i64)
    .bind(row.quote_end_char as i64)
    .bind(&row.created_at)
    .bind(&row.updated_at)
    .execute(&mut *conn)
    .await?;

    Ok(())
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn insert_revision_request_with_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    row: &RevisionRequestRow,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = insert_revision_request_with_event_in_tx(&mut tx, novel_id, row).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`insert_revision_request_with_event`] 的事务内实现：传入已开启事务的
/// 连接（`&mut *tx`），不在内部提交。
pub async fn insert_revision_request_with_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    row: &RevisionRequestRow,
) -> Result<()> {
    insert_revision_request_in_tx(conn, row).await?;
    record_revision_request_event_in_tx(conn, novel_id, row).await
}

pub async fn list_revision_requests_for_job(
    pool: &SqlitePool,
    job_id: JobId,
) -> Result<Vec<RevisionRequestRow>> {
    let rows = sqlx::query(
        r#"
        SELECT id, job_id, chapter_id, status, decision, revision_hunk_id, instruction,
               quote_text, quote_start_char, quote_end_char, created_at, updated_at
        FROM revision_requests
        WHERE job_id = ?
        ORDER BY created_at ASC, id ASC
        "#,
    )
    .bind(job_id.0.to_string())
    .fetch_all(pool)
    .await?;

    rows.into_iter().map(row_to_revision_request).collect()
}

pub async fn claim_next_revision_request(
    pool: &SqlitePool,
    job_id: JobId,
) -> Result<Option<RevisionRequestRow>> {
    let mut tx = pool.begin().await?;
    let result = claim_next_revision_request_in_tx(&mut tx, job_id).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`claim_next_revision_request`] 的事务内实现：SELECT、条件 UPDATE 与
/// 回读都在给定连接（`&mut *tx`）上执行，不在内部提交。
async fn claim_next_revision_request_in_tx(
    conn: &mut SqliteConnection,
    job_id: JobId,
) -> Result<Option<RevisionRequestRow>> {
    let Some(id) = sqlx::query_scalar::<_, String>(
        r#"
        SELECT id
        FROM revision_requests
        WHERE job_id = ? AND status = 'queued'
        ORDER BY created_at ASC, id ASC
        LIMIT 1
        "#,
    )
    .bind(job_id.0.to_string())
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };

    let now = now_timestamp();
    let result = sqlx::query(
        r#"
        UPDATE revision_requests
        SET status = 'processing', updated_at = ?
        WHERE id = ? AND status = 'queued'
        "#,
    )
    .bind(&now)
    .bind(&id)
    .execute(&mut *conn)
    .await?;

    if result.rows_affected() == 0 {
        return Ok(None);
    }

    load_revision_request_in_tx(conn, uuid::Uuid::parse_str(&id)?).await
}

/// 业务行领取与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn claim_next_revision_request_with_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    job_id: JobId,
) -> Result<Option<RevisionRequestRow>> {
    let mut tx = pool.begin().await?;
    let result = claim_next_revision_request_with_event_in_tx(&mut tx, novel_id, job_id).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`claim_next_revision_request_with_event`] 的事务内实现：传入已开启事务
/// 的连接（`&mut *tx`），不在内部提交。
pub async fn claim_next_revision_request_with_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    job_id: JobId,
) -> Result<Option<RevisionRequestRow>> {
    let Some(row) = claim_next_revision_request_in_tx(conn, job_id).await? else {
        return Ok(None);
    };
    record_revision_request_event_in_tx(conn, novel_id, &row).await?;
    Ok(Some(row))
}

pub async fn complete_revision_request(
    pool: &SqlitePool,
    id: uuid::Uuid,
    revision_hunk_id: &str,
) -> Result<()> {
    let mut conn = pool.acquire().await?;
    complete_revision_request_in_tx(&mut conn, id, revision_hunk_id).await
}

async fn complete_revision_request_in_tx(
    conn: &mut SqliteConnection,
    id: uuid::Uuid,
    revision_hunk_id: &str,
) -> Result<()> {
    sqlx::query(
        r#"
        UPDATE revision_requests
        SET status = 'completed', revision_hunk_id = ?, updated_at = ?
        WHERE id = ? AND status = 'processing'
        "#,
    )
    .bind(revision_hunk_id)
    .bind(now_timestamp())
    .bind(id.to_string())
    .execute(&mut *conn)
    .await?;

    Ok(())
}

/// 业务行更新与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn complete_revision_request_with_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    id: uuid::Uuid,
    revision_hunk_id: &str,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result =
        complete_revision_request_with_event_in_tx(&mut tx, novel_id, id, revision_hunk_id).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`complete_revision_request_with_event`] 的事务内实现：传入已开启事务的
/// 连接（`&mut *tx`），不在内部提交。
pub async fn complete_revision_request_with_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    id: uuid::Uuid,
    revision_hunk_id: &str,
) -> Result<()> {
    complete_revision_request_in_tx(conn, id, revision_hunk_id).await?;
    if let Some(row) = load_revision_request_in_tx(conn, id).await? {
        record_revision_request_event_in_tx(conn, novel_id, &row).await?;
    }
    Ok(())
}

async fn load_revision_request_in_tx(
    conn: &mut SqliteConnection,
    id: uuid::Uuid,
) -> Result<Option<RevisionRequestRow>> {
    let row = sqlx::query(
        r#"
        SELECT id, job_id, chapter_id, status, decision, revision_hunk_id, instruction,
               quote_text, quote_start_char, quote_end_char, created_at, updated_at
        FROM revision_requests
        WHERE id = ?
        "#,
    )
    .bind(id.to_string())
    .fetch_optional(&mut *conn)
    .await?;

    row.map(row_to_revision_request).transpose()
}

pub async fn record_revision_request_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    row: &RevisionRequestRow,
) -> Result<()> {
    let event_store = crate::EventStore::new(pool.clone());
    let expected_version = event_store
        .aggregate_version(AggregateId(novel_id.0))
        .await?;
    let event = revision_request_envelope(novel_id, row, expected_version)?;
    event_store.append(&event, expected_version).await
}

async fn record_revision_request_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    row: &RevisionRequestRow,
) -> Result<()> {
    let expected_version =
        crate::EventStore::aggregate_version_in_tx(conn, AggregateId(novel_id.0)).await?;
    let event = revision_request_envelope(novel_id, row, expected_version)?;
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

fn revision_request_envelope(
    novel_id: NovelId,
    row: &RevisionRequestRow,
    expected_version: u64,
) -> Result<EventEnvelope> {
    let next_version = expected_version + 1;
    Ok(EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id: AggregateId(novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::RevisionRequestUpserted,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "id": row.id.to_string(),
            "job_id": row.job_id,
            "chapter_id": row.chapter_id,
            "status": row.status,
            "decision": row.decision,
            "revision_hunk_id": row.revision_hunk_id,
            "instruction": row.instruction,
            "quote_text": row.quote_text,
            "quote_start_char": row.quote_start_char,
            "quote_end_char": row.quote_end_char,
            "created_at": row.created_at,
            "updated_at": row.updated_at,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "revision-request:{}:{}:{}:event-v{}",
            novel_id.0, row.job_id.0, row.id, next_version
        ),
        created_at: OffsetDateTime::now_utc(),
    })
}

fn row_to_revision_request(row: sqlx::sqlite::SqliteRow) -> Result<RevisionRequestRow> {
    Ok(RevisionRequestRow {
        id: uuid::Uuid::parse_str(&row.try_get::<String, _>("id")?)?,
        job_id: JobId(uuid::Uuid::parse_str(&row.try_get::<String, _>("job_id")?)?),
        chapter_id: ChapterId(uuid::Uuid::parse_str(
            &row.try_get::<String, _>("chapter_id")?,
        )?),
        status: row.try_get("status")?,
        decision: row.try_get("decision")?,
        revision_hunk_id: row.try_get("revision_hunk_id")?,
        instruction: row.try_get("instruction")?,
        quote_text: row.try_get("quote_text")?,
        quote_start_char: row.try_get::<i64, _>("quote_start_char")? as u32,
        quote_end_char: row.try_get::<i64, _>("quote_end_char")? as u32,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn now_timestamp() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| {
            time::OffsetDateTime::now_utc()
                .unix_timestamp_nanos()
                .to_string()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn insert_then_list_revision_requests_for_job() {
        let pool = crate::db::connect_memory().await.unwrap();
        let job_id = JobId::new();
        let chapter_id = ChapterId::new();
        let row = RevisionRequestRow {
            id: uuid::Uuid::now_v7(),
            job_id,
            chapter_id,
            status: "queued".to_owned(),
            decision: "queue".to_owned(),
            revision_hunk_id: None,
            instruction: "这句措辞更克制一点".to_owned(),
            quote_text: "夜风像刀一样刮过山脊。".to_owned(),
            quote_start_char: 800,
            quote_end_char: 840,
            created_at: "2026-07-01T12:01:00Z".to_owned(),
            updated_at: "2026-07-01T12:01:00Z".to_owned(),
        };

        insert_revision_request(&pool, &row).await.unwrap();

        assert_eq!(
            list_revision_requests_for_job(&pool, job_id).await.unwrap(),
            vec![row]
        );
        assert!(list_revision_requests_for_job(&pool, JobId::new())
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn claim_and_complete_revision_request_updates_status_in_order() {
        let pool = crate::db::connect_memory().await.unwrap();
        let job_id = JobId::new();
        let chapter_id = ChapterId::new();
        let queued = RevisionRequestRow {
            id: uuid::Uuid::now_v7(),
            job_id,
            chapter_id,
            status: "queued".to_owned(),
            decision: "queue".to_owned(),
            revision_hunk_id: None,
            instruction: "这句措辞更克制一点".to_owned(),
            quote_text: "夜风像刀一样刮过山脊。".to_owned(),
            quote_start_char: 800,
            quote_end_char: 840,
            created_at: "2026-07-01T12:01:00Z".to_owned(),
            updated_at: "2026-07-01T12:01:00Z".to_owned(),
        };
        insert_revision_request(&pool, &queued).await.unwrap();

        let claimed = claim_next_revision_request(&pool, job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(claimed.id, queued.id);
        assert_eq!(claimed.status, "processing");

        assert!(claim_next_revision_request(&pool, job_id)
            .await
            .unwrap()
            .is_none());

        complete_revision_request(&pool, queued.id, "hunk-1")
            .await
            .unwrap();
        let requests = list_revision_requests_for_job(&pool, job_id).await.unwrap();

        assert_eq!(requests[0].status, "completed");
        assert_eq!(requests[0].revision_hunk_id.as_deref(), Some("hunk-1"));
    }

    #[tokio::test]
    async fn revision_request_eventized_lifecycle_records_domain_events() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let job_id = JobId::new();
        let chapter_id = ChapterId::new();
        let row = RevisionRequestRow {
            id: uuid::Uuid::now_v7(),
            job_id,
            chapter_id,
            status: "queued".to_owned(),
            decision: "queue".to_owned(),
            revision_hunk_id: None,
            instruction: "这句措辞更克制一点".to_owned(),
            quote_text: "夜风像刀一样刮过山脊。".to_owned(),
            quote_start_char: 800,
            quote_end_char: 840,
            created_at: "2026-07-01T12:01:00Z".to_owned(),
            updated_at: "2026-07-01T12:01:00Z".to_owned(),
        };

        insert_revision_request_with_event(&pool, novel_id, &row)
            .await
            .unwrap();
        let claimed = claim_next_revision_request_with_event(&pool, novel_id, job_id)
            .await
            .unwrap()
            .unwrap();
        complete_revision_request_with_event(&pool, novel_id, row.id, "hunk-1")
            .await
            .unwrap();

        assert_eq!(claimed.status, "processing");
        let events = crate::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        assert_eq!(events.len(), 3);
        assert!(events.iter().all(|event| {
            event.event_type == novelforge_core::events::DomainEventType::RevisionRequestUpserted
        }));
        assert_eq!(events[0].payload_json["status"], "queued");
        assert_eq!(events[1].payload_json["status"], "processing");
        assert_eq!(events[2].payload_json["status"], "completed");
        assert_eq!(events[2].payload_json["revision_hunk_id"], "hunk-1");
    }
}
