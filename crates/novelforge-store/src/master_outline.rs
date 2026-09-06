use anyhow::Result;
use novelforge_core::events::{Actor, DomainEventType, EventEnvelope};
use novelforge_core::ids::{AggregateId, CorrelationId, EventId};
use novelforge_core::ids::{ChapterId, NovelId};
use sqlx::{Row, SqliteConnection, SqlitePool};

#[derive(Debug, Clone, PartialEq)]
pub struct MasterOutlineRow {
    pub id: uuid::Uuid,
    pub novel_id: NovelId,
    pub branch_id: Option<uuid::Uuid>,
    pub version: u32,
    pub title: String,
    pub premise: String,
    pub ending_anchor: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArcRow {
    pub id: uuid::Uuid,
    pub outline_id: uuid::Uuid,
    pub arc_index: u32,
    pub title: String,
    pub summary: String,
    pub chapter_range_start: Option<u32>,
    pub chapter_range_end: Option<u32>,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MasterBeatRow {
    pub id: uuid::Uuid,
    pub arc_id: uuid::Uuid,
    pub beat_type: String,
    pub chapter_slot: Option<u32>,
    pub anchored: bool,
    pub intensity: f64,
    pub summary: String,
    pub constraints_json: String,
    pub foreshadowing_json: String,
    pub character_refs_json: String,
    pub plotlines_json: String,
    pub dependencies_json: String,
    pub sort_order: u32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MasterOutlineSnapshotRow {
    pub id: uuid::Uuid,
    pub outline_id: uuid::Uuid,
    pub snapshot_type: String,
    pub triggered_by_chapter: Option<ChapterId>,
    pub outline_json: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MasterOutlineBranchRow {
    pub id: uuid::Uuid,
    pub parent_outline_id: uuid::Uuid,
    pub label: String,
    pub status: String,
    pub merged_from_branch_id: Option<uuid::Uuid>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChapterAnchorRow {
    pub id: uuid::Uuid,
    pub chapter_id: ChapterId,
    pub beat_id: uuid::Uuid,
    pub constraints_json: String,
    pub was_satisfied: Option<bool>,
    pub fidelity_score: Option<f64>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchMergeDecision {
    UseBranch,
    KeepMain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchMergeSelection {
    pub kind: String,
    pub label: String,
    pub decision: BranchMergeDecision,
}

pub async fn insert_master_outline(pool: &SqlitePool, row: &MasterOutlineRow) -> Result<()> {
    let mut conn = pool.acquire().await?;
    insert_master_outline_in_tx(&mut conn, row).await
}

async fn insert_master_outline_in_tx(
    conn: &mut SqliteConnection,
    row: &MasterOutlineRow,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO master_outline (
            id, novel_id, branch_id, version, title, premise, ending_anchor,
            status, created_at, updated_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(row.id.to_string())
    .bind(row.novel_id.0.to_string())
    .bind(row.branch_id.map(|id| id.to_string()))
    .bind(row.version as i64)
    .bind(&row.title)
    .bind(&row.premise)
    .bind(&row.ending_anchor)
    .bind(&row.status)
    .bind(&row.created_at)
    .bind(&row.updated_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

pub async fn load_active_master_outline(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Option<MasterOutlineRow>> {
    let row = sqlx::query(
        r#"
        SELECT id, novel_id, branch_id, version, title, premise, ending_anchor,
               status, created_at, updated_at
        FROM master_outline
        WHERE novel_id = ? AND status = 'Active'
        ORDER BY updated_at DESC, id DESC
        LIMIT 1
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_optional(pool)
    .await?;
    row.map(row_to_outline).transpose()
}

pub async fn archive_active_master_outlines(pool: &SqlitePool, novel_id: NovelId) -> Result<()> {
    sqlx::query(
        r#"
        UPDATE master_outline
        SET status = 'Archived'
        WHERE novel_id = ? AND status = 'Active'
        "#,
    )
    .bind(novel_id.0.to_string())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn insert_arc(pool: &SqlitePool, row: &ArcRow) -> Result<()> {
    let mut conn = pool.acquire().await?;
    insert_arc_in_tx(&mut conn, row).await
}

async fn insert_arc_in_tx(conn: &mut SqliteConnection, row: &ArcRow) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO arcs (
            id, outline_id, arc_index, title, summary, chapter_range_start,
            chapter_range_end, status, created_at, updated_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(row.id.to_string())
    .bind(row.outline_id.to_string())
    .bind(row.arc_index as i64)
    .bind(&row.title)
    .bind(&row.summary)
    .bind(row.chapter_range_start.map(|v| v as i64))
    .bind(row.chapter_range_end.map(|v| v as i64))
    .bind(&row.status)
    .bind(&row.created_at)
    .bind(&row.updated_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

pub async fn list_arcs(pool: &SqlitePool, outline_id: uuid::Uuid) -> Result<Vec<ArcRow>> {
    let mut conn = pool.acquire().await?;
    list_arcs_in_tx(&mut conn, outline_id).await
}

async fn list_arcs_in_tx(
    conn: &mut SqliteConnection,
    outline_id: uuid::Uuid,
) -> Result<Vec<ArcRow>> {
    let rows = sqlx::query(
        r#"
        SELECT id, outline_id, arc_index, title, summary, chapter_range_start,
               chapter_range_end, status, created_at, updated_at
        FROM arcs
        WHERE outline_id = ?
        ORDER BY arc_index ASC
        "#,
    )
    .bind(outline_id.to_string())
    .fetch_all(&mut *conn)
    .await?;
    rows.into_iter().map(row_to_arc).collect()
}

pub async fn insert_master_beat(pool: &SqlitePool, row: &MasterBeatRow) -> Result<()> {
    let mut conn = pool.acquire().await?;
    insert_master_beat_in_tx(&mut conn, row).await
}

async fn insert_master_beat_in_tx(conn: &mut SqliteConnection, row: &MasterBeatRow) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO master_beats (
            id, arc_id, beat_type, chapter_slot, anchored, intensity, summary,
            constraints_json, foreshadowing_json, character_refs_json, plotlines_json,
            dependencies_json, sort_order, created_at, updated_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(row.id.to_string())
    .bind(row.arc_id.to_string())
    .bind(&row.beat_type)
    .bind(row.chapter_slot.map(|v| v as i64))
    .bind(if row.anchored { 1_i64 } else { 0_i64 })
    .bind(row.intensity)
    .bind(&row.summary)
    .bind(&row.constraints_json)
    .bind(&row.foreshadowing_json)
    .bind(&row.character_refs_json)
    .bind(&row.plotlines_json)
    .bind(&row.dependencies_json)
    .bind(row.sort_order as i64)
    .bind(&row.created_at)
    .bind(&row.updated_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn insert_master_outline_tree_with_event(
    pool: &SqlitePool,
    outline: &MasterOutlineRow,
    arcs_with_beats: &[(ArcRow, Vec<MasterBeatRow>)],
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result =
        insert_master_outline_tree_with_event_in_tx(&mut tx, outline, arcs_with_beats).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`insert_master_outline_tree_with_event`] 的事务内实现：传入已开启事务的
/// 连接（`&mut *tx`），不在内部提交。
pub async fn insert_master_outline_tree_with_event_in_tx(
    conn: &mut SqliteConnection,
    outline: &MasterOutlineRow,
    arcs_with_beats: &[(ArcRow, Vec<MasterBeatRow>)],
) -> Result<()> {
    insert_master_outline_in_tx(conn, outline).await?;
    for (arc, beats) in arcs_with_beats {
        insert_arc_in_tx(conn, arc).await?;
        for beat in beats {
            insert_master_beat_in_tx(conn, beat).await?;
        }
    }

    record_master_outline_tree_event_in_tx(conn, outline, arcs_with_beats).await
}

pub async fn record_master_outline_tree_event(
    pool: &SqlitePool,
    outline: &MasterOutlineRow,
    arcs_with_beats: &[(ArcRow, Vec<MasterBeatRow>)],
) -> Result<()> {
    let event_store = crate::EventStore::new(pool.clone());
    let expected_version = event_store
        .aggregate_version(AggregateId(outline.novel_id.0))
        .await?;
    let event = master_outline_tree_envelope(outline, arcs_with_beats, expected_version)?;
    event_store.append(&event, expected_version).await
}

async fn record_master_outline_tree_event_in_tx(
    conn: &mut SqliteConnection,
    outline: &MasterOutlineRow,
    arcs_with_beats: &[(ArcRow, Vec<MasterBeatRow>)],
) -> Result<()> {
    let expected_version =
        crate::EventStore::aggregate_version_in_tx(conn, AggregateId(outline.novel_id.0)).await?;
    let event = master_outline_tree_envelope(outline, arcs_with_beats, expected_version)?;
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

fn master_outline_tree_envelope(
    outline: &MasterOutlineRow,
    arcs_with_beats: &[(ArcRow, Vec<MasterBeatRow>)],
    expected_version: u64,
) -> Result<EventEnvelope> {
    let next_version = expected_version + 1;
    Ok(EventEnvelope {
        event_id: EventId::new(),
        novel_id: outline.novel_id,
        aggregate_id: AggregateId(outline.novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::MasterOutlineUpserted,
        payload_schema_version: 1,
        payload_json: master_outline_tree_payload(outline, arcs_with_beats)?,
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "master-outline:{}:{}:v{}:event-v{}",
            outline.novel_id.0, outline.id, outline.version, next_version
        ),
        created_at: time::OffsetDateTime::now_utc(),
    })
}

fn master_outline_tree_payload(
    outline: &MasterOutlineRow,
    arcs_with_beats: &[(ArcRow, Vec<MasterBeatRow>)],
) -> Result<serde_json::Value> {
    let arcs = arcs_with_beats
        .iter()
        .map(|(arc, beats)| -> Result<serde_json::Value> {
            let beat_values = beats
                .iter()
                .map(|beat| -> Result<serde_json::Value> {
                    Ok(serde_json::json!({
                        "id": beat.id.to_string(),
                        "arc_id": beat.arc_id.to_string(),
                        "beat_type": beat.beat_type,
                        "chapter_slot": beat.chapter_slot,
                        "anchored": beat.anchored,
                        "intensity": beat.intensity,
                        "summary": beat.summary,
                        "constraints": serde_json::from_str::<serde_json::Value>(&beat.constraints_json)?,
                        "foreshadowing": serde_json::from_str::<serde_json::Value>(&beat.foreshadowing_json)?,
                        "character_refs": serde_json::from_str::<serde_json::Value>(&beat.character_refs_json)?,
                        "plotlines": serde_json::from_str::<serde_json::Value>(&beat.plotlines_json)?,
                        "dependencies": serde_json::from_str::<serde_json::Value>(&beat.dependencies_json)?,
                        "sort_order": beat.sort_order,
                        "created_at": beat.created_at,
                        "updated_at": beat.updated_at,
                    }))
                })
                .collect::<Result<Vec<_>>>()?;

            Ok(serde_json::json!({
                "id": arc.id.to_string(),
                "outline_id": arc.outline_id.to_string(),
                "index": arc.arc_index,
                "title": arc.title,
                "summary": arc.summary,
                "chapter_range_start": arc.chapter_range_start,
                "chapter_range_end": arc.chapter_range_end,
                "status": arc.status,
                "created_at": arc.created_at,
                "updated_at": arc.updated_at,
                "beats": beat_values,
            }))
        })
        .collect::<Result<Vec<_>>>()?;

    Ok(serde_json::json!({
        "outline_id": outline.id.to_string(),
        "novel_id": outline.novel_id,
        "branch_id": outline.branch_id,
        "version": outline.version,
        "title": outline.title,
        "premise": outline.premise,
        "ending_anchor": outline.ending_anchor,
        "status": outline.status,
        "created_at": outline.created_at,
        "updated_at": outline.updated_at,
        "arcs": arcs,
    }))
}

pub async fn list_master_beats(
    pool: &SqlitePool,
    arc_id: uuid::Uuid,
) -> Result<Vec<MasterBeatRow>> {
    let mut conn = pool.acquire().await?;
    list_master_beats_in_tx(&mut conn, arc_id).await
}

async fn list_master_beats_in_tx(
    conn: &mut SqliteConnection,
    arc_id: uuid::Uuid,
) -> Result<Vec<MasterBeatRow>> {
    let rows = sqlx::query(
        r#"
        SELECT id, arc_id, beat_type, chapter_slot, anchored, intensity, summary,
               constraints_json, foreshadowing_json, character_refs_json, plotlines_json,
               dependencies_json, sort_order, created_at, updated_at
        FROM master_beats
        WHERE arc_id = ?
        ORDER BY sort_order ASC
        "#,
    )
    .bind(arc_id.to_string())
    .fetch_all(&mut *conn)
    .await?;
    rows.into_iter().map(row_to_beat).collect()
}

/// 按 arc 集合批量加载节拍，替代快照聚合与导出中的逐 arc 查询（消除 N+1）。
/// 每个 arc 内的顺序与 `list_master_beats` 一致：按 sort_order 升序。
pub async fn list_beats_for_arcs(
    pool: &SqlitePool,
    arc_ids: &[uuid::Uuid],
) -> Result<Vec<MasterBeatRow>> {
    if arc_ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = arc_ids.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let sql = format!(
        r#"
        SELECT id, arc_id, beat_type, chapter_slot, anchored, intensity, summary,
               constraints_json, foreshadowing_json, character_refs_json, plotlines_json,
               dependencies_json, sort_order, created_at, updated_at
        FROM master_beats
        WHERE arc_id IN ({placeholders})
        ORDER BY sort_order ASC
        "#
    );
    let mut query = sqlx::query(&sql);
    for arc_id in arc_ids {
        query = query.bind(arc_id.to_string());
    }
    let rows = query.fetch_all(pool).await?;
    rows.into_iter().map(row_to_beat).collect()
}

pub async fn insert_master_outline_snapshot(
    pool: &SqlitePool,
    row: &MasterOutlineSnapshotRow,
) -> Result<()> {
    let mut conn = pool.acquire().await?;
    insert_master_outline_snapshot_in_tx(&mut conn, row).await
}

async fn insert_master_outline_snapshot_in_tx(
    conn: &mut SqliteConnection,
    row: &MasterOutlineSnapshotRow,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO master_outline_snapshots (
            id, outline_id, snapshot_type, triggered_by_chapter, outline_json, created_at
        )
        VALUES (?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(row.id.to_string())
    .bind(row.outline_id.to_string())
    .bind(&row.snapshot_type)
    .bind(row.triggered_by_chapter.map(|id| id.0.to_string()))
    .bind(&row.outline_json)
    .bind(&row.created_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn insert_master_outline_snapshot_with_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    row: &MasterOutlineSnapshotRow,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = insert_master_outline_snapshot_with_event_in_tx(&mut tx, novel_id, row).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`insert_master_outline_snapshot_with_event`] 的事务内实现：传入已开启
/// 事务的连接（`&mut *tx`），不在内部提交。
pub async fn insert_master_outline_snapshot_with_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    row: &MasterOutlineSnapshotRow,
) -> Result<()> {
    insert_master_outline_snapshot_in_tx(conn, row).await?;

    let expected_version =
        crate::EventStore::aggregate_version_in_tx(conn, AggregateId(novel_id.0)).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id: AggregateId(novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::MasterOutlineSnapshotUpserted,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "id": row.id.to_string(),
            "outline_id": row.outline_id.to_string(),
            "snapshot_type": row.snapshot_type,
            "triggered_by_chapter": row.triggered_by_chapter.map(|id| id.0.to_string()),
            "outline": serde_json::from_str::<serde_json::Value>(&row.outline_json)?,
            "created_at": row.created_at,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "master-outline-snapshot:{}:{}:event-v{}",
            novel_id.0, row.id, next_version
        ),
        created_at: time::OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

pub async fn list_master_outline_snapshots(
    pool: &SqlitePool,
    outline_id: uuid::Uuid,
) -> Result<Vec<MasterOutlineSnapshotRow>> {
    let rows = sqlx::query(
        r#"
        SELECT id, outline_id, snapshot_type, triggered_by_chapter, outline_json, created_at
        FROM master_outline_snapshots
        WHERE outline_id = ?
        ORDER BY created_at ASC, id ASC
        "#,
    )
    .bind(outline_id.to_string())
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(row_to_snapshot).collect()
}

pub async fn load_master_outline_snapshot(
    pool: &SqlitePool,
    snapshot_id: uuid::Uuid,
) -> Result<Option<MasterOutlineSnapshotRow>> {
    let row = sqlx::query(
        r#"
        SELECT id, outline_id, snapshot_type, triggered_by_chapter, outline_json, created_at
        FROM master_outline_snapshots
        WHERE id = ?
        LIMIT 1
        "#,
    )
    .bind(snapshot_id.to_string())
    .fetch_optional(pool)
    .await?;
    row.map(row_to_snapshot).transpose()
}

pub async fn insert_master_outline_branch(
    pool: &SqlitePool,
    row: &MasterOutlineBranchRow,
) -> Result<()> {
    let mut conn = pool.acquire().await?;
    insert_master_outline_branch_in_tx(&mut conn, row).await
}

async fn insert_master_outline_branch_in_tx(
    conn: &mut SqliteConnection,
    row: &MasterOutlineBranchRow,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO master_outline_branches (
            id, parent_outline_id, label, status, merged_from_branch_id, created_at
        )
        VALUES (?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(row.id.to_string())
    .bind(row.parent_outline_id.to_string())
    .bind(&row.label)
    .bind(&row.status)
    .bind(row.merged_from_branch_id.map(|id| id.to_string()))
    .bind(&row.created_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn insert_master_outline_branch_with_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    row: &MasterOutlineBranchRow,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = insert_master_outline_branch_with_event_in_tx(&mut tx, novel_id, row).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`insert_master_outline_branch_with_event`] 的事务内实现：传入已开启
/// 事务的连接（`&mut *tx`），不在内部提交。
pub async fn insert_master_outline_branch_with_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    row: &MasterOutlineBranchRow,
) -> Result<()> {
    insert_master_outline_branch_in_tx(conn, row).await?;
    record_master_outline_branch_event_in_tx(conn, novel_id, row).await
}

/// 业务行更新与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn update_master_outline_branch_status_with_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    branch_id: uuid::Uuid,
    status: &str,
    merged_from_branch_id: Option<uuid::Uuid>,
) -> Result<MasterOutlineBranchRow> {
    let mut tx = pool.begin().await?;
    let result = update_master_outline_branch_status_with_event_in_tx(
        &mut tx,
        novel_id,
        branch_id,
        status,
        merged_from_branch_id,
    )
    .await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`update_master_outline_branch_status_with_event`] 的事务内实现：传入已
/// 开启事务的连接（`&mut *tx`），不在内部提交。
pub async fn update_master_outline_branch_status_with_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    branch_id: uuid::Uuid,
    status: &str,
    merged_from_branch_id: Option<uuid::Uuid>,
) -> Result<MasterOutlineBranchRow> {
    sqlx::query(
        r#"
        UPDATE master_outline_branches
        SET status = ?, merged_from_branch_id = ?
        WHERE id = ?
        "#,
    )
    .bind(status)
    .bind(merged_from_branch_id.map(|id| id.to_string()))
    .bind(branch_id.to_string())
    .execute(&mut *conn)
    .await?;

    let row = load_master_outline_branch_in_tx(conn, branch_id).await?;
    record_master_outline_branch_event_in_tx(conn, novel_id, &row).await?;
    Ok(row)
}

pub async fn merge_master_outline_branch_with_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    branch_id: uuid::Uuid,
) -> Result<MasterOutlineBranchRow> {
    let mut tx = pool.begin().await?;
    let result = merge_master_outline_branch_with_event_in_tx(&mut tx, novel_id, branch_id).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`merge_master_outline_branch_with_event`] 的事务内实现：传入已开启事务
/// 的连接（`&mut *tx`），不在内部提交。
pub async fn merge_master_outline_branch_with_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    branch_id: uuid::Uuid,
) -> Result<MasterOutlineBranchRow> {
    let branch = load_master_outline_branch_in_tx(conn, branch_id).await?;
    let branch_outline = load_master_outline_by_branch_id_in_tx(conn, novel_id, branch_id).await?;

    sqlx::query(
        r#"
        UPDATE master_outline
        SET status = 'Merged', updated_at = ?
        WHERE novel_id = ? AND status = 'Active' AND id != ?
        "#,
    )
    .bind(time::OffsetDateTime::now_utc().to_string())
    .bind(novel_id.0.to_string())
    .bind(branch_outline.id.to_string())
    .execute(&mut *conn)
    .await?;

    sqlx::query(
        r#"
        UPDATE master_outline
        SET branch_id = NULL, status = 'Active', updated_at = ?
        WHERE id = ?
        "#,
    )
    .bind(time::OffsetDateTime::now_utc().to_string())
    .bind(branch_outline.id.to_string())
    .execute(&mut *conn)
    .await?;

    let promoted = load_master_outline_by_id_in_tx(conn, branch_outline.id).await?;
    let arcs = list_arcs_in_tx(conn, promoted.id).await?;
    let mut arcs_with_beats = Vec::with_capacity(arcs.len());
    for arc in arcs {
        let beats = list_master_beats_in_tx(conn, arc.id).await?;
        arcs_with_beats.push((arc, beats));
    }
    record_master_outline_tree_event_in_tx(conn, &promoted, &arcs_with_beats).await?;

    update_master_outline_branch_status_with_event_in_tx(
        conn,
        novel_id,
        branch.id,
        "Merged",
        Some(branch.id),
    )
    .await
}

pub async fn merge_master_outline_branch_with_selection_with_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    branch_id: uuid::Uuid,
    selections: &[BranchMergeSelection],
) -> Result<MasterOutlineBranchRow> {
    let mut tx = pool.begin().await?;
    let result = merge_master_outline_branch_with_selection_with_event_in_tx(
        &mut tx, novel_id, branch_id, selections,
    )
    .await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`merge_master_outline_branch_with_selection_with_event`] 的事务内实现：
/// 传入已开启事务的连接（`&mut *tx`），不在内部提交。
pub async fn merge_master_outline_branch_with_selection_with_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    branch_id: uuid::Uuid,
    selections: &[BranchMergeSelection],
) -> Result<MasterOutlineBranchRow> {
    let branch = load_master_outline_branch_in_tx(conn, branch_id).await?;
    let main_outline = load_master_outline_by_id_in_tx(conn, branch.parent_outline_id).await?;
    let branch_outline = load_master_outline_by_branch_id_in_tx(conn, novel_id, branch_id).await?;
    let main_arcs = list_arcs_in_tx(conn, main_outline.id).await?;
    let branch_arcs = list_arcs_in_tx(conn, branch_outline.id).await?;
    let now = time::OffsetDateTime::now_utc().to_string();
    let merged_outline = MasterOutlineRow {
        id: uuid::Uuid::now_v7(),
        novel_id,
        branch_id: None,
        version: main_outline.version + 1,
        title: if uses_branch(selections, "outline_title", "总纲标题") {
            branch_outline.title
        } else {
            main_outline.title
        },
        premise: main_outline.premise,
        ending_anchor: main_outline.ending_anchor,
        status: "Active".to_owned(),
        created_at: now.clone(),
        updated_at: now.clone(),
    };

    sqlx::query(
        r#"
        UPDATE master_outline
        SET status = 'Merged', updated_at = ?
        WHERE novel_id = ? AND status = 'Active'
        "#,
    )
    .bind(&now)
    .bind(novel_id.0.to_string())
    .execute(&mut *conn)
    .await?;

    insert_master_outline_in_tx(conn, &merged_outline).await?;
    let max_len = main_arcs.len().max(branch_arcs.len());
    let mut arcs_with_beats = Vec::new();
    for index in 0..max_len {
        let main_arc = main_arcs.get(index);
        let branch_arc = branch_arcs.get(index);
        let label = format!("Arc {}", index + 1);
        let use_branch = uses_branch(selections, "arc_title", &label)
            || (main_arc.is_none() && branch_arc.is_some())
            || uses_branch(selections, "arc_added", &label);
        let Some(source_arc) = (if use_branch { branch_arc } else { main_arc }).or(main_arc) else {
            continue;
        };
        if main_arc.is_some()
            && branch_arc.is_none()
            && uses_branch(selections, "arc_removed", &label)
        {
            continue;
        }

        let merged_arc = ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: merged_outline.id,
            arc_index: source_arc.arc_index,
            title: source_arc.title.clone(),
            summary: source_arc.summary.clone(),
            chapter_range_start: source_arc.chapter_range_start,
            chapter_range_end: source_arc.chapter_range_end,
            status: source_arc.status.clone(),
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        insert_arc_in_tx(conn, &merged_arc).await?;
        let main_beats = if let Some(main_arc) = main_arc {
            list_master_beats_in_tx(conn, main_arc.id).await?
        } else {
            Vec::new()
        };
        let branch_beats = if let Some(branch_arc) = branch_arc {
            list_master_beats_in_tx(conn, branch_arc.id).await?
        } else {
            Vec::new()
        };
        let source_beats = if use_branch {
            &branch_beats
        } else {
            &main_beats
        };
        let mut merged_beats = Vec::with_capacity(source_beats.len());
        for (beat_index, source_beat) in source_beats.iter().enumerate() {
            let beat_label = format!("Arc {} / Beat {}", index + 1, beat_index + 1);
            let main_beat = main_beats.get(beat_index);
            let branch_beat = branch_beats.get(beat_index);
            let merged_beat = MasterBeatRow {
                id: uuid::Uuid::now_v7(),
                arc_id: merged_arc.id,
                beat_type: selected_beat_string(
                    selections,
                    "beat_type",
                    &beat_label,
                    main_beat.map(|beat| beat.beat_type.as_str()),
                    branch_beat.map(|beat| beat.beat_type.as_str()),
                    source_beat.beat_type.as_str(),
                ),
                chapter_slot: selected_beat_copy(
                    selections,
                    "beat_chapter_slot",
                    &beat_label,
                    main_beat.map(|beat| beat.chapter_slot),
                    branch_beat.map(|beat| beat.chapter_slot),
                    source_beat.chapter_slot,
                ),
                anchored: source_beat.anchored,
                intensity: source_beat.intensity,
                summary: selected_beat_string(
                    selections,
                    "beat_summary",
                    &beat_label,
                    main_beat.map(|beat| beat.summary.as_str()),
                    branch_beat.map(|beat| beat.summary.as_str()),
                    source_beat.summary.as_str(),
                ),
                constraints_json: selected_beat_json_array_items(
                    selections,
                    BeatJsonArrayMerge {
                        whole_kind: "beat_constraints",
                        item_kind: "beat_constraints_item",
                        beat_label: &beat_label,
                        field_name: "constraints",
                        main: main_beat.map(|beat| beat.constraints_json.as_str()),
                        branch: branch_beat.map(|beat| beat.constraints_json.as_str()),
                        fallback: source_beat.constraints_json.as_str(),
                    },
                ),
                foreshadowing_json: selected_beat_json_array_items(
                    selections,
                    BeatJsonArrayMerge {
                        whole_kind: "beat_foreshadowing",
                        item_kind: "beat_foreshadowing_item",
                        beat_label: &beat_label,
                        field_name: "foreshadowing",
                        main: main_beat.map(|beat| beat.foreshadowing_json.as_str()),
                        branch: branch_beat.map(|beat| beat.foreshadowing_json.as_str()),
                        fallback: source_beat.foreshadowing_json.as_str(),
                    },
                ),
                character_refs_json: selected_beat_json_array_items(
                    selections,
                    BeatJsonArrayMerge {
                        whole_kind: "beat_character_refs",
                        item_kind: "beat_character_refs_item",
                        beat_label: &beat_label,
                        field_name: "character_refs",
                        main: main_beat.map(|beat| beat.character_refs_json.as_str()),
                        branch: branch_beat.map(|beat| beat.character_refs_json.as_str()),
                        fallback: source_beat.character_refs_json.as_str(),
                    },
                ),
                plotlines_json: selected_beat_json_array_items(
                    selections,
                    BeatJsonArrayMerge {
                        whole_kind: "beat_plotlines",
                        item_kind: "beat_plotlines_item",
                        beat_label: &beat_label,
                        field_name: "plotlines",
                        main: main_beat.map(|beat| beat.plotlines_json.as_str()),
                        branch: branch_beat.map(|beat| beat.plotlines_json.as_str()),
                        fallback: source_beat.plotlines_json.as_str(),
                    },
                ),
                dependencies_json: source_beat.dependencies_json.clone(),
                sort_order: source_beat.sort_order,
                created_at: now.clone(),
                updated_at: now.clone(),
            };
            insert_master_beat_in_tx(conn, &merged_beat).await?;
            merged_beats.push(merged_beat);
        }
        arcs_with_beats.push((merged_arc, merged_beats));
    }
    record_master_outline_tree_event_in_tx(conn, &merged_outline, &arcs_with_beats).await?;

    update_master_outline_branch_status_with_event_in_tx(
        conn,
        novel_id,
        branch.id,
        "Merged",
        Some(branch.id),
    )
    .await
}

fn uses_branch(selections: &[BranchMergeSelection], kind: &str, label: &str) -> bool {
    selections.iter().any(|selection| {
        selection.kind == kind
            && selection.label == label
            && selection.decision == BranchMergeDecision::UseBranch
    })
}

fn selected_beat_string(
    selections: &[BranchMergeSelection],
    kind: &str,
    label: &str,
    main: Option<&str>,
    branch: Option<&str>,
    fallback: &str,
) -> String {
    if uses_branch(selections, kind, label) {
        branch.unwrap_or(fallback).to_owned()
    } else {
        main.unwrap_or(fallback).to_owned()
    }
}

fn selected_beat_copy<T: Copy>(
    selections: &[BranchMergeSelection],
    kind: &str,
    label: &str,
    main: Option<T>,
    branch: Option<T>,
    fallback: T,
) -> T {
    if uses_branch(selections, kind, label) {
        branch.unwrap_or(fallback)
    } else {
        main.unwrap_or(fallback)
    }
}

struct BeatJsonArrayMerge<'a> {
    whole_kind: &'a str,
    item_kind: &'a str,
    beat_label: &'a str,
    field_name: &'a str,
    main: Option<&'a str>,
    branch: Option<&'a str>,
    fallback: &'a str,
}

fn selected_beat_json_array_items(
    selections: &[BranchMergeSelection],
    merge: BeatJsonArrayMerge<'_>,
) -> String {
    if uses_branch(selections, merge.whole_kind, merge.beat_label) {
        return merge.branch.unwrap_or(merge.fallback).to_owned();
    }
    let item_label_prefix = format!("{} / {}", merge.beat_label, merge.field_name);
    if !selections.iter().any(|selection| {
        selection.kind == merge.item_kind
            && selection.decision == BranchMergeDecision::UseBranch
            && selection.label.starts_with(&item_label_prefix)
    }) {
        return merge.main.unwrap_or(merge.fallback).to_owned();
    }
    let Ok(main_items) = serde_json::from_str::<Vec<serde_json::Value>>(merge.main.unwrap_or("[]"))
    else {
        return merge.main.unwrap_or(merge.fallback).to_owned();
    };
    let Ok(branch_items) =
        serde_json::from_str::<Vec<serde_json::Value>>(merge.branch.unwrap_or("[]"))
    else {
        return merge.main.unwrap_or(merge.fallback).to_owned();
    };
    let mut merged = Vec::new();
    for index in 0..main_items.len().max(branch_items.len()) {
        let label = format!("{item_label_prefix}[{index}]");
        if uses_branch(selections, merge.item_kind, &label) {
            if let Some(item) = branch_items.get(index) {
                merged.push(item.clone());
            }
        } else if let Some(merged_item) = selected_beat_json_object_fields(
            selections,
            merge.item_kind,
            &label,
            main_items.get(index),
            branch_items.get(index),
        ) {
            merged.push(merged_item);
        } else if let Some(item) = main_items.get(index) {
            merged.push(item.clone());
        }
    }
    serde_json::to_string(&merged)
        .unwrap_or_else(|_| merge.main.unwrap_or(merge.fallback).to_owned())
}

fn selected_beat_json_object_fields(
    selections: &[BranchMergeSelection],
    item_kind: &str,
    item_label: &str,
    main_item: Option<&serde_json::Value>,
    branch_item: Option<&serde_json::Value>,
) -> Option<serde_json::Value> {
    let mut merged = main_item?.clone();
    let branch_item = branch_item?;
    let field_prefix = format!("{item_label}.");
    if !selections.iter().any(|selection| {
        selection.kind == item_kind
            && selection.decision == BranchMergeDecision::UseBranch
            && selection.label.starts_with(&field_prefix)
    }) {
        return None;
    }
    for selection in selections {
        if selection.kind != item_kind
            || selection.decision != BranchMergeDecision::UseBranch
            || !selection.label.starts_with(&field_prefix)
        {
            continue;
        }
        let field_path = selection.label[field_prefix.len()..].trim();
        let path = field_path
            .split('.')
            .filter(|segment| !segment.is_empty())
            .collect::<Vec<_>>();
        if path.is_empty() {
            continue;
        }
        merge_json_path(&mut merged, branch_item, &path);
    }
    Some(merged)
}

fn merge_json_path(target: &mut serde_json::Value, source: &serde_json::Value, path: &[&str]) {
    let Some((head, tail)) = path.split_first() else {
        *target = source.clone();
        return;
    };
    let (Some(target_object), Some(source_object)) = (target.as_object_mut(), source.as_object())
    else {
        return;
    };
    let Some(source_value) = source_object.get(*head) else {
        return;
    };
    if tail.is_empty() {
        target_object.insert((*head).to_owned(), source_value.clone());
        return;
    }
    if let Some(target_value) = target_object.get_mut(*head) {
        merge_json_path(target_value, source_value, tail);
    }
}

pub async fn load_master_outline_by_branch_id(
    pool: &SqlitePool,
    novel_id: NovelId,
    branch_id: uuid::Uuid,
) -> Result<MasterOutlineRow> {
    let mut conn = pool.acquire().await?;
    load_master_outline_by_branch_id_in_tx(&mut conn, novel_id, branch_id).await
}

async fn load_master_outline_by_branch_id_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    branch_id: uuid::Uuid,
) -> Result<MasterOutlineRow> {
    let row = sqlx::query(
        r#"
        SELECT id, novel_id, branch_id, version, title, premise, ending_anchor,
               status, created_at, updated_at
        FROM master_outline
        WHERE novel_id = ? AND branch_id = ?
        ORDER BY updated_at DESC, id DESC
        LIMIT 1
        "#,
    )
    .bind(novel_id.0.to_string())
    .bind(branch_id.to_string())
    .fetch_one(&mut *conn)
    .await?;
    row_to_outline(row)
}

pub async fn load_master_outline_by_id(
    pool: &SqlitePool,
    outline_id: uuid::Uuid,
) -> Result<MasterOutlineRow> {
    let mut conn = pool.acquire().await?;
    load_master_outline_by_id_in_tx(&mut conn, outline_id).await
}

async fn load_master_outline_by_id_in_tx(
    conn: &mut SqliteConnection,
    outline_id: uuid::Uuid,
) -> Result<MasterOutlineRow> {
    let row = sqlx::query(
        r#"
        SELECT id, novel_id, branch_id, version, title, premise, ending_anchor,
               status, created_at, updated_at
        FROM master_outline
        WHERE id = ?
        "#,
    )
    .bind(outline_id.to_string())
    .fetch_one(&mut *conn)
    .await?;
    row_to_outline(row)
}

pub async fn load_master_outline_branch(
    pool: &SqlitePool,
    branch_id: uuid::Uuid,
) -> Result<MasterOutlineBranchRow> {
    let mut conn = pool.acquire().await?;
    load_master_outline_branch_in_tx(&mut conn, branch_id).await
}

async fn load_master_outline_branch_in_tx(
    conn: &mut SqliteConnection,
    branch_id: uuid::Uuid,
) -> Result<MasterOutlineBranchRow> {
    let row = sqlx::query(
        r#"
        SELECT id, parent_outline_id, label, status, merged_from_branch_id, created_at
        FROM master_outline_branches
        WHERE id = ?
        "#,
    )
    .bind(branch_id.to_string())
    .fetch_one(&mut *conn)
    .await?;
    row_to_branch(row)
}

async fn record_master_outline_branch_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    row: &MasterOutlineBranchRow,
) -> Result<()> {
    let expected_version =
        crate::EventStore::aggregate_version_in_tx(conn, AggregateId(novel_id.0)).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id: AggregateId(novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::MasterOutlineBranchUpserted,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "id": row.id.to_string(),
            "parent_outline_id": row.parent_outline_id.to_string(),
            "label": row.label,
            "status": row.status,
            "merged_from_branch_id": row.merged_from_branch_id.map(|id| id.to_string()),
            "created_at": row.created_at,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "master-outline-branch:{}:{}:event-v{}",
            novel_id.0, row.id, next_version
        ),
        created_at: time::OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

pub async fn list_master_outline_branches(
    pool: &SqlitePool,
    parent_outline_id: uuid::Uuid,
) -> Result<Vec<MasterOutlineBranchRow>> {
    let rows = sqlx::query(
        r#"
        SELECT id, parent_outline_id, label, status, merged_from_branch_id, created_at
        FROM master_outline_branches
        WHERE parent_outline_id = ?
        ORDER BY created_at ASC, id ASC
        "#,
    )
    .bind(parent_outline_id.to_string())
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(row_to_branch).collect()
}

pub async fn insert_chapter_anchor(pool: &SqlitePool, row: &ChapterAnchorRow) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO chapter_anchor (
            id, chapter_id, beat_id, constraints_json, was_satisfied,
            fidelity_score, created_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(row.id.to_string())
    .bind(row.chapter_id.0.to_string())
    .bind(row.beat_id.to_string())
    .bind(&row.constraints_json)
    .bind(
        row.was_satisfied
            .map(|value| if value { 1_i64 } else { 0_i64 }),
    )
    .bind(row.fidelity_score)
    .bind(&row.created_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn upsert_chapter_anchor(pool: &SqlitePool, row: &ChapterAnchorRow) -> Result<()> {
    let mut conn = pool.acquire().await?;
    upsert_chapter_anchor_in_tx(&mut conn, row).await
}

async fn upsert_chapter_anchor_in_tx(
    conn: &mut SqliteConnection,
    row: &ChapterAnchorRow,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO chapter_anchor (
            id, chapter_id, beat_id, constraints_json, was_satisfied,
            fidelity_score, created_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            constraints_json = excluded.constraints_json,
            was_satisfied = excluded.was_satisfied,
            fidelity_score = excluded.fidelity_score
        "#,
    )
    .bind(row.id.to_string())
    .bind(row.chapter_id.0.to_string())
    .bind(row.beat_id.to_string())
    .bind(&row.constraints_json)
    .bind(
        row.was_satisfied
            .map(|value| if value { 1_i64 } else { 0_i64 }),
    )
    .bind(row.fidelity_score)
    .bind(&row.created_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn insert_chapter_anchor_with_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    row: &ChapterAnchorRow,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = insert_chapter_anchor_with_event_in_tx(&mut tx, novel_id, row).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`insert_chapter_anchor_with_event`] 的事务内实现：传入已开启事务的连接
/// （`&mut *tx`），不在内部提交。
pub async fn insert_chapter_anchor_with_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    row: &ChapterAnchorRow,
) -> Result<()> {
    upsert_chapter_anchor_in_tx(conn, row).await?;

    let expected_version =
        crate::EventStore::aggregate_version_in_tx(conn, AggregateId(novel_id.0)).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id: AggregateId(novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::ChapterAnchorUpserted,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "id": row.id.to_string(),
            "chapter_id": row.chapter_id,
            "beat_id": row.beat_id.to_string(),
            "constraints": serde_json::from_str::<serde_json::Value>(&row.constraints_json)?,
            "was_satisfied": row.was_satisfied,
            "fidelity_score": row.fidelity_score,
            "created_at": row.created_at,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "chapter-anchor:{}:{}:event-v{}",
            novel_id.0, row.id, next_version
        ),
        created_at: time::OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

pub async fn list_chapter_anchors(
    pool: &SqlitePool,
    chapter_id: ChapterId,
) -> Result<Vec<ChapterAnchorRow>> {
    let rows = sqlx::query(
        r#"
        SELECT id, chapter_id, beat_id, constraints_json, was_satisfied,
               fidelity_score, created_at
        FROM chapter_anchor
        WHERE chapter_id = ?
        ORDER BY created_at ASC, id ASC
        "#,
    )
    .bind(chapter_id.0.to_string())
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(row_to_chapter_anchor).collect()
}

fn parse_uuid(value: String) -> Result<uuid::Uuid> {
    Ok(uuid::Uuid::parse_str(&value)?)
}

fn row_to_outline(row: sqlx::sqlite::SqliteRow) -> Result<MasterOutlineRow> {
    Ok(MasterOutlineRow {
        id: parse_uuid(row.try_get("id")?)?,
        novel_id: NovelId(parse_uuid(row.try_get("novel_id")?)?),
        branch_id: row
            .try_get::<Option<String>, _>("branch_id")?
            .map(parse_uuid)
            .transpose()?,
        version: row.try_get::<i64, _>("version")? as u32,
        title: row.try_get("title")?,
        premise: row.try_get("premise")?,
        ending_anchor: row.try_get("ending_anchor")?,
        status: row.try_get("status")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn row_to_arc(row: sqlx::sqlite::SqliteRow) -> Result<ArcRow> {
    Ok(ArcRow {
        id: parse_uuid(row.try_get("id")?)?,
        outline_id: parse_uuid(row.try_get("outline_id")?)?,
        arc_index: row.try_get::<i64, _>("arc_index")? as u32,
        title: row.try_get("title")?,
        summary: row.try_get("summary")?,
        chapter_range_start: row
            .try_get::<Option<i64>, _>("chapter_range_start")?
            .map(|value| value as u32),
        chapter_range_end: row
            .try_get::<Option<i64>, _>("chapter_range_end")?
            .map(|value| value as u32),
        status: row.try_get("status")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn row_to_beat(row: sqlx::sqlite::SqliteRow) -> Result<MasterBeatRow> {
    Ok(MasterBeatRow {
        id: parse_uuid(row.try_get("id")?)?,
        arc_id: parse_uuid(row.try_get("arc_id")?)?,
        beat_type: row.try_get("beat_type")?,
        chapter_slot: row
            .try_get::<Option<i64>, _>("chapter_slot")?
            .map(|value| value as u32),
        anchored: row.try_get::<i64, _>("anchored")? != 0,
        intensity: row.try_get("intensity")?,
        summary: row.try_get("summary")?,
        constraints_json: row.try_get("constraints_json")?,
        foreshadowing_json: row.try_get("foreshadowing_json")?,
        character_refs_json: row.try_get("character_refs_json")?,
        plotlines_json: row.try_get("plotlines_json")?,
        dependencies_json: row.try_get("dependencies_json")?,
        sort_order: row.try_get::<i64, _>("sort_order")? as u32,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn row_to_snapshot(row: sqlx::sqlite::SqliteRow) -> Result<MasterOutlineSnapshotRow> {
    Ok(MasterOutlineSnapshotRow {
        id: parse_uuid(row.try_get("id")?)?,
        outline_id: parse_uuid(row.try_get("outline_id")?)?,
        snapshot_type: row.try_get("snapshot_type")?,
        triggered_by_chapter: row
            .try_get::<Option<String>, _>("triggered_by_chapter")?
            .map(parse_uuid)
            .transpose()?
            .map(ChapterId),
        outline_json: row.try_get("outline_json")?,
        created_at: row.try_get("created_at")?,
    })
}

fn row_to_branch(row: sqlx::sqlite::SqliteRow) -> Result<MasterOutlineBranchRow> {
    Ok(MasterOutlineBranchRow {
        id: parse_uuid(row.try_get("id")?)?,
        parent_outline_id: parse_uuid(row.try_get("parent_outline_id")?)?,
        label: row.try_get("label")?,
        status: row.try_get("status")?,
        merged_from_branch_id: row
            .try_get::<Option<String>, _>("merged_from_branch_id")?
            .map(parse_uuid)
            .transpose()?,
        created_at: row.try_get("created_at")?,
    })
}

fn row_to_chapter_anchor(row: sqlx::sqlite::SqliteRow) -> Result<ChapterAnchorRow> {
    Ok(ChapterAnchorRow {
        id: parse_uuid(row.try_get("id")?)?,
        chapter_id: ChapterId(parse_uuid(row.try_get("chapter_id")?)?),
        beat_id: parse_uuid(row.try_get("beat_id")?)?,
        constraints_json: row.try_get("constraints_json")?,
        was_satisfied: row
            .try_get::<Option<i64>, _>("was_satisfied")?
            .map(|value| value != 0),
        fidelity_score: row.try_get("fidelity_score")?,
        created_at: row.try_get("created_at")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outline(novel_id: NovelId) -> MasterOutlineRow {
        MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: None,
            version: 1,
            title: "九霄之巅".to_owned(),
            premise: "废柴少年踏上巅峰".to_owned(),
            ending_anchor: "主角站在九霄之巅".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        }
    }

    fn arc(outline_id: uuid::Uuid, arc_index: u32, title: &str) -> ArcRow {
        ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id,
            arc_index,
            title: title.to_owned(),
            summary: "卷概要".to_owned(),
            chapter_range_start: Some(1),
            chapter_range_end: Some(15),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:01:00Z".to_owned(),
            updated_at: "2026-07-01T00:01:00Z".to_owned(),
        }
    }

    fn beat(arc_id: uuid::Uuid, sort_order: u32, beat_type: &str) -> MasterBeatRow {
        MasterBeatRow {
            id: uuid::Uuid::now_v7(),
            arc_id,
            beat_type: beat_type.to_owned(),
            chapter_slot: Some(sort_order + 1),
            anchored: sort_order == 0,
            intensity: 0.7,
            summary: "关键情节点".to_owned(),
            constraints_json: r#"[{"kind":"MustHappen","description":"觉醒"}]"#.to_owned(),
            foreshadowing_json: "[]".to_owned(),
            character_refs_json: r#"[{"ByRole":"protagonist"}]"#.to_owned(),
            plotlines_json: "[]".to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order,
            created_at: "2026-07-01T00:02:00Z".to_owned(),
            updated_at: "2026-07-01T00:02:00Z".to_owned(),
        }
    }

    #[tokio::test]
    async fn master_outline_roundtrips_and_loads_active_by_novel() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let row = outline(novel_id);

        insert_master_outline(&pool, &row).await.unwrap();

        let loaded = load_active_master_outline(&pool, novel_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded, row);
    }

    #[tokio::test]
    async fn arcs_and_beats_roundtrip_in_story_order() {
        let pool = crate::db::connect_memory().await.unwrap();
        let outline = outline(NovelId::new());
        insert_master_outline(&pool, &outline).await.unwrap();
        let arc_two = arc(outline.id, 2, "逆命而行");
        let arc_one = arc(outline.id, 1, "深渊觉醒");
        insert_arc(&pool, &arc_two).await.unwrap();
        insert_arc(&pool, &arc_one).await.unwrap();

        let arcs = list_arcs(&pool, outline.id).await.unwrap();
        assert_eq!(
            arcs.iter().map(|arc| arc.arc_index).collect::<Vec<_>>(),
            vec![1, 2]
        );

        let late_beat = beat(arc_one.id, 2, "Climax");
        let early_beat = beat(arc_one.id, 0, "Setup");
        insert_master_beat(&pool, &late_beat).await.unwrap();
        insert_master_beat(&pool, &early_beat).await.unwrap();

        let beats = list_master_beats(&pool, arc_one.id).await.unwrap();
        assert_eq!(
            beats.iter().map(|beat| beat.sort_order).collect::<Vec<_>>(),
            vec![0, 2]
        );
        assert!(beats[0].anchored);
    }

    #[tokio::test]
    async fn list_beats_for_arcs_batches_arcs_with_per_arc_sort_order() {
        let pool = crate::db::connect_memory().await.unwrap();
        let outline = outline(NovelId::new());
        insert_master_outline(&pool, &outline).await.unwrap();
        let arc_one = arc(outline.id, 1, "深渊觉醒");
        let arc_two = arc(outline.id, 2, "逆命而行");
        insert_arc(&pool, &arc_one).await.unwrap();
        insert_arc(&pool, &arc_two).await.unwrap();
        let one_climax = beat(arc_one.id, 2, "Climax");
        let one_setup = beat(arc_one.id, 0, "Setup");
        let two_confrontation = beat(arc_two.id, 1, "Confrontation");
        for row in [&one_climax, &one_setup, &two_confrontation] {
            insert_master_beat(&pool, row).await.unwrap();
        }

        let grouped = |rows: Vec<MasterBeatRow>| {
            let mut by_arc = std::collections::HashMap::<uuid::Uuid, Vec<u32>>::new();
            for row in rows {
                by_arc.entry(row.arc_id).or_default().push(row.sort_order);
            }
            by_arc
        };

        // 批量查询一次取回全部，分组后各 arc 内保持 sort_order 升序。
        let beats = list_beats_for_arcs(&pool, &[arc_one.id, arc_two.id])
            .await
            .unwrap();
        assert_eq!(beats.len(), 3);
        let by_arc = grouped(beats);
        assert_eq!(by_arc.get(&arc_one.id), Some(&vec![0, 2]));
        assert_eq!(by_arc.get(&arc_two.id), Some(&vec![1]));

        // 单 arc 场景与 list_master_beats 输出完全一致。
        let single = list_beats_for_arcs(&pool, &[arc_one.id]).await.unwrap();
        assert_eq!(single, list_master_beats(&pool, arc_one.id).await.unwrap());

        // 未命中的 arc 与空入参不产生查询错误。
        assert!(list_beats_for_arcs(&pool, &[uuid::Uuid::now_v7()])
            .await
            .unwrap()
            .is_empty());
        assert!(list_beats_for_arcs(&pool, &[]).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn master_outline_tree_eventized_insert_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let outline = outline(NovelId::new());
        let arc = arc(outline.id, 1, "深渊觉醒");
        let beat = beat(arc.id, 0, "Setup");

        insert_master_outline_tree_with_event(
            &pool,
            &outline,
            &[(arc.clone(), vec![beat.clone()])],
        )
        .await
        .unwrap();

        assert_eq!(
            load_active_master_outline(&pool, outline.novel_id)
                .await
                .unwrap(),
            Some(outline.clone())
        );
        assert_eq!(list_arcs(&pool, outline.id).await.unwrap(), vec![arc]);
        assert_eq!(
            list_master_beats(&pool, beat.arc_id).await.unwrap(),
            vec![beat]
        );

        let events = crate::EventStore::new(pool)
            .load_all(outline.novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::MasterOutlineUpserted
            })
            .expect("master outline tree insert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["title"], "九霄之巅");
        assert_eq!(event.payload_json["arcs"][0]["title"], "深渊觉醒");
        assert_eq!(
            event.payload_json["arcs"][0]["beats"][0]["summary"],
            "关键情节点"
        );
    }

    #[tokio::test]
    async fn snapshots_branches_and_chapter_anchors_roundtrip() {
        let pool = crate::db::connect_memory().await.unwrap();
        let outline = outline(NovelId::new());
        insert_master_outline(&pool, &outline).await.unwrap();
        let arc = arc(outline.id, 1, "深渊觉醒");
        insert_arc(&pool, &arc).await.unwrap();
        let beat = beat(arc.id, 0, "Setup");
        insert_master_beat(&pool, &beat).await.unwrap();

        let snapshot = MasterOutlineSnapshotRow {
            id: uuid::Uuid::now_v7(),
            outline_id: outline.id,
            snapshot_type: "manual".to_owned(),
            triggered_by_chapter: None,
            outline_json: r#"{"title":"九霄之巅"}"#.to_owned(),
            created_at: "2026-07-01T00:03:00Z".to_owned(),
        };
        insert_master_outline_snapshot(&pool, &snapshot)
            .await
            .unwrap();
        assert_eq!(
            list_master_outline_snapshots(&pool, outline.id)
                .await
                .unwrap(),
            vec![snapshot]
        );

        let branch = MasterOutlineBranchRow {
            id: uuid::Uuid::now_v7(),
            parent_outline_id: outline.id,
            label: "主角黑化线".to_owned(),
            status: "Active".to_owned(),
            merged_from_branch_id: None,
            created_at: "2026-07-01T00:04:00Z".to_owned(),
        };
        insert_master_outline_branch_with_event(&pool, outline.novel_id, &branch)
            .await
            .unwrap();
        assert_eq!(
            list_master_outline_branches(&pool, outline.id)
                .await
                .unwrap(),
            vec![branch]
        );

        let chapter_id = ChapterId::new();
        crate::chapters::upsert_chapter(
            &pool,
            &crate::chapters::ChapterRow {
                chapter_id,
                novel_id: outline.novel_id,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "draft".to_owned(),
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
            },
        )
        .await
        .unwrap();

        let anchor = ChapterAnchorRow {
            id: uuid::Uuid::now_v7(),
            chapter_id,
            beat_id: beat.id,
            constraints_json: beat.constraints_json.clone(),
            was_satisfied: Some(true),
            fidelity_score: Some(0.92),
            created_at: "2026-07-01T00:05:00Z".to_owned(),
        };
        insert_chapter_anchor_with_event(&pool, outline.novel_id, &anchor)
            .await
            .unwrap();
        assert_eq!(
            list_chapter_anchors(&pool, anchor.chapter_id)
                .await
                .unwrap(),
            vec![anchor]
        );
    }

    #[tokio::test]
    async fn master_outline_snapshot_eventized_insert_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let outline = outline(NovelId::new());
        insert_master_outline(&pool, &outline).await.unwrap();
        let chapter_id = ChapterId::new();
        crate::chapters::upsert_chapter(
            &pool,
            &crate::chapters::ChapterRow {
                chapter_id,
                novel_id: outline.novel_id,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "published".to_owned(),
                plan_json: None,
                body_json: None,
                final_verdict: None,
                draft: None,
                content: Some("夜色如墨。".to_owned()),
                annotations_json: "[]".to_owned(),
                word_count: 1,
                length_target_min: None,
                length_target_max: None,
                published_at: Some("2026-07-01T00:02:00Z".to_owned()),
            },
        )
        .await
        .unwrap();
        let snapshot = MasterOutlineSnapshotRow {
            id: uuid::Uuid::now_v7(),
            outline_id: outline.id,
            snapshot_type: "auto_post_chapter".to_owned(),
            triggered_by_chapter: Some(chapter_id),
            outline_json: r#"{"title":"九霄之巅","reason":"deviation"}"#.to_owned(),
            created_at: "2026-07-01T00:03:00Z".to_owned(),
        };

        insert_master_outline_snapshot_with_event(&pool, outline.novel_id, &snapshot)
            .await
            .unwrap();

        let events = crate::EventStore::new(pool.clone())
            .load_all(outline.novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type
                    == novelforge_core::events::DomainEventType::MasterOutlineSnapshotUpserted
            })
            .expect("master outline snapshot insert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["id"], snapshot.id.to_string());
        assert_eq!(event.payload_json["outline_id"], outline.id.to_string());
        assert_eq!(event.payload_json["snapshot_type"], "auto_post_chapter");
        assert_eq!(
            event.payload_json["triggered_by_chapter"],
            snapshot.triggered_by_chapter.unwrap().0.to_string()
        );
        assert_eq!(event.payload_json["outline"]["title"], "九霄之巅");
    }

    #[tokio::test]
    async fn master_outline_branch_eventized_insert_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let outline = outline(NovelId::new());
        insert_master_outline(&pool, &outline).await.unwrap();
        let branch = MasterOutlineBranchRow {
            id: uuid::Uuid::now_v7(),
            parent_outline_id: outline.id,
            label: "主角黑化线".to_owned(),
            status: "Active".to_owned(),
            merged_from_branch_id: None,
            created_at: "2026-07-01T00:04:00Z".to_owned(),
        };

        insert_master_outline_branch_with_event(&pool, outline.novel_id, &branch)
            .await
            .unwrap();

        let events = crate::EventStore::new(pool.clone())
            .load_all(outline.novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type
                    == novelforge_core::events::DomainEventType::MasterOutlineBranchUpserted
            })
            .expect("master outline branch insert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["id"], branch.id.to_string());
        assert_eq!(
            event.payload_json["parent_outline_id"],
            outline.id.to_string()
        );
        assert_eq!(event.payload_json["label"], "主角黑化线");
        assert_eq!(event.payload_json["status"], "Active");
    }

    #[tokio::test]
    async fn master_outline_branch_status_update_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let outline = outline(NovelId::new());
        insert_master_outline(&pool, &outline).await.unwrap();
        let branch = MasterOutlineBranchRow {
            id: uuid::Uuid::now_v7(),
            parent_outline_id: outline.id,
            label: "主角黑化线".to_owned(),
            status: "Active".to_owned(),
            merged_from_branch_id: None,
            created_at: "2026-07-01T00:04:00Z".to_owned(),
        };
        insert_master_outline_branch_with_event(&pool, outline.novel_id, &branch)
            .await
            .unwrap();

        update_master_outline_branch_status_with_event(
            &pool,
            outline.novel_id,
            branch.id,
            "Merged",
            Some(branch.id),
        )
        .await
        .unwrap();

        let branches = list_master_outline_branches(&pool, outline.id)
            .await
            .unwrap();
        assert_eq!(branches[0].status, "Merged");
        assert_eq!(branches[0].merged_from_branch_id, Some(branch.id));

        let events = crate::EventStore::new(pool)
            .load_all(outline.novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .rev()
            .find(|event| {
                event.event_type
                    == novelforge_core::events::DomainEventType::MasterOutlineBranchUpserted
            })
            .expect("branch status update should write a domain event");

        assert_eq!(event.aggregate_version, 2);
        assert_eq!(event.payload_json["id"], branch.id.to_string());
        assert_eq!(event.payload_json["status"], "Merged");
        assert_eq!(
            event.payload_json["merged_from_branch_id"],
            branch.id.to_string()
        );
    }

    #[tokio::test]
    async fn master_outline_branch_merge_promotes_branch_outline() {
        let pool = crate::db::connect_memory().await.unwrap();
        let main = outline(NovelId::new());
        insert_master_outline(&pool, &main).await.unwrap();
        let branch = MasterOutlineBranchRow {
            id: uuid::Uuid::now_v7(),
            parent_outline_id: main.id,
            label: "主角黑化线".to_owned(),
            status: "Active".to_owned(),
            merged_from_branch_id: None,
            created_at: "2026-07-01T00:04:00Z".to_owned(),
        };
        insert_master_outline_branch_with_event(&pool, main.novel_id, &branch)
            .await
            .unwrap();
        let mut branch_outline = outline(main.novel_id);
        branch_outline.branch_id = Some(branch.id);
        branch_outline.title = "九霄之巅：黑化线".to_owned();
        branch_outline.updated_at = "2026-07-01T00:05:00Z".to_owned();
        insert_master_outline(&pool, &branch_outline).await.unwrap();
        let branch_arc = arc(branch_outline.id, 1, "黑化复仇");
        insert_arc(&pool, &branch_arc).await.unwrap();

        let merged = merge_master_outline_branch_with_event(&pool, main.novel_id, branch.id)
            .await
            .unwrap();

        assert_eq!(merged.status, "Merged");
        assert_eq!(merged.merged_from_branch_id, Some(branch.id));
        let active = load_active_master_outline(&pool, main.novel_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(active.id, branch_outline.id);
        assert_eq!(active.branch_id, None);
        assert_eq!(active.title, "九霄之巅：黑化线");
        assert_eq!(list_arcs(&pool, active.id).await.unwrap(), vec![branch_arc]);
        let main_after =
            sqlx::query_scalar::<_, String>("SELECT status FROM master_outline WHERE id = ?")
                .bind(main.id.to_string())
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(main_after, "Merged");

        let events = crate::EventStore::new(pool)
            .load_all(main.novel_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::MasterOutlineUpserted
                && event.payload_json["outline_id"] == branch_outline.id.to_string()
                && event.payload_json["branch_id"].is_null()
        }));
    }

    #[tokio::test]
    async fn master_outline_branch_selected_merge_applies_only_chosen_diff_items() {
        let pool = crate::db::connect_memory().await.unwrap();
        let main = outline(NovelId::new());
        insert_master_outline(&pool, &main).await.unwrap();
        let main_arc = arc(main.id, 1, "深渊觉醒");
        insert_arc(&pool, &main_arc).await.unwrap();

        let branch = MasterOutlineBranchRow {
            id: uuid::Uuid::now_v7(),
            parent_outline_id: main.id,
            label: "主角黑化线".to_owned(),
            status: "Active".to_owned(),
            merged_from_branch_id: None,
            created_at: "2026-07-01T00:04:00Z".to_owned(),
        };
        insert_master_outline_branch_with_event(&pool, main.novel_id, &branch)
            .await
            .unwrap();
        let mut branch_outline = outline(main.novel_id);
        branch_outline.branch_id = Some(branch.id);
        branch_outline.title = "九霄之巅：黑化线".to_owned();
        branch_outline.updated_at = "2026-07-01T00:05:00Z".to_owned();
        insert_master_outline(&pool, &branch_outline).await.unwrap();
        let branch_arc = arc(branch_outline.id, 1, "黑化复仇");
        insert_arc(&pool, &branch_arc).await.unwrap();

        let merged = merge_master_outline_branch_with_selection_with_event(
            &pool,
            main.novel_id,
            branch.id,
            &[BranchMergeSelection {
                kind: "outline_title".to_owned(),
                label: "总纲标题".to_owned(),
                decision: BranchMergeDecision::UseBranch,
            }],
        )
        .await
        .unwrap();

        assert_eq!(merged.status, "Merged");
        let active = load_active_master_outline(&pool, main.novel_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(active.title, "九霄之巅：黑化线");
        assert_eq!(active.branch_id, None);
        let active_arcs = list_arcs(&pool, active.id).await.unwrap();
        assert_eq!(active_arcs.len(), 1);
        assert_eq!(active_arcs[0].title, "深渊觉醒");
        assert_ne!(active.id, branch_outline.id);
    }

    #[tokio::test]
    async fn master_outline_branch_selected_merge_applies_beat_json_item_selection() {
        let pool = crate::db::connect_memory().await.unwrap();
        let main = outline(NovelId::new());
        insert_master_outline(&pool, &main).await.unwrap();
        let main_arc = arc(main.id, 1, "深渊觉醒");
        insert_arc(&pool, &main_arc).await.unwrap();
        let mut main_beat = beat(main_arc.id, 0, "Setup");
        main_beat.foreshadowing_json =
            r#"[{"kind":"Plant","description":"黑剑低鸣"},{"kind":"Plant","description":"旧伏笔"}]"#
                .to_owned();
        insert_master_beat(&pool, &main_beat).await.unwrap();

        let branch = MasterOutlineBranchRow {
            id: uuid::Uuid::now_v7(),
            parent_outline_id: main.id,
            label: "伏笔兑现线".to_owned(),
            status: "Active".to_owned(),
            merged_from_branch_id: None,
            created_at: "2026-07-01T00:04:00Z".to_owned(),
        };
        insert_master_outline_branch_with_event(&pool, main.novel_id, &branch)
            .await
            .unwrap();
        let mut branch_outline = outline(main.novel_id);
        branch_outline.branch_id = Some(branch.id);
        branch_outline.updated_at = "2026-07-01T00:05:00Z".to_owned();
        insert_master_outline(&pool, &branch_outline).await.unwrap();
        let branch_arc = arc(branch_outline.id, 1, "深渊觉醒");
        insert_arc(&pool, &branch_arc).await.unwrap();
        let mut branch_beat = beat(branch_arc.id, 0, "Setup");
        branch_beat.foreshadowing_json =
            r#"[{"kind":"Payoff","description":"黑剑认主"},{"kind":"Plant","description":"新伏笔"}]"#
                .to_owned();
        insert_master_beat(&pool, &branch_beat).await.unwrap();

        merge_master_outline_branch_with_selection_with_event(
            &pool,
            main.novel_id,
            branch.id,
            &[BranchMergeSelection {
                kind: "beat_foreshadowing_item".to_owned(),
                label: "Arc 1 / Beat 1 / foreshadowing[0]".to_owned(),
                decision: BranchMergeDecision::UseBranch,
            }],
        )
        .await
        .unwrap();

        let active = load_active_master_outline(&pool, main.novel_id)
            .await
            .unwrap()
            .unwrap();
        let active_arcs = list_arcs(&pool, active.id).await.unwrap();
        let active_beats = list_master_beats(&pool, active_arcs[0].id).await.unwrap();
        assert_eq!(
            active_beats[0].foreshadowing_json,
            r#"[{"description":"黑剑认主","kind":"Payoff"},{"description":"旧伏笔","kind":"Plant"}]"#
        );
    }

    #[tokio::test]
    async fn master_outline_branch_selected_merge_applies_beat_json_object_field_selection() {
        let pool = crate::db::connect_memory().await.unwrap();
        let main = outline(NovelId::new());
        insert_master_outline(&pool, &main).await.unwrap();
        let main_arc = arc(main.id, 1, "深渊觉醒");
        insert_arc(&pool, &main_arc).await.unwrap();
        let mut main_beat = beat(main_arc.id, 0, "Setup");
        main_beat.constraints_json =
            r#"[{"kind":"MustHappen","description":"主角被抛弃","severity":"hard"}]"#.to_owned();
        insert_master_beat(&pool, &main_beat).await.unwrap();

        let branch = MasterOutlineBranchRow {
            id: uuid::Uuid::now_v7(),
            parent_outline_id: main.id,
            label: "约束修正线".to_owned(),
            status: "Active".to_owned(),
            merged_from_branch_id: None,
            created_at: "2026-07-01T00:04:00Z".to_owned(),
        };
        insert_master_outline_branch_with_event(&pool, main.novel_id, &branch)
            .await
            .unwrap();
        let mut branch_outline = outline(main.novel_id);
        branch_outline.branch_id = Some(branch.id);
        branch_outline.updated_at = "2026-07-01T00:05:00Z".to_owned();
        insert_master_outline(&pool, &branch_outline).await.unwrap();
        let branch_arc = arc(branch_outline.id, 1, "深渊觉醒");
        insert_arc(&pool, &branch_arc).await.unwrap();
        let mut branch_beat = beat(branch_arc.id, 0, "Setup");
        branch_beat.constraints_json =
            r#"[{"kind":"MustAvoid","description":"不再被动受辱","severity":"soft"}]"#.to_owned();
        insert_master_beat(&pool, &branch_beat).await.unwrap();

        merge_master_outline_branch_with_selection_with_event(
            &pool,
            main.novel_id,
            branch.id,
            &[BranchMergeSelection {
                kind: "beat_constraints_item".to_owned(),
                label: "Arc 1 / Beat 1 / constraints[0].description".to_owned(),
                decision: BranchMergeDecision::UseBranch,
            }],
        )
        .await
        .unwrap();

        let active = load_active_master_outline(&pool, main.novel_id)
            .await
            .unwrap()
            .unwrap();
        let active_arcs = list_arcs(&pool, active.id).await.unwrap();
        let active_beats = list_master_beats(&pool, active_arcs[0].id).await.unwrap();
        assert_eq!(
            active_beats[0].constraints_json,
            r#"[{"description":"不再被动受辱","kind":"MustHappen","severity":"hard"}]"#
        );
    }

    #[tokio::test]
    async fn master_outline_branch_selected_merge_applies_nested_beat_json_field_selection() {
        let pool = crate::db::connect_memory().await.unwrap();
        let main = outline(NovelId::new());
        insert_master_outline(&pool, &main).await.unwrap();
        let main_arc = arc(main.id, 1, "深渊觉醒");
        insert_arc(&pool, &main_arc).await.unwrap();
        let mut main_beat = beat(main_arc.id, 0, "Setup");
        main_beat.constraints_json = r#"[{"kind":"MustHappen","description":"主角被抛弃","params":{"cost":"寿命","place":"后山"}}]"#.to_owned();
        insert_master_beat(&pool, &main_beat).await.unwrap();

        let branch = MasterOutlineBranchRow {
            id: uuid::Uuid::now_v7(),
            parent_outline_id: main.id,
            label: "代价修正线".to_owned(),
            status: "Active".to_owned(),
            merged_from_branch_id: None,
            created_at: "2026-07-01T00:04:00Z".to_owned(),
        };
        insert_master_outline_branch_with_event(&pool, main.novel_id, &branch)
            .await
            .unwrap();
        let mut branch_outline = outline(main.novel_id);
        branch_outline.branch_id = Some(branch.id);
        branch_outline.updated_at = "2026-07-01T00:05:00Z".to_owned();
        insert_master_outline(&pool, &branch_outline).await.unwrap();
        let branch_arc = arc(branch_outline.id, 1, "深渊觉醒");
        insert_arc(&pool, &branch_arc).await.unwrap();
        let mut branch_beat = beat(branch_arc.id, 0, "Setup");
        branch_beat.constraints_json = r#"[{"kind":"MustAvoid","description":"不再被动受辱","params":{"cost":"灵力","place":"禁地"}}]"#.to_owned();
        insert_master_beat(&pool, &branch_beat).await.unwrap();

        merge_master_outline_branch_with_selection_with_event(
            &pool,
            main.novel_id,
            branch.id,
            &[BranchMergeSelection {
                kind: "beat_constraints_item".to_owned(),
                label: "Arc 1 / Beat 1 / constraints[0].params.cost".to_owned(),
                decision: BranchMergeDecision::UseBranch,
            }],
        )
        .await
        .unwrap();

        let active = load_active_master_outline(&pool, main.novel_id)
            .await
            .unwrap()
            .unwrap();
        let active_arcs = list_arcs(&pool, active.id).await.unwrap();
        let active_beats = list_master_beats(&pool, active_arcs[0].id).await.unwrap();
        assert_eq!(
            active_beats[0].constraints_json,
            r#"[{"description":"主角被抛弃","kind":"MustHappen","params":{"cost":"灵力","place":"后山"}}]"#
        );
    }

    #[tokio::test]
    async fn chapter_anchor_eventized_insert_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let outline = outline(NovelId::new());
        insert_master_outline(&pool, &outline).await.unwrap();
        let arc = arc(outline.id, 1, "深渊觉醒");
        insert_arc(&pool, &arc).await.unwrap();
        let beat = beat(arc.id, 0, "Setup");
        insert_master_beat(&pool, &beat).await.unwrap();
        let chapter_id = ChapterId::new();
        crate::chapters::upsert_chapter(
            &pool,
            &crate::chapters::ChapterRow {
                chapter_id,
                novel_id: outline.novel_id,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "draft".to_owned(),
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
            },
        )
        .await
        .unwrap();
        let anchor = ChapterAnchorRow {
            id: uuid::Uuid::now_v7(),
            chapter_id,
            beat_id: beat.id,
            constraints_json: beat.constraints_json.clone(),
            was_satisfied: Some(true),
            fidelity_score: Some(0.92),
            created_at: "2026-07-01T00:05:00Z".to_owned(),
        };

        insert_chapter_anchor_with_event(&pool, outline.novel_id, &anchor)
            .await
            .unwrap();

        let events = crate::EventStore::new(pool.clone())
            .load_all(outline.novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::ChapterAnchorUpserted
            })
            .expect("chapter anchor insert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["id"], anchor.id.to_string());
        assert_eq!(event.payload_json["chapter_id"], chapter_id.0.to_string());
        assert_eq!(event.payload_json["beat_id"], beat.id.to_string());
        assert_eq!(event.payload_json["constraints"][0]["kind"], "MustHappen");
        assert_eq!(event.payload_json["was_satisfied"], true);
        assert_eq!(event.payload_json["fidelity_score"], 0.92);
    }
}
