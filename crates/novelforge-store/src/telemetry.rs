//! LLM call telemetry storage.

use anyhow::Result;
use novelforge_core::{
    api::{
        BusinessQualityMetrics, CostSummary, DiagnosticsResponse, FailureClassSummary,
        LatencyBucketSummary,
    },
    events::{Actor, DomainEventType, EventEnvelope},
    ids::{AggregateId, CorrelationId, EventId, NovelId},
};
use sqlx::{SqliteConnection, SqlitePool};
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

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn record_llm_call(pool: &SqlitePool, call: NewLlmCall) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = record_llm_call_in_tx(&mut tx, call).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`record_llm_call`] 的事务内实现：传入已开启事务的连接（`&mut *tx`），
/// 不在内部提交。
pub async fn record_llm_call_in_tx(conn: &mut SqliteConnection, call: NewLlmCall) -> Result<()> {
    let total_tokens = call.prompt_tokens + call.completion_tokens;
    let call_id = Uuid::now_v7();
    let trace_id = Uuid::now_v7().to_string();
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
            trace_id,
            created_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(call_id.to_string())
    .bind(call.novel_id.map(|novel_id| novel_id.0.to_string()))
    .bind(&call.provider_kind)
    .bind(&call.model)
    .bind(&call.operation)
    .bind(call.prompt_tokens as i64)
    .bind(call.completion_tokens as i64)
    .bind(total_tokens as i64)
    .bind(call.latency_ms as i64)
    .bind(call.retry_count as i64)
    .bind(&call.status)
    .bind(&call.error_kind)
    .bind(&trace_id)
    .bind(now)
    .execute(&mut *conn)
    .await?;

    if let Some(novel_id) = call.novel_id {
        record_llm_call_event_in_tx(conn, novel_id, &call, call_id, total_tokens, &trace_id)
            .await?;
    }

    Ok(())
}

async fn record_llm_call_event_in_tx(
    conn: &mut SqliteConnection,
    novel_id: NovelId,
    call: &NewLlmCall,
    call_id: Uuid,
    total_tokens: u64,
    trace_id: &str,
) -> Result<()> {
    let aggregate_id = AggregateId(call_id);
    let expected_version = crate::EventStore::aggregate_version_in_tx(conn, aggregate_id).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id,
        aggregate_version: next_version,
        event_type: DomainEventType::LlmCallRecorded,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "call_id": call_id,
            "provider_kind": call.provider_kind,
            "model": call.model,
            "operation": call.operation,
            "prompt_tokens": call.prompt_tokens,
            "completion_tokens": call.completion_tokens,
            "total_tokens": total_tokens,
            "latency_ms": call.latency_ms,
            "retry_count": call.retry_count,
            "status": call.status,
            "error_kind": call.error_kind,
            "trace_id": trace_id,
        }),
        actor: Actor::System,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!("llm-call-recorded:{call_id}:event-v{next_version}"),
        created_at: OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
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
    let trace_id_count: i64 =
        sqlx::query_scalar("SELECT COUNT(NULLIF(trace_id, '')) FROM llm_call_telemetry")
            .fetch_one(pool)
            .await?;
    let quality_metrics = load_quality_metrics(pool).await?;

    Ok(DiagnosticsResponse {
        total_llm_calls: total_llm_calls as u64,
        total_tokens: total_tokens.unwrap_or(0) as u64,
        average_latency_ms: average_latency_ms.unwrap_or(0.0).round() as u64,
        error_count: error_count as u64,
        blocked_call_count: blocked_call_count as u64,
        human_intervention_count: human_intervention_count as u64,
        blocker_rate_percent,
        human_intervention_rate_percent,
        trace_id_count: trace_id_count as u64,
        latency_buckets: load_latency_buckets(pool).await?,
        failure_classes: load_failure_classes(pool).await?,
        cost_by_novel: load_cost_by_novel(pool).await?,
        cost_by_agent: load_cost_by_agent(pool).await?,
        quality_metrics,
    })
}

