//! 章节富类型与 `ChapterRow` 的映射,以及保存/加载/列举。

use anyhow::Result;
use novelforge_core::ids::NovelId;
use novelforge_core::models::FinalVerdict;
use sqlx::SqlitePool;

use crate::series::chapter::{Chapter, ChapterBody, ChapterStatus};

fn verdict_to_str(verdict: &FinalVerdict) -> &'static str {
    match verdict {
        FinalVerdict::Pass => "pass",
        FinalVerdict::Revise => "revise",
        FinalVerdict::HumanReview => "human_review",
        FinalVerdict::Blocked => "blocked",
    }
}

fn verdict_from_str(value: &str) -> Option<FinalVerdict> {
    match value {
        "pass" => Some(FinalVerdict::Pass),
        "revise" => Some(FinalVerdict::Revise),
        "human_review" => Some(FinalVerdict::HumanReview),
        "blocked" => Some(FinalVerdict::Blocked),
        _ => None,
    }
}

fn to_row(chapter: &Chapter) -> Result<novelforge_store::chapters::ChapterRow> {
    Ok(novelforge_store::chapters::ChapterRow {
        chapter_id: chapter.id,
        novel_id: chapter.novel_id,
        chapter_index: chapter.index,
        title: chapter.title.clone(),
        status: chapter.status.as_str().to_owned(),
        plan_json: None, // 后续阶段填入 ChapterPlan
        body_json: chapter
            .body
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?,
        final_verdict: chapter
            .final_verdict
            .as_ref()
            .map(|v| verdict_to_str(v).to_owned()),
    })
}

fn from_row(row: novelforge_store::chapters::ChapterRow) -> Result<Chapter> {
    let body: Option<ChapterBody> = row
        .body_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?;
    Ok(Chapter {
        id: row.chapter_id,
        novel_id: row.novel_id,
        index: row.chapter_index,
        title: row.title,
        status: ChapterStatus::parse_str(&row.status),
        body,
        final_verdict: row.final_verdict.as_deref().and_then(verdict_from_str),
    })
}

pub async fn save_chapter(pool: &SqlitePool, chapter: &Chapter) -> Result<()> {
    novelforge_store::chapters::upsert_chapter(pool, &to_row(chapter)?).await
}

pub async fn load_chapter(
    pool: &SqlitePool,
    novel_id: NovelId,
    index: u32,
) -> Result<Option<Chapter>> {
    novelforge_store::chapters::load_chapter(pool, novel_id, index)
        .await?
        .map(from_row)
        .transpose()
}

pub async fn list_chapters(pool: &SqlitePool, novel_id: NovelId) -> Result<Vec<Chapter>> {
    novelforge_store::chapters::list_chapters(pool, novel_id)
        .await?
        .into_iter()
        .map(from_row)
        .collect()
}

pub async fn next_chapter_index(pool: &SqlitePool, novel_id: NovelId) -> Result<u32> {
    Ok(
        novelforge_store::chapters::max_chapter_index(pool, novel_id)
            .await?
            .map(|max| max + 1)
            .unwrap_or(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::chapter::{Chapter, ChapterBody, ChapterStatus};
    use crate::team::artifacts::DraftScene;
    use novelforge_core::ids::{ChapterId, NovelId, SceneId};

    fn chapter(novel_id: NovelId, index: u32) -> Chapter {
        Chapter {
            id: ChapterId::new(),
            novel_id,
            index,
            title: format!("第 {index} 章"),
            status: ChapterStatus::Published,
            body: Some(ChapterBody {
                scenes: vec![DraftScene {
                    scene_id: SceneId::new(),
                    text: "场景正文".to_owned(),
                    char_count: 4,
                    conflict_marker: "intensity:6".to_owned(),
                }],
                full_text: "场景正文".to_owned(),
                char_count: 4,
            }),
            final_verdict: Some(FinalVerdict::Pass),
        }
    }

    #[tokio::test]
    async fn save_and_load_chapter_roundtrips_body() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let ch = chapter(novel_id, 1);
        save_chapter(&pool, &ch).await.unwrap();

        let loaded = load_chapter(&pool, novel_id, 1).await.unwrap().unwrap();
        assert_eq!(loaded.title, ch.title);
        assert_eq!(loaded.status, ChapterStatus::Published);
        assert_eq!(loaded.body.unwrap().scenes.len(), 1);
        assert!(matches!(loaded.final_verdict, Some(FinalVerdict::Pass)));
    }

    #[tokio::test]
    async fn next_chapter_index_advances_after_save() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        assert_eq!(next_chapter_index(&pool, novel_id).await.unwrap(), 1);
        save_chapter(&pool, &chapter(novel_id, 1)).await.unwrap();
        save_chapter(&pool, &chapter(novel_id, 2)).await.unwrap();
        assert_eq!(next_chapter_index(&pool, novel_id).await.unwrap(), 3);
    }

    #[tokio::test]
    async fn list_chapters_returns_all_in_order() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        save_chapter(&pool, &chapter(novel_id, 2)).await.unwrap();
        save_chapter(&pool, &chapter(novel_id, 1)).await.unwrap();
        let all = list_chapters(&pool, novel_id).await.unwrap();
        assert_eq!(all.iter().map(|c| c.index).collect::<Vec<_>>(), vec![1, 2]);
    }
}
