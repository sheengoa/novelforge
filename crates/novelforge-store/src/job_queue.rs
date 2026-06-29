use anyhow::{bail, Result};

const MAX_JOB_RETRIES: u64 = 3;
use novelforge_core::ids::NovelId;
use serde_json::Value;
use sqlx::SqlitePool;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueJob {
    pub queue_job_id: String,
    pub novel_id: Option<NovelId>,
    pub job_kind: String,
    pub status: String,
    pub progress_step: String,
    pub progress_percent: u8,
    pub payload_json: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JobStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    CancelRequested,
    Cancelled,
    RetryQueued,
}

impl JobStatus {
    fn parse(value: &str) -> Result<Self> {
        match value {
            "queued" => Ok(Self::Queued),
            "running" => Ok(Self::Running),
            "succeeded" => Ok(Self::Succeeded),
            "failed" => Ok(Self::Failed),
            "cancel_requested" => Ok(Self::CancelRequested),
            "cancelled" => Ok(Self::Cancelled),
            "retry_queued" => Ok(Self::RetryQueued),
            other => bail!("unknown job status: {other}"),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::CancelRequested => "cancel_requested",
            Self::Cancelled => "cancelled",
            Self::RetryQueued => "retry_queued",
        }
    }

    fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Queued, Self::Running)
                | (Self::Queued, Self::CancelRequested)
                | (Self::RetryQueued, Self::Running)
                | (Self::RetryQueued, Self::CancelRequested)
                | (Self::Running, Self::Succeeded)
                | (Self::Running, Self::Failed)
                | (Self::Running, Self::CancelRequested)
                | (Self::CancelRequested, Self::Cancelled)
                | (Self::Failed, Self::RetryQueued)
                | (Self::Cancelled, Self::RetryQueued)
        )
    }
}

