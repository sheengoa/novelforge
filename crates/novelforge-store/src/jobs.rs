use anyhow::Result;
use novelforge_core::{
    events::{Actor, DomainEventType, EventEnvelope, WorkflowEventType},
    ids::{AggregateId, CandidateArtifactId, CorrelationId, EventId, JobId, NovelId},
};
use serde_json::Value;
use sqlx::{SqliteConnection, SqlitePool};
use time::OffsetDateTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobStatus {
    Running,
    Paused,
    Completed,
    Failed,
}

impl JobStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

/// 业务行写入与事件追加共享同一个 SQLite 事务：事件追加失败时任务行写入
/// 一并回滚（ARCH-04）。INSERT OR IGNORE 未命中（幂等重放）则不写事件。
pub async fn create_job_if_absent(
    pool: &SqlitePool,
    job_id: JobId,
    novel_id: NovelId,
    status: JobStatus,
    payload: &Value,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = create_job_if_absent_in_tx(&mut tx, job_id, novel_id, status, payload).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`create_job_if_absent`] 的事务内实现：传入已开启事务的连接（`&mut *tx`），
/// 不在内部提交。
pub async fn create_job_if_absent_in_tx(
    conn: &mut SqliteConnection,
    job_id: JobId,
    novel_id: NovelId,
    status: JobStatus,
    payload: &Value,
) -> Result<()> {
    let now = now_nanos();

    let result = sqlx::query(
        r#"
        INSERT OR IGNORE INTO jobs (job_id, novel_id, status, payload_json, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(job_id.0.to_string())
    .bind(novel_id.0.to_string())
    .bind(status.as_str())
    .bind(serde_json::to_string(payload)?)
    .bind(now.clone())
    .bind(now)
    .execute(&mut *conn)
    .await?;

    if result.rows_affected() > 0 {
        record_workflow_job_created_event_in_tx(conn, job_id, novel_id, status, payload).await?;
    }

    Ok(())
}

/// 业务行更新与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn update_job_status(pool: &SqlitePool, job_id: JobId, status: JobStatus) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = update_job_status_in_tx(&mut tx, job_id, status).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`update_job_status`] 的事务内实现：传入已开启事务的连接（`&mut *tx`），
/// 不在内部提交。
pub async fn update_job_status_in_tx(
    conn: &mut SqliteConnection,
    job_id: JobId,
    status: JobStatus,
) -> Result<()> {
    let result = sqlx::query(
        r#"
        UPDATE jobs
        SET status = ?, updated_at = ?
        WHERE job_id = ?
        "#,
    )
    .bind(status.as_str())
    .bind(now_nanos())
    .bind(job_id.0.to_string())
    .execute(&mut *conn)
    .await?;

    if result.rows_affected() > 0 {
        if let Some((novel_id, payload)) = load_job_event_context_in_tx(conn, job_id).await? {
            record_workflow_job_status_updated_event_in_tx(
                conn, job_id, novel_id, status, &payload,
            )
            .await?;
        }
    }

    Ok(())
}

/// 业务行更新与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn update_job_status_and_payload(
    pool: &SqlitePool,
    job_id: JobId,
    status: JobStatus,
    payload: &Value,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = update_job_status_and_payload_in_tx(&mut tx, job_id, status, payload).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`update_job_status_and_payload`] 的事务内实现：传入已开启事务的连接
/// （`&mut *tx`），不在内部提交。
pub async fn update_job_status_and_payload_in_tx(
    conn: &mut SqliteConnection,
    job_id: JobId,
    status: JobStatus,
    payload: &Value,
) -> Result<()> {
    let result = sqlx::query(
        r#"
        UPDATE jobs
        SET status = ?, payload_json = ?, updated_at = ?
        WHERE job_id = ?
        "#,
    )
    .bind(status.as_str())
    .bind(serde_json::to_string(payload)?)
    .bind(now_nanos())
    .bind(job_id.0.to_string())
    .execute(&mut *conn)
    .await?;

    if result.rows_affected() > 0 {
        if let Some((novel_id, _)) = load_job_event_context_in_tx(conn, job_id).await? {
            record_workflow_job_status_updated_event_in_tx(conn, job_id, novel_id, status, payload)
                .await?;
        }
    }

    Ok(())
}

pub async fn load_job_status(pool: &SqlitePool, job_id: JobId) -> Result<Option<String>> {
    sqlx::query_scalar(
        r#"
        SELECT status
        FROM jobs
        WHERE job_id = ?
        "#,
    )
    .bind(job_id.0.to_string())
    .fetch_optional(pool)
    .await
    .map_err(Into::into)
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn save_candidate_artifact_if_absent(
    pool: &SqlitePool,
    candidate_artifact_id: CandidateArtifactId,
    novel_id: NovelId,
    job_id: JobId,
    artifact_type: &str,
    payload: &Value,
    status: &str,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = save_candidate_artifact_if_absent_in_tx(
        &mut tx,
        candidate_artifact_id,
        novel_id,
        job_id,
        artifact_type,
        payload,
        status,
    )
    .await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`save_candidate_artifact_if_absent`] 的事务内实现：传入已开启事务的
/// 连接（`&mut *tx`），不在内部提交。
pub async fn save_candidate_artifact_if_absent_in_tx(
    conn: &mut SqliteConnection,
    candidate_artifact_id: CandidateArtifactId,
    novel_id: NovelId,
    job_id: JobId,
    artifact_type: &str,
    payload: &Value,
    status: &str,
) -> Result<()> {
    let now = now_nanos();

    let result = sqlx::query(
        r#"
        INSERT OR IGNORE INTO candidate_artifacts (
            candidate_artifact_id,
            novel_id,
            job_id,
            artifact_type,
            payload_schema_version,
            payload_json,
            status,
            created_at,
            updated_at
        )
        VALUES (?, ?, ?, ?, 1, ?, ?, ?, ?)
        "#,
    )
    .bind(candidate_artifact_id.0.to_string())
    .bind(novel_id.0.to_string())
    .bind(job_id.0.to_string())
    .bind(artifact_type)
    .bind(serde_json::to_string(payload)?)
    .bind(status)
    .bind(now.clone())
    .bind(now)
    .execute(&mut *conn)
    .await?;

    if result.rows_affected() > 0 {
        record_candidate_artifact_saved_event_in_tx(
            conn,
            candidate_artifact_id,
            novel_id,
            job_id,
            artifact_type,
            payload,
            status,
        )
        .await?;
    }

    Ok(())
}

pub async fn record_workflow_event_if_absent(
    pool: &SqlitePool,
    workflow_event_id: &str,
    novel_id: NovelId,
    job_id: JobId,
    event_type: WorkflowEventType,
    payload: &Value,
) -> Result<()> {
    let event_type = serde_json::to_value(event_type)?
        .as_str()
        .unwrap_or("unknown")
        .to_owned();

    // workflow_events 是面向实时流的技术日志：不再级联写领域事件。
    // 级联曾把每条 delta 的 payload 原文复制进事件流，令事件存储体积
    // 膨胀到业务数据的数倍，而投影层本就忽略 WorkflowEventRecorded。
    sqlx::query(
        r#"
        INSERT OR IGNORE INTO workflow_events (
            workflow_event_id,
            novel_id,
            job_id,
            event_type,
            payload_json,
            created_at
        )
        VALUES (?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(workflow_event_id)
    .bind(novel_id.0.to_string())
    .bind(job_id.0.to_string())
    .bind(&event_type)
    .bind(serde_json::to_string(payload)?)
    .bind(now_nanos())
    .execute(pool)
    .await?;

    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredWorkflowEvent {
    pub workflow_event_id: String,
    pub created_at: String,
    pub event_type: WorkflowEventType,
    pub payload: Value,
}

pub async fn load_workflow_events_for_job(
    pool: &SqlitePool,
    job_id: JobId,
) -> Result<Vec<StoredWorkflowEvent>> {
    let rows = sqlx::query_as::<_, (String, String, String, String)>(
        r#"
        SELECT workflow_event_id, created_at, event_type, payload_json
        FROM workflow_events
        WHERE job_id = ?
        ORDER BY created_at ASC, workflow_event_id ASC
        "#,
    )
    .bind(job_id.0.to_string())
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(
            |(workflow_event_id, created_at, event_type, payload_json)| {
                Ok(StoredWorkflowEvent {
                    workflow_event_id,
                    created_at,
                    event_type: serde_json::from_value(serde_json::Value::String(event_type))?,
                    payload: serde_json::from_str(&payload_json)?,
                })
            },
        )
        .collect()
}

pub async fn load_workflow_events_for_job_after(
    pool: &SqlitePool,
    job_id: JobId,
    after_workflow_event_id: Option<&str>,
) -> Result<Vec<StoredWorkflowEvent>> {
    let rows = if let Some(after_workflow_event_id) = after_workflow_event_id {
        sqlx::query_as::<_, (String, String, String, String)>(
            r#"
            WITH cursor AS (
                SELECT created_at, workflow_event_id
                FROM workflow_events
                WHERE workflow_event_id = ?
            )
            SELECT workflow_events.workflow_event_id,
                   workflow_events.created_at,
                   workflow_events.event_type,
                   workflow_events.payload_json
            FROM workflow_events
            WHERE workflow_events.job_id = ?
              AND EXISTS (SELECT 1 FROM cursor)
              AND (
                  workflow_events.created_at > (SELECT created_at FROM cursor)
                  OR (
                      workflow_events.created_at = (SELECT created_at FROM cursor)
                      AND workflow_events.workflow_event_id > (SELECT workflow_event_id FROM cursor)
                  )
              )
            ORDER BY workflow_events.created_at ASC, workflow_events.workflow_event_id ASC
            "#,
        )
        .bind(after_workflow_event_id)
        .bind(job_id.0.to_string())
        .fetch_all(pool)
        .await?
    } else {
        sqlx::query_as::<_, (String, String, String, String)>(
            r#"
            SELECT workflow_event_id, created_at, event_type, payload_json
            FROM workflow_events
            WHERE job_id = ?
            ORDER BY created_at ASC, workflow_event_id ASC
            "#,
        )
        .bind(job_id.0.to_string())
        .fetch_all(pool)
        .await?
    };

    rows.into_iter()
        .map(
            |(workflow_event_id, created_at, event_type, payload_json)| {
                Ok(StoredWorkflowEvent {
                    workflow_event_id,
                    created_at,
                    event_type: serde_json::from_value(serde_json::Value::String(event_type))?,
                    payload: serde_json::from_str(&payload_json)?,
                })
            },
        )
        .collect()
}

pub async fn find_completed_submitted_job_by_idempotency_key(
    pool: &SqlitePool,
    novel_id: NovelId,
    idempotency_key: &str,
) -> Result<Option<(JobId, Value)>> {
    // 幂等键来自迁移 0017 的生成列（json_extract(payload_json, '$.idempotency_key')），
    // 由 idx_jobs_novel_idempotency_key 等值命中，替代旧的 completed 全量扫描
    // 加逐行 serde 解析。
    // workflow/engine 残余过滤保持既有语义：只有提交式写作工作流的 job
    // 参与幂等去重；等值命中的至多几行再过滤，成本可忽略。
    let row = sqlx::query_as::<_, (String, String)>(
        r#"
        SELECT job_id, payload_json
        FROM jobs
        WHERE novel_id = ?
          AND idempotency_key = ?
          AND status = 'completed'
          AND (
              json_extract(payload_json, '$.workflow') = 'phase_1b_submitted_write_chapter'
              OR json_extract(payload_json, '$.engine') = 'agent_team_primary_write_chapter'
          )
        ORDER BY created_at ASC
        LIMIT 1
        "#,
    )
    .bind(novel_id.0.to_string())
    .bind(idempotency_key)
    .fetch_optional(pool)
    .await?;

    row.map(|(job_id, payload_json)| {
        Ok((
            JobId(uuid::Uuid::parse_str(&job_id)?),
            serde_json::from_str(&payload_json)?,
        ))
    })
    .transpose()
}

/// 19 位零填充纳秒时间戳：定长保证字典序 == 数值序（PERF-05）。
/// 真实墙钟值恒 ≥ 10^18（2001 年之后）且 < 10^19（2286 年之前），
/// 本就是 19 位，因此对既有数据无形态变化。
fn now_nanos() -> String {
    format!("{:019}", OffsetDateTime::now_utc().unix_timestamp_nanos())
}

async fn load_job_event_context_in_tx(
    conn: &mut SqliteConnection,
    job_id: JobId,
) -> Result<Option<(NovelId, Value)>> {
    let row = sqlx::query_as::<_, (String, Option<String>)>(
        r#"
        SELECT novel_id, payload_json
        FROM jobs
        WHERE job_id = ?
        "#,
    )
    .bind(job_id.0.to_string())
    .fetch_optional(&mut *conn)
    .await?;

    row.map(|(novel_id, payload_json)| {
        Ok((
            NovelId(uuid::Uuid::parse_str(&novel_id)?),
            payload_json
                .map(|raw| serde_json::from_str(&raw))
                .transpose()?
                .unwrap_or(Value::Null),
        ))
    })
    .transpose()
}

async fn record_workflow_job_created_event_in_tx(
    conn: &mut SqliteConnection,
    job_id: JobId,
    novel_id: NovelId,
    status: JobStatus,
    payload: &Value,
) -> Result<()> {
    record_workflow_job_event_in_tx(
        conn,
        job_id,
        novel_id,
        DomainEventType::WorkflowJobCreated,
        serde_json::json!({
            "job_id": job_id,
            "status": status.as_str(),
            "payload": payload,
        }),
        "workflow-job-created",
    )
    .await
}

async fn record_workflow_job_status_updated_event_in_tx(
    conn: &mut SqliteConnection,
    job_id: JobId,
    novel_id: NovelId,
    status: JobStatus,
    payload: &Value,
) -> Result<()> {
    record_workflow_job_event_in_tx(
        conn,
        job_id,
        novel_id,
        DomainEventType::WorkflowJobStatusUpdated,
        serde_json::json!({
            "job_id": job_id,
            "status": status.as_str(),
            "payload": payload,
        }),
        "workflow-job-status-updated",
    )
    .await
}

async fn record_workflow_job_event_in_tx(
    conn: &mut SqliteConnection,
    job_id: JobId,
    novel_id: NovelId,
    event_type: DomainEventType,
    payload_json: Value,
    idempotency_prefix: &str,
) -> Result<()> {
    let aggregate_id = AggregateId(job_id.0);
    let expected_version = crate::EventStore::aggregate_version_in_tx(conn, aggregate_id).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id,
        aggregate_version: next_version,
        event_type,
        payload_schema_version: 1,
        payload_json,
        actor: Actor::System,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!("{idempotency_prefix}:{}:event-v{}", job_id.0, next_version),
        created_at: OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

async fn record_candidate_artifact_saved_event_in_tx(
    conn: &mut SqliteConnection,
    candidate_artifact_id: CandidateArtifactId,
    novel_id: NovelId,
    job_id: JobId,
    artifact_type: &str,
    payload: &Value,
    status: &str,
) -> Result<()> {
    let aggregate_id = AggregateId(candidate_artifact_id.0);
    let expected_version = crate::EventStore::aggregate_version_in_tx(conn, aggregate_id).await?;
    let next_version = expected_version + 1;
    let event = EventEnvelope {
        event_id: EventId::new(),
        novel_id,
        aggregate_id,
        aggregate_version: next_version,
        event_type: DomainEventType::CandidateArtifactSaved,
        payload_schema_version: 1,
        payload_json: serde_json::json!({
            "candidate_artifact_id": candidate_artifact_id,
            "job_id": job_id,
            "artifact_type": artifact_type,
            "status": status,
            "payload": payload,
        }),
        actor: Actor::System,
        causation_id: None,
        correlation_id: CorrelationId::new(),
        idempotency_key: format!(
            "candidate-artifact-saved:{}:event-v{}",
            candidate_artifact_id.0, next_version
        ),
        created_at: OffsetDateTime::now_utc(),
    };
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::events::DomainEventType;
    use novelforge_core::ids::{JobId, NovelId};
    use uuid::Uuid;

    #[tokio::test]
    async fn load_workflow_events_for_job_after_uses_created_at_then_id_cursor() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId(Uuid::now_v7());
        let job_id = JobId(Uuid::now_v7());

        for (workflow_event_id, created_at) in [
            ("z-later-id-first", "100"),
            ("a-smaller-id-second", "200"),
            ("m-third", "300"),
        ] {
            sqlx::query(
                r#"
                INSERT INTO workflow_events (
                    workflow_event_id,
                    novel_id,
                    job_id,
                    event_type,
                    payload_json,
                    created_at
                )
                VALUES (?, ?, ?, ?, ?, ?)
                "#,
            )
            .bind(workflow_event_id)
            .bind(novel_id.0.to_string())
            .bind(job_id.0.to_string())
            .bind("job_started")
            .bind("{}")
            .bind(created_at)
            .execute(&pool)
            .await
            .unwrap();
        }

        let events = load_workflow_events_for_job_after(&pool, job_id, Some("z-later-id-first"))
            .await
            .unwrap();

        assert_eq!(
            events
                .iter()
                .map(|event| event.workflow_event_id.as_str())
                .collect::<Vec<_>>(),
            vec!["a-smaller-id-second", "m-third"]
        );
    }

    #[tokio::test]
    async fn update_job_status_persists_terminal_state() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId(Uuid::now_v7());
        let job_id = JobId(Uuid::now_v7());

        create_job_if_absent(
            &pool,
            job_id,
            novel_id,
            JobStatus::Running,
            &serde_json::json!({}),
        )
        .await
        .unwrap();
        update_job_status(&pool, job_id, JobStatus::Completed)
            .await
            .unwrap();

        assert_eq!(
            load_job_status(&pool, job_id).await.unwrap().as_deref(),
            Some("completed")
        );
    }

    #[tokio::test]
    async fn workflow_job_create_and_status_update_record_domain_events() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId(Uuid::now_v7());
        let job_id = JobId(Uuid::now_v7());

        create_job_if_absent(
            &pool,
            job_id,
            novel_id,
            JobStatus::Running,
            &serde_json::json!({ "workflow": "agent_team_primary_write_chapter" }),
        )
        .await
        .unwrap();
        update_job_status(&pool, job_id, JobStatus::Completed)
            .await
            .unwrap();

        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_type, DomainEventType::WorkflowJobCreated);
        assert_eq!(events[0].aggregate_id.0, job_id.0);
        assert_eq!(events[0].aggregate_version, 1);
        assert_eq!(events[0].payload_json["status"], "running");
        assert_eq!(
            events[0].payload_json["payload"]["workflow"],
            "agent_team_primary_write_chapter"
        );
        assert_eq!(
            events[1].event_type,
            DomainEventType::WorkflowJobStatusUpdated
        );
        assert_eq!(events[1].aggregate_id.0, job_id.0);
        assert_eq!(events[1].aggregate_version, 2);
        assert_eq!(events[1].payload_json["status"], "completed");
    }

    #[tokio::test]
    async fn candidate_artifact_save_records_domain_event_once() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId(Uuid::now_v7());
        let job_id = JobId(Uuid::now_v7());
        let artifact_id = CandidateArtifactId(Uuid::now_v7());

        save_candidate_artifact_if_absent(
            &pool,
            artifact_id,
            novel_id,
            job_id,
            "SceneDraft",
            &serde_json::json!({ "scene_id": "scene-1", "draft": "first" }),
            "accepted",
        )
        .await
        .unwrap();
        save_candidate_artifact_if_absent(
            &pool,
            artifact_id,
            novel_id,
            job_id,
            "SceneDraft",
            &serde_json::json!({ "scene_id": "scene-1", "draft": "duplicate" }),
            "rejected",
        )
        .await
        .unwrap();

        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();

        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].event_type,
            DomainEventType::CandidateArtifactSaved
        );
        assert_eq!(events[0].aggregate_id.0, artifact_id.0);
        assert_eq!(events[0].aggregate_version, 1);
        assert_eq!(events[0].payload_json["job_id"], job_id.0.to_string());
        assert_eq!(events[0].payload_json["artifact_type"], "SceneDraft");
        assert_eq!(events[0].payload_json["status"], "accepted");
        assert_eq!(events[0].payload_json["payload"]["draft"], "first");
    }

    #[tokio::test]
    async fn workflow_event_insert_is_idempotent_without_domain_cascade() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId(Uuid::now_v7());
        let job_id = JobId(Uuid::now_v7());

        record_workflow_event_if_absent(
            &pool,
            "workflow-event-1",
            novel_id,
            job_id,
            WorkflowEventType::JobStarted,
            &serde_json::json!({ "step": "started" }),
        )
        .await
        .unwrap();
        record_workflow_event_if_absent(
            &pool,
            "workflow-event-1",
            novel_id,
            job_id,
            WorkflowEventType::JobCompleted,
            &serde_json::json!({ "step": "duplicate" }),
        )
        .await
        .unwrap();

        let workflow_event_count: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*)
            FROM workflow_events
            WHERE workflow_event_id = ?
            "#,
        )
        .bind("workflow-event-1")
        .fetch_one(&pool)
        .await
        .unwrap();

        // 技术日志只写 workflow_events 表，不再级联膨胀领域事件流。
        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();

        assert_eq!(events.len(), 0);
        assert_eq!(workflow_event_count, 1);
    }

    #[tokio::test]
    async fn update_job_status_and_payload_persists_terminal_payload() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId(Uuid::now_v7());
        let job_id = JobId(Uuid::now_v7());

        create_job_if_absent(
            &pool,
            job_id,
            novel_id,
            JobStatus::Running,
            &serde_json::json!({ "workflow": "agent_team_primary_write_chapter" }),
        )
        .await
        .unwrap();
        update_job_status_and_payload(
            &pool,
            job_id,
            JobStatus::Completed,
            &serde_json::json!({
                "workflow": "agent_team_primary_write_chapter",
                "accepted_scene_count": 1
            }),
        )
        .await
        .unwrap();

        let row: (String, String) =
            sqlx::query_as("SELECT status, payload_json FROM jobs WHERE job_id = ?")
                .bind(job_id.0.to_string())
                .fetch_one(&pool)
                .await
                .unwrap();
        let payload: serde_json::Value = serde_json::from_str(&row.1).unwrap();

        assert_eq!(row.0, "completed");
        assert_eq!(payload["accepted_scene_count"], 1);
    }
}
