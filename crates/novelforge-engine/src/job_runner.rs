use anyhow::Result;
use novelforge_core::ids::NovelId;
use novelforge_store::job_queue::{self, QueueJob};
use serde_json::Value;
use sqlx::SqlitePool;

pub async fn enqueue_background_job(
    pool: &SqlitePool,
    novel_id: Option<NovelId>,
    job_kind: &str,
    payload: Value,
) -> Result<QueueJob> {
    job_queue::enqueue_job(pool, novel_id, job_kind, payload).await
}

pub async fn cancel_background_job(pool: &SqlitePool, queue_job_id: &str) -> Result<()> {
    job_queue::cancel_job(pool, queue_job_id).await
}

pub async fn retry_background_job(pool: &SqlitePool, queue_job_id: &str) -> Result<u64> {
    job_queue::update_job_progress(pool, queue_job_id, "queued", "retry_queued", 0).await?;
    job_queue::record_attempt(pool, queue_job_id, "retry_queued", None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn job_runner_enqueues_cancels_and_retries_jobs() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let job = enqueue_background_job(&pool, None, "write_chapter", serde_json::json!({}))
            .await
            .unwrap();
        assert_eq!(job.status, "queued");

        cancel_background_job(&pool, &job.queue_job_id)
            .await
            .unwrap();
        let cancelled = job_queue::load_job(&pool, &job.queue_job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cancelled.status, "cancelled");

        let retry_attempt = retry_background_job(&pool, &job.queue_job_id)
            .await
            .unwrap();
        let retried = job_queue::load_job(&pool, &job.queue_job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(retry_attempt, 1);
        assert_eq!(retried.status, "queued");
    }
}
