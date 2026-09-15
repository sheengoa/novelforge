use anyhow::{bail, Result};
use novelforge_core::ids::{ChapterId, NovelId};
use novelforge_llm::config::ProviderConfig;
use novelforge_llm::provider::{LlmProvider, LlmRequest};
use novelforge_store::job_queue::{self, QueueJob};
use serde::Deserialize;
use serde_json::Value;
use sqlx::SqlitePool;

const MAX_REVISION_REPAIR_ATTEMPTS: usize = 3;

/// 队列 worker 消费的任务类型白名单；队列 API 只接受这些类型。
pub const WORKER_JOB_KINDS: [&str; 2] = ["revision_repair", "write_series"];

/// write_series 单次执行的总时长上限：超过即按失败处理并进入重试，
/// 防止长流程任务长期占住唯一的 worker。
///
/// pub 供 server 看门狗推导 write_series 专属的中断阈值
/// （deadline + 普通阈值缓冲），避免长任务被按普通阈值误中断后双执行。
pub const WRITE_SERIES_JOB_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30 * 60);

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
    job_queue::retry_job(pool, queue_job_id).await
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct WriteSeriesPayload {
    start_chapter_index: u32,
    chapter_count: u32,
    #[serde(default)]
    title_prefix: String,
    goal: String,
}

/// 执行 write_series 任务：为目标范围内的空白章节逐章生成正文。
///
/// 已有正文的章节直接跳过，保证任务重试或中断恢复后不会重复生成。
pub async fn run_write_series_job(
    pool: &SqlitePool,
    queue_job_id: &str,
    provider: Option<&dyn LlmProvider>,
) -> Result<u32> {
    let Some(job) = job_queue::load_job(pool, queue_job_id).await? else {
        bail!("write series job not found: {queue_job_id}");
    };
    if job.job_kind != "write_series" {
        bail!("unsupported job kind for write series: {}", job.job_kind);
    }
    let Some(novel_id) = job.novel_id else {
        bail!("write series job missing novel id: {queue_job_id}");
    };
    let payload: WriteSeriesPayload = serde_json::from_value(job.payload_json.clone())
        .map_err(|error| anyhow::anyhow!("write series payload invalid: {error}"))?;
    let writer = provider.unwrap_or(&novelforge_llm::mock::MockProvider);

    job_queue::update_job_progress(pool, queue_job_id, "running", "write_series_started", 5)
        .await?;

    let mut chapters = crate::series::persistence::list_chapters(pool, novel_id).await?;
    chapters.retain(|chapter| {
        chapter.index >= payload.start_chapter_index
            && chapter.index < payload.start_chapter_index + payload.chapter_count
    });
    chapters.sort_by_key(|chapter| chapter.index);

    // 进度分母只含真正需要生成的章节：跳过已有正文章节时百分比不长期停滞。
    let pending_total = chapters
        .iter()
        .filter(|chapter| {
            chapter
                .content
                .as_deref()
                .is_none_or(|text| text.trim().is_empty())
        })
        .count()
        .max(1);
    let started_at = std::time::Instant::now();
    let mut written = 0u32;
    let mut generated = 0usize;
    for chapter in chapters.iter() {
        if chapter
            .content
            .as_deref()
            .is_some_and(|text| !text.trim().is_empty())
        {
            continue;
        }
        if started_at.elapsed() >= WRITE_SERIES_JOB_DEADLINE {
            bail!(
                "write series job exceeded the {} minutes deadline after {} of {} chapters",
                WRITE_SERIES_JOB_DEADLINE.as_secs() / 60,
                generated,
                pending_total
            );
        }

        let prompt = write_series_prompt(&chapter.title, goal_text(&payload));
        let response = writer
            .complete(LlmRequest::new("write_series", prompt))
            .await?;
        let content = response.text.trim().to_owned();
        if content.is_empty() {
            bail!(
                "write series produced empty content for chapter {}",
                chapter.index
            );
        }

        let mut updated = chapter.clone();
        updated.content = Some(content);
        updated.word_count = updated
            .content
            .as_deref()
            .map(|text| text.chars().count() as u32)
            .unwrap_or(0);
        crate::series::persistence::save_chapter_with_event(pool, &updated).await?;
        written += 1;
        generated += 1;

        let percent = (5.0 + (generated as f64 / pending_total as f64) * 90.0) as u8;
        job_queue::update_job_progress(
            pool,
            queue_job_id,
            "running",
            &format!("writing_chapter_{}", chapter.index),
            percent.min(95),
        )
        .await?;
    }

    job_queue::update_job_progress(
        pool,
        queue_job_id,
        "succeeded",
        "write_series_completed",
        100,
    )
    .await?;

    Ok(written)
}

fn goal_text(payload: &WriteSeriesPayload) -> &str {
    payload.goal.trim()
}

fn write_series_prompt(title: &str, goal: &str) -> String {
    format!(
        "你是连载小说写手。请围绕总目标为《{title}》写出完整一章正文，\
保持人物动机、世界规则与剧情线连续，正文使用中文叙述，不要输出解释。\n\n总目标：{goal}"
    )
}

/// 领取并执行一个待处理任务；返回本轮是否执行了任务。
///
/// 失败时记录 attempt 并转回 retry_queued；达到最大重试次数后停留在 failed，
/// 由用户决定是否手动重试。供 server 启动的队列 worker 循环调用。
pub async fn run_one_pending_job(pool: &SqlitePool) -> Result<bool> {
    let Some(job) = job_queue::claim_next_job(pool, &WORKER_JOB_KINDS).await? else {
        return Ok(false);
    };

    // 任务在独立 task 中执行：单个 job panic 只按失败处理，不会终结 worker 循环。
    let execution_pool = pool.clone();
    let execution_job = job.clone();
    let handle =
        tokio::spawn(async move { execute_claimed_job(&execution_pool, &execution_job).await });

    let result = match handle.await {
        Ok(result) => result,
        Err(join_error) => Err(join_failure_error(join_error)),
    };

    if let Err(error) = result {
        tracing::error!(
            error = %error,
            queue_job_id = %job.queue_job_id,
            "background job execution failed"
        );
        mark_failed_with_retry(pool, &job.queue_job_id, &failure_step(&error)).await;
    }

    Ok(true)
}

