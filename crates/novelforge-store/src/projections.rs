use anyhow::Result;
use novelforge_core::{api::CurrentReadModel, ids::NovelId};
use sqlx::SqlitePool;
use time::OffsetDateTime;

pub async fn save_current_read_model(
    pool: &SqlitePool,
    novel_id: NovelId,
    model: &CurrentReadModel,
) -> Result<()> {
    let model_json = serde_json::to_string(model)?;
    let updated_at = OffsetDateTime::now_utc().unix_timestamp_nanos().to_string();

    sqlx::query(
        r#"
        INSERT INTO read_model_current (novel_id, model_json, updated_at)
        VALUES (?, ?, ?)
        ON CONFLICT(novel_id) DO UPDATE SET
            model_json = excluded.model_json,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(novel_id.0.to_string())
    .bind(model_json)
    .bind(updated_at)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn load_current_read_model(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Option<CurrentReadModel>> {
    let model_json: Option<String> =
        sqlx::query_scalar("SELECT model_json FROM read_model_current WHERE novel_id = ?")
            .bind(novel_id.0.to_string())
            .fetch_optional(pool)
            .await?;

    model_json
        .map(|json| serde_json::from_str(&json).map_err(Into::into))
        .transpose()
}

pub async fn record_projection_status(
    pool: &SqlitePool,
    projection_name: &str,
    novel_id: NovelId,
    last_event_id: Option<&str>,
) -> Result<()> {
    let updated_at = OffsetDateTime::now_utc().unix_timestamp_nanos().to_string();

    sqlx::query(
        r#"
        INSERT INTO projection_status (projection_name, novel_id, last_event_id, updated_at)
        VALUES (?, ?, ?, ?)
        ON CONFLICT(projection_name, novel_id) DO UPDATE SET
            last_event_id = excluded.last_event_id,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(projection_name)
    .bind(novel_id.0.to_string())
    .bind(last_event_id)
    .bind(updated_at)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn projection_is_current(
    pool: &SqlitePool,
    projection_name: &str,
    novel_id: NovelId,
) -> Result<bool> {
    let projection_last_event_id: Option<String> = sqlx::query_scalar(
        "SELECT last_event_id FROM projection_status WHERE projection_name = ? AND novel_id = ?",
    )
    .bind(projection_name)
    .bind(novel_id.0.to_string())
    .fetch_optional(pool)
    .await?;

    let latest_event_id: Option<String> = sqlx::query_scalar(
        r#"
        SELECT event_id
        FROM event_store
        WHERE novel_id = ?
        ORDER BY sequence DESC
        LIMIT 1
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_optional(pool)
    .await?;

    Ok(projection_last_event_id.is_some() && projection_last_event_id == latest_event_id)
}
