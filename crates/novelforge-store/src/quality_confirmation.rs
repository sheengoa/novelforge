use anyhow::Result;
use novelforge_core::{
    events::{Actor, DomainEventType, EventEnvelope},
    ids::{AggregateId, CorrelationId, EventId, NovelId},
};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualityConfirmationState {
    pub false_positive_state: String,
    pub human_confirmation_state: String,
}

pub async fn save_quality_confirmation(
    pool: &SqlitePool,
    novel_id: NovelId,
    action: &str,
) -> Result<QualityConfirmationState> {
    let state = state_for_action(action)?;

    sqlx::query(
        r#"
        INSERT INTO quality_confirmations (
            confirmation_id,
            novel_id,
            false_positive_state,
            human_confirmation_state,
            action,
            created_at
        )
        VALUES (?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(Uuid::now_v7().to_string())
    .bind(novel_id.0.to_string())
    .bind(&state.false_positive_state)
    .bind(&state.human_confirmation_state)
    .bind(action)
    .bind(OffsetDateTime::now_utc().unix_timestamp_nanos().to_string())
    .execute(pool)
    .await?;

    record_quality_confirmation_saved_event(pool, novel_id, action, &state).await?;

    Ok(state)
}

async fn record_quality_confirmation_saved_event(
    pool: &SqlitePool,
    novel_id: NovelId,
    action: &str,
    state: &QualityConfirmationState,
) -> Result<()> {
    let event_store = crate::EventStore::new(pool.clone());
    let aggregate_id = AggregateId(novel_id.0);
    let expected_version = event_store.aggregate_version(aggregate_id).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id,
        aggregate_version: next_version,
        event_type: DomainEventType::QualityConfirmationSaved,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "action": action,
            "false_positive_state": state.false_positive_state,
            "human_confirmation_state": state.human_confirmation_state,
        }),
        actor: Actor::User,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "quality-confirmation:{}:event-v{}",
            novel_id.0, next_version
        ),
        created_at: OffsetDateTime::now_utc(),
    };
    event_store.append(&event, expected_version).await
}

pub async fn load_quality_confirmation(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Option<QualityConfirmationState>> {
    let row = sqlx::query_as::<_, (String, String)>(
        r#"
        SELECT false_positive_state, human_confirmation_state
        FROM quality_confirmations
        WHERE novel_id = ?
        ORDER BY created_at DESC
        LIMIT 1
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_optional(pool)
    .await?;

    Ok(row.map(
        |(false_positive_state, human_confirmation_state)| QualityConfirmationState {
            false_positive_state,
            human_confirmation_state,
        },
    ))
}

fn state_for_action(action: &str) -> Result<QualityConfirmationState> {
    match action {
        "confirm_human_review" => Ok(QualityConfirmationState {
            false_positive_state: "unreviewed".to_owned(),
            human_confirmation_state: "confirmed".to_owned(),
        }),
        "mark_false_positive" => Ok(QualityConfirmationState {
            false_positive_state: "marked_false_positive".to_owned(),
            human_confirmation_state: "confirmed".to_owned(),
        }),
        _ => anyhow::bail!("invalid quality confirmation action"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::events::DomainEventType;

    #[tokio::test]
    async fn quality_confirmation_round_trips_latest_state() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId(Uuid::now_v7());

        let first = save_quality_confirmation(&pool, novel_id, "confirm_human_review")
            .await
            .unwrap();
        assert_eq!(first.human_confirmation_state, "confirmed");

        save_quality_confirmation(&pool, novel_id, "mark_false_positive")
            .await
            .unwrap();

        let loaded = load_quality_confirmation(&pool, novel_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded.false_positive_state, "marked_false_positive");
        assert_eq!(loaded.human_confirmation_state, "confirmed");
    }

    #[tokio::test]
    async fn quality_confirmation_rejects_unknown_action() {
        let pool = crate::db::connect_memory().await.unwrap();
        let result = save_quality_confirmation(&pool, NovelId(Uuid::now_v7()), "skip_review").await;

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn quality_confirmation_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId(Uuid::now_v7());

        let state = save_quality_confirmation(&pool, novel_id, "mark_false_positive")
            .await
            .unwrap();

        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| event.event_type == DomainEventType::QualityConfirmationSaved)
            .expect("quality confirmation should record a domain event");

        assert_eq!(event.aggregate_id.0, novel_id.0);
        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["action"], "mark_false_positive");
        assert_eq!(
            event.payload_json["false_positive_state"],
            state.false_positive_state
        );
        assert_eq!(
            event.payload_json["human_confirmation_state"],
            state.human_confirmation_state
        );
    }
}
