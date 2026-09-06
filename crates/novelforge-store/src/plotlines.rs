use anyhow::Result;
use novelforge_core::events::{Actor, DomainEventType, EventEnvelope};
use novelforge_core::ids::{AggregateId, CorrelationId, EventId};
use novelforge_core::ids::{ChapterId, NovelId};
use sqlx::{Row, SqliteConnection, SqlitePool};

#[derive(Debug, Clone, PartialEq)]
pub struct PlotLineRow {
    pub id: uuid::Uuid,
    pub novel_id: NovelId,
    pub name: String,
    pub line_type: String,
    pub priority: u32,
    pub status: String,
    pub last_chapter_progressed: Option<u32>,
    pub forget_risk_score: f64,
    pub notes_json: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviationLogRow {
    pub id: uuid::Uuid,
    pub chapter_id: ChapterId,
    pub beat_id: uuid::Uuid,
    pub severity: String,
    pub category: String,
    pub description: String,
    pub resolution: String,
    pub resolved_at: Option<String>,
    pub created_at: String,
}

pub async fn upsert_plot_line(pool: &SqlitePool, row: &PlotLineRow) -> Result<()> {
    let mut conn = pool.acquire().await?;
    upsert_plot_line_in_tx(&mut conn, row).await
}

async fn upsert_plot_line_in_tx(conn: &mut SqliteConnection, row: &PlotLineRow) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO plot_lines (
            id, novel_id, name, type, priority, status,
            last_chapter_progressed, forget_risk_score, notes_json
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            name = excluded.name,
            type = excluded.type,
            priority = excluded.priority,
            status = excluded.status,
            last_chapter_progressed = excluded.last_chapter_progressed,
            forget_risk_score = excluded.forget_risk_score,
            notes_json = excluded.notes_json
        "#,
    )
    .bind(row.id.to_string())
    .bind(row.novel_id.0.to_string())
    .bind(&row.name)
    .bind(&row.line_type)
    .bind(row.priority as i64)
    .bind(&row.status)
    .bind(row.last_chapter_progressed.map(|value| value as i64))
    .bind(row.forget_risk_score)
    .bind(&row.notes_json)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn upsert_plot_line_with_event(pool: &SqlitePool, row: &PlotLineRow) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = upsert_plot_line_with_event_in_tx(&mut tx, row).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`upsert_plot_line_with_event`] 的事务内实现：传入已开启事务的连接
