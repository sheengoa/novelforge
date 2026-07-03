use anyhow::Result;
use sqlx::{Row, SqlitePool};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NovelSettingsRow {
    pub novel_id: String,
    pub default_length_target_min: u32,
    pub default_length_target_max: u32,
    pub updated_at: String,
}

pub async fn upsert_novel_settings(pool: &SqlitePool, row: &NovelSettingsRow) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO novel_settings (
            novel_id, default_length_target_min, default_length_target_max, updated_at
        )
        VALUES (?, ?, ?, ?)
        ON CONFLICT(novel_id) DO UPDATE SET
            default_length_target_min = excluded.default_length_target_min,
            default_length_target_max = excluded.default_length_target_max,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(&row.novel_id)
    .bind(row.default_length_target_min)
    .bind(row.default_length_target_max)
    .bind(&row.updated_at)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn load_novel_settings(
    pool: &SqlitePool,
    novel_id: &str,
) -> Result<Option<NovelSettingsRow>> {
    let row = sqlx::query(
        r#"
        SELECT novel_id, default_length_target_min, default_length_target_max, updated_at
        FROM novel_settings
        WHERE novel_id = ?
        "#,
    )
    .bind(novel_id)
    .fetch_optional(pool)
    .await?;

    row.map(|row| {
        Ok(NovelSettingsRow {
            novel_id: row.try_get("novel_id")?,
            default_length_target_min: row.try_get::<i64, _>("default_length_target_min")? as u32,
            default_length_target_max: row.try_get::<i64, _>("default_length_target_max")? as u32,
            updated_at: row.try_get("updated_at")?,
        })
    })
    .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn upsert_and_load_novel_settings() {
        let pool = crate::db::connect_memory().await.unwrap();
        crate::novels::insert_novel(
            &pool,
            crate::novels::NewNovel {
                novel_id: novelforge_core::ids::NovelId(
                    "00000000-0000-0000-0000-000000000501".parse().unwrap(),
                ),
                title: "星火".to_owned(),
                genre: novelforge_core::models::GenreId("xianxia".to_owned()),
                target_reader: "热血读者".to_owned(),
                long_term_promise: "一路追光".to_owned(),
            },
        )
        .await
        .unwrap();

        upsert_novel_settings(
            &pool,
            &NovelSettingsRow {
                novel_id: "00000000-0000-0000-0000-000000000501".to_owned(),
                default_length_target_min: 5000,
                default_length_target_max: 6000,
                updated_at: "2026-07-03T00:00:01Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let settings = load_novel_settings(&pool, "00000000-0000-0000-0000-000000000501")
            .await
            .unwrap()
            .expect("settings should exist");
        assert_eq!(settings.default_length_target_min, 5000);
        assert_eq!(settings.default_length_target_max, 6000);
    }
}
