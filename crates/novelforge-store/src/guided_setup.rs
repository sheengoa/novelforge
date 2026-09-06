use anyhow::Result;
use novelforge_core::events::{Actor, DomainEventType, EventEnvelope};
use novelforge_core::ids::{AggregateId, CorrelationId, EventId, NovelId};
use sqlx::{Row, SqliteConnection, SqlitePool};
use time::OffsetDateTime;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuidedSetupDraftRow {
    pub novel_id: NovelId,
    pub current_step: Option<String>,
    pub draft_json: String,
    pub updated_at: String,
}

pub async fn upsert_guided_setup_draft(pool: &SqlitePool, row: &GuidedSetupDraftRow) -> Result<()> {
    let mut conn = pool.acquire().await?;
    upsert_guided_setup_draft_in_tx(&mut conn, row).await
}

async fn upsert_guided_setup_draft_in_tx(
    conn: &mut SqliteConnection,
    row: &GuidedSetupDraftRow,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO guided_setup_drafts (novel_id, current_step, draft_json, updated_at)
        VALUES (?, ?, ?, ?)
        ON CONFLICT(novel_id) DO UPDATE SET
            current_step = excluded.current_step,
            draft_json = excluded.draft_json,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(row.novel_id.0.to_string())
    .bind(&row.current_step)
    .bind(&row.draft_json)
    .bind(&row.updated_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn upsert_guided_setup_draft_with_event(
    pool: &SqlitePool,
    row: &GuidedSetupDraftRow,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = upsert_guided_setup_draft_with_event_in_tx(&mut tx, row).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`upsert_guided_setup_draft_with_event`] 的事务内实现：传入已开启事务的
/// 连接（`&mut *tx`），不在内部提交。
pub async fn upsert_guided_setup_draft_with_event_in_tx(
    conn: &mut SqliteConnection,
    row: &GuidedSetupDraftRow,
) -> Result<()> {
    upsert_guided_setup_draft_in_tx(conn, row).await?;

    let expected_version =
        crate::EventStore::aggregate_version_in_tx(conn, AggregateId(row.novel_id.0)).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id: row.novel_id,
        aggregate_id: AggregateId(row.novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::GuidedSetupDraftUpserted,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "current_step": row.current_step,
            "draft": serde_json::from_str::<serde_json::Value>(&row.draft_json)?,
            "updated_at": row.updated_at,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "guided-setup-draft:{}:event-v{}",
            row.novel_id.0, next_version
        ),
        created_at: OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

pub async fn load_guided_setup_draft(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Option<GuidedSetupDraftRow>> {
    let row = sqlx::query(
        r#"
        SELECT novel_id, current_step, draft_json, updated_at
        FROM guided_setup_drafts
        WHERE novel_id = ?
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_optional(pool)
    .await?;
    row.map(row_to_guided_setup_draft).transpose()
}

fn row_to_guided_setup_draft(row: sqlx::sqlite::SqliteRow) -> Result<GuidedSetupDraftRow> {
    Ok(GuidedSetupDraftRow {
        novel_id: NovelId(uuid::Uuid::parse_str(
            &row.try_get::<String, _>("novel_id")?,
        )?),
        current_step: row.try_get("current_step")?,
        draft_json: row.try_get("draft_json")?,
        updated_at: row.try_get("updated_at")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn guided_setup_draft_eventized_upsert_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let row = GuidedSetupDraftRow {
            novel_id,
            current_step: Some("world".to_owned()),
            draft_json: r#"{"premise":"废柴觉醒封印灵根"}"#.to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };

        upsert_guided_setup_draft_with_event(&pool, &row)
            .await
            .unwrap();

        assert_eq!(
            load_guided_setup_draft(&pool, novel_id).await.unwrap(),
            Some(row)
        );
        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type
                    == novelforge_core::events::DomainEventType::GuidedSetupDraftUpserted
            })
            .expect("guided setup draft upsert should write a domain event");
        assert_eq!(event.payload_json["current_step"], "world");
        assert_eq!(event.payload_json["draft"]["premise"], "废柴觉醒封印灵根");
    }
}