/// （`&mut *tx`），不在内部提交。
pub async fn upsert_plot_line_with_event_in_tx(
    conn: &mut SqliteConnection,
    row: &PlotLineRow,
) -> Result<()> {
    upsert_plot_line_in_tx(conn, row).await?;

    let expected_version =
        crate::EventStore::aggregate_version_in_tx(conn, AggregateId(row.novel_id.0)).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id: row.novel_id,
        aggregate_id: AggregateId(row.novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::PlotLineUpserted,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "id": row.id.to_string(),
            "novel_id": row.novel_id,
            "name": row.name,
            "type": row.line_type,
            "priority": row.priority,
            "status": row.status,
            "last_chapter_progressed": row.last_chapter_progressed,
            "forget_risk_score": row.forget_risk_score,
            "notes": serde_json::from_str::<serde_json::Value>(&row.notes_json)?,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "plot-line:{}:{}:event-v{}",
            row.novel_id.0, row.id, next_version
        ),
        created_at: time::OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

pub async fn list_plot_lines(pool: &SqlitePool, novel_id: NovelId) -> Result<Vec<PlotLineRow>> {
    let rows = sqlx::query(
        r#"
        SELECT id, novel_id, name, type, priority, status,
               last_chapter_progressed, forget_risk_score, notes_json
        FROM plot_lines
        WHERE novel_id = ?
        ORDER BY priority DESC, name ASC
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(row_to_plot_line).collect()
}

pub async fn insert_deviation_log(pool: &SqlitePool, row: &DeviationLogRow) -> Result<()> {
    let mut conn = pool.acquire().await?;
    insert_deviation_log_in_tx(&mut conn, row).await
}

async fn insert_deviation_log_in_tx(
    conn: &mut SqliteConnection,
    row: &DeviationLogRow,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO deviation_log (
            id, chapter_id, beat_id, severity, category, description,
            resolution, resolved_at, created_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(row.id.to_string())
    .bind(row.chapter_id.0.to_string())
    .bind(row.beat_id.to_string())
    .bind(&row.severity)
    .bind(&row.category)
    .bind(&row.description)
    .bind(&row.resolution)
    .bind(&row.resolved_at)
    .bind(&row.created_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn insert_deviation_log_with_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    row: &DeviationLogRow,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = insert_deviation_log_with_event_in_tx(&mut tx, novel_id, row).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`insert_deviation_log_with_event`] 的事务内实现：传入已开启事务的连接
/// （`&mut *tx`），不在内部提交。
pub async fn insert_deviation_log_with_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    row: &DeviationLogRow,
) -> Result<()> {
    insert_deviation_log_in_tx(conn, row).await?;
    record_deviation_log_event_in_tx(conn, novel_id, row).await
}

async fn record_deviation_log_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    row: &DeviationLogRow,
) -> Result<()> {
    let expected_version =
        crate::EventStore::aggregate_version_in_tx(conn, AggregateId(novel_id.0)).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id: AggregateId(novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::DeviationLogUpserted,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "id": row.id.to_string(),
            "chapter_id": row.chapter_id,
            "beat_id": row.beat_id.to_string(),
            "severity": row.severity,
            "category": row.category,
            "description": row.description,
            "resolution": row.resolution,
            "resolved_at": row.resolved_at,
            "created_at": row.created_at,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "deviation-log:{}:{}:event-v{}",
            novel_id.0, row.id, next_version
        ),
        created_at: time::OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

pub async fn resolve_deviation_log(
    pool: &SqlitePool,
    id: uuid::Uuid,
    resolution: &str,
) -> Result<()> {
    let mut conn = pool.acquire().await?;
    resolve_deviation_log_in_tx(&mut conn, id, resolution).await
}

async fn resolve_deviation_log_in_tx(
    conn: &mut SqliteConnection,
    id: uuid::Uuid,
    resolution: &str,
) -> Result<()> {
    let now = now_timestamp();
    sqlx::query(
        r#"
        UPDATE deviation_log
        SET resolution = ?, resolved_at = ?
        WHERE id = ? AND resolution = 'None' AND resolved_at IS NULL
        "#,
    )
    .bind(resolution)
    .bind(now)
    .bind(id.to_string())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 业务行更新与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn resolve_deviation_log_with_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    id: uuid::Uuid,
    resolution: &str,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = resolve_deviation_log_with_event_in_tx(&mut tx, novel_id, id, resolution).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`resolve_deviation_log_with_event`] 的事务内实现：传入已开启事务的
/// 连接（`&mut *tx`），不在内部提交。
pub async fn resolve_deviation_log_with_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    id: uuid::Uuid,
    resolution: &str,
) -> Result<()> {
    resolve_deviation_log_in_tx(conn, id, resolution).await?;
    let row = load_deviation_log_in_tx(conn, id).await?;
    record_deviation_log_event_in_tx(conn, novel_id, &row).await
}

async fn load_deviation_log_in_tx(
    conn: &mut SqliteConnection,
    id: uuid::Uuid,
) -> Result<DeviationLogRow> {
    let row = sqlx::query(
        r#"
        SELECT id, chapter_id, beat_id, severity, category, description,
               resolution, resolved_at, created_at
        FROM deviation_log
        WHERE id = ?
        "#,
    )
    .bind(id.to_string())
    .fetch_one(&mut *conn)
    .await?;
    row_to_deviation(row)
}

pub async fn list_deviations_for_chapter(
    pool: &SqlitePool,
    chapter_id: ChapterId,
) -> Result<Vec<DeviationLogRow>> {
    let rows = sqlx::query(
        r#"
        SELECT id, chapter_id, beat_id, severity, category, description,
               resolution, resolved_at, created_at
        FROM deviation_log
        WHERE chapter_id = ?
        ORDER BY created_at ASC, id ASC
        "#,
    )
    .bind(chapter_id.0.to_string())
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(row_to_deviation).collect()
}

/// 批量加载多个章节的偏差记录，替代导出路径的逐章查询（消除 N+1）。
/// 全局按 created_at ASC, id ASC 排序，各章节内的相对顺序与
/// `list_deviations_for_chapter` 一致。
pub async fn list_deviations_for_chapters(
    pool: &SqlitePool,
    chapter_ids: &[ChapterId],
) -> Result<Vec<DeviationLogRow>> {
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
        SELECT id, chapter_id, beat_id, severity, category, description,
               resolution, resolved_at, created_at
        FROM deviation_log
        WHERE chapter_id IN ({placeholders})
        ORDER BY created_at ASC, id ASC
        "#
    );
    let mut query = sqlx::query(&sql);
    for chapter_id in chapter_ids {
        query = query.bind(chapter_id.0.to_string());
    }
    let rows = query.fetch_all(pool).await?;
    rows.into_iter().map(row_to_deviation).collect()
}

pub async fn list_deviations_for_novel(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Vec<DeviationLogRow>> {
    let rows = sqlx::query(
        r#"
        SELECT d.id, d.chapter_id, d.beat_id, d.severity, d.category, d.description,
               d.resolution, d.resolved_at, d.created_at
        FROM deviation_log d
        JOIN chapters c ON c.chapter_id = d.chapter_id
        WHERE c.novel_id = ?
        ORDER BY d.created_at ASC, d.id ASC
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(row_to_deviation).collect()
}

fn row_to_plot_line(row: sqlx::sqlite::SqliteRow) -> Result<PlotLineRow> {
    Ok(PlotLineRow {
        id: uuid::Uuid::parse_str(&row.try_get::<String, _>("id")?)?,
        novel_id: NovelId(uuid::Uuid::parse_str(
            &row.try_get::<String, _>("novel_id")?,
        )?),
        name: row.try_get("name")?,
        line_type: row.try_get("type")?,
        priority: row.try_get::<i64, _>("priority")? as u32,
        status: row.try_get("status")?,
        last_chapter_progressed: row
            .try_get::<Option<i64>, _>("last_chapter_progressed")?
            .map(|value| value as u32),
        forget_risk_score: row.try_get("forget_risk_score")?,
        notes_json: row.try_get("notes_json")?,
    })
}

fn row_to_deviation(row: sqlx::sqlite::SqliteRow) -> Result<DeviationLogRow> {
    Ok(DeviationLogRow {
        id: uuid::Uuid::parse_str(&row.try_get::<String, _>("id")?)?,
        chapter_id: ChapterId(uuid::Uuid::parse_str(
            &row.try_get::<String, _>("chapter_id")?,
        )?),
        beat_id: uuid::Uuid::parse_str(&row.try_get::<String, _>("beat_id")?)?,
        severity: row.try_get("severity")?,
        category: row.try_get("category")?,
        description: row.try_get("description")?,
        resolution: row.try_get("resolution")?,
        resolved_at: row.try_get("resolved_at")?,
        created_at: row.try_get("created_at")?,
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
    async fn plot_lines_roundtrip_in_priority_order() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let low = PlotLineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            name: "支线".to_owned(),
            line_type: "sub".to_owned(),
            priority: 2,
            status: "active".to_owned(),
            last_chapter_progressed: Some(1),
            forget_risk_score: 0.2,
            notes_json: "[]".to_owned(),
        };
        let high = PlotLineRow {
            id: uuid::Uuid::now_v7(),
            priority: 9,
            name: "主线".to_owned(),
            ..low.clone()
        };

        upsert_plot_line(&pool, &low).await.unwrap();
        upsert_plot_line(&pool, &high).await.unwrap();

        let lines = list_plot_lines(&pool, novel_id).await.unwrap();
        assert_eq!(
            lines.iter().map(|line| line.priority).collect::<Vec<_>>(),
            vec![9, 2]
        );
    }

    #[tokio::test]
    async fn plot_line_eventized_upsert_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let row = PlotLineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            name: "主线推进".to_owned(),
            line_type: "main".to_owned(),
            priority: 9,
            status: "active".to_owned(),
            last_chapter_progressed: Some(3),
            forget_risk_score: 0.4,
            notes_json: r#"["靠近高潮"]"#.to_owned(),
        };

        upsert_plot_line_with_event(&pool, &row).await.unwrap();

        let lines = list_plot_lines(&pool, novel_id).await.unwrap();
        assert_eq!(lines, vec![row.clone()]);

        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::PlotLineUpserted
            })
            .expect("plot line upsert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["name"], "主线推进");
        assert_eq!(event.payload_json["forget_risk_score"], 0.4);
    }

    #[tokio::test]
    async fn deviation_log_roundtrips_for_chapter() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let outline = crate::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: None,
            version: 1,
            title: "总纲".to_owned(),
            premise: "前提".to_owned(),
            ending_anchor: "结局".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_master_outline(&pool, &outline)
            .await
            .unwrap();
        let arc = crate::master_outline::ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: outline.id,
            arc_index: 1,
            title: "第一卷".to_owned(),
            summary: "概要".to_owned(),
            chapter_range_start: Some(1),
            chapter_range_end: Some(10),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_arc(&pool, &arc)
            .await
            .unwrap();
        let beat = crate::master_outline::MasterBeatRow {
            id: uuid::Uuid::now_v7(),
            arc_id: arc.id,
            beat_type: "Setup".to_owned(),
            chapter_slot: Some(1),
            anchored: true,
            intensity: 0.3,
            summary: "觉醒".to_owned(),
            constraints_json: "[]".to_owned(),
            foreshadowing_json: "[]".to_owned(),
            character_refs_json: "[]".to_owned(),
            plotlines_json: "[]".to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 0,
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_master_beat(&pool, &beat)
            .await
            .unwrap();
        let chapter_id = ChapterId::new();
        crate::chapters::upsert_chapter(
            &pool,
            &crate::chapters::ChapterRow {
                chapter_id,
                novel_id,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "published".to_owned(),
                plan_json: None,
                body_json: None,
                final_verdict: None,
                draft: None,
                content: Some("正文".to_owned()),
                annotations_json: "[]".to_owned(),
                word_count: 2,
                length_target_min: None,
                length_target_max: None,
                published_at: None,
            },
        )
        .await
        .unwrap();

        let deviation = DeviationLogRow {
            id: uuid::Uuid::now_v7(),
            chapter_id,
            beat_id: beat.id,
            severity: "Major".to_owned(),
            category: "BeatMissed".to_owned(),
            description: "未兑现觉醒".to_owned(),
            resolution: "None".to_owned(),
            resolved_at: None,
            created_at: "2026-07-01T00:01:00Z".to_owned(),
        };
        insert_deviation_log(&pool, &deviation).await.unwrap();

        assert_eq!(
            list_deviations_for_chapter(&pool, chapter_id)
                .await
                .unwrap(),
            vec![deviation]
        );
    }

    #[tokio::test]
    async fn deviation_log_eventized_insert_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let outline = crate::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: None,
            version: 1,
            title: "总纲".to_owned(),
            premise: "前提".to_owned(),
            ending_anchor: "结局".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_master_outline(&pool, &outline)
            .await
            .unwrap();
        let arc = crate::master_outline::ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: outline.id,
            arc_index: 1,
            title: "第一卷".to_owned(),
            summary: "概要".to_owned(),
            chapter_range_start: Some(1),
            chapter_range_end: Some(10),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_arc(&pool, &arc)
            .await
            .unwrap();
        let beat = crate::master_outline::MasterBeatRow {
            id: uuid::Uuid::now_v7(),
            arc_id: arc.id,
            beat_type: "Setup".to_owned(),
            chapter_slot: Some(1),
            anchored: true,
            intensity: 0.3,
            summary: "觉醒".to_owned(),
            constraints_json: "[]".to_owned(),
            foreshadowing_json: "[]".to_owned(),
            character_refs_json: "[]".to_owned(),
            plotlines_json: "[]".to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 0,
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_master_beat(&pool, &beat)
            .await
            .unwrap();
        let chapter_id = ChapterId::new();
        crate::chapters::upsert_chapter(
            &pool,
            &crate::chapters::ChapterRow {
                chapter_id,
                novel_id,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "published".to_owned(),
                plan_json: None,
                body_json: None,
                final_verdict: None,
                draft: None,
                content: Some("正文".to_owned()),
                annotations_json: "[]".to_owned(),
                word_count: 2,
                length_target_min: None,
                length_target_max: None,
                published_at: None,
            },
        )
        .await
        .unwrap();
        let deviation = DeviationLogRow {
            id: uuid::Uuid::now_v7(),
            chapter_id,
            beat_id: beat.id,
            severity: "Major".to_owned(),
            category: "BeatMissed".to_owned(),
            description: "未兑现觉醒".to_owned(),
            resolution: "None".to_owned(),
            resolved_at: None,
            created_at: "2026-07-01T00:01:00Z".to_owned(),
        };

        insert_deviation_log_with_event(&pool, novel_id, &deviation)
            .await
            .unwrap();

        assert_eq!(
            list_deviations_for_chapter(&pool, chapter_id)
                .await
                .unwrap(),
            vec![deviation.clone()]
        );
        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::DeviationLogUpserted
            })
            .expect("deviation insert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["category"], "BeatMissed");
        assert_eq!(event.payload_json["resolution"], "None");
    }

    #[tokio::test]
    async fn list_deviations_for_novel_scopes_by_chapter_owner() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let other_novel_id = NovelId::new();
        let chapter_id = ChapterId::new();
        let other_chapter_id = ChapterId::new();
        let outline = crate::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: None,
            version: 1,
            title: "总纲".to_owned(),
            premise: "前提".to_owned(),
            ending_anchor: "结局".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_master_outline(&pool, &outline)
            .await
            .unwrap();
        let arc = crate::master_outline::ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: outline.id,
            arc_index: 1,
            title: "第一卷".to_owned(),
            summary: "概要".to_owned(),
            chapter_range_start: Some(1),
            chapter_range_end: Some(10),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_arc(&pool, &arc)
            .await
            .unwrap();
        let beat = crate::master_outline::MasterBeatRow {
            id: uuid::Uuid::now_v7(),
            arc_id: arc.id,
            beat_type: "Setup".to_owned(),
            chapter_slot: Some(1),
            anchored: true,
            intensity: 0.3,
            summary: "觉醒".to_owned(),
            constraints_json: "[]".to_owned(),
            foreshadowing_json: "[]".to_owned(),
            character_refs_json: "[]".to_owned(),
            plotlines_json: "[]".to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 0,
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_master_beat(&pool, &beat)
            .await
            .unwrap();
        for (chapter_id, novel_id, title) in [
            (chapter_id, novel_id, "第一章"),
            (other_chapter_id, other_novel_id, "别的小说"),
        ] {
            crate::chapters::upsert_chapter(
                &pool,
                &crate::chapters::ChapterRow {
                    chapter_id,
                    novel_id,
                    chapter_index: 1,
                    title: title.to_owned(),
                    status: "published".to_owned(),
                    plan_json: None,
                    body_json: None,
                    final_verdict: None,
                    draft: None,
                    content: Some("正文".to_owned()),
                    annotations_json: "[]".to_owned(),
                    word_count: 2,
                    length_target_min: None,
                    length_target_max: None,
                    published_at: None,
                },
            )
            .await
            .unwrap();
        }

        let deviation = DeviationLogRow {
            id: uuid::Uuid::now_v7(),
            chapter_id,
            beat_id: beat.id,
            severity: "Major".to_owned(),
            category: "BeatMissed".to_owned(),
            description: "未兑现觉醒".to_owned(),
            resolution: "None".to_owned(),
            resolved_at: None,
            created_at: "2026-07-01T00:01:00Z".to_owned(),
        };
        let other_deviation = DeviationLogRow {
            id: uuid::Uuid::now_v7(),
            chapter_id: other_chapter_id,
            created_at: "2026-07-01T00:02:00Z".to_owned(),
            ..deviation.clone()
        };
        insert_deviation_log(&pool, &deviation).await.unwrap();
        insert_deviation_log(&pool, &other_deviation).await.unwrap();

        assert_eq!(
            list_deviations_for_novel(&pool, novel_id).await.unwrap(),
            vec![deviation]
        );
    }

    #[tokio::test]
    async fn list_deviations_for_chapters_batches_and_keeps_order() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter_one = ChapterId::new();
        let chapter_two = ChapterId::new();
        let outline = crate::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: None,
            version: 1,
            title: "总纲".to_owned(),
            premise: "前提".to_owned(),
            ending_anchor: "结局".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_master_outline(&pool, &outline)
            .await
            .unwrap();
        let arc = crate::master_outline::ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: outline.id,
            arc_index: 1,
            title: "第一卷".to_owned(),
            summary: "概要".to_owned(),
            chapter_range_start: Some(1),
            chapter_range_end: Some(10),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_arc(&pool, &arc)
            .await
            .unwrap();
        let beat = crate::master_outline::MasterBeatRow {
            id: uuid::Uuid::now_v7(),
            arc_id: arc.id,
            beat_type: "Setup".to_owned(),
            chapter_slot: Some(1),
            anchored: true,
            intensity: 0.3,
            summary: "觉醒".to_owned(),
            constraints_json: "[]".to_owned(),
            foreshadowing_json: "[]".to_owned(),
            character_refs_json: "[]".to_owned(),
            plotlines_json: "[]".to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 0,
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_master_beat(&pool, &beat)
            .await
            .unwrap();
        for (chapter_id, index) in [(chapter_one, 1), (chapter_two, 2)] {
            crate::chapters::upsert_chapter(
                &pool,
                &crate::chapters::ChapterRow {
                    chapter_id,
                    novel_id,
                    chapter_index: index,
                    title: format!("第{index}章"),
                    status: "published".to_owned(),
                    plan_json: None,
                    body_json: None,
                    final_verdict: None,
                    draft: None,
                    content: Some("正文".to_owned()),
                    annotations_json: "[]".to_owned(),
                    word_count: 2,
                    length_target_min: None,
                    length_target_max: None,
                    published_at: None,
                },
            )
            .await
            .unwrap();
        }

        let one_early = DeviationLogRow {
            id: uuid::Uuid::now_v7(),
            chapter_id: chapter_one,
            beat_id: beat.id,
            severity: "Major".to_owned(),
            category: "BeatMissed".to_owned(),
            description: "第一章早".to_owned(),
            resolution: "None".to_owned(),
            resolved_at: None,
            created_at: "2026-07-01T00:01:00Z".to_owned(),
        };
        let one_late = DeviationLogRow {
            id: uuid::Uuid::now_v7(),
            chapter_id: chapter_one,
            beat_id: beat.id,
            severity: "Minor".to_owned(),
            category: "PacingDrift".to_owned(),
            description: "第一章晚".to_owned(),
            resolution: "None".to_owned(),
            resolved_at: None,
            created_at: "2026-07-02T00:01:00Z".to_owned(),
        };
        let two_only = DeviationLogRow {
            id: uuid::Uuid::now_v7(),
            chapter_id: chapter_two,
            beat_id: beat.id,
            severity: "Major".to_owned(),
            category: "BeatMissed".to_owned(),
            description: "第二章".to_owned(),
            resolution: "None".to_owned(),
            resolved_at: None,
            created_at: "2026-07-01T12:00:00Z".to_owned(),
        };
        // 乱序插入，验证批量查询仍按 created_at ASC, id ASC 排序。
        for deviation in [&one_late, &two_only, &one_early] {
            insert_deviation_log(&pool, deviation).await.unwrap();
        }

        let deviations =
            list_deviations_for_chapters(&pool, &[chapter_one, chapter_two, chapter_one])
                .await
                .unwrap();

        let ids: Vec<uuid::Uuid> = deviations.iter().map(|row| row.id).collect();
        assert_eq!(ids, vec![one_early.id, two_only.id, one_late.id]);

        // 空入参直接返回空结果。
        assert!(list_deviations_for_chapters(&pool, &[])
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn resolve_deviation_log_with_event_updates_resolution_and_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let outline = crate::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: None,
            version: 1,
            title: "总纲".to_owned(),
            premise: "前提".to_owned(),
            ending_anchor: "结局".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_master_outline(&pool, &outline)
            .await
            .unwrap();
        let arc = crate::master_outline::ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: outline.id,
            arc_index: 1,
            title: "第一卷".to_owned(),
            summary: "概要".to_owned(),
            chapter_range_start: Some(1),
            chapter_range_end: Some(10),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_arc(&pool, &arc)
            .await
            .unwrap();
        let beat = crate::master_outline::MasterBeatRow {
            id: uuid::Uuid::now_v7(),
            arc_id: arc.id,
            beat_type: "Setup".to_owned(),
            chapter_slot: Some(1),
            anchored: true,
            intensity: 0.3,
            summary: "觉醒".to_owned(),
            constraints_json: "[]".to_owned(),
            foreshadowing_json: "[]".to_owned(),
            character_refs_json: "[]".to_owned(),
            plotlines_json: "[]".to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 0,
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        crate::master_outline::insert_master_beat(&pool, &beat)
            .await
            .unwrap();
        let chapter_id = ChapterId::new();
        crate::chapters::upsert_chapter(
            &pool,
            &crate::chapters::ChapterRow {
                chapter_id,
                novel_id,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "published".to_owned(),
                plan_json: None,
                body_json: None,
                final_verdict: None,
                draft: None,
                content: Some("正文".to_owned()),
                annotations_json: "[]".to_owned(),
                word_count: 2,
                length_target_min: None,
                length_target_max: None,
                published_at: None,
            },
        )
        .await
        .unwrap();
        let deviation = DeviationLogRow {
            id: uuid::Uuid::now_v7(),
            chapter_id,
            beat_id: beat.id,
            severity: "Major".to_owned(),
            category: "BeatMissed".to_owned(),
            description: "未兑现觉醒".to_owned(),
            resolution: "None".to_owned(),
            resolved_at: None,
            created_at: "2026-07-01T00:01:00Z".to_owned(),
        };
        insert_deviation_log_with_event(&pool, novel_id, &deviation)
            .await
            .unwrap();

        resolve_deviation_log_with_event(&pool, novel_id, deviation.id, "UserOverridden")
            .await
            .unwrap();

        let deviations = list_deviations_for_chapter(&pool, chapter_id)
            .await
            .unwrap();
        assert_eq!(deviations[0].resolution, "UserOverridden");
        assert!(deviations[0].resolved_at.is_some());

        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let deviation_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type == novelforge_core::events::DomainEventType::DeviationLogUpserted
            })
            .collect();
        assert_eq!(deviation_events.len(), 2);
        assert_eq!(deviation_events[0].payload_json["resolution"], "None");
        assert_eq!(
            deviation_events[1].payload_json["resolution"],
            "UserOverridden"
        );
        assert!(deviation_events[1].payload_json["resolved_at"]
            .as_str()
            .is_some());
    }
}