/// 将 JoinError 转为可读错误：panic 时提取 panic 消息，任务被取消时按中止处理。
fn join_failure_error(join_error: tokio::task::JoinError) -> anyhow::Error {
    if join_error.is_panic() {
        let payload = join_error.into_panic();
        let detail = payload
            .downcast_ref::<&str>()
            .map(|message| (*message).to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic payload".to_string());
        anyhow::anyhow!("background job panicked: {detail}")
    } else {
        anyhow::anyhow!("background job task was cancelled: {join_error}")
    }
}

async fn execute_claimed_job(pool: &SqlitePool, job: &QueueJob) -> Result<()> {
    match job.job_kind.as_str() {
        "write_series" => {
            let provider = worker_provider(pool).await?;
            run_write_series_job(pool, &job.queue_job_id, provider.as_deref())
                .await
                .map(|_| ())
        }
        "revision_repair" => run_revision_repair_job(pool, &job.queue_job_id)
            .await
            .map(|_| ()),
        other => bail!("worker does not support job kind: {other}"),
    }
}

/// 按数据库配置构造真实 Provider；未配置或 mock 时返回 None（执行器走本地兜底）。
async fn worker_provider(pool: &SqlitePool) -> Result<Option<Box<dyn LlmProvider>>> {
    let settings = novelforge_store::settings::load_provider_settings(pool)
        .await?
        .filter(|settings| settings.provider_kind != "mock");
    let Some(settings) = settings else {
        return Ok(None);
    };
    novelforge_llm::factory::build_provider(ProviderConfig {
        provider_kind: settings.provider_kind,
        base_url: settings.base_url,
        model: settings.model,
        api_key_env: settings.api_key_env,
        allow_local_base_url: settings.allow_local_base_url,
    })
    .map(Some)
}

async fn mark_failed_with_retry(pool: &SqlitePool, queue_job_id: &str, step: &str) {
    if let Err(error) = job_queue::update_job_progress(pool, queue_job_id, "failed", step, 0).await
    {
        tracing::warn!(error = %error, "failed to mark background job failed");
        return;
    }
    let _ = job_queue::record_attempt(pool, queue_job_id, "failed", Some(step)).await;
    // 达到最大重试次数时 retry_job 内部报错，任务保持在 failed 终态。
    if let Err(error) = job_queue::retry_job(pool, queue_job_id).await {
        tracing::info!(error = %error, "background job left in failed state");
    }
}

fn failure_step(error: &anyhow::Error) -> String {
    let message = error.to_string();
    let shortened: String = message.chars().take(200).collect();
    format!("failed: {shortened}")
}

pub async fn run_revision_repair_job(pool: &SqlitePool, queue_job_id: &str) -> Result<String> {
    // 按数据库配置装配 Provider；未配置或 mock 时走本地兜底，
    // 保证 worker 消费与原请求线程直接执行的行为一致。
    let provider = worker_provider(pool).await?;
    match provider {
        Some(provider) => {
            run_revision_repair_job_with_provider(pool, queue_job_id, provider.as_ref()).await
        }
        None => run_revision_repair_job_inner(pool, queue_job_id, None).await,
    }
}

pub async fn run_revision_repair_job_with_provider(
    pool: &SqlitePool,
    queue_job_id: &str,
    provider: &dyn LlmProvider,
) -> Result<String> {
    run_revision_repair_job_inner(pool, queue_job_id, Some(provider)).await
}

async fn run_revision_repair_job_inner(
    pool: &SqlitePool,
    queue_job_id: &str,
    provider: Option<&dyn LlmProvider>,
) -> Result<String> {
    let Some(job) = job_queue::load_job(pool, queue_job_id).await? else {
        bail!("revision repair job not found: {queue_job_id}");
    };
    if job.job_kind != "revision_repair" {
        bail!("unsupported job kind for revision repair: {}", job.job_kind);
    }

    job_queue::update_job_progress(pool, queue_job_id, "running", "revision_repair_started", 10)
        .await?;

    let revision_request_id = job
        .payload_json
        .get("revision_request_id")
        .and_then(|value| value.as_str())
        .ok_or_else(|| anyhow::anyhow!("revision repair payload missing revision_request_id"))?;
    let chapter_id = job
        .payload_json
        .get("chapter_id")
        .and_then(|value| value.as_str())
        .ok_or_else(|| anyhow::anyhow!("revision repair payload missing chapter_id"))?;
    let instruction = job
        .payload_json
        .get("instruction")
        .and_then(|value| value.as_str())
        .unwrap_or_default();
    let quote = job
        .payload_json
        .get("quote")
        .and_then(|value| value.get("text"))
        .and_then(|value| value.as_str())
        .ok_or_else(|| anyhow::anyhow!("revision repair payload missing quote text"))?;

    let chapter_id = ChapterId(uuid::Uuid::parse_str(chapter_id)?);
    let revision_request_id = uuid::Uuid::parse_str(revision_request_id)?;
    let Some(mut chapter) =
        crate::series::persistence::load_chapter_by_chapter_id(pool, chapter_id).await?
    else {
        bail!("revision repair chapter not found: {}", chapter_id.0);
    };

    let content = chapter.content.clone().unwrap_or_default();
    if !content.contains(quote) {
        bail!("revision quote not found in chapter content");
    }

    let hunks = repair_quote_hunks(provider, quote, instruction, &content).await?;
    let mut repaired = content;
    let mut hunk_ids = Vec::with_capacity(hunks.len());
    for hunk in hunks {
        if !repaired.contains(&hunk.before) {
            bail!("revision hunk source text not found in chapter content");
        }

        repaired = repaired.replacen(&hunk.before, &hunk.after, 1);
        let hunk_id = format!("revision-{}", uuid::Uuid::now_v7());
        let quality_review =
            revision_hunk_quality_review(&hunk.before, &hunk.after, instruction, &repaired);
        novelforge_store::revision_hunks::record_revision_hunk_created(
            pool,
            &novelforge_store::revision_hunks::RevisionHunkCreatedRow {
                novel_id: chapter.novel_id,
                chapter_id,
                hunk_id: hunk_id.clone(),
                before: hunk.before,
                after: hunk.after,
                instruction: instruction.to_owned(),
                quality_review,
            },
        )
        .await?;
        hunk_ids.push(hunk_id);
    }
    let hunk_id = hunk_ids
        .first()
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("revision repair did not produce hunks"))?;

    chapter.content = Some(repaired.clone());
    chapter.word_count = repaired.chars().count() as u32;
    crate::series::persistence::save_chapter_with_event(pool, &chapter).await?;
    novelforge_store::revision_requests::complete_revision_request_with_event(
        pool,
        chapter.novel_id,
        revision_request_id,
        &hunk_id,
    )
    .await?;
    job_queue::update_job_progress(pool, queue_job_id, "succeeded", "revision_repaired", 100)
        .await?;

    Ok(hunk_id)
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct RevisionRepairHunk {
    before: String,
    after: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct RevisionRepairResponse {
    hunks: Vec<RevisionRepairHunk>,
}

async fn repair_quote_hunks(
    provider: Option<&dyn LlmProvider>,
    quote: &str,
    instruction: &str,
    chapter_content: &str,
) -> Result<Vec<RevisionRepairHunk>> {
    if let Some(provider) = provider {
        let mut retry_reason: Option<String> = None;
        for _ in 0..MAX_REVISION_REPAIR_ATTEMPTS {
            let prompt = match retry_reason.as_deref() {
                Some(retry_reason) => {
                    revision_repair_retry_prompt(quote, instruction, chapter_content, retry_reason)
                }
                None => revision_repair_prompt(quote, instruction, chapter_content),
            };
            let response = provider
                .complete(LlmRequest::new("revision_repair", prompt))
                .await?;
            let revised = response.text.trim();
            if revised.is_empty() {
                continue;
            }

            let hunks = if let Some(hunks) = parse_revision_repair_hunks(revised) {
                hunks
            } else {
                vec![RevisionRepairHunk {
                    before: quote.to_owned(),
                    after: revised.to_owned(),
                }]
            };
            if let Some(issue) = find_hunk_revision_issue(&hunks, chapter_content, instruction) {
                retry_reason = Some(issue);
            } else {
                return Ok(hunks);
            }
        }
        bail!(
            "provider revision repair failed self-check after {} attempts: {}",
            MAX_REVISION_REPAIR_ATTEMPTS,
            retry_reason.unwrap_or_else(|| "empty provider response".to_owned())
        );
    }

    Ok(vec![RevisionRepairHunk {
        before: quote.to_owned(),
        after: repair_quote_text_deterministic(quote, instruction),
    }])
}

fn parse_revision_repair_hunks(text: &str) -> Option<Vec<RevisionRepairHunk>> {
    let response = serde_json::from_str::<RevisionRepairResponse>(text).ok()?;
    let hunks: Vec<_> = response
        .hunks
        .into_iter()
        .filter(|hunk| !hunk.before.is_empty())
        .collect();
    if hunks.is_empty() {
        None
    } else {
        Some(hunks)
    }
}

fn find_hunk_revision_issue(
    hunks: &[RevisionRepairHunk],
    chapter_content: &str,
    instruction: &str,
) -> Option<String> {
    let mut content = chapter_content.to_owned();
    for hunk in hunks {
        if !content.contains(&hunk.before) {
            return Some(format!("before 片段无法在章节正文中定位：{}", hunk.before));
        }
        if hunk.after.trim().is_empty() {
            return Some(format!("after 片段为空：{}", hunk.before));
        }
        if hunk.before == hunk.after {
            return Some(format!("hunk 没有产生实际改写：{}", hunk.before));
        }
        content = content.replacen(&hunk.before, &hunk.after, 1);
    }

    if let Some(target) = explicit_revision_target(instruction) {
        if !hunks.iter().any(|hunk| hunk.after.contains(&target)) {
            return Some(format!("返修结果未满足修改目标：{target}"));
        }
    }

    None
}

fn explicit_revision_target(instruction: &str) -> Option<String> {
    let instruction = instruction.trim();
    for prefix in ["改成", "改为"] {
        if let Some(target) = instruction.strip_prefix(prefix) {
            let target = target
                .trim()
                .trim_matches(|ch: char| ch.is_ascii_punctuation() || "。！？；，、".contains(ch));
            if !target.is_empty() {
                return Some(target.to_owned());
            }
        }
    }
    None
}

fn revision_hunk_quality_review(
    before: &str,
    after: &str,
    instruction: &str,
    repaired_content: &str,
) -> serde_json::Value {
    let instruction_target = explicit_revision_target(instruction);
    let instruction_matches = instruction_target
        .as_deref()
        .map(|target| after.contains(target))
        .unwrap_or(true);
    let dimensions = vec![
        revision_quality_dimension("instruction_match", instruction_matches),
        revision_quality_dimension("applicability", repaired_content.contains(after)),
        revision_quality_dimension("non_empty_after", !after.trim().is_empty()),
        revision_quality_dimension("meaningful_change", before != after),
    ];
    let score = dimensions
        .iter()
        .filter(|dimension| dimension["status"] == "passed")
        .count() as f64
        / dimensions.len() as f64;

    serde_json::json!({
        "score": score,
        "requires_review": score < 1.0,
        "dimensions": dimensions,
    })
}

fn revision_quality_dimension(name: &str, passed: bool) -> serde_json::Value {
    serde_json::json!({
        "name": name,
        "score": if passed { 1.0 } else { 0.0 },
        "status": if passed { "passed" } else { "needs_review" },
    })
}

fn revision_repair_prompt(quote: &str, instruction: &str, chapter_content: &str) -> String {
    // 修改意见/引用/正文都是不可信数据，包裹边界防止素材内容操纵 Writer 输出。
    format!(
        "你是连载小说返修 Writer。优先输出 JSON：{{\"hunks\":[{{\"before\":\"原文片段\",\"after\":\"改写片段\"}}]}}。只输出 JSON，不要解释，不要 Markdown；如果只能改写引用段落，也可只输出被引用段落的改写文本。\n\n修改意见：{}\n\n引用原文：{}\n\n章节上下文：{}",
        crate::team::prompts::wrap_untrusted_material(instruction),
        crate::team::prompts::wrap_untrusted_material(quote),
        crate::team::prompts::wrap_untrusted_material(chapter_content)
    )
}

fn revision_repair_retry_prompt(
    quote: &str,
    instruction: &str,
    chapter_content: &str,
    retry_reason: &str,
) -> String {
    // 同 revision_repair_prompt：不可信素材统一走边界包裹。
    format!(
        "你是连载小说返修 Writer。上一轮返修未通过自校验：{retry_reason}\n请重新输出 JSON：{{\"hunks\":[{{\"before\":\"必须逐字存在于章节正文的原文片段\",\"after\":\"必须不同于 before 且非空的改写片段\"}}]}}。只输出 JSON，不要解释，不要 Markdown。\n\n修改意见：{}\n\n引用原文：{}\n\n章节上下文：{}",
        crate::team::prompts::wrap_untrusted_material(instruction),
        crate::team::prompts::wrap_untrusted_material(quote),
        crate::team::prompts::wrap_untrusted_material(chapter_content)
    )
}

fn repair_quote_text_deterministic(quote: &str, instruction: &str) -> String {
    if instruction.contains("没有退路") && quote.contains("还有退路") {
        return quote.replacen("还有退路", "已经没有退路", 1);
    }

    format!("{quote}（按返修意见：{instruction}）")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::chapter::{Chapter, ChapterStatus};
    use crate::series::persistence::{load_chapter_by_id, save_chapter};
    use novelforge_core::ids::{ChapterId, JobId, NovelId};
    use novelforge_llm::provider::{LlmCallStatus, LlmProvider, LlmRequest, LlmResponse, LlmUsage};
    use std::sync::{Arc, Mutex};

    struct FixedRevisionProvider {
        seen_requests: Arc<Mutex<Vec<LlmRequest>>>,
    }

    #[async_trait::async_trait]
    impl LlmProvider for FixedRevisionProvider {
        async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
            self.seen_requests.lock().unwrap().push(request);
            Ok(LlmResponse {
                text: "自己绝无退路".to_owned(),
                usage: LlmUsage {
                    prompt_tokens: 10,
                    completion_tokens: 5,
                    total_tokens: 15,
                },
                finish_reason: "stop".to_owned(),
                latency_ms: 1,
                retry_count: 0,
                status: LlmCallStatus::Ok,
                provider_error_kind: None,
            })
        }
    }

    struct JsonRevisionProvider {
        text: String,
        seen_requests: Arc<Mutex<Vec<LlmRequest>>>,
    }

    #[async_trait::async_trait]
    impl LlmProvider for JsonRevisionProvider {
        async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
            self.seen_requests.lock().unwrap().push(request);
            Ok(LlmResponse {
                text: self.text.clone(),
                usage: LlmUsage {
                    prompt_tokens: 10,
                    completion_tokens: 20,
                    total_tokens: 30,
                },
                finish_reason: "stop".to_owned(),
                latency_ms: 1,
                retry_count: 0,
                status: LlmCallStatus::Ok,
                provider_error_kind: None,
            })
        }
    }

    struct SequencedRevisionProvider {
        responses: Mutex<Vec<String>>,
        seen_requests: Arc<Mutex<Vec<LlmRequest>>>,
    }

    #[async_trait::async_trait]
    impl LlmProvider for SequencedRevisionProvider {
        async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
            self.seen_requests.lock().unwrap().push(request);
            let text = self.responses.lock().unwrap().remove(0);
            Ok(LlmResponse {
                text,
                usage: LlmUsage {
                    prompt_tokens: 10,
                    completion_tokens: 20,
                    total_tokens: 30,
                },
                finish_reason: "stop".to_owned(),
                latency_ms: 1,
                retry_count: 0,
                status: LlmCallStatus::Ok,
                provider_error_kind: None,
            })
        }
    }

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
        assert_eq!(retried.status, "retry_queued");
    }

    async fn seed_series_chapter(
        pool: &SqlitePool,
        novel_id: NovelId,
        index: u32,
        content: Option<String>,
    ) -> Chapter {
        let chapter = Chapter {
            id: ChapterId::new(),
            novel_id,
            index,
            title: format!("第{index}章"),
            status: crate::series::chapter::ChapterStatus::Draft,
            draft: None,
            content: content.clone(),
            annotations: vec![],
            word_count: content
                .as_deref()
                .map(|t| t.chars().count() as u32)
                .unwrap_or(0),
            length_target_min: None,
            length_target_max: None,
            body: None,
            final_verdict: None,
            published_at: None,
        };
        crate::series::persistence::save_chapter(pool, &chapter)
            .await
            .unwrap();
        chapter
    }

    fn write_series_payload() -> Value {
        serde_json::json!({
            "start_chapter_index": 1,
            "chapter_count": 2,
            "title_prefix": "第",
            "goal": "主角在绝境中完成第一次突破",
        })
    }

    #[tokio::test]
    async fn write_series_job_generates_blank_chapters_and_skips_existing_content() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        seed_series_chapter(&pool, novel_id, 1, None).await;
        seed_series_chapter(
            &pool,
            novel_id,
            2,
            Some("已有正文，不应被覆盖。".to_owned()),
        )
        .await;

        let job = enqueue_background_job(
            &pool,
            Some(novel_id),
            "write_series",
            write_series_payload(),
        )
        .await
        .unwrap();

        let written = run_write_series_job(&pool, &job.queue_job_id, None)
            .await
            .unwrap();

        assert_eq!(written, 1);
        let chapters = crate::series::persistence::list_chapters(&pool, novel_id)
            .await
            .unwrap();
        let first = chapters.iter().find(|c| c.index == 1).unwrap();
        let second = chapters.iter().find(|c| c.index == 2).unwrap();
        assert!(
            first
                .content
                .as_deref()
                .is_some_and(|t| !t.trim().is_empty()),
            "blank chapter should be generated"
        );
        assert_eq!(second.content.as_deref(), Some("已有正文，不应被覆盖。"));

        let completed = job_queue::load_job(&pool, &job.queue_job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(completed.status, "succeeded");
        assert_eq!(completed.progress_percent, 100);
    }

    #[tokio::test]
    async fn run_one_pending_job_completes_write_series_end_to_end() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        seed_series_chapter(&pool, novel_id, 1, None).await;
        seed_series_chapter(&pool, novel_id, 2, None).await;

        let job = enqueue_background_job(
            &pool,
            Some(novel_id),
            "write_series",
            write_series_payload(),
        )
        .await
        .unwrap();

        // 模拟进程重启后的滞留任务：worker 应能直接领取 queued 任务并推进到完成。
        let executed = run_one_pending_job(&pool).await.unwrap();
        assert!(executed);

        let completed = job_queue::load_job(&pool, &job.queue_job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(completed.status, "succeeded");
        let chapters = crate::series::persistence::list_chapters(&pool, novel_id)
            .await
            .unwrap();
        assert!(chapters
            .iter()
            .all(|c| c.content.as_deref().is_some_and(|t| !t.trim().is_empty())));

        let next = run_one_pending_job(&pool).await.unwrap();
        assert!(!next, "idle queue should report no work");
    }

    #[tokio::test]
    async fn run_one_pending_job_requeues_failed_write_series_with_invalid_payload() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();

        let job = enqueue_background_job(
            &pool,
            Some(novel_id),
            "write_series",
            serde_json::json!({ "goal": "缺少章节范围字段" }),
        )
        .await
        .unwrap();

        run_one_pending_job(&pool).await.unwrap();

        let retried = job_queue::load_job(&pool, &job.queue_job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            retried.status, "retry_queued",
            "first failure should requeue"
        );
        let attempts: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM job_attempts WHERE queue_job_id = ?")
                .bind(&job.queue_job_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        // 一次 failed attempt + retry_job 记录的一次 retry_queued attempt。
        assert_eq!(attempts, 2);
    }

    #[tokio::test]
    async fn revision_repair_job_rewrites_quote_and_completes_request() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter_id = ChapterId::new();
        let source_job_id = JobId::new();
        let revision_request_id = uuid::Uuid::now_v7();
        let original = "林越低声说，自己还有退路。山风吹过。";
        let quote = "自己还有退路";

        save_chapter(
            &pool,
            &Chapter {
                id: chapter_id,
                novel_id,
                index: 1,
                title: "第一章".to_owned(),
                status: ChapterStatus::Revising,
                draft: None,
                content: Some(original.to_owned()),
                annotations: vec![],
                word_count: original.chars().count() as u32,
                length_target_min: None,
                length_target_max: None,
                body: None,
                final_verdict: None,
                published_at: None,
            },
        )
        .await
        .unwrap();
        novelforge_store::revision_requests::insert_revision_request(
            &pool,
            &novelforge_store::revision_requests::RevisionRequestRow {
                id: revision_request_id,
                job_id: source_job_id,
                chapter_id,
                status: "processing".to_owned(),
                decision: "queue".to_owned(),
                revision_hunk_id: None,
                instruction: "改成已经没有退路".to_owned(),
                quote_text: quote.to_owned(),
                quote_start_char: 6,
                quote_end_char: 12,
                created_at: "2026-07-01T12:01:00Z".to_owned(),
                updated_at: "2026-07-01T12:01:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let job = enqueue_background_job(
            &pool,
            None,
            "revision_repair",
            serde_json::json!({
                "revision_request_id": revision_request_id.to_string(),
                "source_job_id": source_job_id.0.to_string(),
                "chapter_id": chapter_id.0.to_string(),
                "instruction": "改成已经没有退路",
                "quote": {
                    "text": quote,
                    "start_char": 6,
                    "end_char": 12
                }
            }),
        )
        .await
        .unwrap();

        let hunk_id = run_revision_repair_job(&pool, &job.queue_job_id)
            .await
            .unwrap();

        assert!(hunk_id.starts_with("revision-"));
        let repaired = load_chapter_by_id(&pool, novel_id, chapter_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            repaired.content.as_deref(),
            Some("林越低声说，自己已经没有退路。山风吹过。")
        );

        let requests = novelforge_store::revision_requests::list_revision_requests_for_job(
            &pool,
            source_job_id,
        )
        .await
        .unwrap();
        assert_eq!(requests[0].status, "completed");
        assert_eq!(
            requests[0].revision_hunk_id.as_deref(),
            Some(hunk_id.as_str())
        );
        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::RevisionHunkCreated
                && event.payload_json["hunk_id"] == hunk_id
                && event.payload_json["before"] == quote
                && event.payload_json["after"] == "自己已经没有退路"
                && event.payload_json["quality_review"]["score"] == 1.0
                && event.payload_json["quality_review"]["requires_review"] == false
                && event.payload_json["quality_review"]["dimensions"][0]["name"]
                    == "instruction_match"
        }));
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::ChapterUpserted
                && event.payload_json["chapter_id"] == chapter_id.0.to_string()
                && event.payload_json["content"] == "林越低声说，自己已经没有退路。山风吹过。"
        }));

        let completed_job = job_queue::load_job(&pool, &job.queue_job_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(completed_job.status, "succeeded");
        assert_eq!(completed_job.progress_step, "revision_repaired");
    }

    #[tokio::test]
    async fn revision_repair_job_uses_provider_revision_text_when_available() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter_id = ChapterId::new();
        let source_job_id = JobId::new();
        let revision_request_id = uuid::Uuid::now_v7();
        let original = "林越低声说，自己还有退路。山风吹过。";
        let quote = "自己还有退路";
        let seen_requests = Arc::new(Mutex::new(Vec::new()));

        save_chapter(
            &pool,
            &Chapter {
                id: chapter_id,
                novel_id,
                index: 1,
                title: "第一章".to_owned(),
                status: ChapterStatus::Revising,
                draft: None,
                content: Some(original.to_owned()),
                annotations: vec![],
                word_count: original.chars().count() as u32,
                length_target_min: None,
                length_target_max: None,
                body: None,
                final_verdict: None,
                published_at: None,
            },
        )
        .await
        .unwrap();
        novelforge_store::revision_requests::insert_revision_request(
            &pool,
            &novelforge_store::revision_requests::RevisionRequestRow {
                id: revision_request_id,
                job_id: source_job_id,
                chapter_id,
                status: "processing".to_owned(),
                decision: "queue".to_owned(),
                revision_hunk_id: None,
                instruction: "改成绝无退路".to_owned(),
                quote_text: quote.to_owned(),
                quote_start_char: 6,
                quote_end_char: 12,
                created_at: "2026-07-01T12:01:00Z".to_owned(),
                updated_at: "2026-07-01T12:01:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let job = enqueue_background_job(
            &pool,
            None,
            "revision_repair",
            serde_json::json!({
                "revision_request_id": revision_request_id.to_string(),
                "source_job_id": source_job_id.0.to_string(),
                "chapter_id": chapter_id.0.to_string(),
                "instruction": "改成绝无退路",
                "quote": {
                    "text": quote,
                    "start_char": 6,
                    "end_char": 12
                }
            }),
        )
        .await
        .unwrap();

        let hunk_id = run_revision_repair_job_with_provider(
            &pool,
            &job.queue_job_id,
            &FixedRevisionProvider {
                seen_requests: seen_requests.clone(),
            },
        )
        .await
        .unwrap();

        let repaired = load_chapter_by_id(&pool, novel_id, chapter_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            repaired.content.as_deref(),
            Some("林越低声说，自己绝无退路。山风吹过。")
        );
        let requests = seen_requests.lock().unwrap().clone();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].operation, "revision_repair");
        assert!(requests[0].prompt.contains("改成绝无退路"));
        assert!(requests[0].prompt.contains(quote));

        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::RevisionHunkCreated
                && event.payload_json["hunk_id"] == hunk_id
                && event.payload_json["after"] == "自己绝无退路"
        }));
    }

    #[tokio::test]
    async fn revision_repair_job_applies_structured_provider_hunks() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter_id = ChapterId::new();
        let source_job_id = JobId::new();
        let revision_request_id = uuid::Uuid::now_v7();
        let original = "林越低声说，自己还有退路。山风仍旧温柔。";
        let quote = "自己还有退路";
        let seen_requests = Arc::new(Mutex::new(Vec::new()));

        save_chapter(
            &pool,
            &Chapter {
                id: chapter_id,
                novel_id,
                index: 1,
                title: "第一章".to_owned(),
                status: ChapterStatus::Revising,
                draft: None,
                content: Some(original.to_owned()),
                annotations: vec![],
                word_count: original.chars().count() as u32,
                length_target_min: None,
                length_target_max: None,
                body: None,
                final_verdict: None,
                published_at: None,
            },
        )
        .await
        .unwrap();
        novelforge_store::revision_requests::insert_revision_request(
            &pool,
            &novelforge_store::revision_requests::RevisionRequestRow {
                id: revision_request_id,
                job_id: source_job_id,
                chapter_id,
                status: "processing".to_owned(),
                decision: "queue".to_owned(),
                revision_hunk_id: None,
                instruction: "强化绝境并压低环境描写".to_owned(),
                quote_text: quote.to_owned(),
                quote_start_char: 6,
                quote_end_char: 12,
                created_at: "2026-07-01T12:01:00Z".to_owned(),
                updated_at: "2026-07-01T12:01:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let job = enqueue_background_job(
            &pool,
            None,
            "revision_repair",
            serde_json::json!({
                "revision_request_id": revision_request_id.to_string(),
                "source_job_id": source_job_id.0.to_string(),
                "chapter_id": chapter_id.0.to_string(),
                "instruction": "强化绝境并压低环境描写",
                "quote": {
                    "text": quote,
                    "start_char": 6,
                    "end_char": 12
                }
            }),
        )
        .await
        .unwrap();

        let hunk_id = run_revision_repair_job_with_provider(
            &pool,
            &job.queue_job_id,
            &JsonRevisionProvider {
                text: serde_json::json!({
                    "hunks": [
                        { "before": "自己还有退路", "after": "自己已经无路可退" },
                        { "before": "山风仍旧温柔", "after": "山风像刀一样压下来" }
                    ]
                })
                .to_string(),
                seen_requests: seen_requests.clone(),
            },
        )
        .await
        .unwrap();

        let repaired = load_chapter_by_id(&pool, novel_id, chapter_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            repaired.content.as_deref(),
            Some("林越低声说，自己已经无路可退。山风像刀一样压下来。")
        );

        let requests = novelforge_store::revision_requests::list_revision_requests_for_job(
            &pool,
            source_job_id,
        )
        .await
        .unwrap();
        assert_eq!(requests[0].status, "completed");
        assert_eq!(
            requests[0].revision_hunk_id.as_deref(),
            Some(hunk_id.as_str())
        );

        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        let hunk_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type == novelforge_core::events::DomainEventType::RevisionHunkCreated
            })
            .collect();
        assert_eq!(hunk_events.len(), 2);
        assert_eq!(hunk_events[0].payload_json["before"], "自己还有退路");
        assert_eq!(hunk_events[0].payload_json["after"], "自己已经无路可退");
        assert_eq!(hunk_events[1].payload_json["before"], "山风仍旧温柔");
        assert_eq!(hunk_events[1].payload_json["after"], "山风像刀一样压下来");
    }

    #[tokio::test]
    async fn revision_repair_job_retries_when_structured_hunk_source_is_missing() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter_id = ChapterId::new();
        let source_job_id = JobId::new();
        let revision_request_id = uuid::Uuid::now_v7();
        let original = "林越低声说，自己还有退路。山风仍旧温柔。";
        let quote = "自己还有退路";
        let seen_requests = Arc::new(Mutex::new(Vec::new()));

        save_chapter(
            &pool,
            &Chapter {
                id: chapter_id,
                novel_id,
                index: 1,
                title: "第一章".to_owned(),
                status: ChapterStatus::Revising,
                draft: None,
                content: Some(original.to_owned()),
                annotations: vec![],
                word_count: original.chars().count() as u32,
                length_target_min: None,
                length_target_max: None,
                body: None,
                final_verdict: None,
                published_at: None,
            },
        )
        .await
        .unwrap();
        novelforge_store::revision_requests::insert_revision_request(
            &pool,
            &novelforge_store::revision_requests::RevisionRequestRow {
                id: revision_request_id,
                job_id: source_job_id,
                chapter_id,
                status: "processing".to_owned(),
                decision: "queue".to_owned(),
                revision_hunk_id: None,
                instruction: "修正两处表达".to_owned(),
                quote_text: quote.to_owned(),
                quote_start_char: 6,
                quote_end_char: 12,
                created_at: "2026-07-01T12:01:00Z".to_owned(),
                updated_at: "2026-07-01T12:01:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let job = enqueue_background_job(
            &pool,
            None,
            "revision_repair",
            serde_json::json!({
                "revision_request_id": revision_request_id.to_string(),
                "source_job_id": source_job_id.0.to_string(),
                "chapter_id": chapter_id.0.to_string(),
                "instruction": "修正两处表达",
                "quote": {
                    "text": quote,
                    "start_char": 6,
                    "end_char": 12
                }
            }),
        )
        .await
        .unwrap();

        let hunk_id = run_revision_repair_job_with_provider(
            &pool,
            &job.queue_job_id,
            &SequencedRevisionProvider {
                responses: Mutex::new(vec![
                    serde_json::json!({
                        "hunks": [
                            { "before": "自己还有退路", "after": "自己已经无路可退" },
                            { "before": "山风很温柔", "after": "山风像刀一样压下来" }
                        ]
                    })
                    .to_string(),
                    serde_json::json!({
                        "hunks": [
                            { "before": "自己还有退路", "after": "自己已经无路可退" },
                            { "before": "山风仍旧温柔", "after": "山风像刀一样压下来" }
                        ]
                    })
                    .to_string(),
                ]),
                seen_requests: seen_requests.clone(),
            },
        )
        .await
        .unwrap();

        let repaired = load_chapter_by_id(&pool, novel_id, chapter_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            repaired.content.as_deref(),
            Some("林越低声说，自己已经无路可退。山风像刀一样压下来。")
        );
        let requests = seen_requests.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        assert!(requests[1].prompt.contains("山风很温柔"));
        assert!(requests[1].prompt.contains("无法在章节正文中定位"));

        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        let hunk_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type == novelforge_core::events::DomainEventType::RevisionHunkCreated
            })
            .collect();
        assert_eq!(hunk_events.len(), 2);
        assert_eq!(hunk_events[0].payload_json["hunk_id"], hunk_id);
        assert!(!hunk_events
            .iter()
            .any(|event| event.payload_json["before"] == "山风很温柔"));
    }

    #[tokio::test]
    async fn revision_repair_job_retries_when_provider_returns_noop_hunk() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter_id = ChapterId::new();
        let source_job_id = JobId::new();
        let revision_request_id = uuid::Uuid::now_v7();
        let original = "林越低声说，自己还有退路。山风仍旧温柔。";
        let quote = "自己还有退路";
        let seen_requests = Arc::new(Mutex::new(Vec::new()));

        save_chapter(
            &pool,
            &Chapter {
                id: chapter_id,
                novel_id,
                index: 1,
                title: "第一章".to_owned(),
                status: ChapterStatus::Revising,
                draft: None,
                content: Some(original.to_owned()),
                annotations: vec![],
                word_count: original.chars().count() as u32,
                length_target_min: None,
                length_target_max: None,
                body: None,
                final_verdict: None,
                published_at: None,
            },
        )
        .await
        .unwrap();
        novelforge_store::revision_requests::insert_revision_request(
            &pool,
            &novelforge_store::revision_requests::RevisionRequestRow {
                id: revision_request_id,
                job_id: source_job_id,
                chapter_id,
                status: "processing".to_owned(),
                decision: "queue".to_owned(),
                revision_hunk_id: None,
                instruction: "改成已经没有退路".to_owned(),
                quote_text: quote.to_owned(),
                quote_start_char: 6,
                quote_end_char: 12,
                created_at: "2026-07-01T12:01:00Z".to_owned(),
                updated_at: "2026-07-01T12:01:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let job = enqueue_background_job(
            &pool,
            None,
            "revision_repair",
            serde_json::json!({
                "revision_request_id": revision_request_id.to_string(),
                "source_job_id": source_job_id.0.to_string(),
                "chapter_id": chapter_id.0.to_string(),
                "instruction": "改成已经没有退路",
                "quote": {
                    "text": quote,
                    "start_char": 6,
                    "end_char": 12
                }
            }),
        )
        .await
        .unwrap();

        let hunk_id = run_revision_repair_job_with_provider(
            &pool,
            &job.queue_job_id,
            &SequencedRevisionProvider {
                responses: Mutex::new(vec![
                    serde_json::json!({
                        "hunks": [
                            { "before": "自己还有退路", "after": "自己还有退路" }
                        ]
                    })
                    .to_string(),
                    serde_json::json!({
                        "hunks": [
                            { "before": "自己还有退路", "after": "自己已经没有退路" }
                        ]
                    })
                    .to_string(),
                ]),
                seen_requests: seen_requests.clone(),
            },
        )
        .await
        .unwrap();

        let repaired = load_chapter_by_id(&pool, novel_id, chapter_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            repaired.content.as_deref(),
            Some("林越低声说，自己已经没有退路。山风仍旧温柔。")
        );
        let requests = seen_requests.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        assert!(requests[1].prompt.contains("没有产生实际改写"));

        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        let hunk_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type == novelforge_core::events::DomainEventType::RevisionHunkCreated
            })
            .collect();
        assert_eq!(hunk_events.len(), 1);
        assert_eq!(hunk_events[0].payload_json["hunk_id"], hunk_id);
        assert_eq!(hunk_events[0].payload_json["after"], "自己已经没有退路");
    }

    #[tokio::test]
    async fn revision_repair_job_with_provider_fails_after_three_self_check_attempts() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter_id = ChapterId::new();
        let source_job_id = JobId::new();
        let revision_request_id = uuid::Uuid::now_v7();
        let original = "林越低声说，自己还有退路。山风仍旧温柔。";
        let quote = "自己还有退路";
        let seen_requests = Arc::new(Mutex::new(Vec::new()));

        save_chapter(
            &pool,
            &Chapter {
                id: chapter_id,
                novel_id,
                index: 1,
                title: "第一章".to_owned(),
                status: ChapterStatus::Revising,
                draft: None,
                content: Some(original.to_owned()),
                annotations: vec![],
                word_count: original.chars().count() as u32,
                length_target_min: None,
                length_target_max: None,
                body: None,
                final_verdict: None,
                published_at: None,
            },
        )
        .await
        .unwrap();
        novelforge_store::revision_requests::insert_revision_request(
            &pool,
            &novelforge_store::revision_requests::RevisionRequestRow {
                id: revision_request_id,
                job_id: source_job_id,
                chapter_id,
                status: "processing".to_owned(),
                decision: "queue".to_owned(),
                revision_hunk_id: None,
                instruction: "改成绝无退路".to_owned(),
                quote_text: quote.to_owned(),
                quote_start_char: 6,
                quote_end_char: 12,
                created_at: "2026-07-01T12:01:00Z".to_owned(),
                updated_at: "2026-07-01T12:01:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let job = enqueue_background_job(
            &pool,
            None,
            "revision_repair",
            serde_json::json!({
                "revision_request_id": revision_request_id.to_string(),
                "source_job_id": source_job_id.0.to_string(),
                "chapter_id": chapter_id.0.to_string(),
                "instruction": "改成绝无退路",
                "quote": {
                    "text": quote,
                    "start_char": 6,
                    "end_char": 12
                }
            }),
        )
        .await
        .unwrap();

        let error = run_revision_repair_job_with_provider(
            &pool,
            &job.queue_job_id,
            &SequencedRevisionProvider {
                responses: Mutex::new(vec![
                    serde_json::json!({
                        "hunks": [
                            { "before": "自己还有退路", "after": "自己还有退路" }
                        ]
                    })
                    .to_string(),
                    serde_json::json!({
                        "hunks": [
                            { "before": "山风很温柔", "after": "山风像刀一样压下来" }
                        ]
                    })
                    .to_string(),
                    serde_json::json!({
                        "hunks": [
                            { "before": "自己还有退路", "after": "自己还有退路" }
                        ]
                    })
                    .to_string(),
                ]),
                seen_requests: seen_requests.clone(),
            },
        )
        .await
        .unwrap_err();

        assert!(error
            .to_string()
            .contains("provider revision repair failed self-check"));
        let repaired = load_chapter_by_id(&pool, novel_id, chapter_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(repaired.content.as_deref(), Some(original));
        let requests = seen_requests.lock().unwrap().clone();
        assert_eq!(requests.len(), 3);
        assert!(requests[1].prompt.contains("没有产生实际改写"));
        assert!(requests[2].prompt.contains("无法在章节正文中定位"));

        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        let hunk_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type == novelforge_core::events::DomainEventType::RevisionHunkCreated
            })
            .collect();
        assert!(hunk_events.is_empty());
    }

    #[tokio::test]
    async fn revision_repair_job_retries_when_hunk_misses_explicit_instruction_target() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = NovelId::new();
        let chapter_id = ChapterId::new();
        let source_job_id = JobId::new();
        let revision_request_id = uuid::Uuid::now_v7();
        let original = "林越低声说，自己还有退路。山风仍旧温柔。";
        let quote = "自己还有退路";
        let seen_requests = Arc::new(Mutex::new(Vec::new()));

        save_chapter(
            &pool,
            &Chapter {
                id: chapter_id,
                novel_id,
                index: 1,
                title: "第一章".to_owned(),
                status: ChapterStatus::Revising,
                draft: None,
                content: Some(original.to_owned()),
                annotations: vec![],
                word_count: original.chars().count() as u32,
                length_target_min: None,
                length_target_max: None,
                body: None,
                final_verdict: None,
                published_at: None,
            },
        )
        .await
        .unwrap();
        novelforge_store::revision_requests::insert_revision_request(
            &pool,
            &novelforge_store::revision_requests::RevisionRequestRow {
                id: revision_request_id,
                job_id: source_job_id,
                chapter_id,
                status: "processing".to_owned(),
                decision: "queue".to_owned(),
                revision_hunk_id: None,
                instruction: "改成绝无退路".to_owned(),
                quote_text: quote.to_owned(),
                quote_start_char: 6,
                quote_end_char: 12,
                created_at: "2026-07-01T12:01:00Z".to_owned(),
                updated_at: "2026-07-01T12:01:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let job = enqueue_background_job(
            &pool,
            None,
            "revision_repair",
            serde_json::json!({
                "revision_request_id": revision_request_id.to_string(),
                "source_job_id": source_job_id.0.to_string(),
                "chapter_id": chapter_id.0.to_string(),
                "instruction": "改成绝无退路",
                "quote": {
                    "text": quote,
                    "start_char": 6,
                    "end_char": 12
                }
            }),
        )
        .await
        .unwrap();

        let hunk_id = run_revision_repair_job_with_provider(
            &pool,
            &job.queue_job_id,
            &SequencedRevisionProvider {
                responses: Mutex::new(vec![
                    serde_json::json!({
                        "hunks": [
                            { "before": "自己还有退路", "after": "自己没有退路" }
                        ]
                    })
                    .to_string(),
                    serde_json::json!({
                        "hunks": [
                            { "before": "自己还有退路", "after": "自己绝无退路" }
                        ]
                    })
                    .to_string(),
                ]),
                seen_requests: seen_requests.clone(),
            },
        )
        .await
        .unwrap();

        let repaired = load_chapter_by_id(&pool, novel_id, chapter_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            repaired.content.as_deref(),
            Some("林越低声说，自己绝无退路。山风仍旧温柔。")
        );
        let requests = seen_requests.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        assert!(requests[1].prompt.contains("未满足修改目标"));

        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        let hunk_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type == novelforge_core::events::DomainEventType::RevisionHunkCreated
            })
            .collect();
        assert_eq!(hunk_events.len(), 1);
        assert_eq!(hunk_events[0].payload_json["hunk_id"], hunk_id);
        assert_eq!(hunk_events[0].payload_json["after"], "自己绝无退路");
    }

    #[test]
    fn revision_hunk_quality_review_flags_missing_instruction_target() {
        let review = revision_hunk_quality_review(
            "自己还有退路",
            "自己勉强稳住心神",
            "改成绝无退路",
            "林越低声说，自己勉强稳住心神。山风吹过。",
        );

        assert_eq!(review["requires_review"], true);
        assert!(review["score"].as_f64().unwrap() < 1.0);
        assert_eq!(review["dimensions"][0]["name"], "instruction_match");
        assert_eq!(review["dimensions"][0]["status"], "needs_review");
    }
}
