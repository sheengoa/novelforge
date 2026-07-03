use anyhow::Result;
use novelforge_core::events::{Actor, DomainEventType, EventEnvelope};
use novelforge_core::ids::{AggregateId, CorrelationId, EventId};
use novelforge_core::ids::{ChapterId, NovelId};
use sqlx::SqlitePool;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionHunkCreatedRow {
    pub novel_id: NovelId,
    pub chapter_id: ChapterId,
    pub hunk_id: String,
    pub before: String,
    pub after: String,
    pub instruction: String,
    pub quality_review: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionHunkAppliedRow {
    pub novel_id: NovelId,
    pub chapter_id: ChapterId,
    pub hunk_id: String,
    pub before: String,
    pub after: String,
    pub action: String,
    pub content: String,
    pub word_count: u32,
}

pub async fn record_revision_hunk_created(
    pool: &SqlitePool,
    row: &RevisionHunkCreatedRow,
) -> Result<()> {
    record_revision_hunk_event(
        pool,
        row.novel_id,
        DomainEventType::RevisionHunkCreated,
        serde_json::json!({
            "chapter_id": row.chapter_id,
            "hunk_id": row.hunk_id,
            "before": row.before,
            "after": row.after,
            "instruction": row.instruction,
            "quality_review": row.quality_review,
        }),
        format!("revision-hunk-created:{}:{}", row.chapter_id.0, row.hunk_id),
    )
    .await
}

pub async fn record_revision_hunk_applied(
    pool: &SqlitePool,
    row: &RevisionHunkAppliedRow,
) -> Result<()> {
    record_revision_hunk_event(
        pool,
        row.novel_id,
        DomainEventType::RevisionHunkApplied,
        serde_json::json!({
            "chapter_id": row.chapter_id,
            "hunk_id": row.hunk_id,
            "before": row.before,
            "after": row.after,
            "action": row.action,
            "content": row.content,
            "word_count": row.word_count,
        }),
        format!(
            "revision-hunk-applied:{}:{}:{}",
            row.chapter_id.0, row.hunk_id, row.action
        ),
    )
    .await
}

async fn record_revision_hunk_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    event_type: DomainEventType,
    payload_json: serde_json::Value,
    idempotency_prefix: String,
) -> Result<()> {
    let event_store = crate::EventStore::new(pool.clone());
    let expected_version = event_store
        .aggregate_version(AggregateId(novel_id.0))
        .await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id: AggregateId(novel_id.0),
        aggregate_version: next_version,
        event_type,
        payload_schema_version: 1,
        payload_json,
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!("{idempotency_prefix}:event-v{next_version}"),
        created_at: time::OffsetDateTime::now_utc(),
    };
    event_store.append(&event, expected_version).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn revision_hunk_created_and_applied_record_domain_events() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter_id = ChapterId::new();

        record_revision_hunk_created(
            &pool,
            &RevisionHunkCreatedRow {
                novel_id,
                chapter_id,
                hunk_id: "hunk-1".to_owned(),
                before: "自己还有退路".to_owned(),
                after: "自己已经没有退路".to_owned(),
                instruction: "改成已经没有退路".to_owned(),
                quality_review: serde_json::json!({
                    "score": 0.92,
                    "requires_review": false,
                    "dimensions": [
                        { "name": "instruction_match", "score": 1.0, "status": "passed" },
                        { "name": "applicability", "score": 1.0, "status": "passed" }
                    ],
                }),
            },
        )
        .await
        .unwrap();
        record_revision_hunk_applied(
            &pool,
            &RevisionHunkAppliedRow {
                novel_id,
                chapter_id,
                hunk_id: "hunk-1".to_owned(),
                before: "自己还有退路".to_owned(),
                after: "自己已经没有退路".to_owned(),
                action: "accept".to_owned(),
                content: "林越低声说，自己已经没有退路。山风吹过。".to_owned(),
                word_count: 21,
            },
        )
        .await
        .unwrap();

        let events = crate::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0].event_type,
            novelforge_core::events::DomainEventType::RevisionHunkCreated
        );
        assert_eq!(events[0].payload_json["hunk_id"], "hunk-1");
        assert_eq!(events[0].payload_json["before"], "自己还有退路");
        assert_eq!(events[0].payload_json["after"], "自己已经没有退路");
        assert_eq!(events[0].payload_json["quality_review"]["score"], 0.92);
        assert_eq!(
            events[0].payload_json["quality_review"]["dimensions"][0]["name"],
            "instruction_match"
        );
        assert_eq!(
            events[1].event_type,
            novelforge_core::events::DomainEventType::RevisionHunkApplied
        );
        assert_eq!(events[1].payload_json["action"], "accept");
        assert_eq!(
            events[1].payload_json["content"],
            "林越低声说，自己已经没有退路。山风吹过。"
        );
    }
}