async fn load_quality_metrics(pool: &SqlitePool) -> Result<BusinessQualityMetrics> {
    let (
        current_read_model_count,
        chapter_length_ok_count,
        chapter_continuation_count,
        continuation_rounds_total,
        blocked_verdict_count,
    ) = sqlx::query_as::<_, (i64, i64, i64, i64, i64)>(
        r#"
        SELECT
            COUNT(*) AS current_read_model_count,
            COALESCE(SUM(
                CASE WHEN COALESCE(
                    CAST(json_extract(model_json, '$.chapter_length.needs_continuation') AS INTEGER),
                    0
                ) = 0 THEN 1 ELSE 0 END
            ), 0) AS chapter_length_ok_count,
            COALESCE(SUM(
                CASE WHEN COALESCE(
                    CAST(json_extract(model_json, '$.chapter_length.needs_continuation') AS INTEGER),
                    0
                ) = 1 THEN 1 ELSE 0 END
            ), 0) AS chapter_continuation_count,
            COALESCE(SUM(
                COALESCE(
                    CAST(json_extract(model_json, '$.chapter_length.continuation_rounds_used') AS INTEGER),
                    0
                )
            ), 0) AS continuation_rounds_total,
            COALESCE(SUM(CASE WHEN json_extract(model_json, '$.latest_verdict.final_verdict') = 'blocked'
                THEN 1 ELSE 0 END), 0) AS blocked_verdict_count
        FROM read_model_current
        "#,
    )
    .fetch_one(pool)
    .await?;

    let (
        quality_confirmation_count,
        false_positive_confirmation_count,
        human_confirmation_count,
    ) = sqlx::query_as::<_, (i64, i64, i64)>(
        r#"
        SELECT
            COUNT(*) AS quality_confirmation_count,
            COALESCE(SUM(CASE WHEN false_positive_state = 'marked_false_positive' THEN 1 ELSE 0 END), 0)
                AS false_positive_confirmation_count,
            COALESCE(SUM(CASE WHEN human_confirmation_state = 'confirmed' THEN 1 ELSE 0 END), 0)
                AS human_confirmation_count
        FROM quality_confirmations
        "#,
    )
    .fetch_one(pool)
    .await?;

    let chapter_length_ok_rate_percent = percent(chapter_length_ok_count, current_read_model_count);
    let blocked_verdict_rate_percent = percent(blocked_verdict_count, current_read_model_count);
    let human_confirmation_rate_percent =
        percent(human_confirmation_count, quality_confirmation_count);
    let average_continuation_rounds = if current_read_model_count == 0 {
        0
    } else {
        ((continuation_rounds_total as f64 / current_read_model_count as f64).round()) as u64
    };

    Ok(BusinessQualityMetrics {
        current_read_model_count: current_read_model_count as u64,
        chapter_length_ok_count: chapter_length_ok_count as u64,
        chapter_length_ok_rate_percent,
        chapter_continuation_count: chapter_continuation_count as u64,
        average_continuation_rounds,
        blocked_verdict_count: blocked_verdict_count as u64,
        blocked_verdict_rate_percent,
        quality_confirmation_count: quality_confirmation_count as u64,
        false_positive_confirmation_count: false_positive_confirmation_count as u64,
        human_confirmation_count: human_confirmation_count as u64,
        human_confirmation_rate_percent,
    })
}

async fn load_latency_buckets(pool: &SqlitePool) -> Result<Vec<LatencyBucketSummary>> {
    let rows = sqlx::query_as::<_, (String, i64)>(
        r#"
        SELECT
            CASE
                WHEN latency_ms < 1000 THEN 'lt_1s'
                WHEN latency_ms < 5000 THEN '1s_to_5s'
                ELSE 'gte_5s'
            END AS bucket,
            COUNT(*) AS call_count
        FROM llm_call_telemetry
        GROUP BY bucket
        "#,
    )
    .fetch_all(pool)
    .await?;

    let mut buckets = rows
        .into_iter()
        .map(|(bucket, call_count)| LatencyBucketSummary {
            bucket,
            call_count: call_count as u64,
        })
        .collect::<Vec<_>>();
    buckets.sort_by_key(|summary| latency_bucket_order(&summary.bucket));

    Ok(buckets)
}

