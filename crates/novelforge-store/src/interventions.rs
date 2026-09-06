use anyhow::{ensure, Result};
use novelforge_core::events::{Actor, DomainEventType, EventEnvelope};
use novelforge_core::ids::{AggregateId, CorrelationId, EventId};
use novelforge_core::ids::{ChapterId, NovelId};
use sqlx::{Row, SqliteConnection, SqlitePool};
use time::OffsetDateTime;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterventionRow {
    pub id: uuid::Uuid,
    pub novel_id: NovelId,
    pub chapter_id: Option<ChapterId>,
    pub point: String,
    pub label: String,
    pub description: String,
    pub actions_json: String,
    pub status: String,
    pub decision: Option<String>,
    pub decision_note: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub resolved_at: Option<String>,
}

pub async fn insert_intervention(pool: &SqlitePool, row: &InterventionRow) -> Result<()> {
    let mut conn = pool.acquire().await?;
    insert_intervention_in_tx(&mut conn, row).await
}

async fn insert_intervention_in_tx(
    conn: &mut SqliteConnection,
    row: &InterventionRow,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO interventions (
            id, novel_id, chapter_id, point, label, description, actions_json,
            status, decision, decision_note, created_at, updated_at, resolved_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(row.id.to_string())
    .bind(row.novel_id.0.to_string())
    .bind(row.chapter_id.map(|id| id.0.to_string()))
    .bind(&row.point)
    .bind(&row.label)
    .bind(&row.description)
    .bind(&row.actions_json)
    .bind(&row.status)
    .bind(&row.decision)
    .bind(&row.decision_note)
    .bind(&row.created_at)
    .bind(&row.updated_at)
    .bind(&row.resolved_at)
    .execute(&mut *conn)
    .await?;

    Ok(())
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn insert_intervention_with_event(
    pool: &SqlitePool,
    row: &InterventionRow,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = insert_intervention_with_event_in_tx(&mut tx, row).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`insert_intervention_with_event`] 的事务内实现：传入已开启事务的连接
/// （`&mut *tx`），不在内部提交。
pub async fn insert_intervention_with_event_in_tx(
    conn: &mut SqliteConnection,
    row: &InterventionRow,
) -> Result<()> {
    insert_intervention_in_tx(conn, row).await?;
    record_intervention_event_in_tx(conn, row).await
}

async fn record_intervention_event_in_tx(
    conn: &mut SqliteConnection,
    row: &InterventionRow,
) -> Result<()> {
    let expected_version =
        crate::EventStore::aggregate_version_in_tx(conn, AggregateId(row.novel_id.0)).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id: row.novel_id,
        aggregate_id: AggregateId(row.novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::InterventionUpserted,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "id": row.id.to_string(),
            "novel_id": row.novel_id,
            "chapter_id": row.chapter_id,
            "point": row.point,
            "label": row.label,
            "description": row.description,
            "actions": serde_json::from_str::<serde_json::Value>(&row.actions_json)?,
            "status": row.status,
            "decision": row.decision,
            "decision_note": row.decision_note,
            "created_at": row.created_at,
            "updated_at": row.updated_at,
            "resolved_at": row.resolved_at,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "intervention:{}:{}:event-v{}",
            row.novel_id.0, row.id, next_version
        ),
        created_at: OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

pub async fn list_interventions_for_novel(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Vec<InterventionRow>> {
    let rows = sqlx::query(
        r#"
        SELECT id, novel_id, chapter_id, point, label, description, actions_json,
               status, decision, decision_note, created_at, updated_at, resolved_at
        FROM interventions
        WHERE novel_id = ?
        ORDER BY created_at ASC, id ASC
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_all(pool)
    .await?;

    rows.into_iter().map(row_to_intervention).collect()
}

pub async fn resolve_intervention(pool: &SqlitePool, id: uuid::Uuid, decision: &str) -> Result<()> {
    resolve_intervention_with_note(pool, id, decision, None).await
}

pub async fn resolve_intervention_with_note(
    pool: &SqlitePool,
    id: uuid::Uuid,
    decision: &str,
    decision_note: Option<&str>,
) -> Result<()> {
    let mut conn = pool.acquire().await?;
    resolve_intervention_with_note_in_tx(&mut conn, id, decision, decision_note).await
}

async fn resolve_intervention_with_note_in_tx(
    conn: &mut SqliteConnection,
    id: uuid::Uuid,
    decision: &str,
    decision_note: Option<&str>,
) -> Result<()> {
    let now = now_timestamp();
    sqlx::query(
        r#"
        UPDATE interventions
        SET status = 'resolved', decision = ?, decision_note = ?, updated_at = ?, resolved_at = ?
        WHERE id = ? AND status = 'pending'
        "#,
    )
    .bind(decision)
    .bind(decision_note)
    .bind(&now)
    .bind(&now)
    .bind(id.to_string())
    .execute(&mut *conn)
    .await?;

    Ok(())
}

/// 业务行更新与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn resolve_intervention_with_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    id: uuid::Uuid,
    decision: &str,
    decision_note: Option<&str>,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result =
        resolve_intervention_with_event_in_tx(&mut tx, novel_id, id, decision, decision_note).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`resolve_intervention_with_event`] 的事务内实现：传入已开启事务的连接
/// （`&mut *tx`），不在内部提交。
pub async fn resolve_intervention_with_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    id: uuid::Uuid,
    decision: &str,
    decision_note: Option<&str>,
) -> Result<()> {
    resolve_intervention_with_note_in_tx(conn, id, decision, decision_note).await?;
    let row = load_intervention_in_tx(conn, id).await?;
    ensure!(
        row.novel_id == novel_id,
        "intervention {id} does not belong to novel {}",
        novel_id.0
    );
    record_intervention_event_in_tx(conn, &row).await?;
    Ok(())
}

async fn load_intervention_in_tx(
    conn: &mut SqliteConnection,
    id: uuid::Uuid,
) -> Result<InterventionRow> {
    let row = sqlx::query(
        r#"
        SELECT id, novel_id, chapter_id, point, label, description, actions_json,
               status, decision, decision_note, created_at, updated_at, resolved_at
        FROM interventions
        WHERE id = ?
        "#,
    )
    .bind(id.to_string())
    .fetch_one(&mut *conn)
    .await?;
    row_to_intervention(row)
}

fn row_to_intervention(row: sqlx::sqlite::SqliteRow) -> Result<InterventionRow> {
    Ok(InterventionRow {
        id: uuid::Uuid::parse_str(&row.try_get::<String, _>("id")?)?,
        novel_id: NovelId(uuid::Uuid::parse_str(
            &row.try_get::<String, _>("novel_id")?,
        )?),
        chapter_id: row
            .try_get::<Option<String>, _>("chapter_id")?
            .map(|value| uuid::Uuid::parse_str(&value).map(ChapterId))
            .transpose()?,
        point: row.try_get("point")?,
        label: row.try_get("label")?,
        description: row.try_get("description")?,
        actions_json: row.try_get("actions_json")?,
        status: row.try_get("status")?,
        decision: row.try_get("decision")?,
        decision_note: row.try_get("decision_note")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        resolved_at: row.try_get("resolved_at")?,
    })
}

pub fn now_timestamp() -> String {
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
    async fn intervention_roundtrips_and_resolves_for_novel() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let intervention = InterventionRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            chapter_id: None,
            point: "pacing_allocation".to_owned(),
            label: "节奏分配".to_owned(),
            description: "审阅本章节奏强度和篇幅分配。".to_owned(),
            actions_json: r#"["approve","modify","reject"]"#.to_owned(),
            status: "pending".to_owned(),
            decision: None,
            decision_note: None,
            created_at: "2026-07-01T12:00:00Z".to_owned(),
            updated_at: "2026-07-01T12:00:00Z".to_owned(),
            resolved_at: None,
        };

        insert_intervention(&pool, &intervention).await.unwrap();

        let rows = list_interventions_for_novel(&pool, novel_id).await.unwrap();
        assert_eq!(rows, vec![intervention.clone()]);
        assert!(list_interventions_for_novel(&pool, NovelId::new())
            .await
            .unwrap()
            .is_empty());

        resolve_intervention(&pool, intervention.id, "approve")
            .await
            .unwrap();
        let resolved = list_interventions_for_novel(&pool, novel_id).await.unwrap();
        assert_eq!(resolved[0].status, "resolved");
        assert_eq!(resolved[0].decision.as_deref(), Some("approve"));
        assert!(resolved[0].resolved_at.is_some());
    }

    #[tokio::test]
    async fn resolve_intervention_can_store_modify_note() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let intervention = InterventionRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            chapter_id: None,
            point: "pacing_allocation".to_owned(),
            label: "节奏分配".to_owned(),
            description: "审阅本章节奏强度和篇幅分配。".to_owned(),
            actions_json: r#"["approve","modify","reject"]"#.to_owned(),
            status: "pending".to_owned(),
            decision: None,
            decision_note: None,
            created_at: "2026-07-01T12:00:00Z".to_owned(),
            updated_at: "2026-07-01T12:00:00Z".to_owned(),
            resolved_at: None,
        };
        insert_intervention(&pool, &intervention).await.unwrap();

        resolve_intervention_with_note(
            &pool,
            intervention.id,
            "modify",
            Some("第二幕节奏放慢一章"),
        )
        .await
        .unwrap();

        let resolved = list_interventions_for_novel(&pool, novel_id).await.unwrap();
        assert_eq!(resolved[0].decision.as_deref(), Some("modify"));
        assert_eq!(
            resolved[0].decision_note.as_deref(),
            Some("第二幕节奏放慢一章")
        );
    }

    #[tokio::test]
    async fn intervention_eventized_insert_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let intervention = InterventionRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            chapter_id: None,
            point: "outline_expansion".to_owned(),
            label: "大纲展开".to_owned(),
            description: "审阅下一章场景展开。".to_owned(),
            actions_json: r#"["approve","modify"]"#.to_owned(),
            status: "pending".to_owned(),
            decision: None,
            decision_note: None,
            created_at: "2026-07-01T12:00:00Z".to_owned(),
            updated_at: "2026-07-01T12:00:00Z".to_owned(),
            resolved_at: None,
        };

        insert_intervention_with_event(&pool, &intervention)
            .await
            .unwrap();

        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::InterventionUpserted
            })
            .expect("intervention insert should record a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["id"], intervention.id.to_string());
        assert_eq!(event.payload_json["point"], "outline_expansion");
        assert_eq!(
            event.payload_json["actions"],
            serde_json::json!(["approve", "modify"])
        );
        assert_eq!(event.payload_json["status"], "pending");
    }

    #[tokio::test]
    async fn intervention_eventized_resolve_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let intervention = InterventionRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            chapter_id: None,
            point: "pacing_allocation".to_owned(),
            label: "节奏分配".to_owned(),
            description: "审阅本章节奏强度和篇幅分配。".to_owned(),
            actions_json: r#"["approve","modify","reject"]"#.to_owned(),
            status: "pending".to_owned(),
            decision: None,
            decision_note: None,
            created_at: "2026-07-01T12:00:00Z".to_owned(),
            updated_at: "2026-07-01T12:00:00Z".to_owned(),
            resolved_at: None,
        };

        insert_intervention_with_event(&pool, &intervention)
            .await
            .unwrap();
        resolve_intervention_with_event(
            &pool,
            novel_id,
            intervention.id,
            "modify",
            Some("第二幕节奏放慢一章"),
        )
        .await
        .unwrap();

        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let intervention_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type == novelforge_core::events::DomainEventType::InterventionUpserted
            })
            .collect();

        assert_eq!(intervention_events.len(), 2);
        assert_eq!(intervention_events[0].payload_json["status"], "pending");
        assert_eq!(intervention_events[1].payload_json["status"], "resolved");
        assert_eq!(intervention_events[1].payload_json["decision"], "modify");
        assert_eq!(
            intervention_events[1].payload_json["decision_note"],
            "第二幕节奏放慢一章"
        );
        assert!(intervention_events[1].payload_json["resolved_at"]
            .as_str()
            .is_some());
    }
}
