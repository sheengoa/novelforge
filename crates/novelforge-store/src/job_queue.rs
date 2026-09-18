use anyhow::{bail, Result};

const MAX_JOB_RETRIES: u64 = 3;
use novelforge_core::{
    events::{Actor, DomainEventType, EventEnvelope},
    ids::{AggregateId, CorrelationId, EventId, NovelId},
};
use serde_json::Value;
use sqlx::{SqliteConnection, SqlitePool};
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
                | (Self::Running, Self::Running)
                | (Self::Running, Self::Succeeded)
                | (Self::Running, Self::Failed)
                | (Self::Running, Self::CancelRequested)
                | (Self::CancelRequested, Self::Cancelled)
                | (Self::Failed, Self::RetryQueued)
                | (Self::Cancelled, Self::RetryQueued)
        )
    }
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn enqueue_job(
    pool: &SqlitePool,
    novel_id: Option<NovelId>,
    job_kind: &str,
    payload: Value,
) -> Result<QueueJob> {
    let mut tx = pool.begin().await?;
    let result = enqueue_job_in_tx(&mut tx, novel_id, job_kind, payload).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`enqueue_job`] 的事务内实现：传入已开启事务的连接（`&mut *tx`），
/// 不在内部提交。
pub async fn enqueue_job_in_tx(
    conn: &mut SqliteConnection,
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
    .execute(&mut *conn)
    .await?;

    record_job_queued_event_in_tx(conn, &job).await?;

    Ok(job)
}

/// 业务行更新与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn update_job_progress(
    pool: &SqlitePool,
    queue_job_id: &str,
    status: &str,
    progress_step: &str,
    progress_percent: u8,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = update_job_progress_in_tx(
        &mut tx,
        queue_job_id,
        status,
        progress_step,
        progress_percent,
    )
    .await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`update_job_progress`] 的事务内实现：传入已开启事务的连接（`&mut *tx`），
/// 不在内部提交。
pub async fn update_job_progress_in_tx(
    conn: &mut SqliteConnection,
    queue_job_id: &str,
    status: &str,
    progress_step: &str,
    progress_percent: u8,
) -> Result<()> {
    let current_status = load_job_status_in_tx(conn, queue_job_id).await?;
    let next_status = JobStatus::parse(status)?;

    if !current_status.can_transition_to(next_status) {
        bail!(
            "invalid job transition: {} -> {}",
            current_status.as_str(),
            next_status.as_str()
        );
    }

    let applied = transition_job_row_in_tx(
        conn,
        queue_job_id,
        &[current_status],
        next_status,
        progress_step,
        progress_percent,
    )
    .await?;

    if !applied {
        // 并发修改导致当前状态不再是读取时的值；以最新状态报告冲突。
        let latest_status = load_job_status_in_tx(conn, queue_job_id).await?;
        bail!(
            "invalid job transition: {} -> {}",
            latest_status.as_str(),
            next_status.as_str()
        );
    }

    if let Some(job) = load_job_in_tx(conn, queue_job_id).await? {
        record_job_progress_updated_event_in_tx(conn, &job).await?;
    }

    Ok(())
}

/// 仅当行当前状态命中期望集合时才原子更新，返回是否发生了更新。
async fn transition_job_row_in_tx(
    conn: &mut SqliteConnection,
    queue_job_id: &str,
    expected_statuses: &[JobStatus],
    next_status: JobStatus,
    progress_step: &str,
    progress_percent: u8,
) -> Result<bool> {
    let expected: Vec<&str> = expected_statuses.iter().map(|s| s.as_str()).collect();
    let in_clause = expected.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let sql = format!(
        r#"
        UPDATE job_queue
        SET status = ?, progress_step = ?, progress_percent = ?, updated_at = ?
        WHERE queue_job_id = ? AND status IN ({in_clause})
        "#
    );
    let mut query = sqlx::query(&sql)
        .bind(next_status.as_str())
        .bind(progress_step)
        .bind(progress_percent as i64)
        .bind(now_nanos())
        .bind(queue_job_id);
    for status in &expected {
        query = query.bind(status);
    }
    let result = query.execute(&mut *conn).await?;

    Ok(result.rows_affected() > 0)
}

const CANCELLABLE_STATUSES: [JobStatus; 4] = [
    JobStatus::Queued,
    JobStatus::RetryQueued,
    JobStatus::Running,
    JobStatus::CancelRequested,
];

/// 业务行更新与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn cancel_job(pool: &SqlitePool, queue_job_id: &str) -> Result<()> {
    let mut tx = pool.begin().await?;
    let result = cancel_job_in_tx(&mut tx, queue_job_id).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`cancel_job`] 的事务内实现：传入已开启事务的连接（`&mut *tx`），
/// 不在内部提交。
pub async fn cancel_job_in_tx(conn: &mut SqliteConnection, queue_job_id: &str) -> Result<()> {
    let Some(job) = load_job_in_tx(conn, queue_job_id).await? else {
        bail!("job not found: {queue_job_id}");
    };
    let current_status = JobStatus::parse(&job.status)?;

    // 终态任务无需取消，幂等返回。
    if matches!(
        current_status,
        JobStatus::Succeeded | JobStatus::Failed | JobStatus::Cancelled
    ) {
        return Ok(());
    }

    // 单条条件 UPDATE 原子完成到 cancelled 的转换；
    // 未命中说明并发下已进入终态，同样按幂等处理。
    let applied = transition_job_row_in_tx(
        conn,
        queue_job_id,
        &CANCELLABLE_STATUSES,
        JobStatus::Cancelled,
        "cancelled",
        0,
    )
    .await?;

    if applied {
        if let Some(job) = load_job_in_tx(conn, queue_job_id).await? {
            record_job_progress_updated_event_in_tx(conn, &job).await?;
        }
    }

    Ok(())
}