async fn load_failure_classes(pool: &SqlitePool) -> Result<Vec<FailureClassSummary>> {
    let rows = sqlx::query_as::<_, (String, i64)>(
        r#"
        SELECT COALESCE(error_kind, 'unknown_error') AS error_kind, COUNT(*) AS call_count
        FROM llm_call_telemetry
        WHERE status = 'error' OR error_kind IS NOT NULL
        GROUP BY COALESCE(error_kind, 'unknown_error')
        ORDER BY call_count DESC, error_kind ASC
        "#,
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|(error_kind, call_count)| FailureClassSummary {
            error_kind: stable_failure_class(&error_kind).to_owned(),
            call_count: call_count as u64,
        })
        .collect())
}

async fn load_cost_by_novel(pool: &SqlitePool) -> Result<Vec<CostSummary>> {
    load_cost_summary(
        pool,
        r#"
        SELECT COALESCE(novel_id, 'unscoped') AS scope,
            COUNT(*) AS total_calls,
            SUM(total_tokens) AS total_tokens
        FROM llm_call_telemetry
        GROUP BY COALESCE(novel_id, 'unscoped')
        ORDER BY total_tokens DESC, scope ASC
        "#,
    )
    .await
}

async fn load_cost_by_agent(pool: &SqlitePool) -> Result<Vec<CostSummary>> {
    load_cost_summary(
        pool,
        r#"
        SELECT
            CASE
                WHEN instr(operation, ':') > 0
                    THEN substr(operation, 1, instr(operation, ':') - 1)
                ELSE operation
            END AS scope,
            COUNT(*) AS total_calls,
            SUM(total_tokens) AS total_tokens
        FROM llm_call_telemetry
        GROUP BY scope
        ORDER BY total_tokens DESC, scope ASC
        "#,
    )
    .await
}

async fn load_cost_summary(pool: &SqlitePool, query: &str) -> Result<Vec<CostSummary>> {
    let rows = sqlx::query_as::<_, (String, i64, Option<i64>)>(query)
        .fetch_all(pool)
        .await?;

    Ok(rows
        .into_iter()
        .map(|(scope, total_calls, total_tokens)| CostSummary {
            scope,
            total_calls: total_calls as u64,
            total_tokens: total_tokens.unwrap_or(0) as u64,
        })
        .collect())
}

fn latency_bucket_order(bucket: &str) -> u8 {
    match bucket {
        "lt_1s" => 0,
        "1s_to_5s" => 1,
        _ => 2,
    }
}

fn percent(count: i64, total: i64) -> u64 {
    if total == 0 {
        0
    } else {
        ((count as f64 / total as f64) * 100.0).round() as u64
    }
}

