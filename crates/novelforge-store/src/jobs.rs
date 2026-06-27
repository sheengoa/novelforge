use anyhow::Result;
use novelforge_core::{
    events::WorkflowEventType,
    ids::{CandidateArtifactId, JobId, NovelId},
};
use serde_json::Value;
use sqlx::SqlitePool;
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

pub async fn create_job_if_absent(
    pool: &SqlitePool,
    job_id: JobId,
    novel_id: NovelId,
    status: JobStatus,
    payload: &Value,
) -> Result<()> {
    let now = now_nanos();

    sqlx::query(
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
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn save_candidate_artifact_if_absent(
    pool: &SqlitePool,
    candidate_artifact_id: CandidateArtifactId,
    novel_id: NovelId,
    job_id: JobId,
    artifact_type: &str,
    payload: &Value,
    status: &str,
) -> Result<()> {
    let now = now_nanos();

    sqlx::query(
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
    .execute(pool)
    .await?;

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
    .bind(event_type)
    .bind(serde_json::to_string(payload)?)
    .bind(now_nanos())
    .execute(pool)
    .await?;

    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredWorkflowEvent {
    pub event_type: WorkflowEventType,
    pub payload: Value,
}

pub async fn load_workflow_events_for_job(
    pool: &SqlitePool,
    job_id: JobId,
) -> Result<Vec<StoredWorkflowEvent>> {
    let rows = sqlx::query_as::<_, (String, String)>(
        r#"
        SELECT event_type, payload_json
        FROM workflow_events
        WHERE job_id = ?
        ORDER BY created_at ASC, workflow_event_id ASC
        "#,
    )
    .bind(job_id.0.to_string())
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(|(event_type, payload_json)| {
            Ok(StoredWorkflowEvent {
                event_type: serde_json::from_value(serde_json::Value::String(event_type))?,
                payload: serde_json::from_str(&payload_json)?,
            })
        })
        .collect()
}

pub async fn find_completed_submitted_job_by_idempotency_key(
    pool: &SqlitePool,
    novel_id: NovelId,
    idempotency_key: &str,
) -> Result<Option<(JobId, Value)>> {
    let rows = sqlx::query_as::<_, (String, String)>(
        r#"
        SELECT job_id, payload_json
        FROM jobs
        WHERE novel_id = ? AND status = 'completed'
        ORDER BY created_at ASC
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_all(pool)
    .await?;

    for (job_id, payload_json) in rows {
        let payload: Value = serde_json::from_str(&payload_json)?;
        let matches_submitted_workflow = payload.get("workflow").and_then(Value::as_str)
            == Some("phase_1b_submitted_write_chapter");
        let matches_key =
            payload.get("idempotency_key").and_then(Value::as_str) == Some(idempotency_key);

        if matches_submitted_workflow && matches_key {
            return Ok(Some((JobId(uuid::Uuid::parse_str(&job_id)?), payload)));
        }
    }

    Ok(None)
}

fn now_nanos() -> String {
    OffsetDateTime::now_utc().unix_timestamp_nanos().to_string()
}
