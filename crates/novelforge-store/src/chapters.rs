//! 章节行 I/O。只依赖 `novelforge-core` ids 与 JSON 字符串,富类型在 engine 层映射。

use anyhow::Result;
use novelforge_core::events::{Actor, DomainEventType, EventEnvelope};
use novelforge_core::ids::{AggregateId, CorrelationId, EventId};
use novelforge_core::ids::{ChapterId, NovelId};
use sqlx::{Row, SqliteConnection, SqlitePool};
use time::OffsetDateTime;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterRow {
    pub chapter_id: ChapterId,
    pub novel_id: NovelId,
    pub chapter_index: u32,
    pub title: String,
    pub status: String,
    pub plan_json: Option<String>,
    pub body_json: Option<String>,
    pub final_verdict: Option<String>,
    pub draft: Option<String>,
    pub content: Option<String>,
    pub annotations_json: String,
    pub word_count: u32,
    pub length_target_min: Option<u32>,
    pub length_target_max: Option<u32>,
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterSnapshotRow {
    pub id: uuid::Uuid,
    pub chapter_id: ChapterId,
    pub snapshot_type: String,
    pub content: String,
    pub created_at: String,
}

pub async fn upsert_chapter(pool: &SqlitePool, row: &ChapterRow) -> Result<()> {
    let mut conn = pool.acquire().await?;
    upsert_chapter_in_tx(&mut conn, row).await
}

async fn upsert_chapter_in_tx(conn: &mut SqliteConnection, row: &ChapterRow) -> Result<()> {
    let now = OffsetDateTime::now_utc().unix_timestamp_nanos().to_string();
    sqlx::query(
        r#"
        INSERT INTO chapters (
            chapter_id, novel_id, chapter_index, title, status,
            draft, content, annotations_json, word_count, length_target_min,
            length_target_max, plan_json, body_json, final_verdict, published_at,
            created_at, updated_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(novel_id, chapter_index) DO UPDATE SET
            title = excluded.title,
            status = excluded.status,
            draft = excluded.draft,
            content = excluded.content,
            annotations_json = excluded.annotations_json,
            word_count = excluded.word_count,
            length_target_min = excluded.length_target_min,
            length_target_max = excluded.length_target_max,
            plan_json = excluded.plan_json,
            body_json = excluded.body_json,
            final_verdict = excluded.final_verdict,
            published_at = excluded.published_at,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(row.chapter_id.0.to_string())
    .bind(row.novel_id.0.to_string())
    .bind(row.chapter_index as i64)
    .bind(&row.title)
    .bind(&row.status)
    .bind(&row.draft)
    .bind(&row.content)
    .bind(&row.annotations_json)
    .bind(row.word_count as i64)
    .bind(row.length_target_min.map(|v| v as i64))
    .bind(row.length_target_max.map(|v| v as i64))
    .bind(&row.plan_json)
    .bind(&row.body_json)
    .bind(&row.final_verdict)
    .bind(&row.published_at)
    .bind(&now)
    .bind(&now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 业务行写入与事件追加共享同一个 SQLite 事务：事件追加失败时章节行写入
/// 一并回滚，投影不会读到"行已更新、事件缺失"的中间态（ARCH-04）。
pub async fn upsert_chapter_with_event(pool: &SqlitePool, row: &ChapterRow) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = upsert_chapter_with_event_in_tx(&mut tx, row).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`upsert_chapter_with_event`] 的事务内实现：传入已开启事务的连接
/// （`&mut *tx`），业务行写入与事件追加都在该事务上执行，不在内部提交。
pub async fn upsert_chapter_with_event_in_tx(
    conn: &mut SqliteConnection,
    row: &ChapterRow,
) -> Result<()> {
    upsert_chapter_in_tx(conn, row).await?;

    let expected_version =
        crate::EventStore::aggregate_version_in_tx(conn, AggregateId(row.novel_id.0)).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id: row.novel_id,
        aggregate_id: AggregateId(row.novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::ChapterUpserted,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "chapter_id": row.chapter_id,
            "novel_id": row.novel_id,
            "chapter_number": row.chapter_index,
            "title": row.title,
            "status": row.status,
            "draft": row.draft,
            "content": row.content,
            "annotations": serde_json::from_str::<serde_json::Value>(&row.annotations_json)?,
            "word_count": row.word_count,
            "length_target_min": row.length_target_min,
            "length_target_max": row.length_target_max,
            "published_at": row.published_at,
            "plan": row.plan_json.as_deref().map(parse_json_or_string).transpose()?,
            "body": row.body_json.as_deref().map(parse_json_or_string).transpose()?,
            "final_verdict": row.final_verdict,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "chapter:{}:{}:event-v{}",
            row.novel_id.0, row.chapter_id.0, next_version
        ),
        created_at: OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

/// 硬删除章节及其子表记录，并追加 `ChapterDeleted` 领域事件（BIZ-07）。
///
/// 子表清理与章节行删除、事件追加共享同一个 SQLite 事务（ARCH-04）：
/// 任一步失败整体回滚。需要清理的子表为持有 `FOREIGN KEY(chapter_id)
/// REFERENCES chapters(chapter_id)` 的 `chapter_snapshots`、`chapter_anchor`、
/// `deviation_log`，以及 `master_outline_snapshots.triggered_by_chapter`；
/// `interventions`、`revision_requests` 仅逻辑引用章节（无外键约束），作为
/// 审计记录保留。
///
/// 返回 `Ok(false)` 表示章节不存在（调用方据此映射 404），此时不写任何数据。
pub async fn delete_chapter_with_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    chapter_id: ChapterId,
) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let result = delete_chapter_with_event_in_tx(&mut tx, novel_id, chapter_id).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`delete_chapter_with_event`] 的事务内实现：传入已开启事务的连接
/// （`&mut *tx`），不在内部提交。
pub async fn delete_chapter_with_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    chapter_id: ChapterId,
) -> Result<bool> {
    // 事务内先读取章节，作为 404 判定与事件 payload 的来源，避免依赖
    // 删除后不可得的行数据。
    let Some(chapter) = load_chapter_by_id_in_tx(conn, novel_id, chapter_id).await? else {
        return Ok(false);
    };

    // 先清子表再删主行：外键开启（PRAGMA foreign_keys = ON）时，
    // 保留任何引用行都会让章节删除失败。
    sqlx::query("DELETE FROM chapter_snapshots WHERE chapter_id = ?")
        .bind(chapter_id.0.to_string())
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM chapter_anchor WHERE chapter_id = ?")
        .bind(chapter_id.0.to_string())
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM deviation_log WHERE chapter_id = ?")
        .bind(chapter_id.0.to_string())
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM master_outline_snapshots WHERE triggered_by_chapter = ?")
        .bind(chapter_id.0.to_string())
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM chapters WHERE chapter_id = ? AND novel_id = ?")
        .bind(chapter_id.0.to_string())
        .bind(novel_id.0.to_string())
        .execute(&mut *conn)
        .await?;

    let expected_version =
        crate::EventStore::aggregate_version_in_tx(conn, AggregateId(novel_id.0)).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id: AggregateId(novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::ChapterDeleted,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "chapter_id": chapter.chapter_id,
            "novel_id": chapter.novel_id,
            "chapter_number": chapter.chapter_index,
            "title": chapter.title,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "chapter-deleted:{}:{}:event-v{}",
            novel_id.0, chapter_id.0, next_version
        ),
        created_at: OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await?;

    Ok(true)
}

async fn load_chapter_by_id_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    chapter_id: ChapterId,
) -> Result<Option<ChapterRow>> {
    let row = sqlx::query(
        r#"
        SELECT chapter_id, novel_id, chapter_index, title, status,
               draft, content, annotations_json, word_count, length_target_min,
               length_target_max, plan_json, body_json, final_verdict, published_at
        FROM chapters
        WHERE novel_id = ? AND chapter_id = ?
        "#,
    )
    .bind(novel_id.0.to_string())
    .bind(chapter_id.0.to_string())
    .fetch_optional(&mut *conn)
    .await?;
    row.map(row_to_chapter).transpose()
}

fn parse_json_or_string(raw: &str) -> Result<serde_json::Value> {
    Ok(serde_json::from_str(raw).unwrap_or_else(|_| serde_json::Value::String(raw.to_owned())))
}

pub async fn load_chapter(
    pool: &SqlitePool,
    novel_id: NovelId,
    chapter_index: u32,
) -> Result<Option<ChapterRow>> {
    let row = sqlx::query(
        r#"
        SELECT chapter_id, novel_id, chapter_index, title, status,
               draft, content, annotations_json, word_count, length_target_min,
               length_target_max, plan_json, body_json, final_verdict, published_at
        FROM chapters
        WHERE novel_id = ? AND chapter_index = ?
        "#,
    )
    .bind(novel_id.0.to_string())
    .bind(chapter_index as i64)
    .fetch_optional(pool)
    .await?;
    row.map(row_to_chapter).transpose()
}

pub async fn load_chapter_by_id(
    pool: &SqlitePool,
    novel_id: NovelId,
    chapter_id: ChapterId,
) -> Result<Option<ChapterRow>> {
    let row = sqlx::query(
        r#"
        SELECT chapter_id, novel_id, chapter_index, title, status,
               draft, content, annotations_json, word_count, length_target_min,
               length_target_max, plan_json, body_json, final_verdict, published_at
        FROM chapters
        WHERE novel_id = ? AND chapter_id = ?
        "#,
    )
    .bind(novel_id.0.to_string())
    .bind(chapter_id.0.to_string())
    .fetch_optional(pool)
    .await?;
    row.map(row_to_chapter).transpose()
}

pub async fn load_chapter_by_chapter_id(
    pool: &SqlitePool,
    chapter_id: ChapterId,
) -> Result<Option<ChapterRow>> {
    let row = sqlx::query(
        r#"
        SELECT chapter_id, novel_id, chapter_index, title, status,
               draft, content, annotations_json, word_count, length_target_min,
               length_target_max, plan_json, body_json, final_verdict, published_at
        FROM chapters
        WHERE chapter_id = ?
        "#,
    )
    .bind(chapter_id.0.to_string())
    .fetch_optional(pool)
    .await?;
    row.map(row_to_chapter).transpose()
}

pub async fn list_chapters(pool: &SqlitePool, novel_id: NovelId) -> Result<Vec<ChapterRow>> {
    let rows = sqlx::query(
        r#"
        SELECT chapter_id, novel_id, chapter_index, title, status,
               draft, content, annotations_json, word_count, length_target_min,
               length_target_max, plan_json, body_json, final_verdict, published_at
        FROM chapters
        WHERE novel_id = ?
        ORDER BY chapter_index ASC
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(row_to_chapter).collect()
}

pub async fn max_chapter_index(pool: &SqlitePool, novel_id: NovelId) -> Result<Option<u32>> {
    let value: Option<i64> =
        sqlx::query_scalar("SELECT MAX(chapter_index) FROM chapters WHERE novel_id = ?")
            .bind(novel_id.0.to_string())
            .fetch_one(pool)
            .await?;
    Ok(value.map(|v| v as u32))
}

pub async fn insert_chapter_snapshot(pool: &SqlitePool, row: &ChapterSnapshotRow) -> Result<()> {
    let mut conn = pool.acquire().await?;
    insert_chapter_snapshot_in_tx(&mut conn, row).await
}

async fn insert_chapter_snapshot_in_tx(
    conn: &mut SqliteConnection,
    row: &ChapterSnapshotRow,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO chapter_snapshots (
            id, chapter_id, snapshot_type, content, created_at
        )
        VALUES (?, ?, ?, ?, ?)
        "#,
    )
    .bind(row.id.to_string())
    .bind(row.chapter_id.0.to_string())
    .bind(&row.snapshot_type)
    .bind(&row.content)
    .bind(&row.created_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn insert_chapter_snapshot_with_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    row: &ChapterSnapshotRow,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = insert_chapter_snapshot_with_event_in_tx(&mut tx, novel_id, row).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`insert_chapter_snapshot_with_event`] 的事务内实现：传入已开启事务的
/// 连接（`&mut *tx`），不在内部提交。
pub async fn insert_chapter_snapshot_with_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    row: &ChapterSnapshotRow,
) -> Result<()> {
    insert_chapter_snapshot_in_tx(conn, row).await?;

    let expected_version =
        crate::EventStore::aggregate_version_in_tx(conn, AggregateId(novel_id.0)).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id: AggregateId(novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::ChapterSnapshotUpserted,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "id": row.id.to_string(),
            "chapter_id": row.chapter_id,
            "snapshot_type": row.snapshot_type,
            "content": row.content,
            "created_at": row.created_at,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "chapter-snapshot:{}:{}:event-v{}",
            novel_id.0, row.id, next_version
        ),
        created_at: OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

pub async fn list_chapter_snapshots(
    pool: &SqlitePool,
    chapter_id: ChapterId,
) -> Result<Vec<ChapterSnapshotRow>> {
    let rows = sqlx::query(
        r#"
        SELECT id, chapter_id, snapshot_type, content, created_at
        FROM chapter_snapshots
        WHERE chapter_id = ?
        ORDER BY created_at ASC, id ASC
        "#,
    )
    .bind(chapter_id.0.to_string())
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(row_to_snapshot).collect()
}

/// 批量加载多个章节的快照，替代导出路径的逐章查询（消除 N+1）。
/// 全局按 created_at ASC, id ASC 排序，各章节内的相对顺序与
/// `list_chapter_snapshots` 一致。
pub async fn list_chapter_snapshots_for_chapters(
    pool: &SqlitePool,
    chapter_ids: &[ChapterId],
) -> Result<Vec<ChapterSnapshotRow>> {
    if chapter_ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = chapter_ids
        .iter()
        .map(|_| "?")
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        r#"
        SELECT id, chapter_id, snapshot_type, content, created_at
        FROM chapter_snapshots
        WHERE chapter_id IN ({placeholders})
        ORDER BY created_at ASC, id ASC
        "#
    );
    let mut query = sqlx::query(&sql);
    for chapter_id in chapter_ids {
        query = query.bind(chapter_id.0.to_string());
    }
    let rows = query.fetch_all(pool).await?;
    rows.into_iter().map(row_to_snapshot).collect()
}

fn row_to_chapter(row: sqlx::sqlite::SqliteRow) -> Result<ChapterRow> {
    Ok(ChapterRow {
        chapter_id: ChapterId(uuid::Uuid::parse_str(
            &row.try_get::<String, _>("chapter_id")?,
        )?),
        novel_id: NovelId(uuid::Uuid::parse_str(
            &row.try_get::<String, _>("novel_id")?,
        )?),
        chapter_index: row.try_get::<i64, _>("chapter_index")? as u32,
        title: row.try_get("title")?,
        status: row.try_get("status")?,
        draft: row.try_get("draft")?,
        content: row.try_get("content")?,
        annotations_json: row.try_get("annotations_json")?,
        word_count: row.try_get::<i64, _>("word_count")? as u32,
        length_target_min: row
            .try_get::<Option<i64>, _>("length_target_min")?
            .map(|v| v as u32),
        length_target_max: row
            .try_get::<Option<i64>, _>("length_target_max")?
            .map(|v| v as u32),
        plan_json: row.try_get("plan_json")?,
        body_json: row.try_get("body_json")?,
        final_verdict: row.try_get("final_verdict")?,
        published_at: row.try_get("published_at")?,
    })
}

fn row_to_snapshot(row: sqlx::sqlite::SqliteRow) -> Result<ChapterSnapshotRow> {
    Ok(ChapterSnapshotRow {
        id: uuid::Uuid::parse_str(&row.try_get::<String, _>("id")?)?,
        chapter_id: ChapterId(uuid::Uuid::parse_str(
            &row.try_get::<String, _>("chapter_id")?,
        )?),
        snapshot_type: row.try_get("snapshot_type")?,
        content: row.try_get("content")?,
        created_at: row.try_get("created_at")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(novel_id: NovelId, index: u32, title: &str) -> ChapterRow {
        ChapterRow {
            chapter_id: ChapterId::new(),
            novel_id,
            chapter_index: index,
            title: title.to_owned(),
            status: "planned".to_owned(),
            plan_json: None,
            body_json: None,
            final_verdict: None,
            draft: None,
            content: None,
            annotations_json: "[]".to_owned(),
            word_count: 0,
            length_target_min: None,
            length_target_max: None,
            published_at: None,
        }
    }

    #[tokio::test]
    async fn upsert_then_load_roundtrips() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter = row(novel_id, 1, "第一章");
        upsert_chapter(&pool, &chapter).await.unwrap();

        let loaded = load_chapter(&pool, novel_id, 1).await.unwrap().unwrap();
        assert_eq!(loaded, chapter);
    }

    #[tokio::test]
    async fn upsert_same_index_updates_not_duplicates() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let mut chapter = row(novel_id, 1, "草稿标题");
        upsert_chapter(&pool, &chapter).await.unwrap();
        chapter.title = "终稿标题".to_owned();
        chapter.status = "published".to_owned();
        upsert_chapter(&pool, &chapter).await.unwrap();

        let all = list_chapters(&pool, novel_id).await.unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].title, "终稿标题");
        assert_eq!(all[0].status, "published");
    }

    #[tokio::test]
    async fn list_chapters_orders_by_index() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        upsert_chapter(&pool, &row(novel_id, 3, "三"))
            .await
            .unwrap();
        upsert_chapter(&pool, &row(novel_id, 1, "一"))
            .await
            .unwrap();
        upsert_chapter(&pool, &row(novel_id, 2, "二"))
            .await
            .unwrap();

        let all = list_chapters(&pool, novel_id).await.unwrap();
        let indices: Vec<u32> = all.iter().map(|c| c.chapter_index).collect();
        assert_eq!(indices, vec![1, 2, 3]);
    }

    #[tokio::test]
    async fn max_chapter_index_reports_highest_or_none() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        assert_eq!(max_chapter_index(&pool, novel_id).await.unwrap(), None);
        upsert_chapter(&pool, &row(novel_id, 1, "一"))
            .await
            .unwrap();
        upsert_chapter(&pool, &row(novel_id, 5, "五"))
            .await
            .unwrap();
        assert_eq!(max_chapter_index(&pool, novel_id).await.unwrap(), Some(5));
    }

    #[tokio::test]
    async fn chapters_are_scoped_per_novel() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_a = NovelId::new();
        let novel_b = NovelId::new();
        upsert_chapter(&pool, &row(novel_a, 1, "A1")).await.unwrap();
        upsert_chapter(&pool, &row(novel_b, 1, "B1")).await.unwrap();
        assert_eq!(list_chapters(&pool, novel_a).await.unwrap().len(), 1);
        assert_eq!(list_chapters(&pool, novel_b).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn v2_chapter_fields_roundtrip() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let mut chapter = row(novel_id, 1, "第一章 觉醒");
        chapter.draft = Some("用户草稿".to_owned());
        chapter.content = Some("成品正文".to_owned());
        chapter.annotations_json = r#"[{"id":"ann_1","severity":"fatal"}]"#.to_owned();
        chapter.word_count = 4321;
        chapter.length_target_min = Some(7000);
        chapter.length_target_max = Some(10000);
        chapter.published_at = Some("2026-07-01T12:00:00Z".to_owned());

        upsert_chapter(&pool, &chapter).await.unwrap();

        let loaded = load_chapter(&pool, novel_id, 1).await.unwrap().unwrap();
        assert_eq!(loaded.draft.as_deref(), Some("用户草稿"));
        assert_eq!(loaded.content.as_deref(), Some("成品正文"));
        assert_eq!(
            loaded.annotations_json,
            r#"[{"id":"ann_1","severity":"fatal"}]"#
        );
        assert_eq!(loaded.word_count, 4321);
        assert_eq!(loaded.length_target_min, Some(7000));
        assert_eq!(loaded.length_target_max, Some(10000));
        assert_eq!(loaded.published_at.as_deref(), Some("2026-07-01T12:00:00Z"));
    }

    #[tokio::test]
    async fn chapter_eventized_upsert_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let mut chapter = row(novel_id, 1, "第一章 觉醒");
        chapter.status = "published".to_owned();
        chapter.draft = Some("用户草稿".to_owned());
        chapter.content = Some("成品正文".to_owned());
        chapter.annotations_json = r#"[{"id":"ann_1","severity":"world_rule"}]"#.to_owned();
        chapter.word_count = 4321;
        chapter.length_target_min = Some(7000);
        chapter.length_target_max = Some(10000);
        chapter.published_at = Some("2026-07-01T12:00:00Z".to_owned());

        upsert_chapter_with_event(&pool, &chapter).await.unwrap();

        assert_eq!(
            load_chapter(&pool, novel_id, 1).await.unwrap(),
            Some(chapter.clone())
        );
        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::ChapterUpserted
            })
            .expect("chapter upsert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["title"], "第一章 觉醒");
        assert_eq!(
            event.payload_json["annotations"][0]["severity"],
            "world_rule"
        );
        assert_eq!(event.payload_json["word_count"], 4321);
    }

    #[tokio::test]
    async fn load_chapter_by_id_is_scoped_to_novel() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_a = NovelId::new();
        let novel_b = NovelId::new();
        let chapter = row(novel_a, 1, "A1");
        upsert_chapter(&pool, &chapter).await.unwrap();

        let loaded = load_chapter_by_id(&pool, novel_a, chapter.chapter_id)
            .await
            .unwrap();
        let missing = load_chapter_by_id(&pool, novel_b, chapter.chapter_id)
            .await
            .unwrap();

        assert_eq!(loaded.unwrap().title, "A1");
        assert!(missing.is_none());
    }

    #[tokio::test]
    async fn load_chapter_by_chapter_id_returns_owning_novel() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter = row(novel_id, 1, "A1");
        upsert_chapter(&pool, &chapter).await.unwrap();

        let loaded = load_chapter_by_chapter_id(&pool, chapter.chapter_id)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(loaded.chapter_id, chapter.chapter_id);
        assert_eq!(loaded.novel_id, novel_id);
        assert_eq!(loaded.title, "A1");
    }

    #[tokio::test]
    async fn chapter_snapshots_roundtrip_in_created_order() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter = row(novel_id, 1, "第一章");
        upsert_chapter(&pool, &chapter).await.unwrap();
        let pre = ChapterSnapshotRow {
            id: uuid::Uuid::now_v7(),
            chapter_id: chapter.chapter_id,
            snapshot_type: "pre_revise".to_owned(),
            content: "旧正文".to_owned(),
            created_at: "2026-07-01T12:00:00Z".to_owned(),
        };
        let post = ChapterSnapshotRow {
            id: uuid::Uuid::now_v7(),
            chapter_id: chapter.chapter_id,
            snapshot_type: "post_revise".to_owned(),
            content: "新正文".to_owned(),
            created_at: "2026-07-01T12:01:00Z".to_owned(),
        };

        insert_chapter_snapshot(&pool, &post).await.unwrap();
        insert_chapter_snapshot(&pool, &pre).await.unwrap();

        let snapshots = list_chapter_snapshots(&pool, chapter.chapter_id)
            .await
            .unwrap();
        assert_eq!(snapshots.len(), 2);
        assert_eq!(snapshots[0].snapshot_type, "pre_revise");
        assert_eq!(snapshots[0].content, "旧正文");
        assert_eq!(snapshots[1].snapshot_type, "post_revise");
        assert_eq!(snapshots[1].content, "新正文");
    }

    #[tokio::test]
    async fn list_chapter_snapshots_for_chapters_batches_and_keeps_order() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter_one = row(novel_id, 1, "一");
        let chapter_two = row(novel_id, 2, "二");
        upsert_chapter(&pool, &chapter_one).await.unwrap();
        upsert_chapter(&pool, &chapter_two).await.unwrap();
        let make_snapshot =
            |chapter_id: ChapterId, snapshot_type: &str, created_at: &str| ChapterSnapshotRow {
                id: uuid::Uuid::now_v7(),
                chapter_id,
                snapshot_type: snapshot_type.to_owned(),
                content: "正文".to_owned(),
                created_at: created_at.to_owned(),
            };
        let one_late = make_snapshot(
            chapter_one.chapter_id,
            "post_revise",
            "2026-07-02T00:00:00Z",
        );
        let one_early = make_snapshot(chapter_one.chapter_id, "pre_revise", "2026-07-01T00:00:00Z");
        let two_only = make_snapshot(chapter_two.chapter_id, "pre_revise", "2026-07-01T12:00:00Z");
        // 乱序插入，验证查询仍按 created_at 升序返回。
        for snapshot in [&one_late, &two_only, &one_early] {
            insert_chapter_snapshot(&pool, snapshot).await.unwrap();
        }

        let snapshots = list_chapter_snapshots_for_chapters(
            &pool,
            &[
                chapter_one.chapter_id,
                chapter_two.chapter_id,
                chapter_one.chapter_id,
            ],
        )
        .await
        .unwrap();

        // 全量返回且按 created_at ASC 排序；重复章节 ID 不会重复取数。
        let types: Vec<&str> = snapshots
            .iter()
            .map(|snapshot| snapshot.snapshot_type.as_str())
            .collect();
        assert_eq!(types, vec!["pre_revise", "pre_revise", "post_revise"]);
        assert_eq!(snapshots[0].chapter_id, chapter_one.chapter_id);
        assert_eq!(snapshots[1].chapter_id, chapter_two.chapter_id);
        assert_eq!(snapshots[2].chapter_id, chapter_one.chapter_id);

        // 空入参直接返回空结果。
        assert!(list_chapter_snapshots_for_chapters(&pool, &[])
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn chapter_snapshot_eventized_insert_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter = row(novel_id, 1, "第一章");
        upsert_chapter(&pool, &chapter).await.unwrap();
        let snapshot = ChapterSnapshotRow {
            id: uuid::Uuid::now_v7(),
            chapter_id: chapter.chapter_id,
            snapshot_type: "post_revise".to_owned(),
            content: "新正文".to_owned(),
            created_at: "2026-07-01T12:01:00Z".to_owned(),
        };

        insert_chapter_snapshot_with_event(&pool, novel_id, &snapshot)
            .await
            .unwrap();

        assert_eq!(
            list_chapter_snapshots(&pool, chapter.chapter_id)
                .await
                .unwrap(),
            vec![snapshot.clone()]
        );
        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type
                    == novelforge_core::events::DomainEventType::ChapterSnapshotUpserted
            })
            .expect("chapter snapshot insert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["snapshot_type"], "post_revise");
        assert_eq!(event.payload_json["content"], "新正文");
    }

    #[tokio::test]
    async fn upsert_chapter_with_event_rolls_back_chapter_row_when_event_append_fails() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let event_store = crate::EventStore::new(pool.clone());

        // 预置事件流：单条 v1 事件，其幂等键恰好等于 upsert_chapter_with_event
        // 在空聚合 + 该章节下将生成的键（expected_version=1 → next=2），且
        // event_id 必然不同，使第二步事件追加命中幂等冲突而必然失败，用于
        // 验证第一步章节行写入随之回滚。
        let chapter = row(novel_id, 1, "第一章 觉醒");
        let conflict_key = format!(
            "chapter:{}:{}:event-v{}",
            novel_id.0, chapter.chapter_id.0, 2
        );
        let seed = EventEnvelope {
            event_id: EventId::new(),
            novel_id,
            aggregate_id: AggregateId(novel_id.0),
            aggregate_version: 1,
            event_type: DomainEventType::ChapterUpserted,
            payload_schema_version: 1,
            payload_json: serde_json::json!({ "seed": 1 }),
            actor: Actor::User,
            causation_id: None,
            correlation_id: CorrelationId::new(),
            idempotency_key: conflict_key,
            created_at: OffsetDateTime::now_utc(),
        };
        event_store.append(&seed, 0).await.unwrap();

        let error = upsert_chapter_with_event(&pool, &chapter)
            .await
            .expect_err("idempotency conflict in event append must fail the whole transaction");
        assert!(error.to_string().contains("idempotency key already used"));

        // 事务化后单个函数内部要么两表都写、要么都不写：
        // 章节行随失败的事件追加一并回滚，事件流保持原样。
        assert!(load_chapter(&pool, novel_id, 1).await.unwrap().is_none());
        assert_eq!(event_store.count_events(novel_id).await.unwrap(), 1);
    }

    /// 建立 master_outline → arcs → master_beats 外键链，返回 beat_id，
    /// 供 chapter_anchor / deviation_log / master_outline_snapshots 测试造数。
    async fn seed_outline_beat(pool: &SqlitePool) -> uuid::Uuid {
        let outline_id = uuid::Uuid::now_v7();
        let arc_id = uuid::Uuid::now_v7();
        let beat_id = uuid::Uuid::now_v7();
        sqlx::query(
            r#"
            INSERT INTO master_outline (id, novel_id, version, title, premise, ending_anchor, status, created_at, updated_at)
            VALUES (?, ?, 1, '总纲', '前提', '结局', 'active', '2026-07-01T00:00:00Z', '2026-07-01T00:00:00Z')
            "#,
        )
        .bind(outline_id.to_string())
        .bind(uuid::Uuid::now_v7().to_string())
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            r#"
            INSERT INTO arcs (id, outline_id, arc_index, title, summary, status, created_at, updated_at)
            VALUES (?, ?, 1, '第一卷', '概要', 'active', '2026-07-01T00:00:00Z', '2026-07-01T00:00:00Z')
            "#,
        )
        .bind(arc_id.to_string())
        .bind(outline_id.to_string())
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            r#"
            INSERT INTO master_beats (id, arc_id, beat_type, anchored, intensity, summary, sort_order, created_at, updated_at)
            VALUES (?, ?, 'opening', 0, 0.5, '拍点', 0, '2026-07-01T00:00:00Z', '2026-07-01T00:00:00Z')
            "#,
        )
        .bind(beat_id.to_string())
        .bind(arc_id.to_string())
        .execute(pool)
        .await
        .unwrap();
        beat_id
    }

    #[tokio::test]
    async fn delete_chapter_removes_row_children_and_records_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter = row(novel_id, 1, "第一章 觉醒");
        upsert_chapter(&pool, &chapter).await.unwrap();
        let beat_id = seed_outline_beat(&pool).await;

        // 造齐四类子表数据：快照、锚点、偏差、总纲快照（triggered_by_chapter）。
        insert_chapter_snapshot(
            &pool,
            &ChapterSnapshotRow {
                id: uuid::Uuid::now_v7(),
                chapter_id: chapter.chapter_id,
                snapshot_type: "post_revise".to_owned(),
                content: "正文".to_owned(),
                created_at: "2026-07-01T12:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        sqlx::query(
            r#"
            INSERT INTO chapter_anchor (id, chapter_id, beat_id, created_at)
            VALUES (?, ?, ?, '2026-07-01T12:00:00Z')
            "#,
        )
        .bind(uuid::Uuid::now_v7().to_string())
        .bind(chapter.chapter_id.0.to_string())
        .bind(beat_id.to_string())
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            r#"
            INSERT INTO deviation_log (id, chapter_id, beat_id, severity, category, description, resolution, created_at)
            VALUES (?, ?, ?, 'important', 'BeatMissed', '偏离拍点', 'open', '2026-07-01T12:00:00Z')
            "#,
        )
        .bind(uuid::Uuid::now_v7().to_string())
        .bind(chapter.chapter_id.0.to_string())
        .bind(beat_id.to_string())
        .execute(&pool)
        .await
        .unwrap();
        let outline_id: String = sqlx::query_scalar("SELECT id FROM master_outline LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        sqlx::query(
            r#"
            INSERT INTO master_outline_snapshots (id, outline_id, snapshot_type, triggered_by_chapter, outline_json, created_at)
            VALUES (?, ?, 'post_publish', ?, '{}', '2026-07-01T12:00:00Z')
            "#,
        )
        .bind(uuid::Uuid::now_v7().to_string())
        .bind(&outline_id)
        .bind(chapter.chapter_id.0.to_string())
        .execute(&pool)
        .await
        .unwrap();

        let deleted = delete_chapter_with_event(&pool, novel_id, chapter.chapter_id)
            .await
            .unwrap();
        assert!(deleted);

        // 列表、快照、偏差（及锚点/总纲快照）均不再包含该章节数据。
        assert!(list_chapters(&pool, novel_id).await.unwrap().is_empty());
        assert!(list_chapter_snapshots(&pool, chapter.chapter_id)
            .await
            .unwrap()
            .is_empty());
        for (sql, label) in [
            (
                "SELECT COUNT(*) FROM chapter_anchor WHERE chapter_id = ?",
                "锚点",
            ),
            (
                "SELECT COUNT(*) FROM deviation_log WHERE chapter_id = ?",
                "偏差",
            ),
            (
                "SELECT COUNT(*) FROM master_outline_snapshots WHERE triggered_by_chapter = ?",
                "总纲快照",
            ),
        ] {
            let remaining: i64 = sqlx::query_scalar(sql)
                .bind(chapter.chapter_id.0.to_string())
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(remaining, 0, "{label} 记录应随章节一并删除");
        }

        // ChapterDeleted 领域事件存在且携带章节标识。
        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::ChapterDeleted
            })
            .expect("chapter delete should write a domain event");
        assert_eq!(
            event.payload_json["chapter_id"],
            chapter.chapter_id.0.to_string()
        );
        assert_eq!(event.payload_json["chapter_number"], 1);
        assert_eq!(event.payload_json["title"], "第一章 觉醒");
    }

    #[tokio::test]
    async fn delete_chapter_keeps_other_novels_and_chapters_intact() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_a = NovelId::new();
        let novel_b = NovelId::new();
        let chapter_a1 = row(novel_a, 1, "A1");
        let chapter_a2 = row(novel_a, 2, "A2");
        let chapter_b1 = row(novel_b, 1, "B1");
        for chapter in [&chapter_a1, &chapter_a2, &chapter_b1] {
            upsert_chapter(&pool, chapter).await.unwrap();
        }

        // 用 A 小说的 novel_id 删 B 小说的章节：作用域不匹配时不得误删。
        let cross_novel = delete_chapter_with_event(&pool, novel_a, chapter_b1.chapter_id)
            .await
            .unwrap();
        assert!(!cross_novel);
        assert_eq!(list_chapters(&pool, novel_b).await.unwrap().len(), 1);

        let deleted = delete_chapter_with_event(&pool, novel_a, chapter_a2.chapter_id)
            .await
            .unwrap();
        assert!(deleted);

        let remaining = list_chapters(&pool, novel_a).await.unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].chapter_id, chapter_a1.chapter_id);
        // 其他章节的事件不受影响，ChapterDeleted 仅记录被删章节。
        let events = crate::EventStore::new(pool)
            .load_all(novel_a)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::ChapterDeleted
                && event.payload_json["chapter_id"] == chapter_a2.chapter_id.0.to_string()
        }));
    }

    #[tokio::test]
    async fn delete_chapter_missing_returns_false_without_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let missing_chapter_id = ChapterId::new();

        let deleted = delete_chapter_with_event(&pool, novel_id, missing_chapter_id)
            .await
            .unwrap();
        assert!(!deleted);

        // 404 路径不产生任何领域事件。
        assert_eq!(
            crate::EventStore::new(pool.clone())
                .count_events(novel_id)
                .await
                .unwrap(),
            0
        );
    }
}
