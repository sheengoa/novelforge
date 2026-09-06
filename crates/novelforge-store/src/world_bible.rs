use anyhow::Result;
use novelforge_core::events::{Actor, DomainEventType, EventEnvelope};
use novelforge_core::ids::NovelId;
use novelforge_core::ids::{AggregateId, CorrelationId, EventId};
use sqlx::{Row, SqliteConnection, SqlitePool};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldBibleRow {
    pub novel_id: NovelId,
    pub settings_json: String,
    pub rules_json: String,
    pub locations_json: String,
    pub timeline_json: String,
    pub version: u32,
    pub updated_at: String,
}

pub async fn upsert_world_bible(pool: &SqlitePool, row: &WorldBibleRow) -> Result<()> {
    let mut conn = pool.acquire().await?;
    upsert_world_bible_in_tx(&mut conn, row).await
}

async fn upsert_world_bible_in_tx(conn: &mut SqliteConnection, row: &WorldBibleRow) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO world_bible (
            novel_id, settings_json, rules_json, locations_json,
            timeline_json, version, updated_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(novel_id) DO UPDATE SET
            settings_json = excluded.settings_json,
            rules_json = excluded.rules_json,
            locations_json = excluded.locations_json,
            timeline_json = excluded.timeline_json,
            version = excluded.version,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(row.novel_id.0.to_string())
    .bind(&row.settings_json)
    .bind(&row.rules_json)
    .bind(&row.locations_json)
    .bind(&row.timeline_json)
    .bind(row.version as i64)
    .bind(&row.updated_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 业务行写入与事件追加共享同一个 SQLite 事务：事件追加失败时业务行写入
/// 一并回滚，投影不会读到"行已更新、事件缺失"的中间态（ARCH-04）。
pub async fn upsert_world_bible_with_event(pool: &SqlitePool, row: &WorldBibleRow) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = upsert_world_bible_with_event_in_tx(&mut tx, row).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`upsert_world_bible_with_event`] 的事务内实现：传入已开启事务的连接
/// （`&mut *tx`），业务行写入与事件追加都在该事务上执行，不在内部提交。
pub async fn upsert_world_bible_with_event_in_tx(
    conn: &mut SqliteConnection,
    row: &WorldBibleRow,
) -> Result<()> {
    upsert_world_bible_in_tx(conn, row).await?;

    let expected_version =
        crate::EventStore::aggregate_version_in_tx(conn, AggregateId(row.novel_id.0)).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id: row.novel_id,
        aggregate_id: AggregateId(row.novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::WorldBibleUpserted,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "version": row.version,
            "settings": serde_json::from_str::<serde_json::Value>(&row.settings_json)?,
            "rules": serde_json::from_str::<serde_json::Value>(&row.rules_json)?,
            "locations": serde_json::from_str::<serde_json::Value>(&row.locations_json)?,
            "timeline": serde_json::from_str::<serde_json::Value>(&row.timeline_json)?,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "world-bible:{}:v{}:event-v{}",
            row.novel_id.0, row.version, next_version
        ),
        created_at: time::OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

pub async fn load_world_bible(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Option<WorldBibleRow>> {
    let mut conn = pool.acquire().await?;
    load_world_bible_in_tx(&mut conn, novel_id).await
}

async fn load_world_bible_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
) -> Result<Option<WorldBibleRow>> {
    let row = sqlx::query(
        r#"
        SELECT novel_id, settings_json, rules_json, locations_json,
               timeline_json, version, updated_at
        FROM world_bible
        WHERE novel_id = ?
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_optional(&mut *conn)
    .await?;
    row.map(row_to_world_bible).transpose()
}

fn row_to_world_bible(row: sqlx::sqlite::SqliteRow) -> Result<WorldBibleRow> {
    Ok(WorldBibleRow {
        novel_id: NovelId(uuid::Uuid::parse_str(
            &row.try_get::<String, _>("novel_id")?,
        )?),
        settings_json: row.try_get("settings_json")?,
        rules_json: row.try_get("rules_json")?,
        locations_json: row.try_get("locations_json")?,
        timeline_json: row.try_get("timeline_json")?,
        version: row.try_get::<i64, _>("version")? as u32,
        updated_at: row.try_get("updated_at")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn world_bible_roundtrips_and_upserts_by_novel() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let mut row = WorldBibleRow {
            novel_id,
            settings_json: r#"[{"kind":"power","name":"修仙体系"}]"#.to_owned(),
            rules_json: r#"[{"id":"rule-1","description":"封印灵根突破消耗寿命"}]"#.to_owned(),
            locations_json: r#"[{"name":"九霄大陆"}]"#.to_owned(),
            timeline_json: r#"[{"name":"宗门割据"}]"#.to_owned(),
            version: 1,
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };

        upsert_world_bible(&pool, &row).await.unwrap();
        assert_eq!(
            load_world_bible(&pool, novel_id).await.unwrap(),
            Some(row.clone())
        );

        row.version = 2;
        row.rules_json = r#"[{"id":"rule-2","description":"世界规则已更新"}]"#.to_owned();
        row.updated_at = "2026-07-01T00:01:00Z".to_owned();
        upsert_world_bible(&pool, &row).await.unwrap();
        assert_eq!(load_world_bible(&pool, novel_id).await.unwrap(), Some(row));
    }

    #[tokio::test]
    async fn world_bible_eventized_upsert_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let row = WorldBibleRow {
            novel_id,
            settings_json: r#"[{"kind":"power","name":"修仙体系"}]"#.to_owned(),
            rules_json: r#"[{"id":"rule-1","description":"封印灵根突破消耗寿命"}]"#.to_owned(),
            locations_json: r#"[{"name":"九霄大陆"}]"#.to_owned(),
            timeline_json: r#"[{"name":"宗门割据"}]"#.to_owned(),
            version: 1,
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };

        upsert_world_bible_with_event(&pool, &row).await.unwrap();

        assert_eq!(
            load_world_bible(&pool, novel_id).await.unwrap(),
            Some(row.clone())
        );
        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::WorldBibleUpserted
            })
            .expect("world bible upsert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["version"], 1);
        assert_eq!(event.payload_json["rules"][0]["id"], "rule-1");
    }

    #[tokio::test]
    async fn upsert_world_bible_with_event_rolls_back_row_when_event_append_fails() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let event_store = crate::EventStore::new(pool.clone());

        // 预置事件流：单条 v1 事件，其幂等键恰好等于 upsert_world_bible_with_event
        // 在空聚合 + 该业务版本下将生成的键（expected_version=1 → next=2），
        // 且 event_id 必然不同，使第二步事件追加命中幂等冲突而必然失败，
        // 用于验证第一步业务行写入随之回滚。
        let row = WorldBibleRow {
            novel_id,
            settings_json: "[]".to_owned(),
            rules_json: "[]".to_owned(),
            locations_json: "[]".to_owned(),
            timeline_json: "[]".to_owned(),
            version: 1,
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        let conflict_key = format!("world-bible:{}:v{}:event-v{}", novel_id.0, row.version, 2);
        let seed = EventEnvelope {
            event_id: EventId::new(),
            novel_id,
            aggregate_id: AggregateId(novel_id.0),
            aggregate_version: 1,
            event_type: DomainEventType::WorldBibleUpserted,
            payload_schema_version: 1,
            payload_json: serde_json::json!({ "seed": 1 }),
            actor: Actor::User,
            causation_id: None,
            correlation_id: CorrelationId::new(),
            idempotency_key: conflict_key,
            created_at: time::OffsetDateTime::now_utc(),
        };
        event_store.append(&seed, 0).await.unwrap();

        let error = upsert_world_bible_with_event(&pool, &row)
            .await
            .expect_err("idempotency conflict in event append must fail the whole transaction");
        assert!(error.to_string().contains("idempotency key already used"));

        // 事务化后单个函数内部要么两表都写、要么都不写：
        // 业务行随失败的事件追加一并回滚，事件流保持原样。
        assert!(load_world_bible(&pool, novel_id).await.unwrap().is_none());
        assert_eq!(event_store.count_events(novel_id).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn upsert_world_bible_with_event_in_tx_writes_both_tables_only_on_commit() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let row = WorldBibleRow {
            novel_id,
            settings_json: "[]".to_owned(),
            rules_json: "[]".to_owned(),
            locations_json: "[]".to_owned(),
            timeline_json: "[]".to_owned(),
            version: 1,
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };

        // 直接驱动 _in_tx 变体：事务内两表变更同时可见。
        let mut tx = pool.begin().await.unwrap();
        upsert_world_bible_with_event_in_tx(&mut tx, &row)
            .await
            .unwrap();
        assert_eq!(
            load_world_bible_in_tx(&mut tx, novel_id).await.unwrap(),
            Some(row.clone())
        );
        assert_eq!(
            crate::EventStore::aggregate_version_in_tx(&mut tx, AggregateId(novel_id.0))
                .await
                .unwrap(),
            1
        );

        // 手动回滚后两表均无变更，证明 _in_tx 不在内部提交。
        tx.rollback().await.unwrap();
        assert!(load_world_bible(&pool, novel_id).await.unwrap().is_none());
        assert_eq!(
            crate::EventStore::new(pool)
                .count_events(novel_id)
                .await
                .unwrap(),
            0
        );
    }
}
