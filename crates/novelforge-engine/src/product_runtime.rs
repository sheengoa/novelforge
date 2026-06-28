use std::collections::BTreeMap;

use anyhow::Result;
use novelforge_core::{
    api::{
        CreateNovelRequest, CreateNovelResponse, CurrentReadModel, ExportedChapter,
        NovelExportResponse,
    },
    ids::{ChapterId, NovelId},
    models::{AuthorIntent, GenreId, Novel, NovelStatus},
};
use novelforge_store::{
    novels::{insert_novel, NewNovel},
    projections::{load_current_read_model, save_current_read_model},
};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use uuid::Uuid;

pub async fn create_novel(
    pool: &SqlitePool,
    request: CreateNovelRequest,
) -> Result<CreateNovelResponse> {
    if let Err(error) = request.validate() {
        anyhow::bail!(error.code());
    }

    let novel_id = NovelId::new();
    let now = OffsetDateTime::now_utc();
    let genre = GenreId("xuanhuan".to_owned());

    insert_novel(
        pool,
        NewNovel {
            novel_id,
            title: request.title.clone(),
            genre: genre.clone(),
            target_reader: request.target_reader.clone(),
            long_term_promise: request.long_term_promise.clone(),
        },
    )
    .await?;

    let mut read_model = crate::workflow::build_demo_read_model();
    read_model.novel = Novel {
        id: novel_id,
        title: request.title.clone(),
        genre,
        status: NovelStatus::Drafting,
        created_at: now,
        updated_at: now,
    };
    read_model.author_intent = AuthorIntent {
        novel_id,
        target_reader: request.target_reader,
        long_term_promise: request.long_term_promise.clone(),
        must_keep: Vec::new(),
        must_avoid: Vec::new(),
        tone_preference: Vec::new(),
    };
    read_model.current_focus.novel_id = novel_id;
    read_model.opening_pack.novel_id = novel_id;
    read_model.opening_pack.long_term_promise = request.long_term_promise;

    for plotline in &mut read_model.plotlines {
        plotline.novel_id = novel_id;
    }

    for scene in &mut read_model.scenes {
        scene.novel_id = novel_id;
    }

    save_current_read_model(pool, novel_id, &read_model).await?;

    Ok(CreateNovelResponse {
        novel_id,
        title: request.title,
    })
}

pub async fn load_read_model(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Option<CurrentReadModel>> {
    load_current_read_model(pool, novel_id).await
}

pub async fn export_novel(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Option<NovelExportResponse>> {
    let Some(read_model) = load_current_read_model(pool, novel_id).await? else {
        return Ok(None);
    };

    let mut chapters_by_id = BTreeMap::<String, (ChapterId, Vec<_>)>::new();
    for scene in read_model.scenes {
        let key = scene.chapter_id.0.to_string();
        chapters_by_id
            .entry(key)
            .or_insert_with(|| (scene.chapter_id, Vec::new()))
            .1
            .push(scene);
    }

    let export = NovelExportResponse {
        novel_id,
        title: read_model.novel.title,
        chapters: chapters_by_id
            .into_values()
            .map(|(chapter_id, scenes)| ExportedChapter { chapter_id, scenes })
            .collect(),
        audit_records: read_model.latest_verdict.into_iter().collect(),
        plotlines: read_model.plotlines,
    };

    record_export_manifest(pool, novel_id, &export).await?;

    Ok(Some(export))
}

async fn record_export_manifest(
    pool: &SqlitePool,
    novel_id: NovelId,
    export: &NovelExportResponse,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO export_manifests (
            export_id,
            novel_id,
            export_kind,
            payload_json,
            created_at
        )
        VALUES (?, ?, 'novel_json', ?, ?)
        "#,
    )
    .bind(Uuid::now_v7().to_string())
    .bind(novel_id.0.to_string())
    .bind(serde_json::to_string(export)?)
    .bind(OffsetDateTime::now_utc().unix_timestamp_nanos().to_string())
    .execute(pool)
    .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::api::CreateNovelRequest;

    #[tokio::test]
    async fn rejects_invalid_novel_metadata() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let err = create_novel(
            &pool,
            CreateNovelRequest {
                title: " ".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap_err();

        assert!(err.to_string().contains("invalid_novel_title"));
    }

    #[tokio::test]
    async fn creates_novel_and_loads_its_read_model() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let created = create_novel(
            &pool,
            CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();

        let read_model = load_read_model(&pool, created.novel_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(read_model.novel.title, "Ash Crown");
        assert_eq!(
            read_model.author_intent.long_term_promise,
            "A fallen heir rebuilds a flame empire."
        );
    }

    #[tokio::test]
    async fn exports_novel_chapters_audit_records_and_plotlines() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let created = create_novel(
            &pool,
            CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();

        let exported = export_novel(&pool, created.novel_id)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(exported.novel_id, created.novel_id);
        assert_eq!(exported.title, "Ash Crown");
        assert!(!exported.chapters.is_empty());
        assert!(!exported.chapters[0].scenes.is_empty());
        assert!(!exported.audit_records.is_empty());
        assert!(!exported.plotlines.is_empty());

        let manifest_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM export_manifests WHERE novel_id = ?")
                .bind(created.novel_id.0.to_string())
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(manifest_count, 1);
    }
}
