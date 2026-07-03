use anyhow::Result;
use novelforge_core::events::{Actor, DomainEventType, EventEnvelope};
use novelforge_core::ids::NovelId;
use novelforge_core::ids::{AggregateId, CorrelationId, EventId};
use sqlx::{Row, SqlitePool};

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
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn upsert_world_bible_with_event(pool: &SqlitePool, row: &WorldBibleRow) -> Result<()> {
    upsert_world_bible(pool, row).await?;

    let event_store = crate::EventStore::new(pool.clone());
    let expected_version = event_store
        .aggregate_version(AggregateId(row.novel_id.0))
        .await?;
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
    event_store.append(&event, expected_version).await
}

pub async fn load_world_bible(
    pool: &SqlitePool,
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
    .fetch_optional(pool)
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
}
