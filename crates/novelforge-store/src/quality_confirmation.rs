use anyhow::Result;
use novelforge_core::ids::NovelId;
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

    Ok(state)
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
}
