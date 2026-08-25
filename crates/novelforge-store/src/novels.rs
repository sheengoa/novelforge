//! Novel metadata storage.

use anyhow::{bail, Result};
use novelforge_core::{
    api::NovelSummary,
    ids::NovelId,
    models::{GenreId, NovelStatus},
};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use uuid::Uuid;

pub const LOCAL_USER_ID: &str = "local-user";

pub struct NewNovel {
    pub novel_id: NovelId,
    pub title: String,
    pub genre: GenreId,
    pub target_reader: String,
    pub long_term_promise: String,
}

pub async fn ensure_local_user(pool: &SqlitePool) -> Result<()> {
    let now = now_nanos();

    sqlx::query(
        r#"
        INSERT INTO local_users (user_id, display_name, role, created_at, updated_at)
        VALUES (?, 'Local User', 'owner', ?, ?)
        ON CONFLICT(user_id) DO UPDATE SET
            display_name = excluded.display_name,
            role = excluded.role,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(LOCAL_USER_ID)
    .bind(now.clone())
    .bind(now)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn insert_novel(pool: &SqlitePool, novel: NewNovel) -> Result<()> {
    ensure_local_user(pool).await?;

    let now = now_nanos();

    sqlx::query(
        r#"
        INSERT INTO novels (
            novel_id,
            owner_id,
            title,
            genre,
            status,
            target_reader,
            long_term_promise,
            created_at,
            updated_at
        )
        VALUES (?, ?, ?, ?, 'drafting', ?, ?, ?, ?)
        "#,
    )
    .bind(novel.novel_id.0.to_string())
    .bind(LOCAL_USER_ID)
    .bind(novel.title)
    .bind(novel.genre.0)
    .bind(novel.target_reader)
    .bind(novel.long_term_promise)
    .bind(now.clone())
    .bind(now)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn list_novels(pool: &SqlitePool) -> Result<Vec<NovelSummary>> {
    let rows = sqlx::query_as::<_, (String, String, String, String)>(
        r#"
        SELECT novel_id, title, genre, status
        FROM novels
        ORDER BY updated_at DESC, rowid DESC
        "#,
    )
    .fetch_all(pool)
    .await?;

    rows.into_iter().map(row_to_summary).collect()
}

pub async fn load_novel(pool: &SqlitePool, novel_id: NovelId) -> Result<Option<NovelSummary>> {
    let row = sqlx::query_as::<_, (String, String, String, String)>(
        r#"
        SELECT novel_id, title, genre, status
        FROM novels
        WHERE novel_id = ?
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_optional(pool)
    .await?;

    row.map(row_to_summary).transpose()
}

fn row_to_summary(row: (String, String, String, String)) -> Result<NovelSummary> {
    let (novel_id, title, genre, status) = row;

    Ok(NovelSummary {
        novel_id: NovelId(Uuid::parse_str(&novel_id)?),
        title,
        genre: GenreId(genre),
        status: parse_novel_status(&status)?,
    })
}

fn parse_novel_status(status: &str) -> Result<NovelStatus> {
    match status {
        "drafting" => Ok(NovelStatus::Drafting),
        "paused" => Ok(NovelStatus::Paused),
        "archived" => Ok(NovelStatus::Archived),
        _ => bail!("unknown novel status: {status}"),
    }
}

fn now_nanos() -> String {
    OffsetDateTime::now_utc().unix_timestamp_nanos().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::{ids::NovelId, models::GenreId};

    #[tokio::test]
    async fn inserts_and_lists_novels_for_local_user() {
        let pool = crate::db::connect_memory().await.unwrap();
        ensure_local_user(&pool).await.unwrap();

        let novel_id = NovelId::new();
        insert_novel(
            &pool,
            NewNovel {
                novel_id,
                title: "Ash Crown".to_owned(),
                genre: GenreId("xuanhuan".to_owned()),
                target_reader: "Progression fantasy readers".to_owned(),
                long_term_promise: "A fallen heir reclaims a burning throne.".to_owned(),
            },
        )
        .await
        .unwrap();

        let novels = list_novels(&pool).await.unwrap();
        assert_eq!(novels.len(), 1);
        assert_eq!(novels[0].novel_id, novel_id);
        assert_eq!(novels[0].title, "Ash Crown");
    }
}