pub async fn retry_job(pool: &SqlitePool, queue_job_id: &str) -> Result<u64> {
    // 只统计真实执行失败的尝试；每轮失败会写 failed 与 retry_queued 两行，
    // 若按总行数计数会把“最多执行 MAX_JOB_RETRIES 次”压缩成两次。
    let attempt_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM job_attempts WHERE queue_job_id = ? AND status = 'failed'",
    )
    .bind(queue_job_id)
    .fetch_one(pool)
    .await?;

    if attempt_count as u64 >= MAX_JOB_RETRIES {
        bail!("job {queue_job_id} has reached the maximum retry limit ({MAX_JOB_RETRIES})");
    }

    update_job_progress(pool, queue_job_id, "retry_queued", "retry_queued", 0).await?;
    record_attempt(pool, queue_job_id, "retry_queued", None).await
}

/// 将超时未更新的 running 任务标记为 failed("interrupted") 并自动重新入队。
///
/// 自动重排受 MAX_JOB_RETRIES 约束：claim 与执行之间进程崩溃的任务在重启后
/// 无需人工干预即可恢复；达到重试上限的任务保持 failed 终态。
pub async fn mark_interrupted_running_jobs(
    pool: &SqlitePool,
    older_than_nanos: i128,
) -> Result<u64> {
    mark_interrupted_running_jobs_for_kinds(pool, &[], older_than_nanos).await
}

/// [`mark_interrupted_running_jobs`] 的按 job_kind 过滤变体。
///
/// `kinds` 为空切片时不过滤（覆盖全部类型）；非空时只处理命中的类型。
/// 看门狗对不同 job_kind 采用不同中断阈值（如 write_series 长流程任务的
/// 单章生成可能远超普通阈值），按类型分别扫描时两次扫描 kind 互斥，
/// 不会竞争或重复处理同一任务。
pub async fn mark_interrupted_running_jobs_for_kinds(
    pool: &SqlitePool,
    kinds: &[&str],
    older_than_nanos: i128,
) -> Result<u64> {
    // updated_at 一律由 now_nanos() 写入：真实墙钟值 ≥ 10^18 纳秒（2001 年后）
    // 恒为 19 位，与定长零填充形态字典序一致，因此 `updated_at < ?` 的字符串
    // 比较与数值比较等价，无需再 CAST 阻断 idx_job_queue_status_updated 的
    // 范围过滤。cutoff 同样按 19 位定长绑定。
    let cutoff = format_nanos(OffsetDateTime::now_utc().unix_timestamp_nanos() - older_than_nanos);
    let kind_filter = if kinds.is_empty() {
        String::new()
    } else {
        let placeholders = kinds.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
        format!(" AND job_kind IN ({placeholders})")
    };
    let sql = format!(
        r#"
        SELECT queue_job_id
        FROM job_queue
        WHERE status = 'running' AND updated_at < ?{kind_filter}
        "#
    );
    let mut query = sqlx::query_scalar::<_, String>(&sql).bind(cutoff);
    for kind in kinds {
        query = query.bind(kind);
    }
    let job_ids = query.fetch_all(pool).await?;

    let mut interrupted = 0u64;
    for queue_job_id in &job_ids {
        // 单个任务处理失败不应中断整轮扫描：记 warn 后继续处理其余滞留任务。
        if let Err(error) = interrupt_stalled_job(pool, queue_job_id).await {
            tracing::warn!(
                error = %error,
                queue_job_id = %queue_job_id,
                "failed to interrupt stalled job; continuing with remaining jobs"
            );
            continue;
        }
        interrupted += 1;
    }

    Ok(interrupted)
}

/// 将单个滞留任务标记为 failed("interrupted") 并尝试自动重排。
async fn interrupt_stalled_job(pool: &SqlitePool, queue_job_id: &str) -> Result<()> {
    update_job_progress(pool, queue_job_id, "failed", "interrupted", 0).await?;
    record_attempt(pool, queue_job_id, "failed", Some("interrupted")).await?;
    if let Err(error) = retry_job(pool, queue_job_id).await {
        tracing::info!(
            error = %error,
            queue_job_id = %queue_job_id,
            "interrupted job left in failed state"
        );
    }
    Ok(())
}

async fn load_job_status_in_tx(
    conn: &mut SqliteConnection,
    queue_job_id: &str,
) -> Result<JobStatus> {
    let Some(status) =
        sqlx::query_scalar::<_, String>("SELECT status FROM job_queue WHERE queue_job_id = ?")
            .bind(queue_job_id)
            .fetch_optional(&mut *conn)
            .await?
    else {
        bail!("job not found: {queue_job_id}");
    };

    JobStatus::parse(&status)
}

pub async fn load_job(pool: &SqlitePool, queue_job_id: &str) -> Result<Option<QueueJob>> {
    let mut conn = pool.acquire().await?;
    load_job_in_tx(&mut conn, queue_job_id).await
}

