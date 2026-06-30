//! 章节行 I/O。只依赖 `novelforge-core` ids 与 JSON 字符串,富类型在 engine 层映射。

use anyhow::Result;
use novelforge_core::ids::{ChapterId, NovelId};
use sqlx::{Row, SqlitePool};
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
}

pub async fn upsert_chapter(pool: &SqlitePool, row: &ChapterRow) -> Result<()> {
    let now = OffsetDateTime::now_utc().unix_timestamp_nanos().to_string();
    sqlx::query(
        r#"
        INSERT INTO chapters (
            chapter_id, novel_id, chapter_index, title, status,
            plan_json, body_json, final_verdict, created_at, updated_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(novel_id, chapter_index) DO UPDATE SET
            title = excluded.title,
            status = excluded.status,
            plan_json = excluded.plan_json,
            body_json = excluded.body_json,
            final_verdict = excluded.final_verdict,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(row.chapter_id.0.to_string())
    .bind(row.novel_id.0.to_string())
    .bind(row.chapter_index as i64)
    .bind(&row.title)
    .bind(&row.status)
    .bind(&row.plan_json)
    .bind(&row.body_json)
    .bind(&row.final_verdict)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn load_chapter(
    pool: &SqlitePool,
    novel_id: NovelId,
    chapter_index: u32,
) -> Result<Option<ChapterRow>> {
    let row = sqlx::query(
        r#"
        SELECT chapter_id, novel_id, chapter_index, title, status,
               plan_json, body_json, final_verdict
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

pub async fn list_chapters(pool: &SqlitePool, novel_id: NovelId) -> Result<Vec<ChapterRow>> {
    let rows = sqlx::query(
        r#"
        SELECT chapter_id, novel_id, chapter_index, title, status,
               plan_json, body_json, final_verdict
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
        plan_json: row.try_get("plan_json")?,
        body_json: row.try_get("body_json")?,
        final_verdict: row.try_get("final_verdict")?,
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
}
