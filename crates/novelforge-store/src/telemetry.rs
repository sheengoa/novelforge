//! LLM call telemetry storage.

use anyhow::Result;
use novelforge_core::{api::DiagnosticsResponse, ids::NovelId};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use uuid::Uuid;

pub struct NewLlmCall {
    pub novel_id: Option<NovelId>,
    pub provider_kind: String,
    pub model: String,
    pub operation: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub latency_ms: u64,
    pub retry_count: u64,
    pub status: String,
    pub error_kind: Option<String>,
}

pub async fn record_llm_call(pool: &SqlitePool, call: NewLlmCall) -> Result<()> {
    let total_tokens = call.prompt_tokens + call.completion_tokens;
    let now = OffsetDateTime::now_utc().unix_timestamp_nanos().to_string();

    sqlx::query(
        r#"
        INSERT INTO llm_call_telemetry (
            call_id,
            novel_id,
            provider_kind,
            model,
            operation,
            prompt_tokens,
            completion_tokens,
            total_tokens,
            latency_ms,
            retry_count,
            status,
            error_kind,
            created_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(Uuid::now_v7().to_string())
    .bind(call.novel_id.map(|novel_id| novel_id.0.to_string()))
    .bind(call.provider_kind)
    .bind(call.model)
    .bind(call.operation)
    .bind(call.prompt_tokens as i64)
    .bind(call.completion_tokens as i64)
    .bind(total_tokens as i64)
    .bind(call.latency_ms as i64)
    .bind(call.retry_count as i64)
    .bind(call.status)
    .bind(call.error_kind)
    .bind(now)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn load_diagnostics(pool: &SqlitePool) -> Result<DiagnosticsResponse> {
    let (
        total_llm_calls,
        total_tokens,
        average_latency_ms,
        error_count,
        blocked_call_count,
        human_intervention_count,
    ) = sqlx::query_as::<_, (i64, Option<i64>, Option<f64>, i64, i64, i64)>(
        r#"
            SELECT
                COUNT(*) AS total_llm_calls,
                SUM(total_tokens) AS total_tokens,
                AVG(latency_ms) AS average_latency_ms,
                SUM(CASE WHEN status = 'error' OR error_kind IS NOT NULL THEN 1 ELSE 0 END)
                    AS error_count,
                SUM(CASE WHEN status = 'blocked' THEN 1 ELSE 0 END) AS blocked_call_count,
                SUM(CASE WHEN status = 'human_intervention' THEN 1 ELSE 0 END)
                    AS human_intervention_count
            FROM llm_call_telemetry
            "#,
    )
    .fetch_one(pool)
    .await?;
    let blocker_rate_percent = percent(blocked_call_count, total_llm_calls);
    let human_intervention_rate_percent = percent(human_intervention_count, total_llm_calls);

    Ok(DiagnosticsResponse {
        total_llm_calls: total_llm_calls as u64,
        total_tokens: total_tokens.unwrap_or(0) as u64,
        average_latency_ms: average_latency_ms.unwrap_or(0.0).round() as u64,
        error_count: error_count as u64,
        blocked_call_count: blocked_call_count as u64,
        human_intervention_count: human_intervention_count as u64,
        blocker_rate_percent,
        human_intervention_rate_percent,
    })
}

fn percent(count: i64, total: i64) -> u64 {
    if total == 0 {
        0
    } else {
        ((count as f64 / total as f64) * 100.0).round() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::ids::NovelId;

    #[tokio::test]
    async fn aggregates_llm_call_diagnostics() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();

        record_llm_call(
            &pool,
            NewLlmCall {
                novel_id: Some(novel_id),
                provider_kind: "mock".to_owned(),
                model: "writer".to_owned(),
                operation: "draft".to_owned(),
                prompt_tokens: 10,
                completion_tokens: 20,
                latency_ms: 100,
                retry_count: 0,
                status: "ok".to_owned(),
                error_kind: None,
            },
        )
        .await
        .unwrap();
        record_llm_call(
            &pool,
            NewLlmCall {
                novel_id: Some(novel_id),
                provider_kind: "mock".to_owned(),
                model: "auditor".to_owned(),
                operation: "audit".to_owned(),
                prompt_tokens: 5,
                completion_tokens: 5,
                latency_ms: 300,
                retry_count: 1,
                status: "error".to_owned(),
                error_kind: Some("timeout".to_owned()),
            },
        )
        .await
        .unwrap();
        record_llm_call(
            &pool,
            NewLlmCall {
                novel_id: Some(novel_id),
                provider_kind: "mock".to_owned(),
                model: "reviewer".to_owned(),
                operation: "review".to_owned(),
                prompt_tokens: 4,
                completion_tokens: 6,
                latency_ms: 100,
                retry_count: 0,
                status: "blocked".to_owned(),
                error_kind: None,
            },
        )
        .await
        .unwrap();
        record_llm_call(
            &pool,
            NewLlmCall {
                novel_id: Some(novel_id),
                provider_kind: "mock".to_owned(),
                model: "reviewer".to_owned(),
                operation: "review".to_owned(),
                prompt_tokens: 7,
                completion_tokens: 3,
                latency_ms: 300,
                retry_count: 0,
                status: "human_intervention".to_owned(),
                error_kind: None,
            },
        )
        .await
        .unwrap();

        let diagnostics = load_diagnostics(&pool).await.unwrap();
        assert_eq!(diagnostics.total_llm_calls, 4);
        assert_eq!(diagnostics.total_tokens, 60);
        assert_eq!(diagnostics.average_latency_ms, 200);
        assert_eq!(diagnostics.error_count, 1);
        assert_eq!(diagnostics.blocked_call_count, 1);
        assert_eq!(diagnostics.human_intervention_count, 1);
        assert_eq!(diagnostics.blocker_rate_percent, 25);
        assert_eq!(diagnostics.human_intervention_rate_percent, 25);
    }
}