/// 取任务最近一次失败 attempt 的错误原因，供任务详情接口回填 error 字段。
///
/// 失败时 `error_kind` 写入的是 `failed: <原因>`（见 job_runner 的
/// `failure_step`），这里剥掉前缀只返回原因；无失败记录时返回 None。
pub async fn latest_failed_attempt_error(
    pool: &SqlitePool,
    queue_job_id: &str,
) -> Result<Option<String>> {
    let mut conn = pool.acquire().await?;
    let error_kind: Option<String> =
        sqlx::query_scalar::<_, Option<String>>(
            r#"
            SELECT error_kind
            FROM job_attempts
            WHERE queue_job_id = ? AND status = 'failed' AND error_kind IS NOT NULL
            ORDER BY attempt_number DESC
            LIMIT 1
            "#,
        )
        .bind(queue_job_id)
        .fetch_optional(&mut *conn)
        .await?
        .flatten();
    Ok(error_kind.map(|kind| {
        kind.strip_prefix("failed: ")
            .unwrap_or(&kind)
            .to_string()
    }))
}

async fn load_job_in_tx(
    conn: &mut SqliteConnection,
    queue_job_id: &str,
) -> Result<Option<QueueJob>> {
    let row = sqlx::query_as::<_, (String, Option<String>, String, String, String, i64, String)>(
        r#"
        SELECT queue_job_id, novel_id, job_kind, status, progress_step, progress_percent, payload_json
        FROM job_queue
        WHERE queue_job_id = ?
        "#,
    )
    .bind(queue_job_id)
    .fetch_optional(&mut *conn)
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

/// Loads every queued job for a novel in creation order. The legacy workbench
/// exposes the full activity list, while the modern snapshot intentionally
/// keeps only the current job for the compact editor header.
pub async fn list_jobs_for_novel(pool: &SqlitePool, novel_id: NovelId) -> Result<Vec<QueueJob>> {
    let rows = sqlx::query_as::<_, (String, Option<String>, String, String, String, i64, String)>(
        r#"
        SELECT queue_job_id, novel_id, job_kind, status, progress_step, progress_percent, payload_json
        FROM job_queue
        WHERE novel_id = ?
        ORDER BY created_at ASC, queue_job_id ASC
        "#,
    )
    .bind(novel_id.0.to_string())
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(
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
        .collect()
}

/// 按创建顺序原子领取一个指定类型的待处理任务（queued/retry_queued → running）。
///
/// 条件 UPDATE 保证并发领取不会重复消费；未命中（已被其他执行方抢走）返回 None。
/// 领取成功后记录 JobProgressUpdated 域事件，保持事件流与行数据一致。
pub async fn claim_next_job(pool: &SqlitePool, job_kinds: &[&str]) -> Result<Option<QueueJob>> {
    if job_kinds.is_empty() {
        return Ok(None);
    }
    let placeholders = job_kinds.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let select_sql = format!(
        r#"
        SELECT queue_job_id
        FROM job_queue
        WHERE status IN ('queued', 'retry_queued') AND job_kind IN ({placeholders})
        ORDER BY created_at ASC, queue_job_id ASC
        LIMIT 1
        "#
    );
    let mut select = sqlx::query_scalar::<_, String>(&select_sql);
    for kind in job_kinds {
        select = select.bind(kind);
    }
    let Some(queue_job_id) = select.fetch_optional(pool).await? else {
        return Ok(None);
    };

    let claim_sql = r#"
        UPDATE job_queue
        SET status = 'running', progress_step = 'claimed', progress_percent = 0, updated_at = ?
        WHERE queue_job_id = ? AND status IN ('queued', 'retry_queued')
        "#
    .to_string();
    let result = sqlx::query(&claim_sql)
        .bind(now_nanos())
        .bind(&queue_job_id)
        .execute(pool)
        .await?;
    if result.rows_affected() == 0 {
        return Ok(None);
    }

    let job = match load_job(pool, &queue_job_id).await {
        Ok(job) => job,
        Err(error) => {
            // 领取已生效但加载失败：尽力回滚到 queued，避免任务滞留 running 无人执行。
            let rollback = sqlx::query(
                r#"
                UPDATE job_queue
                SET status = 'queued', progress_step = 'claim_rollback', progress_percent = 0, updated_at = ?
                WHERE queue_job_id = ? AND status = 'running'
                "#,
            )
            .bind(now_nanos())
            .bind(&queue_job_id)
            .execute(pool)
            .await;
            if let Err(rollback_error) = rollback {
                tracing::warn!(
                    error = %rollback_error,
                    queue_job_id = %queue_job_id,
                    "failed to roll back claimed job after load error"
                );
            }
            return Err(error);
        }
    };
    if let Some(job) = &job {
        // 事件记录失败不能让已领取的任务失联；记录告警后照常执行。
        // 注：此处刻意不做事务化——回滚领取会让调用方在"以为已领取"的
        // 情况下继续执行，与其他执行方重复消费同一任务；因此 claim 事件
        // 是唯一允许"行已写、事件缺失"的容忍点。
        if let Err(error) = record_job_progress_updated_event(pool, job).await {
            tracing::warn!(
                error = %error,
                queue_job_id = %queue_job_id,
                "failed to record claim progress event; continuing with claimed job"
            );
        }
    }

    Ok(job)
}

/// 业务行写入与事件追加共享同一个 SQLite 事务（ARCH-04）。
pub async fn record_attempt(
    pool: &SqlitePool,
    queue_job_id: &str,
    status: &str,
    error_kind: Option<&str>,
) -> Result<u64> {
    let mut tx = pool.begin().await?;
    let result = record_attempt_in_tx(&mut tx, queue_job_id, status, error_kind).await;
    crate::db::commit_or_rollback(tx, result).await
}

/// [`record_attempt`] 的事务内实现：传入已开启事务的连接（`&mut *tx`），
/// 不在内部提交。
pub async fn record_attempt_in_tx(
    conn: &mut SqliteConnection,
    queue_job_id: &str,
    status: &str,
    error_kind: Option<&str>,
) -> Result<u64> {
    let next_attempt = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT MAX(attempt_number) FROM job_attempts WHERE queue_job_id = ?",
    )
    .bind(queue_job_id)
    .fetch_one(&mut *conn)
    .await?
    .unwrap_or(0)
        + 1;
    let finished_at = if status == "running" {
        None
    } else {
        Some(now_nanos())
    };

    let attempt_id = Uuid::now_v7().to_string();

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
    .bind(&attempt_id)
    .bind(queue_job_id)
    .bind(next_attempt)
    .bind(status)
    .bind(error_kind)
    .bind(now_nanos())
    .bind(finished_at)
    .execute(&mut *conn)
    .await?;

    if let Some(job) = load_job_in_tx(conn, queue_job_id).await? {
        record_job_attempt_recorded_event_in_tx(
            conn,
            &job,
            &attempt_id,
            next_attempt as u64,
            status,
            error_kind,
        )
        .await?;
    }

    Ok(next_attempt as u64)
}

fn now_nanos() -> String {
    format_nanos(OffsetDateTime::now_utc().unix_timestamp_nanos())
}

/// 19 位零填充纳秒时间戳：定长保证字典序 == 数值序（PERF-05）。
/// 宽度 19 覆盖 10^18（2001-09）到 10^19（2286 年）之间的全部真实墙钟值，
/// 历史写入的未填充值同样是 19 位（应用运行期 ≥ 10^18），形态完全兼容；
/// 早于 10^18 的值只能来自测试或手工数据。
fn format_nanos(nanos: i128) -> String {
    format!("{nanos:019}")
}

async fn record_job_queued_event_in_tx(conn: &mut SqliteConnection, job: &QueueJob) -> Result<()> {
    record_job_event_in_tx(
        conn,
        job,
        DomainEventType::JobQueued,
        serde_json::json!({
            "queue_job_id": job.queue_job_id,
            "job_kind": job.job_kind,
            "status": job.status,
            "progress_step": job.progress_step,
            "progress_percent": job.progress_percent,
            "payload": job.payload_json,
        }),
        "job-queued",
    )
    .await
}

async fn record_job_progress_updated_event_in_tx(
    conn: &mut SqliteConnection,
    job: &QueueJob,
) -> Result<()> {
    record_job_event_in_tx(
        conn,
        job,
        DomainEventType::JobProgressUpdated,
        serde_json::json!({
            "queue_job_id": job.queue_job_id,
            "job_kind": job.job_kind,
            "status": job.status,
            "progress_step": job.progress_step,
            "progress_percent": job.progress_percent,
        }),
        "job-progress-updated",
    )
    .await
}

/// 仅由 `claim_next_job` 使用：领取动作刻意容忍事件记录失败（见调用点注释），
/// 因此走独立的 pool 路径而不是事务内核。
async fn record_job_progress_updated_event(pool: &SqlitePool, job: &QueueJob) -> Result<()> {
    let Some(novel_id) = job.novel_id else {
        return Ok(());
    };
    let aggregate_id = AggregateId(Uuid::parse_str(&job.queue_job_id)?);
    let event_store = crate::EventStore::new(pool.clone());
    let expected_version = event_store.aggregate_version(aggregate_id).await?;
    let event = job_event_envelope(
        novel_id,
        aggregate_id,
        job,
        DomainEventType::JobProgressUpdated,
        serde_json::json!({
            "queue_job_id": job.queue_job_id,
            "job_kind": job.job_kind,
            "status": job.status,
            "progress_step": job.progress_step,
            "progress_percent": job.progress_percent,
        }),
        "job-progress-updated",
        expected_version,
    )?;
    event_store.append(&event, expected_version).await
}

async fn record_job_attempt_recorded_event_in_tx(
    conn: &mut SqliteConnection,
    job: &QueueJob,
    attempt_id: &str,
    attempt_number: u64,
    status: &str,
    error_kind: Option<&str>,
) -> Result<()> {
    record_job_event_in_tx(
        conn,
        job,
        DomainEventType::JobAttemptRecorded,
        serde_json::json!({
            "attempt_id": attempt_id,
            "queue_job_id": job.queue_job_id,
            "job_kind": job.job_kind,
            "attempt_number": attempt_number,
            "status": status,
            "error_kind": error_kind,
        }),
        "job-attempt-recorded",
    )
    .await
}

async fn record_job_event_in_tx(
    conn: &mut SqliteConnection,
    job: &QueueJob,
    event_type: DomainEventType,
    payload_json: Value,
    idempotency_prefix: &str,
) -> Result<()> {
    let Some(novel_id) = job.novel_id else {
        return Ok(());
    };
    let aggregate_id = AggregateId(Uuid::parse_str(&job.queue_job_id)?);
    let expected_version = crate::EventStore::aggregate_version_in_tx(conn, aggregate_id).await?;
    let event = job_event_envelope(
        novel_id,
        aggregate_id,
        job,
        event_type,
        payload_json,
        idempotency_prefix,
        expected_version,
    )?;
    crate::EventStore::append_in_tx(conn, &event, expected_version).await
}

fn job_event_envelope(
    novel_id: NovelId,
    aggregate_id: AggregateId,
    job: &QueueJob,
    event_type: DomainEventType,
    payload_json: Value,
    idempotency_prefix: &str,
    expected_version: u64,
) -> Result<EventEnvelope> {
    let next_version = expected_version + 1;
    Ok(EventEnvelope {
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
        idempotency_key: format!(
            "{idempotency_prefix}:{}:event-v{}",
            job.queue_job_id, next_version
        ),
        created_at: OffsetDateTime::now_utc(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::events::DomainEventType;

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
    async fn novel_scoped_job_queue_records_domain_events() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId(Uuid::now_v7());

        let job = enqueue_job(
            &pool,
            Some(novel_id),
            "revision_repair",
            serde_json::json!({ "chapter_id": "chapter-1" }),
        )
        .await
        .unwrap();
        update_job_progress(
            &pool,
            &job.queue_job_id,
            "running",
            "revision_repair_started",
            10,
        )
        .await
        .unwrap();

        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_type, DomainEventType::JobQueued);
        assert_eq!(events[0].aggregate_id.0.to_string(), job.queue_job_id);
        assert_eq!(events[0].aggregate_version, 1);
        assert_eq!(events[0].payload_json["job_kind"], "revision_repair");
        assert_eq!(events[0].payload_json["status"], "queued");
        assert_eq!(events[1].event_type, DomainEventType::JobProgressUpdated);
        assert_eq!(events[1].aggregate_id.0.to_string(), job.queue_job_id);
        assert_eq!(events[1].aggregate_version, 2);
        assert_eq!(events[1].payload_json["status"], "running");
        assert_eq!(
            events[1].payload_json["progress_step"],
            "revision_repair_started"
        );
        assert_eq!(events[1].payload_json["progress_percent"], 10);
    }

    #[tokio::test]
    async fn novel_scoped_job_attempt_records_domain_event() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = NovelId(Uuid::now_v7());

        let job = enqueue_job(
            &pool,
            Some(novel_id),
            "revision_repair",
            serde_json::json!({ "chapter_id": "chapter-1" }),
        )
        .await
        .unwrap();
        let attempt = record_attempt(&pool, &job.queue_job_id, "failed", Some("provider_timeout"))
            .await
            .unwrap();

        let attempt_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM job_attempts WHERE queue_job_id = ?")
                .bind(&job.queue_job_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();

        assert_eq!(attempt, 1);
        assert_eq!(attempt_count, 1);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_type, DomainEventType::JobQueued);
        assert_eq!(events[1].event_type, DomainEventType::JobAttemptRecorded);
        assert_eq!(events[1].aggregate_id.0.to_string(), job.queue_job_id);
        assert_eq!(events[1].aggregate_version, 2);
        assert_eq!(events[1].payload_json["queue_job_id"], job.queue_job_id);
        assert_eq!(events[1].payload_json["job_kind"], "revision_repair");
        assert_eq!(events[1].payload_json["attempt_number"], 1);
        assert_eq!(events[1].payload_json["status"], "failed");
        assert_eq!(events[1].payload_json["error_kind"], "provider_timeout");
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
    async fn cancel_job_is_idempotent_for_terminal_states() {
        let pool = crate::db::connect_memory().await.unwrap();

        for terminal in ["succeeded", "failed", "cancelled"] {
            let job = enqueue_job(&pool, None, "write_chapter", serde_json::json!({}))
                .await
                .unwrap();
            update_job_progress(&pool, &job.queue_job_id, "running", "drafting", 40)
                .await
                .unwrap();
            if terminal != "cancelled" {
                update_job_progress(&pool, &job.queue_job_id, terminal, terminal, 100)
                    .await
                    .unwrap();
            } else {
                cancel_job(&pool, &job.queue_job_id).await.unwrap();
            }

            cancel_job(&pool, &job.queue_job_id)
                .await
                .expect("cancelling a terminal job should stay idempotent");
            let latest = load_job(&pool, &job.queue_job_id).await.unwrap().unwrap();
            assert_eq!(latest.status, terminal);
        }
    }

    #[tokio::test]
    async fn latest_failed_attempt_error_returns_newest_reason_without_prefix() {
        let pool = crate::db::connect_memory().await.unwrap();
        let job = enqueue_job(&pool, None, "write_series", serde_json::json!({}))
            .await
            .unwrap();

        // 无失败记录时返回 None。
        let missing =
            latest_failed_attempt_error(&pool, &job.queue_job_id).await.unwrap();
        assert_eq!(missing, None);

        update_job_progress(&pool, &job.queue_job_id, "running", "drafting", 10)
            .await
            .unwrap();
        update_job_progress(&pool, &job.queue_job_id, "failed", "failed: provider timeout", 0)
            .await
            .unwrap();
        record_attempt(
            &pool,
            &job.queue_job_id,
            "failed",
            Some("failed: provider timeout"),
        )
        .await
        .unwrap();
        // 与 mark_failed_with_retry 相同的合法重试链：failed -> retry_queued -> running。
        retry_job(&pool, &job.queue_job_id).await.unwrap();
        update_job_progress(&pool, &job.queue_job_id, "running", "drafting", 10)
            .await
            .unwrap();
        update_job_progress(
            &pool,
            &job.queue_job_id,
            "failed",
            "failed: 长流程任务超时中断",
            0,
        )
        .await
        .unwrap();
        record_attempt(
            &pool,
            &job.queue_job_id,
            "failed",
            Some("failed: 长流程任务超时中断"),
        )
        .await
        .unwrap();

        let error =
            latest_failed_attempt_error(&pool, &job.queue_job_id).await.unwrap();
        assert_eq!(error.as_deref(), Some("长流程任务超时中断"));
    }

    #[tokio::test]
    async fn cancel_job_rejects_stale_status_transitions() {
        // 模拟 TOCTOU：读取状态后行被并发修改，条件 UPDATE 不应命中。
        let pool = crate::db::connect_memory().await.unwrap();
        let job = enqueue_job(&pool, None, "write_chapter", serde_json::json!({}))
            .await
            .unwrap();
        update_job_progress(&pool, &job.queue_job_id, "running", "drafting", 40)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE job_queue SET status = 'succeeded', updated_at = ? WHERE queue_job_id = ?",
        )
        .bind(now_nanos())
        .bind(&job.queue_job_id)
        .execute(&pool)
        .await
        .unwrap();

        cancel_job(&pool, &job.queue_job_id).await.unwrap();
        let latest = load_job(&pool, &job.queue_job_id).await.unwrap().unwrap();
        assert_eq!(latest.status, "succeeded");
    }

    #[tokio::test]
    async fn concurrent_progress_update_reports_latest_conflicting_status() {
        let pool = crate::db::connect_memory().await.unwrap();
        let job = enqueue_job(&pool, None, "write_chapter", serde_json::json!({}))
            .await
            .unwrap();

        update_job_progress(&pool, &job.queue_job_id, "running", "drafting", 40)
            .await
            .unwrap();
        // 直接绕过 API 模拟并发写入，使条件更新不命中。
        sqlx::query("UPDATE job_queue SET status = 'cancel_requested', updated_at = ? WHERE queue_job_id = ?")
            .bind(now_nanos())
            .bind(&job.queue_job_id)
            .execute(&pool)
            .await
            .unwrap();

        let err = update_job_progress(&pool, &job.queue_job_id, "succeeded", "done", 100)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("invalid job transition"));
        assert!(err.to_string().contains("-> succeeded"));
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
    async fn old_running_jobs_are_marked_interrupted_and_requeued() {
        let pool = crate::db::connect_memory().await.unwrap();
        let job = enqueue_job(&pool, None, "write_chapter", serde_json::json!({}))
            .await
            .unwrap();
        update_job_progress(&pool, &job.queue_job_id, "running", "drafting", 40)
            .await
            .unwrap();
        // 去 CAST 后按定长字典序比较：绑定与 now_nanos 同形态的零填充值。
        sqlx::query("UPDATE job_queue SET updated_at = ? WHERE queue_job_id = ?")
            .bind(format_nanos(1))
            .bind(&job.queue_job_id)
            .execute(&pool)
            .await
            .unwrap();

        let interrupted = mark_interrupted_running_jobs(&pool, 1_000_000_000)
            .await
            .unwrap();
        let requeued = load_job(&pool, &job.queue_job_id).await.unwrap().unwrap();

        assert_eq!(interrupted, 1);
        // 中断的任务自动重新入队（受最大重试次数约束），重启后无需人工干预。
        assert_eq!(requeued.status, "retry_queued");
        assert_eq!(requeued.progress_step, "retry_queued");
    }

    #[tokio::test]
    async fn interrupted_jobs_stop_requeueing_at_retry_limit() {
        let pool = crate::db::connect_memory().await.unwrap();
        let job = enqueue_job(&pool, None, "write_chapter", serde_json::json!({}))
            .await
            .unwrap();
        // 预填 MAX_JOB_RETRIES 条 failed 记录：本次中断不应再重排。
        for _ in 0..MAX_JOB_RETRIES {
            record_attempt(&pool, &job.queue_job_id, "failed", Some("interrupted"))
                .await
                .unwrap();
        }
        update_job_progress(&pool, &job.queue_job_id, "running", "drafting", 40)
            .await
            .unwrap();
        sqlx::query("UPDATE job_queue SET updated_at = ? WHERE queue_job_id = ?")
            .bind(format_nanos(1))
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

    #[tokio::test]
    async fn write_series_jobs_survive_default_threshold_window() {
        let pool = crate::db::connect_memory().await.unwrap();
        let job = enqueue_job(&pool, None, "write_series", serde_json::json!({}))
            .await
            .unwrap();
        update_job_progress(&pool, &job.queue_job_id, "running", "writing_chapter_1", 40)
            .await
            .unwrap();
        // updated_at 距今 6 分钟：已超过普通任务的 5 分钟阈值。
        let six_minutes_ago =
            OffsetDateTime::now_utc().unix_timestamp_nanos() - 6 * 60 * 1_000_000_000;
        sqlx::query("UPDATE job_queue SET updated_at = ? WHERE queue_job_id = ?")
            .bind(format_nanos(six_minutes_ago))
            .bind(&job.queue_job_id)
            .execute(&pool)
            .await
            .unwrap();

        // 模拟看门狗一轮两次扫描：write_series 用 35 分钟专属阈值，其余类型用 5 分钟。
        let write_series_hits = mark_interrupted_running_jobs_for_kinds(
            &pool,
            &["write_series"],
            35 * 60 * 1_000_000_000,
        )
        .await
        .unwrap();
        let other_hits = mark_interrupted_running_jobs_for_kinds(
            &pool,
            &["revision_repair"],
            5 * 60 * 1_000_000_000,
        )
        .await
        .unwrap();

        // 单章生成耗时超过普通阈值的长任务既不被专属阈值中断，
        // 也不被普通阈值的其余类型扫描误伤，避免与原始执行形成双执行。
        assert_eq!(write_series_hits, 0);
        assert_eq!(other_hits, 0);
        let running = load_job(&pool, &job.queue_job_id).await.unwrap().unwrap();
        assert_eq!(running.status, "running");
    }

    #[tokio::test]
    async fn revision_repair_jobs_interrupted_at_default_threshold() {
        let pool = crate::db::connect_memory().await.unwrap();
        let job = enqueue_job(&pool, None, "revision_repair", serde_json::json!({}))
            .await
            .unwrap();
        update_job_progress(&pool, &job.queue_job_id, "running", "repairing", 40)
            .await
            .unwrap();
        let six_minutes_ago =
            OffsetDateTime::now_utc().unix_timestamp_nanos() - 6 * 60 * 1_000_000_000;
        sqlx::query("UPDATE job_queue SET updated_at = ? WHERE queue_job_id = ?")
            .bind(format_nanos(six_minutes_ago))
            .bind(&job.queue_job_id)
            .execute(&pool)
            .await
            .unwrap();

        let interrupted = mark_interrupted_running_jobs_for_kinds(
            &pool,
            &["revision_repair"],
            5 * 60 * 1_000_000_000,
        )
        .await
        .unwrap();
        let requeued = load_job(&pool, &job.queue_job_id).await.unwrap().unwrap();

        // 普通任务在同样的停滞时长下仍按 5 分钟阈值中断并自动重排。
        assert_eq!(interrupted, 1);
        assert_eq!(requeued.status, "retry_queued");
        assert_eq!(requeued.progress_step, "retry_queued");
    }

    #[tokio::test]
    async fn write_series_jobs_interrupted_after_series_deadline_buffer() {
        let pool = crate::db::connect_memory().await.unwrap();
        let job = enqueue_job(&pool, None, "write_series", serde_json::json!({}))
            .await
            .unwrap();
        update_job_progress(&pool, &job.queue_job_id, "running", "writing_chapter_1", 40)
            .await
            .unwrap();
        // 距今 36 分钟：超过 write_series 专属阈值 35 分钟（30 分钟 deadline + 5 分钟缓冲）。
        let thirty_six_minutes_ago =
            OffsetDateTime::now_utc().unix_timestamp_nanos() - 36 * 60 * 1_000_000_000;
        sqlx::query("UPDATE job_queue SET updated_at = ? WHERE queue_job_id = ?")
            .bind(format_nanos(thirty_six_minutes_ago))
            .bind(&job.queue_job_id)
            .execute(&pool)
            .await
            .unwrap();

        let interrupted = mark_interrupted_running_jobs_for_kinds(
            &pool,
            &["write_series"],
            35 * 60 * 1_000_000_000,
        )
        .await
        .unwrap();
        let requeued = load_job(&pool, &job.queue_job_id).await.unwrap().unwrap();

        // 真正超过任务 deadline + 缓冲的滞留任务仍会被中断重排。
        assert_eq!(interrupted, 1);
        assert_eq!(requeued.status, "retry_queued");
    }

    #[tokio::test]
    async fn claim_next_job_claims_oldest_supported_kind_atomically() {
        let novel_id = NovelId(Uuid::now_v7());
        let pool = crate::db::connect_memory().await.unwrap();
        let older = enqueue_job(&pool, Some(novel_id), "write_series", serde_json::json!({}))
            .await
            .unwrap();
        sqlx::query("UPDATE job_queue SET created_at = '1' WHERE queue_job_id = ?")
            .bind(&older.queue_job_id)
            .execute(&pool)
            .await
            .unwrap();
        let newer = enqueue_job(
            &pool,
            Some(novel_id),
            "revision_repair",
            serde_json::json!({}),
        )
        .await
        .unwrap();
        // 白名单之外的类型不应被领取。
        let unsupported = enqueue_job(
            &pool,
            Some(novel_id),
            "generate_preview",
            serde_json::json!({}),
        )
        .await
        .unwrap();

        let claimed = claim_next_job(&pool, &["revision_repair", "write_series"])
            .await
            .unwrap()
            .expect("oldest supported job should be claimed");
        assert_eq!(claimed.queue_job_id, older.queue_job_id);
        assert_eq!(claimed.status, "running");

        let second = claim_next_job(&pool, &["revision_repair", "write_series"])
            .await
            .unwrap()
            .expect("second supported job should be claimed");
        assert_eq!(second.queue_job_id, newer.queue_job_id);

        let none = claim_next_job(&pool, &["revision_repair", "write_series"])
            .await
            .unwrap();
        assert!(none.is_none(), "unsupported kinds must stay queued");
        let untouched = load_job(&pool, &unsupported.queue_job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(untouched.status, "queued");
    }

    #[tokio::test]
    async fn claim_records_progress_event_for_event_stream_consistency() {
        let novel_id = NovelId(Uuid::now_v7());
        let pool = crate::db::connect_memory().await.unwrap();
        let job = enqueue_job(&pool, Some(novel_id), "write_series", serde_json::json!({}))
            .await
            .unwrap();

        claim_next_job(&pool, &["write_series"]).await.unwrap();

        let events = crate::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let progress_events: Vec<_> = events
            .iter()
            .filter(|event| event.event_type == DomainEventType::JobProgressUpdated)
            .collect();
        assert_eq!(progress_events.len(), 1);
        assert_eq!(
            progress_events[0].payload_json["status"],
            serde_json::json!("running")
        );
        assert_eq!(job.job_kind, "write_series");
    }

    #[test]
    fn nanos_strings_are_fixed_width_and_monotonic() {
        // 跨 10^18 边界（2001-09-09 前后）：未填充时 18 位的 "9…" 在字典序上
        // 反而大于 19 位的 "1…"；零填充后两者同为 19 位，字典序恢复数值序。
        let below = format_nanos(999_999_999_999_999_999);
        let at = format_nanos(1_000_000_000_000_000_000);
        assert_eq!(below, "0999999999999999999");
        assert_eq!(at, "1000000000000000000");
        assert_eq!(below.len(), 19);
        assert_eq!(at.len(), 19);
        assert!(below < at);

        // 升序样本（含 10^18 两侧与真实历史值），字典序必须与数值序逐对一致。
        let samples = [
            1i128,
            99_999_999_999_999_999,
            999_999_999_999_999_999,
            1_000_000_000_000_000_000,
            1_700_000_000_000_000_000,
            OffsetDateTime::now_utc().unix_timestamp_nanos(),
        ];
        for pair in samples.windows(2) {
            assert!(pair[0] < pair[1], "samples must be ascending");
            assert_eq!(format_nanos(pair[0]).len(), 19);
            assert_eq!(format_nanos(pair[1]).len(), 19);
            assert_eq!(
                format_nanos(pair[0]) < format_nanos(pair[1]),
                pair[0] < pair[1]
            );
        }

        // 宽度上界：10^19 纳秒 ≈ 2286 年，之前所有真实值都恰好 19 位。
        assert_eq!(format_nanos(9_999_999_999_999_999_999).len(), 19);
    }

    #[tokio::test]
    async fn interrupted_marker_compares_legacy_and_padded_timestamps_lexicographically() {
        let pool = crate::db::connect_memory().await.unwrap();

        // 历史形态：应用运行期（≥2023）写入的未填充纳秒值本就是 19 位，
        // 与零填充 cutoff 字典序一致，必须继续命中。
        let legacy = enqueue_job(&pool, None, "write_chapter", serde_json::json!({}))
            .await
            .unwrap();
        update_job_progress(&pool, &legacy.queue_job_id, "running", "drafting", 40)
            .await
            .unwrap();
        sqlx::query("UPDATE job_queue SET updated_at = ? WHERE queue_job_id = ?")
            .bind("1700000000000000000")
            .bind(&legacy.queue_job_id)
            .execute(&pool)
            .await
            .unwrap();

        // 新写入：updated_at 恒为 19 位零填充，晚于 cutoff，不应命中。
        let fresh = enqueue_job(&pool, None, "write_chapter", serde_json::json!({}))
            .await
            .unwrap();
        update_job_progress(&pool, &fresh.queue_job_id, "running", "drafting", 40)
            .await
            .unwrap();

        // 变长短值（如 "1"）只能来自测试或手工数据：生产写入恒 19 位。
        // 字典序下 "1" 是 '1' 开头的 19 位 cutoff 的前缀，故被视为更老而命中，
        // 与原先 CAST 数值比较的"更旧则标记"方向一致，不会漏标停滞任务。
        let short = enqueue_job(&pool, None, "write_chapter", serde_json::json!({}))
            .await
            .unwrap();
        update_job_progress(&pool, &short.queue_job_id, "running", "drafting", 40)
            .await
            .unwrap();
        sqlx::query("UPDATE job_queue SET updated_at = ? WHERE queue_job_id = ?")
            .bind("1")
            .bind(&short.queue_job_id)
            .execute(&pool)
            .await
            .unwrap();

        let interrupted = mark_interrupted_running_jobs(&pool, 1_000_000_000)
            .await
            .unwrap();

        assert_eq!(interrupted, 2);
        assert_eq!(
            load_job(&pool, &legacy.queue_job_id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "retry_queued"
        );
        assert_eq!(
            load_job(&pool, &fresh.queue_job_id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "running"
        );
        assert_eq!(
            load_job(&pool, &short.queue_job_id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "retry_queued"
        );
    }
}
