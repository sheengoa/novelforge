//! Scene draft revision storage.

use anyhow::{bail, Result};
use novelforge_core::{
    api::{validate_draft_text, SceneDraftResponse},
    ids::{NovelId, SceneId},
};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use uuid::Uuid;

pub async fn latest_scene_draft(
    pool: &SqlitePool,
    scene_id: SceneId,
) -> Result<Option<SceneDraftResponse>> {
    let row = sqlx::query_as::<_, (String, i64, String)>(
        r#"
        SELECT scene_id, revision, draft_text
        FROM scene_draft_revisions
        WHERE scene_id = ?
        ORDER BY revision DESC
        LIMIT 1
        "#,
    )
    .bind(scene_id.0.to_string())
    .fetch_optional(pool)
    .await?;

    row.map(|(scene_id, revision, draft_text)| {
        Ok(SceneDraftResponse {
            scene_id: SceneId(scene_id.parse()?),
            revision: revision as u64,
            draft_text,
        })
    })
    .transpose()
}

pub async fn save_scene_draft(
    pool: &SqlitePool,
    novel_id: NovelId,
    scene_id: SceneId,
    base_revision: Option<u64>,
    draft_text: String,
) -> Result<SceneDraftResponse> {
    if let Err(error) = validate_draft_text(&draft_text) {
        bail!(error.code());
    }

    let current_revision: Option<i64> = sqlx::query_scalar(
        r#"
        SELECT MAX(revision)
        FROM scene_draft_revisions
        WHERE scene_id = ?
        "#,
    )
    .bind(scene_id.0.to_string())
    .fetch_one(pool)
    .await?;
    let current_revision = current_revision.unwrap_or(0) as u64;

    if let Some(base_revision) = base_revision {
        if base_revision != current_revision {
            bail!(
                "draft revision conflict: base revision {} does not match current revision {}",
                base_revision,
                current_revision
            );
        }
    }

    let next_revision = current_revision + 1;
    let created_at = OffsetDateTime::now_utc().unix_timestamp_nanos().to_string();

    sqlx::query(
        r#"
        INSERT INTO scene_draft_revisions (
            revision_id,
            novel_id,
            scene_id,
            revision,
            draft_text,
            base_revision,
            source,
            created_at
        )
        VALUES (?, ?, ?, ?, ?, ?, 'editor', ?)
        "#,
    )
    .bind(Uuid::now_v7().to_string())
    .bind(novel_id.0.to_string())
    .bind(scene_id.0.to_string())
    .bind(next_revision as i64)
    .bind(&draft_text)
    .bind(base_revision.map(|revision| revision as i64))
    .bind(created_at)
    .execute(pool)
    .await?;

    Ok(SceneDraftResponse {
        scene_id,
        revision: next_revision,
        draft_text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::{
        ids::{NovelId, SceneId},
        models::GenreId,
    };

    #[tokio::test]
    async fn rejects_stale_draft_revision() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        crate::novels::insert_novel(
            &pool,
            crate::novels::NewNovel {
                novel_id,
                title: "Ash Crown".to_owned(),
                genre: GenreId("xuanhuan".to_owned()),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();
        let scene_id = SceneId::new();

        save_scene_draft(&pool, novel_id, scene_id, None, "first".to_owned())
            .await
            .unwrap();
        let err = save_scene_draft(&pool, novel_id, scene_id, Some(0), "stale".to_owned())
            .await
            .unwrap_err();

        assert!(err.to_string().contains("draft revision conflict"));
    }

    #[tokio::test]
    async fn rejects_overlarge_draft_text() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let scene_id = SceneId::new();
        let err = save_scene_draft(
            &pool,
            novel_id,
            scene_id,
            None,
            "x".repeat(novelforge_core::api::DRAFT_TEXT_MAX_BYTES + 1),
        )
        .await
        .unwrap_err();

        assert!(err.to_string().contains("draft_too_large"));
    }
}