fn stable_failure_class(error_kind: &str) -> &'static str {
    match error_kind {
        "provider_timeout" | "timeout" | "timed_out" => "provider_timeout",
        "provider_http_error" | "http_error" | "http_500" | "provider_status" => {
            "provider_http_error"
        }
        "provider_invalid_json" | "invalid_json" | "malformed_json" => "provider_invalid_json",
        "validation_error" | "validation_failed" | "invalid_request" => "validation_error",
        "database_error" | "database" | "sqlite" => "database_error",
        "backup_integrity_error" | "backup_integrity" | "integrity_check" => {
            "backup_integrity_error"
        }
        "job_interrupted" | "interrupted" | "worker_interrupted" => "job_interrupted",
        _ => "unknown_error",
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
                operation: "writer:draft".to_owned(),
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
                operation: "auditor:audit".to_owned(),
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
                operation: "reviewer:review".to_owned(),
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
                operation: "reviewer:review".to_owned(),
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
        assert_eq!(diagnostics.trace_id_count, 4);
        assert_eq!(diagnostics.latency_buckets[0].bucket, "lt_1s");
        assert_eq!(diagnostics.latency_buckets[0].call_count, 4);
        assert_eq!(
            diagnostics.failure_classes[0].error_kind,
            "provider_timeout"
        );
        assert_eq!(diagnostics.failure_classes[0].call_count, 1);
        assert_eq!(diagnostics.cost_by_novel[0].scope, novel_id.0.to_string());
        assert_eq!(diagnostics.cost_by_novel[0].total_tokens, 60);
        assert_eq!(diagnostics.cost_by_agent[0].scope, "writer");
        assert_eq!(diagnostics.cost_by_agent[0].total_tokens, 30);
        assert_eq!(diagnostics.cost_by_agent[1].scope, "reviewer");
        assert_eq!(diagnostics.cost_by_agent[1].total_tokens, 20);
    }

    #[tokio::test]
    async fn normalizes_failure_classes_to_stable_names() {
        let pool = crate::db::connect_memory().await.unwrap();

        for error_kind in [
            "timeout",
            "http_500",
            "invalid_json",
            "validation_failed",
            "database",
            "backup_integrity",
            "interrupted",
        ] {
            record_llm_call(
                &pool,
                NewLlmCall {
                    novel_id: None,
                    provider_kind: "mock".to_owned(),
                    model: "writer".to_owned(),
                    operation: "writer:draft".to_owned(),
                    prompt_tokens: 1,
                    completion_tokens: 1,
                    latency_ms: 100,
                    retry_count: 0,
                    status: "error".to_owned(),
                    error_kind: Some(error_kind.to_owned()),
                },
            )
            .await
            .unwrap();
        }

        let diagnostics = load_diagnostics(&pool).await.unwrap();
        let classes = diagnostics
            .failure_classes
            .into_iter()
            .map(|summary| summary.error_kind)
            .collect::<Vec<_>>();

        assert!(classes.contains(&"provider_timeout".to_owned()));
        assert!(classes.contains(&"provider_http_error".to_owned()));
        assert!(classes.contains(&"provider_invalid_json".to_owned()));
        assert!(classes.contains(&"validation_error".to_owned()));
        assert!(classes.contains(&"database_error".to_owned()));
        assert!(classes.contains(&"backup_integrity_error".to_owned()));
        assert!(classes.contains(&"job_interrupted".to_owned()));
    }

    #[tokio::test]
    async fn novel_scoped_llm_call_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();

        record_llm_call(
            &pool,
            NewLlmCall {
                novel_id: Some(novel_id),
                provider_kind: "mock".to_owned(),
                model: "writer".to_owned(),
                operation: "writer:draft".to_owned(),
                prompt_tokens: 11,
                completion_tokens: 13,
                latency_ms: 250,
                retry_count: 1,
                status: "ok".to_owned(),
                error_kind: None,
            },
        )
        .await
        .unwrap();
        record_llm_call(
            &pool,
            NewLlmCall {
                novel_id: None,
                provider_kind: "mock".to_owned(),
                model: "healthcheck".to_owned(),
                operation: "provider:healthcheck".to_owned(),
                prompt_tokens: 1,
                completion_tokens: 1,
                latency_ms: 10,
                retry_count: 0,
                status: "ok".to_owned(),
                error_kind: None,
            },
        )
        .await
        .unwrap();

        let telemetry_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM llm_call_telemetry")
            .fetch_one(&pool)
            .await
            .unwrap();
        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();

        assert_eq!(telemetry_count, 2);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, DomainEventType::LlmCallRecorded);
        assert_eq!(events[0].aggregate_version, 1);
        assert_eq!(events[0].payload_json["provider_kind"], "mock");
        assert_eq!(events[0].payload_json["model"], "writer");
        assert_eq!(events[0].payload_json["operation"], "writer:draft");
        assert_eq!(events[0].payload_json["prompt_tokens"], 11);
        assert_eq!(events[0].payload_json["completion_tokens"], 13);
        assert_eq!(events[0].payload_json["total_tokens"], 24);
        assert_eq!(events[0].payload_json["latency_ms"], 250);
        assert_eq!(events[0].payload_json["retry_count"], 1);
        assert_eq!(events[0].payload_json["status"], "ok");
    }
}
