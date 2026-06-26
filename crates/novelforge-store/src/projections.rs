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
