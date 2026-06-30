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

pub async fn update_job_status(pool: &SqlitePool, job_id: JobId, status: JobStatus) -> Result<()> {
    sqlx::query(
        r#"
        UPDATE jobs
        SET status = ?, updated_at = ?
        WHERE job_id = ?
        "#,
    )
    .bind(status.as_str())
    .bind(now_nanos())
    .bind(job_id.0.to_string())
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn update_job_status_and_payload(
    pool: &SqlitePool,
    job_id: JobId,
    status: JobStatus,
    payload: &Value,
) -> Result<()> {
    sqlx::query(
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
    .execute(pool)
    .await?;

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
            == Some("phase_1b_submitted_write_chapter")
            || payload.get("engine").and_then(Value::as_str)
                == Some("agent_team_primary_write_chapter");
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

#[cfg(test)]
mod tests {
    use super::*;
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
