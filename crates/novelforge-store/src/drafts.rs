//! Scene draft revision storage.

use anyhow::Result;
use novelforge_core::{
    api::{validate_draft_text, SceneDraftResponse},
    events::{Actor, DomainEventType, EventEnvelope},
    ids::{AggregateId, CorrelationId, EventId, NovelId, SceneId},
};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use uuid::Uuid;

pub async fn latest_scene_draft(
    pool: &SqlitePool,
    novel_id: NovelId,
    scene_id: SceneId,
) -> Result<Option<SceneDraftResponse>> {
    let row = sqlx::query_as::<_, (String, i64, String)>(
        r#"
        SELECT scene_id, revision, draft_text
        FROM scene_draft_revisions
        WHERE novel_id = ? AND scene_id = ?
        ORDER BY revision DESC
        LIMIT 1
        "#,
    )
    .bind(novel_id.0.to_string())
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
        return Err(novelforge_core::errors::CoreError::Validation(error.code().to_owned()).into());
    }

    // Wrap read-check-write in a transaction to close the TOCTOU window
    let mut tx = pool.begin().await?;

    let current_revision: Option<i64> = sqlx::query_scalar(
        r#"
        SELECT MAX(revision)
        FROM scene_draft_revisions
        WHERE novel_id = ? AND scene_id = ?
        "#,
    )
    .bind(novel_id.0.to_string())
    .bind(scene_id.0.to_string())
    .fetch_one(&mut *tx)
    .await?;
    let current_revision = current_revision.unwrap_or(0) as u64;

    if let Some(base_revision) = base_revision {
        if base_revision != current_revision {
            return Err(
                novelforge_core::errors::CoreError::DraftConflict { current_revision }.into(),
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
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    record_scene_draft_revision_saved_event(
        pool,
        novel_id,
        scene_id,
        next_revision,
        base_revision,
        &draft_text,
    )
    .await?;

    Ok(SceneDraftResponse {
        scene_id,
        revision: next_revision,
        draft_text,
    })
}

async fn record_scene_draft_revision_saved_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    scene_id: SceneId,
    revision: u64,
    base_revision: Option<u64>,
    draft_text: &str,
) -> Result<()> {
    let event_store = crate::EventStore::new(pool.clone());
    let aggregate_id = AggregateId(scene_draft_aggregate_id(novel_id, scene_id));
    let expected_version = event_store.aggregate_version(aggregate_id).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id,
        aggregate_version: next_version,
        event_type: DomainEventType::SceneDraftRevisionSaved,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "scene_id": scene_id,
            "revision": revision,
            "base_revision": base_revision,
            "draft_text": draft_text,
            "source": "editor",
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!("scene-draft:{}:revision-{}", scene_id.0, revision),
        created_at: OffsetDateTime::now_utc(),
    };
    event_store.append(&event, expected_version).await
}

fn scene_draft_aggregate_id(novel_id: NovelId, scene_id: SceneId) -> uuid::Uuid {
    uuid::Uuid::new_v5(
        &uuid::Uuid::NAMESPACE_URL,
        format!("novelforge:scene-draft:{}:{}", novel_id.0, scene_id.0).as_bytes(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::{
        events::DomainEventType,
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

        assert!(err
            .downcast_ref::<novelforge_core::errors::CoreError>()
            .is_some_and(|e| matches!(
                e,
                novelforge_core::errors::CoreError::DraftConflict { .. }
            )));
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

    #[tokio::test]
    async fn loads_latest_scene_draft_scoped_by_novel() {
        let pool = crate::db::connect_memory().await.unwrap();
        let first_novel_id = NovelId::new();
        let second_novel_id = NovelId::new();
        let scene_id = SceneId::new();

        save_scene_draft(
            &pool,
            first_novel_id,
            scene_id,
            None,
            "first novel draft".to_owned(),
        )
        .await
        .unwrap();
        save_scene_draft(
            &pool,
            second_novel_id,
            scene_id,
            None,
            "second novel draft".to_owned(),
        )
        .await
        .unwrap();

        let loaded = latest_scene_draft(&pool, first_novel_id, scene_id)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(loaded.draft_text, "first novel draft");
    }

    #[tokio::test]
    async fn save_scene_draft_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let scene_id = SceneId::new();

        let saved = save_scene_draft(&pool, novel_id, scene_id, None, "first draft".to_owned())
            .await
            .unwrap();

        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| event.event_type == DomainEventType::SceneDraftRevisionSaved)
            .expect("scene draft save should record a domain event");

        assert_eq!(
            event.aggregate_id.0,
            scene_draft_aggregate_id(novel_id, scene_id)
        );
        assert_eq!(event.aggregate_version, saved.revision);
        assert_eq!(event.payload_json["scene_id"], scene_id.0.to_string());
        assert_eq!(event.payload_json["revision"], saved.revision);
        assert_eq!(event.payload_json["draft_text"], saved.draft_text);
    }

    #[tokio::test]
    async fn same_scene_id_is_isolated_between_novels() {
        let pool = crate::db::connect_memory().await.unwrap();
        let first_novel_id = NovelId::new();
        let second_novel_id = NovelId::new();
        for novel_id in [first_novel_id, second_novel_id] {
            crate::novels::insert_novel(
                &pool,
                crate::novels::NewNovel {
                    novel_id,
                    title: "Shared scene test".to_owned(),
                    genre: GenreId("xuanhuan".to_owned()),
                    target_reader: "Readers".to_owned(),
                    long_term_promise: "A promise".to_owned(),
                },
            )
            .await
            .unwrap();
        }

        let shared_scene_id = SceneId::new();
        let first = save_scene_draft(
            &pool,
            first_novel_id,
            shared_scene_id,
            None,
            "first novel".to_owned(),
        )
        .await
        .unwrap();
        let second = save_scene_draft(
            &pool,
            second_novel_id,
            shared_scene_id,
            None,
            "second novel".to_owned(),
        )
        .await
        .unwrap();

        assert_eq!(first.revision, 1);
        assert_eq!(second.revision, 1);
        assert_eq!(
            latest_scene_draft(&pool, first_novel_id, shared_scene_id)
                .await
                .unwrap()
                .unwrap()
                .draft_text,
            "first novel"
        );
        assert_eq!(
            latest_scene_draft(&pool, second_novel_id, shared_scene_id)
                .await
                .unwrap()
                .unwrap()
                .draft_text,
            "second novel"
        );
    }
}
