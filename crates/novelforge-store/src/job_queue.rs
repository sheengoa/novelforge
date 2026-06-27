use anyhow::Result;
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
    sqlx::query(
        r#"
        UPDATE job_queue
        SET status = ?, progress_step = ?, progress_percent = ?, updated_at = ?
        WHERE queue_job_id = ?
        "#,
    )
    .bind(status)
    .bind(progress_step)
    .bind(progress_percent as i64)
    .bind(now_nanos())
    .bind(queue_job_id)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn cancel_job(pool: &SqlitePool, queue_job_id: &str) -> Result<()> {
    update_job_progress(pool, queue_job_id, "cancelled", "cancelled", 0).await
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
}