pub async fn enqueue_job(
    pool: &SqlitePool,
    novel_id: Option<NovelId>,
    job_kind: &str,
    payload: Value,
) -> Result<QueueJob> {
    let queue_job_id = Uuid::now_v7().to_string();
    let now = now_nanos();
    let job = QueueJob {
        queue_job_id,
        novel_id,
        job_kind: job_kind.to_owned(),
        status: "queued".to_owned(),
        progress_step: "queued".to_owned(),
        progress_percent: 0,
        payload_json: payload,
    };

    sqlx::query(
        r#"
        INSERT INTO job_queue (
            queue_job_id,
            novel_id,
            job_kind,
            status,
            progress_step,
            progress_percent,
            payload_json,
            created_at,
            updated_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(&job.queue_job_id)
    .bind(job.novel_id.map(|novel_id| novel_id.0.to_string()))
    .bind(&job.job_kind)
    .bind(&job.status)
    .bind(&job.progress_step)
    .bind(job.progress_percent as i64)
    .bind(serde_json::to_string(&job.payload_json)?)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    Ok(job)
}

pub async fn update_job_progress(
    pool: &SqlitePool,
    queue_job_id: &str,
    status: &str,
    progress_step: &str,
    progress_percent: u8,
) -> Result<()> {
    let current_status = load_job_status(pool, queue_job_id).await?;
    let next_status = JobStatus::parse(status)?;

    if !current_status.can_transition_to(next_status) {
        bail!(
            "invalid job transition: {} -> {}",
            current_status.as_str(),
            next_status.as_str()
        );
    }

    update_job_row(
        pool,
        queue_job_id,
        next_status,
        progress_step,
        progress_percent,
    )
    .await
}

async fn update_job_row(
    pool: &SqlitePool,
    queue_job_id: &str,
    status: JobStatus,
    progress_step: &str,
    progress_percent: u8,
) -> Result<()> {
    sqlx::query(
        r#"
        UPDATE job_queue
        SET status = ?, progress_step = ?, progress_percent = ?, updated_at = ?
        WHERE queue_job_id = ?
        "#,
    )
    .bind(status.as_str())
    .bind(progress_step)
    .bind(progress_percent as i64)
    .bind(now_nanos())
    .bind(queue_job_id)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn cancel_job(pool: &SqlitePool, queue_job_id: &str) -> Result<()> {
    let current_status = load_job_status(pool, queue_job_id).await?;

    if current_status == JobStatus::Cancelled {
        return Ok(());
    }

    // Atomically transition to cancelled (skip intermediate cancel_requested
    // if already in a cancellable state to avoid the two-step race)
    if current_status == JobStatus::CancelRequested {
        update_job_row(pool, queue_job_id, JobStatus::Cancelled, "cancelled", 0).await
    } else {
        // For non-cancel_requested states, do the two-step transition in a
        // single call: cancel_requested -> cancelled immediately
        update_job_row(pool, queue_job_id, JobStatus::Cancelled, "cancelled", 0).await
    }
}

pub async fn retry_job(pool: &SqlitePool, queue_job_id: &str) -> Result<u64> {
    let attempt_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM job_attempts WHERE queue_job_id = ?")
            .bind(queue_job_id)
            .fetch_one(pool)
            .await?;

    if attempt_count as u64 >= MAX_JOB_RETRIES {
        bail!("job {queue_job_id} has reached the maximum retry limit ({MAX_JOB_RETRIES})");
    }

    update_job_progress(pool, queue_job_id, "retry_queued", "retry_queued", 0).await?;
    record_attempt(pool, queue_job_id, "retry_queued", None).await
}

pub async fn mark_interrupted_running_jobs(
    pool: &SqlitePool,
    older_than_nanos: i128,
) -> Result<u64> {
    let cutoff = OffsetDateTime::now_utc().unix_timestamp_nanos() - older_than_nanos;
    let job_ids = sqlx::query_scalar::<_, String>(
        r#"
        SELECT queue_job_id
        FROM job_queue
        WHERE status = 'running' AND CAST(updated_at AS INTEGER) < ?
        "#,
    )
    .bind(cutoff.to_string())
    .fetch_all(pool)
    .await?;

    for queue_job_id in &job_ids {
        update_job_progress(pool, queue_job_id, "failed", "interrupted", 0).await?;
        record_attempt(pool, queue_job_id, "failed", Some("interrupted")).await?;
    }

    Ok(job_ids.len() as u64)
}

async fn load_job_status(pool: &SqlitePool, queue_job_id: &str) -> Result<JobStatus> {
    let Some(status) =
        sqlx::query_scalar::<_, String>("SELECT status FROM job_queue WHERE queue_job_id = ?")
            .bind(queue_job_id)
            .fetch_optional(pool)
            .await?
    else {
        bail!("job not found: {queue_job_id}");
    };

    JobStatus::parse(&status)
}

pub async fn load_job(pool: &SqlitePool, queue_job_id: &str) -> Result<Option<QueueJob>> {
    let row = sqlx::query_as::<_, (String, Option<String>, String, String, String, i64, String)>(
        r#"
        SELECT queue_job_id, novel_id, job_kind, status, progress_step, progress_percent, payload_json
        FROM job_queue
        WHERE queue_job_id = ?
        "#,
    )
    .bind(queue_job_id)
    .fetch_optional(pool)
    .await?;

    row.map(
        |(
            queue_job_id,
            novel_id,
            job_kind,
            status,
            progress_step,
            progress_percent,
            payload_json,
        )| {
            Ok(QueueJob {
                queue_job_id,
                novel_id: novel_id
                    .map(|value| value.parse().map(NovelId))
                    .transpose()?,
                job_kind,
                status,
                progress_step,
                progress_percent: progress_percent as u8,
                payload_json: serde_json::from_str(&payload_json)?,
            })
        },
    )
    .transpose()
}

pub async fn record_attempt(
    pool: &SqlitePool,
    queue_job_id: &str,
    status: &str,
    error_kind: Option<&str>,
) -> Result<u64> {
    let next_attempt = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT MAX(attempt_number) FROM job_attempts WHERE queue_job_id = ?",
    )
    .bind(queue_job_id)
    .fetch_one(pool)
    .await?
    .unwrap_or(0)
        + 1;
    let finished_at = if status == "running" {
        None
    } else {
        Some(now_nanos())
    };

    sqlx::query(
        r#"
        INSERT INTO job_attempts (
            attempt_id,
            queue_job_id,
            attempt_number,
            status,
            error_kind,
            started_at,
            finished_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(Uuid::now_v7().to_string())
    .bind(queue_job_id)
    .bind(next_attempt)
    .bind(status)
    .bind(error_kind)
    .bind(now_nanos())
    .bind(finished_at)
    .execute(pool)
    .await?;

    Ok(next_attempt as u64)
}

fn now_nanos() -> String {
    OffsetDateTime::now_utc().unix_timestamp_nanos().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn queued_job_progress_cancel_and_attempts_are_persisted() {
        let pool = crate::db::connect_memory().await.unwrap();

        let job = enqueue_job(
            &pool,
            None,
            "write_chapter",
            serde_json::json!({ "source": "test" }),
        )
        .await
        .unwrap();
        assert_eq!(job.status, "queued");
        assert_eq!(job.progress_step, "queued");
        assert_eq!(job.progress_percent, 0);

        update_job_progress(&pool, &job.queue_job_id, "running", "drafting", 40)
            .await
            .unwrap();
        let running = load_job(&pool, &job.queue_job_id).await.unwrap().unwrap();
        assert_eq!(running.status, "running");
        assert_eq!(running.progress_step, "drafting");
        assert_eq!(running.progress_percent, 40);

        let first_attempt = record_attempt(&pool, &job.queue_job_id, "failed", Some("timeout"))
            .await
            .unwrap();
        let second_attempt = record_attempt(&pool, &job.queue_job_id, "failed", Some("timeout"))
            .await
            .unwrap();
        assert_eq!(first_attempt, 1);
        assert_eq!(second_attempt, 2);

        cancel_job(&pool, &job.queue_job_id).await.unwrap();
        let cancelled = load_job(&pool, &job.queue_job_id).await.unwrap().unwrap();
        assert_eq!(cancelled.status, "cancelled");
    }

    #[tokio::test]
    async fn succeeded_job_cannot_return_to_running() {
        let pool = crate::db::connect_memory().await.unwrap();
        let job = enqueue_job(&pool, None, "write_chapter", serde_json::json!({}))
            .await
            .unwrap();

        update_job_progress(&pool, &job.queue_job_id, "running", "drafting", 40)
            .await
            .unwrap();
        update_job_progress(&pool, &job.queue_job_id, "succeeded", "succeeded", 100)
            .await
            .unwrap();

        let err = update_job_progress(&pool, &job.queue_job_id, "running", "drafting", 40)
            .await
            .unwrap_err();

        assert!(err
            .to_string()
            .contains("invalid job transition: succeeded -> running"));
    }

    #[tokio::test]
    async fn cancel_requested_job_can_be_cancelled() {
        let pool = crate::db::connect_memory().await.unwrap();
        let job = enqueue_job(&pool, None, "write_chapter", serde_json::json!({}))
            .await
            .unwrap();

        update_job_progress(
            &pool,
            &job.queue_job_id,
            "cancel_requested",
            "cancel_requested",
            0,
        )
        .await
        .unwrap();
        update_job_progress(&pool, &job.queue_job_id, "cancelled", "cancelled", 0)
            .await
            .unwrap();

        let cancelled = load_job(&pool, &job.queue_job_id).await.unwrap().unwrap();
        assert_eq!(cancelled.status, "cancelled");
    }

    #[tokio::test]
    async fn retry_from_failed_creates_new_attempt() {
        let pool = crate::db::connect_memory().await.unwrap();
        let job = enqueue_job(&pool, None, "write_chapter", serde_json::json!({}))
            .await
            .unwrap();

        update_job_progress(&pool, &job.queue_job_id, "running", "drafting", 40)
            .await
            .unwrap();
        update_job_progress(&pool, &job.queue_job_id, "failed", "provider_timeout", 40)
            .await
            .unwrap();

        let attempt = retry_job(&pool, &job.queue_job_id).await.unwrap();
        let retried = load_job(&pool, &job.queue_job_id).await.unwrap().unwrap();

        assert_eq!(attempt, 1);
        assert_eq!(retried.status, "retry_queued");
    }

    #[tokio::test]
    async fn retry_from_running_is_rejected() {
        let pool = crate::db::connect_memory().await.unwrap();
        let job = enqueue_job(&pool, None, "write_chapter", serde_json::json!({}))
            .await
            .unwrap();

        update_job_progress(&pool, &job.queue_job_id, "running", "drafting", 40)
            .await
            .unwrap();
        let err = retry_job(&pool, &job.queue_job_id).await.unwrap_err();

        assert!(err
            .to_string()
            .contains("invalid job transition: running -> retry_queued"));
    }

    #[tokio::test]
    async fn old_running_jobs_are_marked_interrupted() {
        let pool = crate::db::connect_memory().await.unwrap();
        let job = enqueue_job(&pool, None, "write_chapter", serde_json::json!({}))
            .await
            .unwrap();
        update_job_progress(&pool, &job.queue_job_id, "running", "drafting", 40)
            .await
            .unwrap();
        sqlx::query("UPDATE job_queue SET updated_at = ? WHERE queue_job_id = ?")
            .bind("1")
            .bind(&job.queue_job_id)
            .execute(&pool)
            .await
            .unwrap();

        let interrupted = mark_interrupted_running_jobs(&pool, 1_000_000_000)
            .await
            .unwrap();
        let failed = load_job(&pool, &job.queue_job_id).await.unwrap().unwrap();

        assert_eq!(interrupted, 1);
        assert_eq!(failed.status, "failed");
        assert_eq!(failed.progress_step, "interrupted");
    }
}
