use anyhow::Result;
use novelforge_core::events::{Actor, DomainEventType, EventEnvelope};
use novelforge_core::ids::NovelId;
use novelforge_core::ids::{AggregateId, CorrelationId, EventId};
use sqlx::{Row, SqliteConnection, SqlitePool};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterRow {
    pub id: uuid::Uuid,
    pub novel_id: NovelId,
    pub name: String,
    pub aliases_json: String,
    pub role: String,
    pub traits_json: String,
    pub relationships_json: String,
    pub arc_stage: String,
    pub arc_beats_json: String,
    pub rule_bindings_json: String,
    pub first_appearance_chapter: Option<u32>,
    pub status: String,
    pub died_in_chapter: Option<u32>,
    pub updated_at: String,
}

pub async fn upsert_character(pool: &SqlitePool, row: &CharacterRow) -> Result<()> {
    let mut conn = pool.acquire().await?;
    upsert_character_in_tx(&mut conn, row).await
}

async fn upsert_character_in_tx(conn: &mut SqliteConnection, row: &CharacterRow) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO characters (
            id, novel_id, name, aliases_json, role, traits_json, relationships_json,
            arc_stage, arc_beats_json, rule_bindings_json, first_appearance_chapter,
            status, died_in_chapter, updated_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            name = excluded.name,
            aliases_json = excluded.aliases_json,
            role = excluded.role,
            traits_json = excluded.traits_json,
            relationships_json = excluded.relationships_json,
            arc_stage = excluded.arc_stage,
            arc_beats_json = excluded.arc_beats_json,
            rule_bindings_json = excluded.rule_bindings_json,
            first_appearance_chapter = excluded.first_appearance_chapter,
            status = excluded.status,
            died_in_chapter = excluded.died_in_chapter,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(row.id.to_string())
    .bind(row.novel_id.0.to_string())
    .bind(&row.name)
    .bind(&row.aliases_json)
    .bind(&row.role)
    .bind(&row.traits_json)
    .bind(&row.relationships_json)
    .bind(&row.arc_stage)
    .bind(&row.arc_beats_json)
    .bind(&row.rule_bindings_json)
    .bind(row.first_appearance_chapter.map(|value| value as i64))
    .bind(&row.status)
    .bind(row.died_in_chapter.map(|value| value as i64))
    .bind(&row.updated_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn upsert_character_with_event(pool: &SqlitePool, row: &CharacterRow) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = upsert_character_with_event_in_tx(&mut tx, row).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`upsert_character_with_event`] 的事务内实现：传入已开启事务的连接
/// （`&mut *tx`），不在内部提交。
pub async fn upsert_character_with_event_in_tx(
    conn: &mut SqliteConnection,
    row: &CharacterRow,
) -> Result<()> {
    upsert_character_in_tx(conn, row).await?;

    let expected_version =
        crate::EventStore::aggregate_version_in_tx(conn, AggregateId(row.novel_id.0)).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id: row.novel_id,
        aggregate_id: AggregateId(row.novel_id.0),
        aggregate_version: next_version,
        event_type: DomainEventType::CharacterUpserted,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "id": row.id.to_string(),
            "novel_id": row.novel_id,
            "name": row.name,
            "aliases": serde_json::from_str::<serde_json::Value>(&row.aliases_json)?,
            "role": row.role,
            "traits": serde_json::from_str::<serde_json::Value>(&row.traits_json)?,
            "relationships": serde_json::from_str::<serde_json::Value>(&row.relationships_json)?,
            "arc_stage": row.arc_stage,
            "arc_beats": serde_json::from_str::<serde_json::Value>(&row.arc_beats_json)?,
            "rule_bindings": serde_json::from_str::<serde_json::Value>(&row.rule_bindings_json)?,
            "first_appearance_chapter": row.first_appearance_chapter,
            "status": row.status,
            "died_in_chapter": row.died_in_chapter,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "character:{}:{}:event-v{}",
            row.novel_id.0, row.id, next_version
        ),
        created_at: time::OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

pub async fn list_characters(pool: &SqlitePool, novel_id: NovelId) -> Result<Vec<CharacterRow>> {
    let rows = sqlx::query(
        r#"
        SELECT id, novel_id, name, aliases_json, role, traits_json, relationships_json,
               arc_stage, arc_beats_json, rule_bindings_json, first_appearance_chapter,
               status, died_in_chapter, updated_at
        FROM characters
        WHERE novel_id = ?
        ORDER BY name ASC, id ASC
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(row_to_character).collect()
}

pub async fn load_character(
    pool: &SqlitePool,
    novel_id: NovelId,
    character_id: uuid::Uuid,
) -> Result<Option<CharacterRow>> {
    let row = sqlx::query(
        r#"
        SELECT id, novel_id, name, aliases_json, role, traits_json, relationships_json,
               arc_stage, arc_beats_json, rule_bindings_json, first_appearance_chapter,
               status, died_in_chapter, updated_at
        FROM characters
        WHERE novel_id = ? AND id = ?
        "#,
    )
    .bind(novel_id.0.to_string())
    .bind(character_id.to_string())
    .fetch_optional(pool)
    .await?;
    row.map(row_to_character).transpose()
}

fn row_to_character(row: sqlx::sqlite::SqliteRow) -> Result<CharacterRow> {
    Ok(CharacterRow {
        id: uuid::Uuid::parse_str(&row.try_get::<String, _>("id")?)?,
        novel_id: NovelId(uuid::Uuid::parse_str(
            &row.try_get::<String, _>("novel_id")?,
        )?),
        name: row.try_get("name")?,
        aliases_json: row.try_get("aliases_json")?,
        role: row.try_get("role")?,
        traits_json: row.try_get("traits_json")?,
        relationships_json: row.try_get("relationships_json")?,
        arc_stage: row.try_get("arc_stage")?,
        arc_beats_json: row.try_get("arc_beats_json")?,
        rule_bindings_json: row.try_get("rule_bindings_json")?,
        first_appearance_chapter: row
            .try_get::<Option<i64>, _>("first_appearance_chapter")?
            .map(|value| value as u32),
        status: row.try_get("status")?,
        died_in_chapter: row
            .try_get::<Option<i64>, _>("died_in_chapter")?
            .map(|value| value as u32),
        updated_at: row.try_get("updated_at")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn character(novel_id: NovelId, name: &str) -> CharacterRow {
        CharacterRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            name: name.to_owned(),
            aliases_json: r#"["林少"]"#.to_owned(),
            role: "protagonist".to_owned(),
            traits_json: r#"["骄傲","冷静"]"#.to_owned(),
            relationships_json: r#"[{"target":"林家","kind":"仇敌"}]"#.to_owned(),
            arc_stage: "awakening".to_owned(),
            arc_beats_json: r#"[{"beat_id":"beat-1","role_in_beat":"觉醒"}]"#.to_owned(),
            rule_bindings_json: r#"[{"rule_id":"rule-1","binding_type":"power"}]"#.to_owned(),
            first_appearance_chapter: Some(1),
            status: "active".to_owned(),
            died_in_chapter: None,
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        }
    }

    #[tokio::test]
    async fn characters_roundtrip_list_and_update() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let mut row = character(novel_id, "林越");

        upsert_character(&pool, &row).await.unwrap();
        assert_eq!(
            load_character(&pool, novel_id, row.id).await.unwrap(),
            Some(row.clone())
        );
        assert_eq!(
            list_characters(&pool, novel_id).await.unwrap(),
            vec![row.clone()]
        );

        row.arc_stage = "revenge".to_owned();
        row.status = "dormant".to_owned();
        row.updated_at = "2026-07-01T00:01:00Z".to_owned();
        upsert_character(&pool, &row).await.unwrap();
        assert_eq!(list_characters(&pool, novel_id).await.unwrap(), vec![row]);
    }

    #[tokio::test]
    async fn characters_are_scoped_by_novel() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_a = NovelId::new();
        let novel_b = NovelId::new();
        let character_a = character(novel_a, "林越");
        let character_b = character(novel_b, "梅");
        upsert_character(&pool, &character_a).await.unwrap();
        upsert_character(&pool, &character_b).await.unwrap();

        assert_eq!(
            list_characters(&pool, novel_a).await.unwrap(),
            vec![character_a]
        );
        assert_eq!(
            list_characters(&pool, novel_b).await.unwrap(),
            vec![character_b]
        );
    }

    #[tokio::test]
    async fn character_eventized_upsert_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let row = character(novel_id, "林越");

        upsert_character_with_event(&pool, &row).await.unwrap();

        assert_eq!(
            list_characters(&pool, novel_id).await.unwrap(),
            vec![row.clone()]
        );
        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::CharacterUpserted
            })
            .expect("character upsert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["name"], "林越");
        assert_eq!(event.payload_json["traits"][1], "冷静");
    }
}
