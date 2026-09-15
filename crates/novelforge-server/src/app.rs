use axum::{
    extract::{ConnectInfo, Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::Response,
    routing::{get, get_service, patch, post, put, MethodRouter},
    Router,
};
use novelforge_core::ids::JobId;
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};
use tokio::sync::broadcast;
use tokio::task::AbortHandle;
use tower::limit::ConcurrencyLimitLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

use crate::{routes, ws};

/// 全局停机标志：信号处理与 panic hook 置位，后台循环据此退出。
pub(crate) static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);

const DEFAULT_DATABASE_URL: &str = "sqlite:.novelforge/novelforge.sqlite";
const DEFAULT_BIND_ADDR: &str = "127.0.0.1:3000";
const DEFAULT_ENV: &str = "development";
const DEFAULT_SESSION_TOKEN: &str = "local-dev-token";
const DEFAULT_DB_MAX_CONNECTIONS: u32 = 6;
const DEFAULT_MAX_CONCURRENT_REQUESTS: usize = 50;
const DEFAULT_INTERRUPTED_JOB_THRESHOLD_SECS: i128 = 5 * 60;
const JOB_WATCHDOG_INTERVAL_SECS: u64 = 60;
const WAL_CHECKPOINT_INTERVAL_SECS: u64 = 300;
const JOB_WORKER_POLL_INTERVAL_SECS: u64 = 1;

/// write_series 长流程任务的看门狗中断阈值 = 任务自身 deadline + 普通阈值缓冲。
///
/// run_write_series_job 只在每章完成后刷新 updated_at，单章 LLM 生成可能
/// 远超普通阈值；若按普通阈值中断，会与仍在执行的原始任务形成双执行。
fn write_series_interrupted_threshold_nanos() -> i128 {
    (novelforge_engine::job_runner::WRITE_SERIES_JOB_DEADLINE.as_secs() as i128
        + DEFAULT_INTERRUPTED_JOB_THRESHOLD_SECS)
        * 1_000_000_000
}

/// 执行一轮滞留 running 任务扫描：write_series 与其余 worker 类型按各自
/// 阈值分别处理。两次扫描按 job_kind 互斥，不会重复处理同一任务。
async fn sweep_interrupted_jobs(
    pool: &SqlitePool,
    default_threshold_nanos: i128,
) -> anyhow::Result<()> {
    novelforge_store::job_queue::mark_interrupted_running_jobs_for_kinds(
        pool,
        &["write_series"],
        write_series_interrupted_threshold_nanos(),
    )
    .await?;
    // 其余 worker 类型（当前为 revision_repair）维持普通阈值。
    let other_kinds: Vec<&str> = novelforge_engine::job_runner::WORKER_JOB_KINDS
        .iter()
        .copied()
        .filter(|kind| *kind != "write_series")
        .collect();
    novelforge_store::job_queue::mark_interrupted_running_jobs_for_kinds(
        pool,
        &other_kinds,
        default_threshold_nanos,
    )
    .await?;
    Ok(())
}

/// `.env` 查找的向上层级上限：起始目录本身 + 向上最多 2 级（SEC-07）。
///
/// 避免从深层目录运行时沿祖先链加载到仓库上层或其他项目的无关 `.env`。
const DOTENV_MAX_ANCESTOR_LEVELS: usize = 3;

/// 收集 `.env` 候选路径：exe 目录与 cwd 各自向上最多 [`DOTENV_MAX_ANCESTOR_LEVELS`] 层。
fn dotenv_candidate_paths(exe_dir: Option<&Path>, cwd: Option<&Path>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for start in [exe_dir, cwd].into_iter().flatten() {
        candidates.extend(
            start
                .ancestors()
                .take(DOTENV_MAX_ANCESTOR_LEVELS)
                .map(|path| path.join(".env")),
        );
    }
    candidates
}

/// 返回候选列表中第一个真实存在的 `.env` 路径。
fn first_existing_dotenv(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates
        .iter()
        .find(|path| path.is_file())
        .map(|path| path.to_path_buf())
}

/// 加载 `.env`，不覆盖进程环境中已经提供的值。
///
/// 开发命令通常从仓库根目录运行。发布包可能从其他目录启动，因此也要
/// 沿可执行文件的父目录查找发布包级别的 `.env` 文件；向上查找最多
/// [`DOTENV_MAX_ANCESTOR_LEVELS`] 层，避免加载到深层祖先目录之外的无关 `.env`。
pub fn load_dotenv() {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|executable| executable.parent().map(Path::to_path_buf));
    let current_dir = std::env::current_dir().ok();
    let candidates = dotenv_candidate_paths(exe_dir.as_deref(), current_dir.as_deref());

    let Some(path) = first_existing_dotenv(&candidates) else {
        return;
    };
    if let Err(error) = dotenvy::from_path(&path) {
        tracing::warn!(path = %path.display(), error = %error, "failed to load .env");
    } else {
        tracing::debug!(path = %path.display(), "loaded .env");
    }
}

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub session_token: String,
    pub ws_tickets: Arc<Mutex<HashMap<String, JobWsTicket>>>,
    pub intervention_events: broadcast::Sender<ws::V2WsFrame>,
    pub active_jobs: Arc<Mutex<HashMap<JobId, AbortHandle>>>,
}

#[derive(Clone, Debug)]
pub struct JobWsTicket {
    pub job_id: JobId,
    pub expires_at: Instant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerEnvironment {
    Development,
    Production,
}

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub database_url: String,
    pub session_token: String,
    pub bind_addr: SocketAddr,
    pub environment: ServerEnvironment,
    pub db_max_connections: u32,
    pub interrupted_job_threshold_nanos: i128,
}

impl ServerConfig {
    pub fn from_env() -> anyhow::Result<Self> {
        let database_url = std::env::var("NOVELFORGE_DATABASE_URL")
            .unwrap_or_else(|_| DEFAULT_DATABASE_URL.to_owned());
        let session_token = std::env::var("NOVELFORGE_SESSION_TOKEN")
            .unwrap_or_else(|_| DEFAULT_SESSION_TOKEN.to_owned());
        let bind_addr =
            std::env::var("NOVELFORGE_BIND_ADDR").unwrap_or_else(|_| DEFAULT_BIND_ADDR.to_owned());
        let environment =
            std::env::var("NOVELFORGE_ENV").unwrap_or_else(|_| DEFAULT_ENV.to_owned());
        let db_max_connections = std::env::var("NOVELFORGE_DB_MAX_CONNECTIONS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_DB_MAX_CONNECTIONS);
        let interrupted_job_threshold_secs =
            std::env::var("NOVELFORGE_INTERRUPTED_JOB_THRESHOLD_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(DEFAULT_INTERRUPTED_JOB_THRESHOLD_SECS);

        Self::from_values(
            &database_url,
            &session_token,
            &bind_addr,
            &environment,
            db_max_connections,
            interrupted_job_threshold_secs,
        )
    }

    pub fn from_values(
        database_url: &str,
        session_token: &str,
        bind_addr: &str,
        environment: &str,
        db_max_connections: u32,
        interrupted_job_threshold_secs: i128,
    ) -> anyhow::Result<Self> {
        let database_url = database_url.trim();
        if database_url.is_empty() {
            anyhow::bail!("database URL must not be blank");
        }

        let session_token = session_token.trim();
        if session_token.is_empty() {
            anyhow::bail!("session token must not be blank");
        }

        let bind_addr = bind_addr.parse::<SocketAddr>()?;
        let environment = ServerEnvironment::parse(environment)?;

        if environment == ServerEnvironment::Production && session_token == DEFAULT_SESSION_TOKEN {
            anyhow::bail!("production session token must be changed");
        }

        Ok(Self {
            database_url: database_url.to_owned(),
            session_token: session_token.to_owned(),
            bind_addr,
            environment,
            db_max_connections,
            interrupted_job_threshold_nanos: interrupted_job_threshold_secs * 1_000_000_000,
        })
    }
}

impl ServerEnvironment {
    fn parse(value: &str) -> anyhow::Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "development" => Ok(Self::Development),
            "production" => Ok(Self::Production),
            other => anyhow::bail!("unsupported NOVELFORGE_ENV: {other}"),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Production => "production",
        }
    }
}

pub async fn app_with_config(config: &ServerConfig) -> anyhow::Result<Router> {
    let pool = novelforge_store::db::connect_with_max_connections(
        &config.database_url,
        config.db_max_connections,
    )
    .await?;
    sweep_interrupted_jobs(&pool, config.interrupted_job_threshold_nanos).await?;

    // Background: periodic job watchdog
    let watchdog_pool = pool.clone();
    let watchdog_threshold = config.interrupted_job_threshold_nanos;
    tokio::spawn(async move {
        let mut interval =
            tokio::time::interval(std::time::Duration::from_secs(JOB_WATCHDOG_INTERVAL_SECS));
        loop {
            interval.tick().await;
            if SHUTDOWN_REQUESTED.load(Ordering::SeqCst) {
                return;
            }
            if let Err(err) = sweep_interrupted_jobs(&watchdog_pool, watchdog_threshold).await {
                tracing::warn!(error = %err, "job watchdog sweep failed");
            }
        }
    });

    // Background: periodic WAL checkpoint
    let wal_pool = pool.clone();
    tokio::spawn(async move {
        let mut interval =
            tokio::time::interval(std::time::Duration::from_secs(WAL_CHECKPOINT_INTERVAL_SECS));
        loop {
            interval.tick().await;
            if SHUTDOWN_REQUESTED.load(Ordering::SeqCst) {
                return;
            }
            if let Err(err) = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
                .execute(&wal_pool)
                .await
            {
                tracing::warn!(error = %err, "WAL checkpoint failed");
            }
        }
    });

    // Background: job queue worker. 领取 queued/retry_queued 任务并执行；
    // 进程重启后滞留的 running 任务由 mark_interrupted_running_jobs 标记并自动重新入队。
    let worker_pool = pool.clone();
    tokio::spawn(async move {
        let idle = std::time::Duration::from_secs(JOB_WORKER_POLL_INTERVAL_SECS);
        loop {
            if SHUTDOWN_REQUESTED.load(Ordering::SeqCst) {
                tracing::info!("job worker stopped by shutdown");
                return;
            }
            match novelforge_engine::job_runner::run_one_pending_job(&worker_pool).await {
                Ok(true) => continue,
                Ok(false) => tokio::time::sleep(idle).await,
                Err(error) => {
                    tracing::warn!(error = %error, "job worker iteration failed");
                    tokio::time::sleep(idle).await;
                }
            }
        }
    });

    Ok(app_with_pool_token_and_static(
        pool,
        config.session_token.clone(),
        static_assets_dir(),
    ))
}

#[cfg(test)]
pub fn app_with_pool(pool: SqlitePool) -> Router {
    app_with_pool_token_and_static(pool, DEFAULT_SESSION_TOKEN.to_owned(), None)
}

#[cfg(test)]
fn app_with_pool_and_static(pool: SqlitePool, static_dir: PathBuf) -> Router {
    app_with_pool_token_and_static(pool, DEFAULT_SESSION_TOKEN.to_owned(), Some(static_dir))
}

#[cfg(test)]
fn app_with_pool_and_token(pool: SqlitePool, session_token: String) -> Router {
    app_with_pool_token_and_static(pool, session_token, None)
}

fn app_with_pool_token_and_static(
    pool: SqlitePool,
    session_token: String,
    static_dir: Option<PathBuf>,
) -> Router {
    let state = AppState {
        pool,
        session_token: session_token.clone(),
        ws_tickets: Arc::new(Mutex::new(HashMap::new())),
        intervention_events: broadcast::channel(128).0,
        active_jobs: Arc::new(Mutex::new(HashMap::new())),
    };
    let protected = Router::new()
        .route(
            "/api/novels",
            get(routes::list_novels).post(routes::create_novel),
        )
        .route(
            "/api/novels/{novel_id}/settings",
            get(routes::get_novel_settings).put(routes::upsert_novel_settings),
        )
        .route(
            "/api/novels/{novel_id}/scenes/{scene_id}/draft",
            get(routes::get_scene_draft).put(routes::save_scene_draft),
        )
        .route(
            "/api/novels/{novel_id}/chapters",
            get(routes::list_chapters).post(routes::create_chapter),
        )
        .route(
            "/api/novels/{novel_id}/chapters/{chapter_id}",
            get(routes::get_chapter)
                .put(routes::update_chapter)
                .patch(routes::update_chapter)
                .delete(routes::delete_chapter),
        )
        .route(
            "/api/novels/{novel_id}/chapters/{chapter_id}/publish",
            post(routes::publish_chapter),
        )
        .route(
            "/api/novels/{novel_id}/chapters/{chapter_id}/snapshots",
            get(routes::list_chapter_snapshots),
        )
        .route(
            "/api/novels/{novel_id}/chapters/{chapter_id}/revision-hunks",
            post(routes::apply_revision_hunk),
        )
        .route(
            "/api/novels/{novel_id}/chapters/{chapter_id}/write",
            post(routes::write_v2_chapter),
        )
        .route(
            "/api/novels/{novel_id}/outline",
            get(routes::get_master_outline).put(routes::upsert_master_outline),
        )
        .route(
            "/api/novels/{novel_id}/outline/snapshots",
            get(routes::list_master_outline_snapshots),
        )
        .route(
            "/api/novels/{novel_id}/outline/snapshots/{snapshot_id}/restore",
            post(routes::restore_master_outline_snapshot),
        )
        .route(
            "/api/novels/{novel_id}/outline/branches",
            get(routes::list_master_outline_branches).post(routes::create_master_outline_branch),
        )
        .route(
            "/api/novels/{novel_id}/outline/branches/{branch_id}/merge",
            post(routes::merge_master_outline_branch),
        )
        .route(
            "/api/novels/{novel_id}/outline/branches/{branch_id}/merge-selected",
            post(routes::merge_master_outline_branch_selected),
        )
        .route(
            "/api/novels/{novel_id}/outline/branches/{branch_id}/abandon",
            post(routes::abandon_master_outline_branch),
        )
        .route(
            "/api/novels/{novel_id}/world-bible",
            get(routes::get_world_bible).put(routes::upsert_world_bible),
        )
        .route(
            "/api/novels/{novel_id}/characters",
            get(routes::list_characters).post(routes::create_character),
        )
        .route(
            "/api/novels/{novel_id}/guided-setup/complete",
            post(routes::complete_guided_setup),
        )
        .route(
            "/api/novels/{novel_id}/guided-setup/draft",
            get(routes::get_guided_setup_draft).put(routes::upsert_guided_setup_draft),
        )
        .route(
            "/api/novels/{novel_id}/guided-setup/defer-cross-validation",
            post(routes::defer_guided_setup_cross_validation),
        )
        .route(
            "/api/novels/{novel_id}/chapters/next-plan",
            post(routes::produce_next_chapter_plan),
        )
        .route(
            "/api/novels/{novel_id}/interventions",
            get(routes::list_interventions),
        )
        .route(
            "/api/novels/{novel_id}/interventions/{intervention_id}/resolve",
            post(routes::resolve_intervention),
        )
        .route(
            "/api/novels/{novel_id}/read-model/current",
            get(routes::novel_read_model),
        )
        .route(
            "/api/novels/{novel_id}/workbench",
            get(routes::novel_workbench_snapshot),
        )
        .route(
            "/api/novels/{novel_id}/review/current",
            get(routes::novel_review),
        )
        .route(
            "/api/novels/{novel_id}/quality-report/current",
            get(routes::novel_quality_report),
        )
        .route(
            "/api/novels/{novel_id}/quality-report/confirmation",
            post(routes::confirm_novel_quality_report),
        )
        .route("/api/novels/{novel_id}/export", get(routes::export_novel))
        .route("/api/jobs", post(routes::create_queue_job))
        .route("/api/jobs/generate-preview", post(routes::generate_preview))
        .route("/api/jobs/{queue_job_id}", get(routes::get_queue_job))
        .route(
            "/api/jobs/{queue_job_id}/cancel",
            post(routes::cancel_queue_job),
        )
        .route(
            "/api/jobs/{queue_job_id}/retry",
            post(routes::retry_queue_job),
        )
        .route(
            "/api/jobs/{job_id}/revision-requests/next",
            post(routes::create_revision_repair_job),
        )
        .route("/api/jobs/write-chapter", post(routes::write_chapter))
        .route("/api/read-model/current", get(routes::current_read_model))
        .route("/api/review/current", get(routes::current_review))
        .route(
            "/api/quality-report/current",
            get(routes::current_quality_report),
        )
        .route(
            "/api/quality-report/confirmation",
            post(routes::confirm_current_quality_report),
        )
        .route("/api/diagnostics", get(routes::diagnostics))
        .route("/api/diagnostics/export", get(routes::diagnostics_export))
        .route("/api/operations", get(routes::operations))
        .route(
            "/api/recovery/provider-config",
            post(routes::recover_provider_config),
        )
        .route(
            "/api/recovery/draft-conflict",
            post(routes::recover_draft_conflict),
        )
        .route(
            "/api/recovery/backup-restore",
            post(routes::recover_backup_restore),
        )
        .route("/api/settings", get(routes::settings))
        .route(
            "/api/settings/provider",
            put(routes::save_provider_settings),
        )
        .route(
            "/api/settings/provider/health",
            post(routes::provider_health),
        )
        .route(
            "/api/ws/jobs/{job_id}/ticket",
            post(ws::create_job_ws_ticket),
        )
        .route_layer(middleware::from_fn_with_state(
            session_token,
            require_session,
        ))
        .with_state(state.clone());

    // `/api/novel/v2` 与 `/api/v1/novel/v2` 是同一组 v2 兼容路由的两个前缀。
    // 两个前缀仅在 5 条端点上重复注册（V2_SHARED_ROUTES），其余端点各自独有：
    // 按前缀归属拆成三张表后循环注册，消除手工维护的两份重复清单。最终路由
    // 表与逐条注册完全等价；新增 v2 兼容端点时按其前缀归属加入对应表，两个
    // 前缀都提供时加入共享表。
    let v2_shared_routes: &[(&str, MethodRouter<AppState>)] = &[
        ("/writing-flow", patch(routes::legacy_writing_flow)),
        ("/agent-flow", get(routes::legacy_agent_flow)),
        ("/context-overview", get(routes::legacy_context_overview)),
        ("/context-details", get(routes::legacy_context_details)),
        ("/runtime-activity", get(routes::legacy_runtime_activity)),
    ];
    let v2_novel_only_routes: &[(&str, MethodRouter<AppState>)] = &[
        ("/agent-chat", post(routes::legacy_agent_chat)),
        ("/agent-runs", get(routes::legacy_agent_runs)),
        ("/director/commands", post(routes::legacy_director_command)),
        ("/writing-flow/import", post(routes::legacy_import_material)),
        (
            "/writing-flow/import/confirm",
            post(routes::legacy_confirm_import),
        ),
        (
            "/writing-flow/decision-action-results",
            post(routes::legacy_decision_action),
        ),
        ("/setup", post(routes::legacy_guided_setup)),
        (
            "/chapters/plan-next",
            post(routes::legacy_plan_next_chapter),
        ),
        ("/workbench", get(routes::legacy_workbench_snapshot)),
        (
            "/chapters",
            get(routes::legacy_list_chapters).post(routes::legacy_create_chapter),
        ),
        (
            "/chapters/{chapter_id}/annotations",
            get(routes::legacy_chapter_annotations),
        ),
        ("/chapters/{chapter_id}", patch(routes::update_chapter)),
        ("/chapters/write", post(routes::legacy_write_chapter)),
        ("/chapters/write-series", post(routes::legacy_write_series)),
        (
            "/chapters/write-series/jobs",
            post(routes::legacy_submit_series_job),
        ),
        (
            "/chapters/{chapter_id}/revisions/quote",
            post(routes::legacy_quote_revision),
        ),
        ("/revision-hunks", get(routes::legacy_list_revision_hunks)),
        (
            "/revision-hunks/{hunk_id}/decision",
            post(routes::legacy_revision_hunk_decision),
        ),
        (
            "/revision-hunks/decisions",
            post(routes::legacy_revision_hunk_batch),
        ),
        (
            "/revision-hunks/batch-decision",
            post(routes::legacy_revision_hunk_batch),
        ),
        ("/export", post(routes::legacy_export)),
        ("/reset", post(routes::legacy_reset_project)),
        ("/jobs/{job_id}", get(routes::legacy_get_job)),
        ("/jobs/{job_id}/cancel", post(routes::legacy_cancel_job)),
        (
            "/outline",
            get(routes::legacy_get_outline).put(routes::legacy_upsert_outline),
        ),
        (
            "/world-bible",
            get(routes::legacy_get_world_bible).put(routes::legacy_upsert_world_bible),
        ),
        ("/world", get(routes::legacy_get_world_bible)),
        (
            "/characters",
            get(routes::legacy_list_characters).post(routes::legacy_create_character),
        ),
        (
            "/plotlines",
            get(routes::legacy_list_plotlines).post(routes::legacy_create_plotline),
        ),
        ("/interventions", get(routes::legacy_list_interventions)),
        (
            "/interventions/{intervention_id}/resolve",
            post(routes::legacy_resolve_intervention),
        ),
    ];
    let v1_novel_only_routes: &[(&str, MethodRouter<AppState>)] = &[
        ("/workbench", get(routes::novel_workbench_snapshot)),
        ("/characters", get(routes::legacy_list_characters)),
        ("/plotlines", get(routes::legacy_list_plotlines)),
        ("/chapters", get(routes::legacy_list_chapters)),
    ];
    let protected = {
        let mut protected = protected;
        for (path, method_router) in v2_shared_routes.iter().chain(v2_novel_only_routes) {
            protected = protected.route(
                &format!("/api/novel/v2/{{novel_id}}{path}"),
                method_router.clone(),
            );
        }
        for (path, method_router) in v2_shared_routes.iter().chain(v1_novel_only_routes) {
            protected = protected.route(
                &format!("/api/v1/novel/v2/{{novel_id}}{path}"),
                method_router.clone(),
            );
        }
        protected
    };

    let router = Router::new()
        .route("/api/health", get(routes::health))
        .route("/api/ready", get(routes::readiness))
        .route("/api/runtime-config.js", get(routes::runtime_config))
        .route(
            "/api/ws/jobs/{job_id}",
            get(ws::job_ws).with_state(state.clone()),
        )
        .merge(protected)
        .with_state(state)
        .layer(ConcurrencyLimitLayer::new(DEFAULT_MAX_CONCURRENT_REQUESTS))
        .layer(TraceLayer::new_for_http());

    if let Some(static_dir) = static_dir {
        return router
            .route(
                "/",
                get_service(ServeFile::new(static_dir.join("index.html")))
                    .handle_error(|_| async { StatusCode::NOT_FOUND }),
            )
            .route_service(
                "/favicon.svg",
                ServeFile::new(static_dir.join("favicon.svg")),
            )
            .nest_service("/assets", ServeDir::new(static_dir.join("assets")))
            .fallback_service(ServeFile::new(static_dir.join("index.html")));
    }

    router
}

/// 常量时间字节比较：无论内容是否相等，都走完较长一侧的全部字节并累积 XOR 差异，
/// 避免会话令牌逐字节短路比较带来的时序侧信道（SEC-03）。
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = (a.len() ^ b.len()) as u64;
    let max_len = a.len().max(b.len());
    for index in 0..max_len {
        // 长度不足的一侧以 0 补齐继续比较，保证循环次数只与长度有关、与内容无关。
        let a_byte = a.get(index).copied().unwrap_or(0);
        let b_byte = b.get(index).copied().unwrap_or(0);
        diff |= u64::from(a_byte ^ b_byte);
    }
    diff == 0
}

async fn require_session(
    State(expected_token): State<String>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let token_value = request
        .headers()
        .get("x-novelforge-session")
        .and_then(|value| value.to_str().ok());

    let authorized = match token_value {
        Some(value) => constant_time_eq(value.as_bytes(), expected_token.as_bytes()),
        // 缺少会话头时同样执行一次常量时间比较，保持两条路径的耗时形态一致。
        None => constant_time_eq(&[], expected_token.as_bytes()),
    };

    if authorized {
        Ok(next.run(request).await)
    } else {
        let token_len = token_value.map(|v| v.len()).unwrap_or(0);
        let peer = request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| ci.0.to_string())
            .unwrap_or_else(|| "<unknown>".to_owned());
        tracing::warn!(
            peer = %peer,
            token_len = token_len,
            uri = %request.uri(),
            "unauthorized request rejected"
        );
        Err(StatusCode::UNAUTHORIZED)
    }
}

fn static_assets_dir() -> Option<PathBuf> {
    let path = std::env::var("NOVELFORGE_STATIC_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("frontend/dist"));

    path.join("index.html").exists().then_some(path)
}

#[cfg(test)]
#[allow(clippy::await_holding_lock)]
mod tests {
    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
    };
    use serde_json::Value;
    use std::path::PathBuf;
    use std::sync::{Mutex, MutexGuard};
    use tower::ServiceExt;

    static TEAM_PIPELINE_ENV_LOCK: Mutex<()> = Mutex::new(());

    fn with_team_pipeline_env_lock() -> MutexGuard<'static, ()> {
        let guard = TEAM_PIPELINE_ENV_LOCK.lock().unwrap();
        std::env::remove_var(novelforge_engine::team_runtime::TEAM_PIPELINE_FLAG);
        guard
    }

    fn set_team_pipeline_off() {
        std::env::set_var(novelforge_engine::team_runtime::TEAM_PIPELINE_FLAG, "off");
    }

    #[test]
    fn constant_time_eq_matches_equal_content() {
        assert!(super::constant_time_eq(b"", b""));
        assert!(super::constant_time_eq(b"token", b"token"));
        assert!(super::constant_time_eq(
            "本地会话令牌".as_bytes(),
            "本地会话令牌".as_bytes()
        ));
    }

    /// 构造 `root/a/.../leaf` 形式的临时目录层级，返回根与叶目录。
    fn temp_dir_chain(levels: &[&str]) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "novelforge-dotenv-test-{}-{}",
            std::process::id(),
            levels.first().copied().unwrap_or("root")
        ));
        let _ = std::fs::remove_dir_all(&root);
        let mut current = root.clone();
        for level in levels {
            current = current.join(level);
        }
        std::fs::create_dir_all(&current).expect("create temp dir chain");
        (root, current)
    }

    #[test]
    fn dotenv_candidates_limit_ancestor_depth() {
        let (root, _) = temp_dir_chain(&["a", "b", "c", "d"]);
        let dir_a = root.join("a");
        let dir_b = dir_a.join("b");
        let dir_c = dir_b.join("c");
        let dir_d = dir_c.join("d");

        // 起始目录 + 向上最多 2 级：从 dir_d 出发只覆盖 d/c/b，不再包含 dir_a 与 root。
        let candidates = super::dotenv_candidate_paths(None, Some(&dir_d));
        assert_eq!(
            candidates,
            vec![dir_d.join(".env"), dir_c.join(".env"), dir_b.join(".env"),]
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dotenv_candidates_search_exe_dir_before_cwd() {
        let (root, cwd_dir) = temp_dir_chain(&["pkg", "bin"]);
        let exe_dir = root.join("pkg");

        let candidates = super::dotenv_candidate_paths(Some(&exe_dir), Some(&cwd_dir));

        assert_eq!(
            candidates.first(),
            Some(&exe_dir.join(".env")),
            "exe 目录候选应排在 cwd 候选之前"
        );
        assert!(candidates.contains(&cwd_dir.join(".env")));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn first_existing_dotenv_respects_depth_limit() {
        // 层级：root/repo/pkg/sub/deep，从 deep 向上最多 2 级只能覆盖 sub 与 pkg。
        let (root, _) = temp_dir_chain(&["repo", "pkg", "sub", "deep"]);
        let repo_dir = root.join("repo");
        let pkg_dir = repo_dir.join("pkg");
        let sub_dir = pkg_dir.join("sub");
        let deep_dir = sub_dir.join("deep");
        std::fs::write(repo_dir.join(".env"), "A=1").expect("write repo .env");

        // .env 在限深之外的 repo 目录：从 deep 向上最多 2 级，不应找到它。
        let candidates = super::dotenv_candidate_paths(None, Some(&deep_dir));
        assert_eq!(super::first_existing_dotenv(&candidates), None);

        // .env 在向上 1 级的 sub 目录：应就近命中，而不是更上层的 repo/.env。
        std::fs::write(sub_dir.join(".env"), "B=2").expect("write sub .env");
        let candidates = super::dotenv_candidate_paths(None, Some(&sub_dir));
        assert_eq!(
            super::first_existing_dotenv(&candidates),
            Some(sub_dir.join(".env"))
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn constant_time_eq_rejects_same_length_different_content() {
        assert!(!super::constant_time_eq(b"token-a", b"token-b"));
        assert!(!super::constant_time_eq(
            b"local-dev-token",
            b"local-dev-tokfn"
        ));
    }

    #[test]
    fn constant_time_eq_rejects_different_lengths() {
        assert!(!super::constant_time_eq(b"short", b"shorter"));
        assert!(!super::constant_time_eq(b"", b"token"));
        assert!(!super::constant_time_eq(b"token", b""));
    }

    #[test]
    fn production_config_rejects_default_session_token() {
        let err = super::ServerConfig::from_values(
            "sqlite:.novelforge/novelforge.sqlite",
            "local-dev-token",
            "127.0.0.1:3000",
            "production",
            1,
            300,
        )
        .unwrap_err();

        assert!(err
            .to_string()
            .contains("production session token must be changed"));
    }

    #[test]
    fn development_config_allows_local_defaults() {
        let config = super::ServerConfig::from_values(
            "sqlite:.novelforge/novelforge.sqlite",
            "local-dev-token",
            "127.0.0.1:3000",
            "development",
            1,
            300,
        )
        .unwrap();

        assert_eq!(config.bind_addr.to_string(), "127.0.0.1:3000");
    }

    #[tokio::test]
    async fn health_route_returns_status_ok() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("health request should succeed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json, serde_json::json!({ "status": "ok" }));
    }

    #[tokio::test]
    async fn runtime_config_uses_the_server_session_token() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let response = super::app_with_pool_and_token(pool, "runtime-token".to_owned())
            .oneshot(
                Request::builder()
                    .uri("/api/runtime-config.js")
                    .header("host", "127.0.0.1:3000")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("runtime config request should succeed");

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok()),
            Some("application/javascript; charset=utf-8")
        );
        assert_eq!(
            response
                .headers()
                .get("x-content-type-options")
                .and_then(|value| value.to_str().ok()),
            Some("nosniff")
        );
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        assert!(body.contains("sessionToken: \"runtime-token\""));
    }

    #[tokio::test]
    async fn runtime_config_rejects_non_local_host_headers() {
        for host in [
            "attacker.example:3000",
            "internal-service:8080",
            "localhost.evil.com",
        ] {
            let pool = novelforge_store::db::connect_memory().await.unwrap();
            let response = super::app_with_pool(pool)
                .oneshot(
                    Request::builder()
                        .uri("/api/runtime-config.js")
                        .header("host", host)
                        .body(Body::empty())
                        .expect("request should build"),
                )
                .await
                .expect("runtime config request should succeed");

            assert_eq!(
                response.status(),
                StatusCode::FORBIDDEN,
                "host {host} should be rejected"
            );
        }
    }

    #[tokio::test]
    async fn runtime_config_rejects_cross_site_fetch_metadata() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/runtime-config.js")
                    .header("host", "127.0.0.1:3000")
                    .header("sec-fetch-site", "cross-site")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("runtime config request should succeed");

        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn readiness_reports_the_default_mock_provider_as_ready() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/ready")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("readiness request should succeed");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();

        assert_eq!(json["status"], "ready");
        assert_eq!(json["checks"]["provider"]["ready"], true);
        assert_eq!(json["checks"]["provider"]["status"], "mock");
    }

    #[tokio::test]
    async fn readiness_reports_a_non_mock_provider_as_unavailable() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        novelforge_store::settings::save_provider_settings(
            &pool,
            &novelforge_core::api::ProviderSettingsRequest {
                provider_kind: "openai_compatible".to_owned(),
                base_url: Some("https://api.example.com/v1".to_owned()),
                model: "provider-model".to_owned(),
                api_key_env: Some("NOVELFORGE_MISSING_TEST_KEY".to_owned()),
                allow_local_base_url: false,
            },
        )
        .await
        .unwrap();

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/ready")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("readiness request should succeed");

        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();

        assert_eq!(json["checks"]["provider"]["ready"], false);
        assert_eq!(json["checks"]["provider"]["status"], "not_configured");
    }

    #[tokio::test]
    async fn serves_static_index_without_breaking_api_routes() {
        let root = std::env::temp_dir().join(format!("novelforge-static-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::write(root.join("index.html"), "<html>NovelForge</html>").unwrap();
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool_and_static(pool, root.clone());

        let index_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("static request should succeed");
        assert_eq!(index_response.status(), StatusCode::OK);
        let body = to_bytes(index_response.into_body(), usize::MAX)
            .await
            .unwrap();
        let html = String::from_utf8(body.to_vec()).unwrap();
        assert!(html.contains("NovelForge"));

        let api_response = app
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("health request should succeed");
        assert_eq!(api_response.status(), StatusCode::OK);

        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn protected_api_route_rejects_missing_session_token() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/settings")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("settings request should succeed");

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn protected_api_route_accepts_valid_session_token() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/settings")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("settings request should succeed");

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn export_route_requires_session_token() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/novels/not-a-real-id/export")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn job_ws_ticket_route_requires_session_token() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let job_id = uuid::Uuid::now_v7();

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/ws/jobs/{job_id}/ticket"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn job_ws_ticket_route_returns_ticket_for_valid_session_token() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let job_id = uuid::Uuid::now_v7();

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/ws/jobs/{job_id}/ticket"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::CREATED);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();

        assert!(json["ticket"]
            .as_str()
            .is_some_and(|value| !value.is_empty()));
        assert_eq!(json["expires_in_seconds"], 30);
    }

    #[tokio::test]
    async fn protected_api_route_accepts_custom_session_token() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool_and_token(pool, "rotated-token".to_owned());

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/api/settings")
                    .header("x-novelforge-session", "rotated-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn create_novel_rejects_empty_title() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"   ","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_error_response(response, StatusCode::BAD_REQUEST, "invalid_novel_title").await;
    }

    #[tokio::test]
    async fn create_novel_rejects_overlong_title() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let payload = serde_json::json!({
            "title": "A".repeat(121),
            "target_reader": "Progression readers",
            "long_term_promise": "A fallen heir rebuilds a flame empire."
        });

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_error_response(response, StatusCode::BAD_REQUEST, "invalid_novel_title").await;
    }

    #[tokio::test]
    async fn save_scene_draft_route_rejects_empty_draft() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);
        let novel_id = uuid::Uuid::now_v7();
        let scene_id = uuid::Uuid::now_v7();

        let response = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{novel_id}/scenes/{scene_id}/draft"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"base_revision":null,"draft_text":"   "}"#))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_error_response(response, StatusCode::BAD_REQUEST, "empty_draft_text").await;
    }

    #[tokio::test]
    async fn save_scene_draft_route_rejects_overlarge_draft() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);
        let novel_id = uuid::Uuid::now_v7();
        let scene_id = uuid::Uuid::now_v7();
        let payload = serde_json::json!({
            "base_revision": null,
            "draft_text": "x".repeat(novelforge_core::api::DRAFT_TEXT_MAX_BYTES + 1)
        });

        let response = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{novel_id}/scenes/{scene_id}/draft"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_error_response(response, StatusCode::PAYLOAD_TOO_LARGE, "draft_too_large").await;
    }

    #[tokio::test]
    async fn provider_settings_rejects_invalid_api_key_env_name() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/settings/provider")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"provider_kind":"openai_compatible","base_url":"https://api.example.com/v1","model":"test-model","api_key_env":"bad-key","allow_local_base_url":false}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_error_response(response, StatusCode::BAD_REQUEST, "invalid_api_key_env").await;
    }

    #[tokio::test]
    async fn job_queue_route_rejects_overlarge_payload() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);
        let payload = serde_json::json!({
            "job_kind": "write_chapter",
            "payload_json": {
                "source": "x".repeat(novelforge_core::api::JOB_PAYLOAD_MAX_BYTES + 1)
            }
        });

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_error_response(
            response,
            StatusCode::PAYLOAD_TOO_LARGE,
            "job_payload_too_large",
        )
        .await;
    }

    #[tokio::test]
    async fn provider_settings_rejects_local_url_without_override() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/settings/provider")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"provider_kind":"openai_compatible","base_url":"http://127.0.0.1:11434/v1","model":"test-model","api_key_env":"NOVELFORGE_TEST_KEY","allow_local_base_url":false}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("settings request should succeed");

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn provider_health_returns_mock_status() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/settings/provider/health")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("health request should succeed");

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn settings_route_returns_api_key_env_name_without_secret_value() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        std::env::set_var("NOVELFORGE_TEST_SETTINGS_API_KEY", "non-empty-value");
        novelforge_store::settings::save_provider_settings(
            &pool,
            &novelforge_core::api::ProviderSettingsRequest {
                provider_kind: "openai_compatible".to_owned(),
                base_url: Some("https://api.example.test/v1".to_owned()),
                model: "writer".to_owned(),
                api_key_env: Some("NOVELFORGE_TEST_SETTINGS_API_KEY".to_owned()),
                allow_local_base_url: false,
            },
        )
        .await
        .unwrap();

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/settings")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("settings request should succeed");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();

        assert_eq!(json["api_key_env"], "NOVELFORGE_TEST_SETTINGS_API_KEY");
        assert_eq!(json["api_key_configured"], true);
    }

    #[tokio::test]
    async fn recovery_provider_config_reports_missing_api_key_env() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        novelforge_store::settings::save_provider_settings(
            &pool,
            &novelforge_core::api::ProviderSettingsRequest {
                provider_kind: "openai_compatible".to_owned(),
                base_url: Some("https://api.example.com/v1".to_owned()),
                model: "writer-model".to_owned(),
                api_key_env: Some("NOVELFORGE_MISSING_TEST_KEY".to_owned()),
                allow_local_base_url: false,
            },
        )
        .await
        .unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/recovery/provider-config")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["action"], "provider-config");
        assert_eq!(json["status"], "needs_user_action");
        assert_eq!(
            json["message"],
            "Set environment variable NOVELFORGE_MISSING_TEST_KEY and retry provider health check."
        );
    }

    #[tokio::test]
    async fn recovery_draft_conflict_returns_editor_actions() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/recovery/draft-conflict")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["action"], "draft-conflict");
        assert_eq!(json["status"], "needs_user_action");
        assert_eq!(
            json["message"],
            "Reload scene or keep local copy before saving again."
        );
    }

    #[tokio::test]
    async fn recovery_backup_restore_returns_latest_operation_history() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = novelforge_core::ids::NovelId::new();
        novelforge_store::operation_history::record_operation_for_novel(
            &pool,
            novel_id,
            "backup",
            "ok",
            "backup created",
            serde_json::json!({ "path": "backup-a" }),
        )
        .await
        .unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/recovery/backup-restore")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["action"], "backup-restore");
        assert_eq!(json["status"], "ok");
        assert_eq!(json["message"], "Latest backup operation: backup created");

        let event_store = novelforge_store::EventStore::new(pool);
        let events = event_store.load_all(novel_id).await.unwrap();
        assert!(events.iter().any(|event| event.event_type
            == novelforge_core::events::DomainEventType::OperationRecorded
            && event.payload_json["operation_kind"] == "backup"));
    }

    #[tokio::test]
    async fn job_queue_routes_create_cancel_and_retry_jobs() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let create_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"job_kind":"write_series","payload_json":{"source":"test"}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_response.status(), StatusCode::CREATED);
        let body = to_bytes(create_response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let queue_job_id = json["queue_job_id"].as_str().unwrap();

        let get_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/jobs/{queue_job_id}"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get_response.status(), StatusCode::OK);

        let cancel_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/jobs/{queue_job_id}/cancel"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cancel_response.status(), StatusCode::OK);
        let body = to_bytes(cancel_response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["status"], "cancelled");

        let retry_response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/jobs/{queue_job_id}/retry"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(retry_response.status(), StatusCode::OK);
        let body = to_bytes(retry_response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["status"], "retry_queued");
    }

    #[tokio::test]
    async fn revision_request_route_creates_repair_job_and_claims_request() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let novel_id = novelforge_core::ids::NovelId::new();
        let job_id = novelforge_core::ids::JobId::new();
        let chapter_id = novelforge_core::ids::ChapterId::new();
        let request_id = uuid::Uuid::now_v7();
        novelforge_store::chapters::upsert_chapter(
            &pool,
            &novelforge_store::chapters::ChapterRow {
                chapter_id,
                novel_id,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "reviewing".to_owned(),
                plan_json: None,
                body_json: None,
                final_verdict: None,
                draft: None,
                content: Some("夜风像刀一样刮过山脊。".to_owned()),
                annotations_json: "[]".to_owned(),
                word_count: 1,
                length_target_min: None,
                length_target_max: None,
                published_at: None,
            },
        )
        .await
        .unwrap();
        novelforge_store::revision_requests::insert_revision_request_with_event(
            &pool,
            novel_id,
            &novelforge_store::revision_requests::RevisionRequestRow {
                id: request_id,
                job_id,
                chapter_id,
                status: "queued".to_owned(),
                decision: "queue".to_owned(),
                revision_hunk_id: None,
                instruction: "这句措辞更克制一点".to_owned(),
                quote_text: "夜风像刀一样刮过山脊。".to_owned(),
                quote_start_char: 800,
                quote_end_char: 840,
                created_at: "2026-07-01T12:01:00Z".to_owned(),
                updated_at: "2026-07-01T12:01:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/jobs/{}/revision-requests/next", job_id.0))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::CREATED);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["revision_request_id"], request_id.to_string());
        assert_eq!(json["chapter_id"], chapter_id.0.to_string());
        assert_eq!(json["job"]["job_kind"], "revision_repair");
        assert_eq!(
            json["job"]["payload_json"]["instruction"],
            "这句措辞更克制一点"
        );
        assert_eq!(json["job"]["payload_json"]["quote"]["start_char"], 800);

        let requests =
            novelforge_store::revision_requests::list_revision_requests_for_job(&pool, job_id)
                .await
                .unwrap();
        assert_eq!(requests[0].status, "processing");

        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        let revision_request_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type
                    == novelforge_core::events::DomainEventType::RevisionRequestUpserted
            })
            .collect();
        assert_eq!(revision_request_events.len(), 2);
        assert_eq!(revision_request_events[0].payload_json["status"], "queued");
        assert_eq!(
            revision_request_events[1].payload_json["status"],
            "processing"
        );

        let interventions =
            novelforge_store::interventions::list_interventions_for_novel(&pool, novel_id)
                .await
                .unwrap();
        assert_eq!(interventions.len(), 1);
        assert_eq!(interventions[0].chapter_id, Some(chapter_id));
        assert_eq!(interventions[0].point, "revision_arbitration");
        assert_eq!(interventions[0].label, "返修裁定");
        assert_eq!(interventions[0].status, "pending");
        let actions: serde_json::Value =
            serde_json::from_str(&interventions[0].actions_json).unwrap();
        assert_eq!(
            actions,
            serde_json::json!(["approve", "modify", "override_false_positive"])
        );
        let intervention_event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::InterventionUpserted
            })
            .expect("revision arbitration should record an intervention event");
        assert_eq!(
            intervention_event.payload_json["point"],
            "revision_arbitration"
        );
        assert_eq!(intervention_event.payload_json["status"], "pending");
    }

    #[tokio::test]
    async fn revision_request_route_runs_configured_provider_repair_job() {
        use axum::{
            body::Body as AxumBody, http::StatusCode as AxumStatusCode, response::Response,
            routing::post, Router,
        };
        use tokio::net::TcpListener;

        async fn repair_response() -> Response {
            Response::builder()
                .status(AxumStatusCode::OK)
                .body(AxumBody::from(
                    "data: {\"choices\":[{\"delta\":{\"content\":\"自己绝无退路\"},\"finish_reason\":\"stop\"}]}\n\n\
                     data: [DONE]\n\n",
                ))
                .unwrap()
        }

        let fake_provider = Router::new().route("/chat/completions", post(repair_response));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, fake_provider).await.unwrap();
        });

        let pool = novelforge_store::db::connect_memory().await.unwrap();
        novelforge_store::settings::save_provider_settings(
            &pool,
            &novelforge_core::api::ProviderSettingsRequest {
                provider_kind: "openai_compatible".to_owned(),
                base_url: Some(format!("http://{address}")),
                model: "test-model".to_owned(),
                api_key_env: None,
                allow_local_base_url: true,
            },
        )
        .await
        .unwrap();
        let novel_id = novelforge_core::ids::NovelId::new();
        let job_id = novelforge_core::ids::JobId::new();
        let chapter_id = novelforge_core::ids::ChapterId::new();
        let request_id = uuid::Uuid::now_v7();
        novelforge_store::chapters::upsert_chapter(
            &pool,
            &novelforge_store::chapters::ChapterRow {
                chapter_id,
                novel_id,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "reviewing".to_owned(),
                plan_json: None,
                body_json: None,
                final_verdict: None,
                draft: None,
                content: Some("林越低声说，自己还有退路。山风吹过。".to_owned()),
                annotations_json: "[]".to_owned(),
                word_count: 19,
                length_target_min: None,
                length_target_max: None,
                published_at: None,
            },
        )
        .await
        .unwrap();
        novelforge_store::revision_requests::insert_revision_request_with_event(
            &pool,
            novel_id,
            &novelforge_store::revision_requests::RevisionRequestRow {
                id: request_id,
                job_id,
                chapter_id,
                status: "queued".to_owned(),
                decision: "queue".to_owned(),
                revision_hunk_id: None,
                instruction: "改成绝无退路".to_owned(),
                quote_text: "自己还有退路".to_owned(),
                quote_start_char: 6,
                quote_end_char: 12,
                created_at: "2026-07-01T12:01:00Z".to_owned(),
                updated_at: "2026-07-01T12:01:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/jobs/{}/revision-requests/next", job_id.0))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::CREATED);

        // 任务统一由队列 worker 消费：测试直接驱动一次 worker 领取执行。
        let claimed = novelforge_engine::job_runner::run_one_pending_job(&pool)
            .await
            .unwrap();
        assert!(claimed);
        let chapter = novelforge_store::chapters::load_chapter_by_chapter_id(&pool, chapter_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            chapter.content.as_deref(),
            Some("林越低声说，自己绝无退路。山风吹过。")
        );
    }

    #[tokio::test]
    async fn write_chapter_uses_configured_openai_provider() {
        let _guard = with_team_pipeline_env_lock();
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        novelforge_store::settings::save_provider_settings(
            &pool,
            &novelforge_core::api::ProviderSettingsRequest {
                provider_kind: "openai_compatible".to_owned(),
                base_url: Some("https://api.example.com/v1".to_owned()),
                model: "writer-model".to_owned(),
                api_key_env: Some("NOVELFORGE_MISSING_TEST_KEY".to_owned()),
                allow_local_base_url: false,
            },
        )
        .await
        .unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/write-chapter")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[tokio::test]
    async fn write_chapter_accepts_native_streaming_provider_kinds() {
        let _guard = with_team_pipeline_env_lock();
        for provider_kind in [
            "anthropic_messages",
            "gemini_generate_content",
            "ollama_chat",
            "azure_openai_chat_completions",
        ] {
            let pool = novelforge_store::db::connect_memory().await.unwrap();
            novelforge_store::settings::save_provider_settings(
                &pool,
                &novelforge_core::api::ProviderSettingsRequest {
                    provider_kind: provider_kind.to_owned(),
                    base_url: Some(if provider_kind == "ollama_chat" {
                        "http://127.0.0.1:9".to_owned()
                    } else {
                        "https://api.example.com".to_owned()
                    }),
                    model: "writer-model".to_owned(),
                    api_key_env: Some("NOVELFORGE_MISSING_TEST_KEY".to_owned()),
                    allow_local_base_url: provider_kind == "ollama_chat",
                },
            )
            .await
            .unwrap();
            let app = super::app_with_pool(pool);

            let response = app
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/jobs/write-chapter")
                        .header("x-novelforge-session", "local-dev-token")
                        .body(Body::empty())
                        .expect("request should build"),
                )
                .await
                .expect("write chapter request should succeed");

            assert_eq!(
                response.status(),
                StatusCode::INTERNAL_SERVER_ERROR,
                "{provider_kind}"
            );
        }
    }

    #[tokio::test]
    async fn generate_preview_route_records_provider_text_events() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/generate-preview")
                    .header("x-novelforge-session", "local-dev-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"prompt":"Draft a preview."}"#))
                    .expect("request should build"),
            )
            .await
            .expect("generate preview request should succeed");

        assert_eq!(response.status(), StatusCode::CREATED);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: serde_json::Value = serde_json::from_slice(&body).expect("body should be JSON");
        let job_id = uuid::Uuid::parse_str(json["job_id"].as_str().unwrap()).unwrap();

        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let events = novelforge_store::jobs::load_workflow_events_for_job(
            &pool,
            novelforge_core::ids::JobId(job_id),
        )
        .await
        .unwrap();

        assert!(events.iter().any(|event| event.event_type
            == novelforge_core::events::WorkflowEventType::ProviderTextDelta));
        assert!(events.iter().any(|event| event.event_type
            == novelforge_core::events::WorkflowEventType::ProviderTextCompleted));
        assert_eq!(
            novelforge_store::jobs::load_job_status(&pool, novelforge_core::ids::JobId(job_id),)
                .await
                .unwrap()
                .as_deref(),
            Some("completed")
        );
    }

    #[tokio::test]
    async fn generate_preview_route_records_provider_text_failed_on_provider_error() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        novelforge_store::settings::save_provider_settings(
            &pool,
            &novelforge_core::api::ProviderSettingsRequest {
                provider_kind: "openai_compatible".to_owned(),
                base_url: Some("https://api.example.com/v1".to_owned()),
                model: "writer-model".to_owned(),
                api_key_env: Some("NOVELFORGE_MISSING_TEST_KEY".to_owned()),
                allow_local_base_url: false,
            },
        )
        .await
        .unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/generate-preview")
                    .header("x-novelforge-session", "local-dev-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"prompt":"Draft a preview."}"#))
                    .expect("request should build"),
            )
            .await
            .expect("generate preview request should succeed");

        assert_eq!(response.status(), StatusCode::CREATED);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: serde_json::Value = serde_json::from_slice(&body).expect("body should be JSON");
        let job_id = uuid::Uuid::parse_str(json["job_id"].as_str().unwrap()).unwrap();

        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let events = novelforge_store::jobs::load_workflow_events_for_job(
            &pool,
            novelforge_core::ids::JobId(job_id),
        )
        .await
        .unwrap();

        assert!(events.iter().any(|event| event.event_type
            == novelforge_core::events::WorkflowEventType::ProviderTextFailed));
        assert_eq!(
            novelforge_store::jobs::load_job_status(&pool, novelforge_core::ids::JobId(job_id),)
                .await
                .unwrap()
                .as_deref(),
            Some("failed")
        );
    }

    #[tokio::test]
    async fn diagnostics_route_returns_llm_telemetry_summary() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        novelforge_store::telemetry::record_llm_call(
            &pool,
            novelforge_store::telemetry::NewLlmCall {
                novel_id: None,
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
        novelforge_store::telemetry::record_llm_call(
            &pool,
            novelforge_store::telemetry::NewLlmCall {
                novel_id: None,
                provider_kind: "mock".to_owned(),
                model: "reviewer".to_owned(),
                operation: "reviewer:review".to_owned(),
                prompt_tokens: 5,
                completion_tokens: 5,
                latency_ms: 300,
                retry_count: 0,
                status: "blocked".to_owned(),
                error_kind: None,
            },
        )
        .await
        .unwrap();

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/diagnostics")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("diagnostics request should succeed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["total_llm_calls"], 2);
        assert_eq!(json["total_tokens"], 40);
        assert_eq!(json["average_latency_ms"], 200);
        assert_eq!(json["error_count"], 0);
        assert_eq!(json["blocked_call_count"], 1);
        assert_eq!(json["human_intervention_count"], 0);
        assert_eq!(json["blocker_rate_percent"], 50);
        assert_eq!(json["human_intervention_rate_percent"], 0);
        assert_eq!(json["trace_id_count"], 2);
        assert_eq!(json["latency_buckets"][0]["bucket"], "lt_1s");
        assert_eq!(json["latency_buckets"][0]["call_count"], 2);
        assert_eq!(json["cost_by_agent"][0]["scope"], "writer");
        assert_eq!(json["cost_by_agent"][0]["total_tokens"], 30);
    }

    #[tokio::test]
    async fn operations_route_returns_newest_history() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        novelforge_store::operation_history::record_operation(
            &pool,
            "backup",
            "ok",
            "backup created",
            serde_json::json!({ "path": "backup-a" }),
        )
        .await
        .unwrap();
        novelforge_store::operation_history::record_operation(
            &pool,
            "provider_call",
            "error",
            "provider timeout",
            serde_json::json!({ "error_kind": "timeout" }),
        )
        .await
        .unwrap();

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/operations")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("operations request should succeed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["operations"][0]["operation_kind"], "provider_call");
        assert_eq!(json["operations"][0]["status"], "error");
        assert_eq!(json["operations"][0]["message"], "provider timeout");
        assert!(json["operations"][0]["created_at"].is_string());
        assert_eq!(json["operations"][1]["operation_kind"], "backup");
    }

    #[tokio::test]
    async fn diagnostics_export_returns_redacted_incident_payload() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        novelforge_store::settings::save_provider_settings(
            &pool,
            &novelforge_core::api::ProviderSettingsRequest {
                provider_kind: "openai_compatible".to_owned(),
                base_url: Some("https://api.example.com/v1".to_owned()),
                model: "writer-model".to_owned(),
                api_key_env: Some("NOVELFORGE_TEST_SECRET".to_owned()),
                allow_local_base_url: false,
            },
        )
        .await
        .unwrap();
        novelforge_store::operation_history::record_operation(
            &pool,
            "backup",
            "ok",
            "backup created",
            serde_json::json!({ "path": "backup-a" }),
        )
        .await
        .unwrap();
        novelforge_store::telemetry::record_llm_call(
            &pool,
            novelforge_store::telemetry::NewLlmCall {
                novel_id: None,
                provider_kind: "mock".to_owned(),
                model: "writer".to_owned(),
                operation: "writer:draft".to_owned(),
                prompt_tokens: 10,
                completion_tokens: 20,
                latency_ms: 100,
                retry_count: 0,
                status: "error".to_owned(),
                error_kind: Some("timeout".to_owned()),
            },
        )
        .await
        .unwrap();
        novelforge_store::job_queue::enqueue_job(
            &pool,
            None,
            "write_chapter",
            serde_json::json!({ "kind": "diagnostics-test" }),
        )
        .await
        .unwrap();

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/diagnostics/export")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("diagnostics export request should succeed");

        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers().get("x-novelforge-trace-id").is_some());

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert!(json["trace_id"].is_string());
        assert!(json["settings"]["api_key_configured"].is_boolean());
        assert_eq!(json["settings"]["api_key_env"], "NOVELFORGE_TEST_SECRET");
        assert_eq!(
            json["diagnostics"]["failure_classes"][0]["error_kind"],
            "provider_timeout"
        );
        assert_eq!(json["recent_operations"][0]["operation_kind"], "backup");
        assert_eq!(json["job_summary"]["total_jobs"], 1);
        assert!(json["migration_version"].is_number());
        assert!(!String::from_utf8_lossy(&body).contains("sk-"));
    }

    #[tokio::test]
    async fn diagnostics_export_handles_empty_job_queue() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/diagnostics/export")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("diagnostics export request should succeed");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["job_summary"]["total_jobs"], 0);
        assert_eq!(json["job_summary"]["queued_jobs"], 0);
        assert_eq!(json["job_summary"]["running_jobs"], 0);
        assert_eq!(json["job_summary"]["failed_jobs"], 0);
        assert_eq!(json["job_summary"]["cancelled_jobs"], 0);
    }

    #[tokio::test]
    async fn write_chapter_records_provider_telemetry() {
        let _guard = with_team_pipeline_env_lock();
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let write_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/write-chapter")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");
        assert_eq!(write_response.status(), StatusCode::OK);

        let diagnostics_response = app
            .oneshot(
                Request::builder()
                    .uri("/api/diagnostics")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("diagnostics request should succeed");
        assert_eq!(diagnostics_response.status(), StatusCode::OK);

        let body = to_bytes(diagnostics_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["total_llm_calls"], 1);
        assert_eq!(json["total_tokens"], 8400);
        assert_eq!(json["error_count"], 0);
    }

    #[tokio::test]
    async fn write_chapter_route_returns_scene_counts() {
        let _guard = with_team_pipeline_env_lock();
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/write-chapter")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["accepted_scene_count"], 3);
        assert_eq!(json["blocked_scene_count"], 0);
    }

    #[tokio::test]
    async fn creates_and_lists_novels() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");

        assert_eq!(response.status(), StatusCode::CREATED);

        let list_response = app
            .oneshot(
                Request::builder()
                    .uri("/api/novels")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("list novels request should succeed");

        assert_eq!(list_response.status(), StatusCode::OK);

        let body = to_bytes(list_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["novels"][0]["title"], "Ash Crown");
    }

    #[tokio::test]
    async fn new_novel_returns_empty_outline_and_world_bible() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);
        let create_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = to_bytes(create_response.into_body(), usize::MAX)
            .await
            .unwrap();
        let created: Value = serde_json::from_slice(&body).unwrap();
        let novel_id = created["novel_id"].as_str().unwrap();

        let outline_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{novel_id}/outline"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(outline_response.status(), StatusCode::OK);
        let body = to_bytes(outline_response.into_body(), usize::MAX)
            .await
            .unwrap();
        let outline: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(outline["novel_id"], novel_id);
        assert_eq!(outline["outline_id"], "");
        assert_eq!(outline["version"], 0);
        assert_eq!(outline["arcs"], serde_json::json!([]));

        let world_response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{novel_id}/world-bible"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(world_response.status(), StatusCode::OK);
        let body = to_bytes(world_response.into_body(), usize::MAX)
            .await
            .unwrap();
        let world: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(world["novel_id"], novel_id);
        assert_eq!(world["version"], 0);
        assert_eq!(world["settings"], serde_json::json!([]));
        assert_eq!(world["rules"], serde_json::json!([]));
        assert_eq!(world["locations"], serde_json::json!([]));
        assert_eq!(world["timeline"], serde_json::json!([]));
    }

    #[tokio::test]
    async fn empty_context_routes_keep_missing_novel_not_found() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);
        let missing_novel_id = uuid::Uuid::now_v7();

        for path in ["outline", "world-bible"] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/novels/{missing_novel_id}/{path}"))
                        .header("x-novelforge-session", "local-dev-token")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();

            assert_error_response(response, StatusCode::NOT_FOUND, "novel_not_found").await;
        }
    }

    #[tokio::test]
    async fn workbench_snapshot_route_returns_versioned_read_only_contract() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let create_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let create_body = to_bytes(create_response.into_body(), usize::MAX)
            .await
            .unwrap();
        let create_json: Value = serde_json::from_slice(&create_body).unwrap();
        let novel_id = create_json["novel_id"].as_str().unwrap();
        let novel_id_value =
            novelforge_core::ids::NovelId(uuid::Uuid::parse_str(novel_id).unwrap());
        let chapter_id = novelforge_core::ids::ChapterId::new();
        let job_id = novelforge_core::ids::JobId::new();

        novelforge_store::chapters::upsert_chapter(
            &pool,
            &novelforge_store::chapters::ChapterRow {
                chapter_id,
                novel_id: novel_id_value,
                chapter_index: 1,
                title: "月下归城".to_owned(),
                status: "drafted".to_owned(),
                plan_json: None,
                body_json: None,
                final_verdict: None,
                draft: Some("第一章草稿".to_owned()),
                content: None,
                annotations_json: "[]".to_owned(),
                word_count: 6,
                length_target_min: None,
                length_target_max: None,
                published_at: None,
            },
        )
        .await
        .unwrap();
        novelforge_store::guided_setup::upsert_guided_setup_draft(
            &pool,
            &novelforge_store::guided_setup::GuidedSetupDraftRow {
                novel_id: novel_id_value,
                current_step: Some("world".to_owned()),
                draft_json: r#"{"premise":"失落王城"}"#.to_owned(),
                updated_at: "2026-08-20T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        novelforge_store::world_bible::upsert_world_bible(
            &pool,
            &novelforge_store::world_bible::WorldBibleRow {
                novel_id: novel_id_value,
                settings_json: "[]".to_owned(),
                rules_json: r#"[{"id":"rule-1","description":"王冠认主"}]"#.to_owned(),
                locations_json: "[]".to_owned(),
                timeline_json: "[]".to_owned(),
                version: 1,
                updated_at: "2026-08-20T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        novelforge_store::characters::upsert_character(
            &pool,
            &novelforge_store::characters::CharacterRow {
                id: uuid::Uuid::now_v7(),
                novel_id: novel_id_value,
                name: "林越".to_owned(),
                aliases_json: "[]".to_owned(),
                role: "protagonist".to_owned(),
                traits_json: r#"["冷静"]"#.to_owned(),
                relationships_json: "[]".to_owned(),
                arc_stage: "awakening".to_owned(),
                arc_beats_json: "[]".to_owned(),
                rule_bindings_json: "[]".to_owned(),
                first_appearance_chapter: Some(1),
                status: "active".to_owned(),
                died_in_chapter: None,
                updated_at: "2026-08-20T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        novelforge_store::plotlines::upsert_plot_line(
            &pool,
            &novelforge_store::plotlines::PlotLineRow {
                id: uuid::Uuid::now_v7(),
                novel_id: novel_id_value,
                name: "归城".to_owned(),
                line_type: "main".to_owned(),
                priority: 10,
                status: "active".to_owned(),
                last_chapter_progressed: Some(1),
                forget_risk_score: 0.1,
                notes_json: "[]".to_owned(),
            },
        )
        .await
        .unwrap();
        let intervention_id = uuid::Uuid::now_v7();
        novelforge_store::interventions::insert_intervention(
            &pool,
            &novelforge_store::interventions::InterventionRow {
                id: intervention_id,
                novel_id: novel_id_value,
                chapter_id: Some(chapter_id),
                point: "revision_arbitration".to_owned(),
                label: "返修裁定".to_owned(),
                description: "请选择返修策略".to_owned(),
                actions_json: r#"["approve","modify"]"#.to_owned(),
                status: "pending".to_owned(),
                decision: None,
                decision_note: None,
                created_at: "2026-08-20T00:00:00Z".to_owned(),
                updated_at: "2026-08-20T00:00:00Z".to_owned(),
                resolved_at: None,
            },
        )
        .await
        .unwrap();
        novelforge_store::jobs::create_job_if_absent(
            &pool,
            job_id,
            novel_id_value,
            novelforge_store::jobs::JobStatus::Running,
            &serde_json::json!({
                "workflow": "write_chapter",
                "idempotency_key": "write-ash-crown-1",
                "progress": 40,
            }),
        )
        .await
        .unwrap();
        novelforge_store::revision_hunks::record_revision_hunk_created(
            &pool,
            &novelforge_store::revision_hunks::RevisionHunkCreatedRow {
                novel_id: novel_id_value,
                chapter_id,
                hunk_id: "hunk-1".to_owned(),
                before: "旧句".to_owned(),
                after: "新句".to_owned(),
                instruction: "加强语气".to_owned(),
                quality_review: serde_json::json!({"score": 1.0}),
            },
        )
        .await
        .unwrap();

        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{novel_id}/workbench"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["contract_version"], "novel-workbench/v1");
        assert_eq!(json["title"], "Ash Crown");
        assert_eq!(json["phase"], "paused");
        assert_eq!(json["dossier"]["current_step"], "world");
        assert_eq!(json["chapters"][0]["content"], "第一章草稿");
        assert_eq!(json["context"]["world_rules"][0]["id"], "rule-1");
        assert_eq!(json["context"]["characters"][0]["name"], "林越");
        assert_eq!(json["context"]["plotlines"][0]["name"], "归城");
        assert_eq!(json["job"]["id"], job_id.0.to_string());
        assert_eq!(json["job"]["progress"], 40);
        assert_eq!(json["revision"]["hunks"][0]["status"], "pending");
        assert_eq!(json["intervention"]["id"], intervention_id.to_string());
        assert_eq!(json["decision_cards"][0]["actions"][0]["action"], "approve");
    }

    #[tokio::test]
    async fn workbench_snapshot_route_returns_versioned_error_envelopes() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        for (path, expected_status, expected_code) in [
            (
                "/api/novels/not-a-uuid/workbench".to_owned(),
                StatusCode::BAD_REQUEST,
                "INVALID_NOVEL_ID",
            ),
            (
                format!("/api/novels/{}/workbench", uuid::Uuid::now_v7()),
                StatusCode::NOT_FOUND,
                "NOVEL_NOT_FOUND",
            ),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(path)
                        .header("x-novelforge-session", "local-dev-token")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), expected_status);
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let json: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(json["error"]["code"], expected_code);
            assert!(json["error"]["trace_id"]
                .as_str()
                .is_some_and(|id| !id.is_empty()));
            assert!(json["error"]["retryable"].is_boolean());
        }
    }

    #[tokio::test]
    async fn current_novel_review_route_returns_created_novel_review() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");

        let review_response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{novel_id}/review/current"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("review request should succeed");

        assert_eq!(review_response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn exports_created_novel_payload() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");

        let export_response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{novel_id}/export"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("export request should succeed");

        assert_eq!(export_response.status(), StatusCode::OK);

        let body = to_bytes(export_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["title"], "Ash Crown");
        assert!(!json["chapters"].as_array().unwrap().is_empty());
        assert!(json["audit_records"].as_array().unwrap().is_empty());
        assert!(!json["plotlines"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn chapter_crud_routes_create_update_publish_and_list_snapshots() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");

        let create_chapter_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/chapters"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"第一章 余烬","draft":"林越在雨夜醒来。","length_target_min":7000,"length_target_max":10000}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create chapter request should succeed");

        assert_eq!(create_chapter_response.status(), StatusCode::CREATED);
        let body = to_bytes(create_chapter_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let chapter: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let chapter_id = chapter["chapter_id"]
            .as_str()
            .expect("chapter_id should exist");
        assert_eq!(chapter["chapter_number"], 1);
        assert_eq!(chapter["status"], "draft");
        assert_eq!(chapter["draft"], "林越在雨夜醒来。");
        assert_eq!(chapter["annotations"], serde_json::json!([]));

        let list_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{novel_id}/chapters"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("list chapters request should succeed");
        assert_eq!(list_response.status(), StatusCode::OK);
        let body = to_bytes(list_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let list: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(list["chapters"].as_array().unwrap().len(), 1);
        assert_eq!(list["chapters"][0]["chapter_id"], chapter_id);

        let update_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{novel_id}/chapters/{chapter_id}"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"content":"林越在雨夜醒来，掌心余烬复燃。","status":"revising","annotations":[{"id":"ann_1","start_char":0,"end_char":2,"severity":"fatal","agent":"Continuity","category":"character_mismatch","message":"人物关系矛盾","suggestion":"修正称谓","created_at":"2026-07-01T12:00:00Z","resolved":false}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("update chapter request should succeed");
        assert_eq!(update_response.status(), StatusCode::OK);

        let publish_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{novel_id}/chapters/{chapter_id}/publish"
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("publish chapter request should succeed");
        assert_eq!(publish_response.status(), StatusCode::OK);
        let body = to_bytes(publish_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let published: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(published["status"], "published");
        assert_eq!(published["word_count"], 15);
        assert!(published["published_at"].as_str().is_some());

        let get_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{novel_id}/chapters/{chapter_id}"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("get chapter request should succeed");
        assert_eq!(get_response.status(), StatusCode::OK);
        let body = to_bytes(get_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let loaded: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(loaded["content"], "林越在雨夜醒来，掌心余烬复燃。");
        assert_eq!(loaded["annotations"][0]["severity"], "fatal");

        let snapshots_response = app
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/novels/{novel_id}/chapters/{chapter_id}/snapshots"
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("snapshots request should succeed");
        assert_eq!(snapshots_response.status(), StatusCode::OK);
        let body = to_bytes(snapshots_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let snapshots: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let snapshot_types = snapshots["snapshots"]
            .as_array()
            .unwrap()
            .iter()
            .map(|snapshot| snapshot["snapshot_type"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(snapshot_types, vec!["pre_revise", "post_revise"]);
    }

    #[tokio::test]
    async fn delete_chapter_route_removes_chapter_children_and_returns_404_when_missing() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let create_novel_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        assert_eq!(create_novel_response.status(), StatusCode::CREATED);
        let body = to_bytes(create_novel_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");

        // 建两章，第一章写入正文并发布以产生快照子表数据。
        let mut chapter_ids = Vec::new();
        for (title, draft) in [
            ("第一章 余烬", "林越在雨夜醒来。"),
            ("第二章 复燃", "掌心的余烬再次亮起。"),
        ] {
            let create_chapter_response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/api/novels/{novel_id}/chapters"))
                        .header("content-type", "application/json")
                        .header("x-novelforge-session", "local-dev-token")
                        .body(Body::from(format!(
                            r#"{{"title":"{title}","draft":"{draft}","content":"{draft}"}}"#
                        )))
                        .expect("request should build"),
                )
                .await
                .expect("create chapter request should succeed");
            assert_eq!(create_chapter_response.status(), StatusCode::CREATED);
            let body = to_bytes(create_chapter_response.into_body(), usize::MAX)
                .await
                .expect("body should read");
            let chapter: Value = serde_json::from_slice(&body).expect("body should be JSON");
            chapter_ids.push(
                chapter["chapter_id"]
                    .as_str()
                    .expect("chapter_id should exist")
                    .to_owned(),
            );
        }

        let publish_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{novel_id}/chapters/{}/publish",
                        chapter_ids[0]
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("publish chapter request should succeed");
        assert_eq!(publish_response.status(), StatusCode::OK);

        let delete_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!(
                        "/api/novels/{novel_id}/chapters/{}",
                        chapter_ids[0]
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("delete chapter request should succeed");
        assert_eq!(delete_response.status(), StatusCode::OK);
        let body = to_bytes(delete_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let deleted: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(deleted["deleted"], true);
        assert_eq!(deleted["chapter_id"], chapter_ids[0]);

        // 删除后：列表只剩第二章，被删章节的快照为空。
        let list_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{novel_id}/chapters"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("list chapters request should succeed");
        assert_eq!(list_response.status(), StatusCode::OK);
        let body = to_bytes(list_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let list: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let remaining = list["chapters"].as_array().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0]["chapter_id"], chapter_ids[1]);

        let snapshots_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/novels/{novel_id}/chapters/{}/snapshots",
                        chapter_ids[0]
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("snapshots request should succeed");
        // 章节行已删除，快照端点按"章节不存在"返回 404。
        assert_eq!(snapshots_response.status(), StatusCode::NOT_FOUND);

        // 子表残留直接查表校验：被删章节的快照、偏差、锚点行数均为 0。
        let chapter_id_param = chapter_ids[0].clone();
        for (sql, label) in [
            (
                "SELECT COUNT(*) FROM chapter_snapshots WHERE chapter_id = ?",
                "快照",
            ),
            (
                "SELECT COUNT(*) FROM chapter_anchor WHERE chapter_id = ?",
                "锚点",
            ),
            (
                "SELECT COUNT(*) FROM deviation_log WHERE chapter_id = ?",
                "偏差",
            ),
        ] {
            let remaining: i64 = sqlx::query_scalar(sql)
                .bind(&chapter_id_param)
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(remaining, 0, "{label} 记录应随章节一并删除");
        }

        // ChapterDeleted 事件已写入事件流。
        let novel_uuid = novel_id.parse::<uuid::Uuid>().unwrap();
        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novelforge_core::ids::NovelId(novel_uuid))
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::ChapterDeleted
                && event.payload_json["chapter_id"] == chapter_ids[0]
        }));

        // 重复删除同一章节：404。
        let missing_response = app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!(
                        "/api/novels/{novel_id}/chapters/{}",
                        chapter_ids[0]
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("delete missing chapter request should succeed");
        assert_eq!(missing_response.status(), StatusCode::NOT_FOUND);
        let body = to_bytes(missing_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let missing: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(missing["error"], "chapter_not_found");
    }

    #[tokio::test]
    async fn master_outline_snapshots_can_be_listed_and_restored() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let novel_id = novelforge_core::ids::NovelId::new();
        let upsert_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{}/outline", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"改写后总纲","premise":"新方向","ending_anchor":"新结局","arcs":[]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("outline upsert request should succeed");
        assert_eq!(upsert_response.status(), StatusCode::OK);
        let body = to_bytes(upsert_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let outline: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let outline_id = uuid::Uuid::parse_str(
            outline["outline_id"]
                .as_str()
                .expect("outline id should exist"),
        )
        .expect("outline id should be uuid");
        let auto_snapshots =
            novelforge_store::master_outline::list_master_outline_snapshots(&pool, outline_id)
                .await
                .expect("outline upsert should be able to list snapshots");
        let auto_snapshot = auto_snapshots
            .iter()
            .find(|snapshot| snapshot.snapshot_type == "manual")
            .expect("outline upsert should automatically create a manual snapshot");
        let auto_snapshot_json: Value = serde_json::from_str(&auto_snapshot.outline_json)
            .expect("auto snapshot should contain JSON");
        assert_eq!(auto_snapshot_json["outline"]["title"], "改写后总纲");

        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type
                == novelforge_core::events::DomainEventType::MasterOutlineSnapshotUpserted
                && event.payload_json["snapshot_type"] == "manual"
                && event.payload_json["outline"]["outline"]["title"] == "改写后总纲"
        }));

        let second_upsert_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{}/outline", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"第二版总纲","premise":"第二方向","ending_anchor":"第二结局","arcs":[]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("second outline upsert request should succeed");
        assert_eq!(second_upsert_response.status(), StatusCode::OK);
        let body = to_bytes(second_upsert_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let second_outline: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(second_outline["version"], 2);

        let active_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM master_outline WHERE novel_id = ? AND status = 'Active'",
        )
        .bind(novel_id.0.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(active_count, 1);

        let second_outline_id = uuid::Uuid::parse_str(
            second_outline["outline_id"]
                .as_str()
                .expect("second outline id should exist"),
        )
        .expect("second outline id should be uuid");
        let second_snapshots = novelforge_store::master_outline::list_master_outline_snapshots(
            &pool,
            second_outline_id,
        )
        .await
        .expect("second outline should be able to list snapshots");
        assert!(second_snapshots
            .iter()
            .any(|snapshot| snapshot.snapshot_type == "manual"));

        let snapshot_id = uuid::Uuid::now_v7();
        novelforge_store::master_outline::insert_master_outline_snapshot_with_event(
            &pool,
            novel_id,
            &novelforge_store::master_outline::MasterOutlineSnapshotRow {
                id: snapshot_id,
                outline_id: second_outline_id,
                snapshot_type: "manual".to_owned(),
                triggered_by_chapter: None,
                outline_json: serde_json::json!({
                    "title": "旧版总纲",
                    "premise": "旧方向",
                    "ending_anchor": "旧结局",
                    "arcs": []
                })
                .to_string(),
                created_at: "2026-07-01T00:03:00Z".to_owned(),
            },
        )
        .await
        .expect("snapshot should insert");

        let snapshots_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{}/outline/snapshots", novel_id.0))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("snapshots request should succeed");
        assert_eq!(snapshots_response.status(), StatusCode::OK);
        let body = to_bytes(snapshots_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let snapshots: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let listed_snapshot = snapshots["snapshots"]
            .as_array()
            .unwrap()
            .iter()
            .find(|snapshot| snapshot["id"].as_str() == Some(&snapshot_id.to_string()))
            .expect("manual fixture snapshot should be listed");
        assert_eq!(listed_snapshot["snapshot_type"], "manual");

        let restore_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/outline/snapshots/{}/restore",
                        novel_id.0, snapshot_id
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("restore request should succeed");
        assert_eq!(restore_response.status(), StatusCode::OK);
        let body = to_bytes(restore_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let restored: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(restored["title"], "旧版总纲");
        assert_eq!(restored["version"], 3);

        let restore_auto_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/outline/snapshots/{}/restore",
                        novel_id.0, auto_snapshot.id
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("auto snapshot restore request should succeed");
        assert_eq!(restore_auto_response.status(), StatusCode::OK);
        let body = to_bytes(restore_auto_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let restored_auto: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(restored_auto["title"], "改写后总纲");
        assert_eq!(restored_auto["premise"], "新方向");
        assert_eq!(restored_auto["ending_anchor"], "新结局");
        assert_eq!(restored_auto["version"], 4);

        let get_response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{}/outline", novel_id.0))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("get outline request should succeed");
        let body = to_bytes(get_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let current: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(current["title"], "改写后总纲");
    }

    #[tokio::test]
    async fn upsert_master_outline_generates_default_arcs_and_beats_when_empty() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let novel_id = novelforge_core::ids::NovelId::new();
        let response = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{}/outline", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"九霄之巅","premise":"废柴少年踏上巅峰","ending_anchor":"站在九霄之巅","arcs":[]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("outline upsert request should succeed");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let outline: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let arcs = outline["arcs"].as_array().expect("arcs should be array");

        assert_eq!(arcs.len(), 3);
        assert_eq!(arcs[0]["title"], "第一幕");
        assert_eq!(arcs[1]["title"], "第二幕");
        assert_eq!(arcs[2]["title"], "第三幕");
        for arc in arcs {
            let beats = arc["beats"].as_array().expect("beats should be array");
            assert_eq!(beats.len(), 3);
            assert_eq!(beats[0]["beat_type"], "Setup");
            assert_eq!(beats[1]["beat_type"], "Confrontation");
            assert_eq!(beats[2]["beat_type"], "Climax");
        }
    }

    #[tokio::test]
    async fn resolving_outline_rollback_intervention_restores_snapshot() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();
        let outline_id = uuid::Uuid::now_v7();
        novelforge_store::master_outline::insert_master_outline(
            &pool,
            &novelforge_store::master_outline::MasterOutlineRow {
                id: outline_id,
                novel_id,
                branch_id: None,
                version: 1,
                title: "当前总纲".to_owned(),
                premise: "当前方向".to_owned(),
                ending_anchor: "当前结局".to_owned(),
                status: "Active".to_owned(),
                created_at: "2026-07-01T00:00:00Z".to_owned(),
                updated_at: "2026-07-01T00:00:00Z".to_owned(),
            },
        )
        .await
        .expect("outline should insert");
        let snapshot_id = uuid::Uuid::now_v7();
        novelforge_store::master_outline::insert_master_outline_snapshot_with_event(
            &pool,
            novel_id,
            &novelforge_store::master_outline::MasterOutlineSnapshotRow {
                id: snapshot_id,
                outline_id,
                snapshot_type: "manual".to_owned(),
                triggered_by_chapter: None,
                outline_json: serde_json::json!({
                    "title": "回滚总纲",
                    "premise": "回滚方向",
                    "ending_anchor": "回滚结局",
                    "arcs": []
                })
                .to_string(),
                created_at: "2026-07-01T00:01:00Z".to_owned(),
            },
        )
        .await
        .expect("snapshot should insert");
        let intervention_id = uuid::Uuid::now_v7();
        novelforge_store::interventions::insert_intervention(
            &pool,
            &novelforge_store::interventions::InterventionRow {
                id: intervention_id,
                novel_id,
                chapter_id: None,
                point: "outline_rollback".to_owned(),
                label: "总纲回滚".to_owned(),
                description: "从快照恢复总纲版本。".to_owned(),
                actions_json: r#"["restore_snapshot","reject"]"#.to_owned(),
                status: "pending".to_owned(),
                decision: None,
                decision_note: None,
                created_at: "2026-07-01T00:02:00Z".to_owned(),
                updated_at: "2026-07-01T00:02:00Z".to_owned(),
                resolved_at: None,
            },
        )
        .await
        .expect("intervention should insert");

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/{}/resolve",
                        novel_id.0, intervention_id
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(format!(
                        r#"{{"decision":"restore_snapshot","decision_note":"{{\"snapshot_id\":\"{}\"}}"}}"#,
                        snapshot_id
                    )))
                    .expect("request should build"),
            )
            .await
            .expect("resolve request should succeed");
        assert_eq!(response.status(), StatusCode::OK);

        let current_outline =
            novelforge_store::master_outline::load_active_master_outline(&pool, novel_id)
                .await
                .unwrap()
                .expect("restored outline should exist");
        assert_eq!(current_outline.title, "回滚总纲");

        let resolved =
            novelforge_store::interventions::list_interventions_for_novel(&pool, novel_id)
                .await
                .unwrap();
        assert_eq!(resolved[0].status, "resolved");
        assert_eq!(resolved[0].decision.as_deref(), Some("restore_snapshot"));

        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::MasterOutlineUpserted
                && event.payload_json["title"] == "回滚总纲"
        }));
    }

    #[tokio::test]
    async fn resolving_branch_switch_intervention_promotes_branch_outline() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();
        let outline = novelforge_store::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: None,
            version: 1,
            title: "主线总纲".to_owned(),
            premise: "主线方向".to_owned(),
            ending_anchor: "主线结局".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline(&pool, &outline)
            .await
            .expect("outline should insert");
        let branch = novelforge_store::master_outline::MasterOutlineBranchRow {
            id: uuid::Uuid::now_v7(),
            parent_outline_id: outline.id,
            label: "主角黑化线".to_owned(),
            status: "Active".to_owned(),
            merged_from_branch_id: None,
            created_at: "2026-07-01T00:01:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline_branch_with_event(
            &pool, novel_id, &branch,
        )
        .await
        .expect("branch should insert");
        let branch_outline = novelforge_store::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: Some(branch.id),
            version: 2,
            title: "黑化线总纲".to_owned(),
            premise: "复仇方向".to_owned(),
            ending_anchor: "复仇结局".to_owned(),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:02:00Z".to_owned(),
            updated_at: "2026-07-01T00:02:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline(&pool, &branch_outline)
            .await
            .expect("branch outline should insert");
        let intervention_id = uuid::Uuid::now_v7();
        novelforge_store::interventions::insert_intervention(
            &pool,
            &novelforge_store::interventions::InterventionRow {
                id: intervention_id,
                novel_id,
                chapter_id: None,
                point: "branch_switch".to_owned(),
                label: "分支切换".to_owned(),
                description: "切换当前 active branch。".to_owned(),
                actions_json: r#"["switch_branch","reject"]"#.to_owned(),
                status: "pending".to_owned(),
                decision: None,
                decision_note: None,
                created_at: "2026-07-01T00:03:00Z".to_owned(),
                updated_at: "2026-07-01T00:03:00Z".to_owned(),
                resolved_at: None,
            },
        )
        .await
        .expect("intervention should insert");

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/{}/resolve",
                        novel_id.0, intervention_id
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(format!(
                        r#"{{"decision":"switch_branch","decision_note":"{{\"branch_id\":\"{}\"}}"}}"#,
                        branch.id
                    )))
                    .expect("request should build"),
            )
            .await
            .expect("resolve request should succeed");
        assert_eq!(response.status(), StatusCode::OK);

        let current_outline =
            novelforge_store::master_outline::load_active_master_outline(&pool, novel_id)
                .await
                .unwrap()
                .expect("active outline should exist");
        assert_eq!(current_outline.title, "黑化线总纲");
        assert_eq!(current_outline.branch_id, None);

        let branches =
            novelforge_store::master_outline::list_master_outline_branches(&pool, outline.id)
                .await
                .unwrap();
        assert_eq!(branches[0].status, "Merged");
        assert_eq!(branches[0].merged_from_branch_id, Some(branch.id));

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::MasterOutlineUpserted
                && event.payload_json["title"] == "黑化线总纲"
        }));
    }

    #[tokio::test]
    async fn publish_chapter_creates_character_change_interventions() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");
        let novel_uuid = uuid::Uuid::parse_str(novel_id).unwrap();
        let novel_id_value = novelforge_core::ids::NovelId(novel_uuid);
        novelforge_store::characters::upsert_character(
            &pool,
            &novelforge_store::characters::CharacterRow {
                id: uuid::Uuid::now_v7(),
                novel_id: novel_id_value,
                name: "林越".to_owned(),
                aliases_json: "[]".to_owned(),
                role: "protagonist".to_owned(),
                traits_json: "[]".to_owned(),
                relationships_json: r#"[{"target":"顾青","relation":"背叛"}]"#.to_owned(),
                arc_stage: "fallen".to_owned(),
                arc_beats_json: "[]".to_owned(),
                rule_bindings_json: "[]".to_owned(),
                first_appearance_chapter: Some(1),
                status: "dead".to_owned(),
                died_in_chapter: Some(5),
                updated_at: "2026-07-01T12:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let create_chapter_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/chapters"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"title":"第一章 余烬"}"#))
                    .expect("request should build"),
            )
            .await
            .expect("create chapter request should succeed");
        let body = to_bytes(create_chapter_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let chapter: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let chapter_id = chapter["chapter_id"]
            .as_str()
            .expect("chapter_id should exist");

        let update_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{novel_id}/chapters/{chapter_id}"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"content":"林越沉默地望向苏瑶。苏瑶冷静地说：必须去雷劫峰。林越扶住顾青。","status":"revising"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("update chapter request should succeed");
        assert_eq!(update_response.status(), StatusCode::OK);

        let publish_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{novel_id}/chapters/{chapter_id}/publish"
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("publish chapter request should succeed");
        assert_eq!(publish_response.status(), StatusCode::OK);

        let interventions_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/novels/{novel_id}/interventions?status=pending"
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("list interventions request should succeed");
        assert_eq!(interventions_response.status(), StatusCode::OK);
        let body = to_bytes(interventions_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let listed: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let interventions = listed["interventions"].as_array().unwrap();
        let character_intervention = interventions
            .iter()
            .find(|intervention| {
                intervention["point"] == "character_change"
                    && intervention["status"] == "pending"
                    && intervention["description"]
                        .as_str()
                        .is_some_and(|description| description.contains("林越"))
            })
            .expect("character change intervention should be listed");
        assert!(interventions.iter().any(|intervention| {
            intervention["point"] == "character_change"
                && intervention["status"] == "pending"
                && intervention["description"]
                    .as_str()
                    .is_some_and(|description| description.contains("林越"))
        }));
        assert!(character_intervention["description"]
            .as_str()
            .is_some_and(|description| description.contains("\"conflicts\"")));
        assert!(character_intervention["description"]
            .as_str()
            .is_some_and(|description| description.contains("人物已在第 5 章标记为死亡")));
        assert!(character_intervention["description"]
            .as_str()
            .is_some_and(|description| description
                .contains("关系字段冲突：顾青 已记录为“背叛”，候选为“扶住”")));

        let intervention_id = character_intervention["id"]
            .as_str()
            .expect("intervention should have id");
        let resolve_response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{novel_id}/interventions/{intervention_id}/resolve"
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"decision":"approve"}"#))
                    .expect("request should build"),
            )
            .await
            .expect("resolve character change request should succeed");
        assert_eq!(resolve_response.status(), StatusCode::OK);

        let characters = novelforge_store::characters::list_characters(
            &pool,
            novelforge_core::ids::NovelId(uuid::Uuid::parse_str(novel_id).unwrap()),
        )
        .await
        .unwrap();
        let lin_yue = characters
            .iter()
            .find(|character| character.name == "林越")
            .expect("approved character change should create Lin Yue");
        let traits: Vec<String> = serde_json::from_str(&lin_yue.traits_json).unwrap();
        assert!(traits.iter().any(|trait_name| trait_name == "沉默"));
        let relationships: Value = serde_json::from_str(&lin_yue.relationships_json).unwrap();
        assert!(relationships.as_array().is_some_and(|items| {
            items.iter().any(|relationship| {
                relationship["target"] == "苏瑶" && relationship["relation"] == "望向"
            })
        }));
    }

    #[tokio::test]
    async fn rejecting_character_change_keeps_character_bible_unchanged_with_note() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");
        let novel_uuid = uuid::Uuid::parse_str(novel_id).unwrap();
        let novel_id_value = novelforge_core::ids::NovelId(novel_uuid);
        novelforge_store::characters::upsert_character(
            &pool,
            &novelforge_store::characters::CharacterRow {
                id: uuid::Uuid::now_v7(),
                novel_id: novel_id_value,
                name: "林越".to_owned(),
                aliases_json: "[]".to_owned(),
                role: "protagonist".to_owned(),
                traits_json: r#"["冷静"]"#.to_owned(),
                relationships_json: "[]".to_owned(),
                arc_stage: "fallen".to_owned(),
                arc_beats_json: "[]".to_owned(),
                rule_bindings_json: "[]".to_owned(),
                first_appearance_chapter: Some(1),
                status: "active".to_owned(),
                died_in_chapter: None,
                updated_at: "2026-07-01T12:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let create_chapter_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/chapters"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"title":"第一章 余烬"}"#))
                    .expect("request should build"),
            )
            .await
            .expect("create chapter request should succeed");
        let body = to_bytes(create_chapter_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let chapter: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let chapter_id = chapter["chapter_id"]
            .as_str()
            .expect("chapter_id should exist");

        let update_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{novel_id}/chapters/{chapter_id}"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"content":"林越沉默地望向苏瑶。苏瑶冷静地说：必须去雷劫峰。","status":"revising"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("update chapter request should succeed");
        assert_eq!(update_response.status(), StatusCode::OK);

        let publish_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{novel_id}/chapters/{chapter_id}/publish"
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("publish chapter request should succeed");
        assert_eq!(publish_response.status(), StatusCode::OK);

        let interventions =
            novelforge_store::interventions::list_interventions_for_novel(&pool, novel_id_value)
                .await
                .unwrap();
        let intervention = interventions
            .iter()
            .find(|intervention| {
                intervention.point == "character_change"
                    && intervention.description.contains("\"name\":\"林越\"")
            })
            .expect("character change intervention should be stored");

        let resolve_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{novel_id}/interventions/{}/resolve",
                        intervention.id
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"decision":"reject","decision_note":"与人物卡既定状态冲突"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("reject character change request should succeed");
        assert_eq!(resolve_response.status(), StatusCode::OK);

        let characters = novelforge_store::characters::list_characters(&pool, novel_id_value)
            .await
            .unwrap();
        let lin_yue = characters
            .iter()
            .find(|character| character.name == "林越")
            .expect("existing Lin Yue should remain");
        let traits: Vec<String> = serde_json::from_str(&lin_yue.traits_json).unwrap();
        assert_eq!(traits, vec!["冷静"]);
        let relationships: Value = serde_json::from_str(&lin_yue.relationships_json).unwrap();
        assert!(relationships.as_array().is_some_and(Vec::is_empty));

        let resolved =
            novelforge_store::interventions::list_interventions_for_novel(&pool, novel_id_value)
                .await
                .unwrap();
        let resolved_intervention = resolved
            .iter()
            .find(|row| row.id == intervention.id)
            .expect("resolved intervention should remain queryable");
        assert_eq!(resolved_intervention.status, "resolved");
        assert_eq!(resolved_intervention.decision.as_deref(), Some("reject"));
        assert_eq!(
            resolved_intervention.decision_note.as_deref(),
            Some("与人物卡既定状态冲突")
        );

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id_value)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::InterventionUpserted
                && event.payload_json["decision"] == "reject"
                && event.payload_json["decision_note"] == "与人物卡既定状态冲突"
        }));
    }

    #[tokio::test]
    async fn approving_character_change_can_select_fields_to_merge() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();
        let character_id = uuid::Uuid::now_v7();
        novelforge_store::characters::upsert_character(
            &pool,
            &novelforge_store::characters::CharacterRow {
                id: character_id,
                novel_id,
                name: "林越".to_owned(),
                aliases_json: "[]".to_owned(),
                role: "protagonist".to_owned(),
                traits_json: r#"["冷静"]"#.to_owned(),
                relationships_json: r#"[{"target":"苏瑶","relation":"盟友"}]"#.to_owned(),
                arc_stage: "fallen".to_owned(),
                arc_beats_json: "[]".to_owned(),
                rule_bindings_json: "[]".to_owned(),
                first_appearance_chapter: Some(1),
                status: "active".to_owned(),
                died_in_chapter: None,
                updated_at: "2026-07-01T12:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let intervention = novelforge_store::interventions::InterventionRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            chapter_id: None,
            point: "character_change".to_owned(),
            label: "人物变更".to_owned(),
            description:
                r#"审阅人物库更新建议：{"name":"林越","traits":["沉默","暴躁"],"relationships":[{"target":"顾青","relation":"扶住"},{"target":"苏瑶","relation":"质问"}]}"#
                    .to_owned(),
            actions_json: r#"["approve","reject"]"#.to_owned(),
            status: "pending".to_owned(),
            decision: None,
            decision_note: None,
            created_at: "2026-07-01T12:01:00Z".to_owned(),
            updated_at: "2026-07-01T12:01:00Z".to_owned(),
            resolved_at: None,
        };
        novelforge_store::interventions::insert_intervention(&pool, &intervention)
            .await
            .unwrap();

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/{}/resolve",
                        novel_id.0, intervention.id
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"decision":"approve","decision_note":"{\"include_traits\":true,\"include_relationships\":true,\"selected_traits\":[\"沉默\"],\"selected_relationship_targets\":[\"顾青\"],\"conflict_resolutions\":[{\"category\":\"关系字段\",\"resolution\":\"use_candidate\"}]}"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("approve character change request should succeed");
        assert_eq!(response.status(), StatusCode::OK);

        let character = novelforge_store::characters::load_character(&pool, novel_id, character_id)
            .await
            .unwrap()
            .expect("character should remain");
        let traits: Vec<String> = serde_json::from_str(&character.traits_json).unwrap();
        assert_eq!(traits, vec!["冷静", "沉默"]);
        let relationships: Value = serde_json::from_str(&character.relationships_json).unwrap();
        assert_eq!(
            relationships,
            serde_json::json!([
                { "target": "苏瑶", "relation": "盟友" },
                { "target": "顾青", "relation": "扶住" }
            ])
        );

        let resolved =
            novelforge_store::interventions::list_interventions_for_novel(&pool, novel_id)
                .await
                .unwrap();
        let resolved_intervention = resolved
            .iter()
            .find(|row| row.id == intervention.id)
            .expect("resolved intervention should remain queryable");
        let decision_note: Value = serde_json::from_str(
            resolved_intervention
                .decision_note
                .as_deref()
                .expect("decision note should be stored"),
        )
        .unwrap();
        assert_eq!(
            decision_note["conflict_resolutions"],
            serde_json::json!([{ "category": "关系字段", "resolution": "use_candidate" }])
        );

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::InterventionUpserted
                && event.payload_json["decision_note"]
                    .as_str()
                    .is_some_and(|note| note.contains("conflict_resolutions"))
        }));
        let character_event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::CharacterUpserted
            })
            .expect("approved character change should write a character domain event");
        assert_eq!(character_event.payload_json["name"], "林越");
        assert_eq!(
            character_event.payload_json["traits"],
            serde_json::json!(["冷静", "沉默"])
        );
        assert_eq!(
            character_event.payload_json["relationships"],
            serde_json::json!([
                { "target": "苏瑶", "relation": "盟友" },
                { "target": "顾青", "relation": "扶住" }
            ])
        );
    }

    #[tokio::test]
    async fn chapter_revision_hunk_route_accepts_or_reverts_content_segment() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");

        let create_chapter_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/chapters"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"title":"第一章 余烬"}"#))
                    .expect("request should build"),
            )
            .await
            .expect("create chapter request should succeed");
        let body = to_bytes(create_chapter_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let chapter: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let chapter_id = chapter["chapter_id"]
            .as_str()
            .expect("chapter_id should exist");

        let update_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{novel_id}/chapters/{chapter_id}"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"content":"林越低声说，自己还有退路。山风吹过。","status":"revising"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("update chapter request should succeed");
        assert_eq!(update_response.status(), StatusCode::OK);

        let accept_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{novel_id}/chapters/{chapter_id}/revision-hunks"
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"hunk_id":"hunk-1","before":"自己还有退路","after":"自己已经没有退路","action":"accept"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("accept hunk request should succeed");
        assert_eq!(accept_response.status(), StatusCode::OK);
        let body = to_bytes(accept_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let accepted: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(accepted["hunk_id"], "hunk-1");
        assert_eq!(accepted["action"], "accept");
        assert_eq!(
            accepted["content"],
            "林越低声说，自己已经没有退路。山风吹过。"
        );

        let revert_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{novel_id}/chapters/{chapter_id}/revision-hunks"
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"hunk_id":"hunk-1","before":"自己还有退路","after":"自己已经没有退路","action":"revert"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("revert hunk request should succeed");
        assert_eq!(revert_response.status(), StatusCode::OK);
        let body = to_bytes(revert_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let reverted: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(reverted["hunk_id"], "hunk-1");
        assert_eq!(reverted["action"], "revert");
        assert_eq!(reverted["content"], "林越低声说，自己还有退路。山风吹过。");

        let novel_id = novelforge_core::ids::NovelId(uuid::Uuid::parse_str(novel_id).unwrap());
        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let chapter_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type == novelforge_core::events::DomainEventType::ChapterUpserted
            })
            .collect();
        let revision_hunk_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type == novelforge_core::events::DomainEventType::RevisionHunkApplied
            })
            .collect();

        assert_eq!(chapter_events.len(), 4);
        assert_eq!(revision_hunk_events.len(), 2);
        assert_eq!(revision_hunk_events[0].payload_json["hunk_id"], "hunk-1");
        assert_eq!(revision_hunk_events[0].payload_json["action"], "accept");
        assert_eq!(revision_hunk_events[1].payload_json["action"], "revert");
        assert_eq!(
            chapter_events[2].payload_json["content"],
            "林越低声说，自己已经没有退路。山风吹过。"
        );
        assert_eq!(
            chapter_events[3].payload_json["content"],
            "林越低声说，自己还有退路。山风吹过。"
        );
    }

    #[tokio::test]
    async fn series_foundation_routes_save_outline_world_and_characters() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");

        let outline_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{novel_id}/outline"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"九霄之巅","premise":"废柴少年踏上巅峰","ending_anchor":"主角站在九霄之巅","arcs":[{"index":1,"title":"深渊觉醒","summary":"废柴现世到传承觉醒","chapter_range_start":1,"chapter_range_end":15,"status":"Draft","beats":[{"beat_type":"Setup","chapter_slot":1,"anchored":true,"intensity":0.3,"summary":"废柴现世","constraints":[{"kind":"MustHappen","description":"主角被抛弃","params":{}}],"foreshadowing":[],"character_refs":[{"ByRole":"protagonist"}],"plotlines":[],"dependencies":[],"sort_order":0}]}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("outline request should succeed");
        assert_eq!(outline_response.status(), StatusCode::OK);
        let body = to_bytes(outline_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let outline: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(outline["title"], "九霄之巅");
        assert_eq!(outline["arcs"][0]["beats"][0]["beat_type"], "Setup");

        let world_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{novel_id}/world-bible"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"settings":[{"kind":"power","name":"修仙体系"}],"rules":[{"id":"rule-1","description":"封印灵根突破消耗寿命"}],"locations":[{"name":"九霄大陆"}],"timeline":[{"name":"宗门割据"}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("world request should succeed");
        assert_eq!(world_response.status(), StatusCode::OK);
        let body = to_bytes(world_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let world: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(world["rules"][0]["id"], "rule-1");

        let character_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/characters"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"name":"林越","aliases":["林少"],"role":"protagonist","traits":["骄傲"],"relationships":[{"target":"林家","kind":"仇敌"}],"arc_stage":"awakening","arc_beats":[],"rule_bindings":[],"first_appearance_chapter":1,"status":"active"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("character request should succeed");
        assert_eq!(character_response.status(), StatusCode::CREATED);

        let list_characters_response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{novel_id}/characters"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("list characters request should succeed");
        assert_eq!(list_characters_response.status(), StatusCode::OK);
        let body = to_bytes(list_characters_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let characters: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(characters["characters"][0]["name"], "林越");
        assert_eq!(characters["characters"][0]["aliases"][0], "林少");
    }

    #[tokio::test]
    async fn guided_setup_route_creates_outline_world_and_characters() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");

        let setup_response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/guided-setup/complete"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"premise":"林越被家族抛弃后觉醒封印灵根","ending_anchor":"站在九霄之巅","characters":[{"name":"林越","aliases":[],"role":"protagonist","traits":["骄傲"],"relationships":[],"arc_stage":"awakening","arc_beats":[],"rule_bindings":[],"first_appearance_chapter":1,"status":"active"}],"world_bible":{"settings":[{"kind":"power","name":"修仙体系"}],"rules":[{"id":"rule-1","description":"强行突破消耗寿命"}],"locations":[],"timeline":[]},"arcs":[{"index":1,"title":"深渊觉醒","summary":"废柴现世到传承觉醒","chapter_range_start":1,"chapter_range_end":15,"status":"Draft","beats":[]}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("guided setup request should succeed");
        let status = setup_response.status();
        let body = to_bytes(setup_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        assert_eq!(
            status,
            StatusCode::CREATED,
            "guided setup response body: {}",
            String::from_utf8_lossy(&body)
        );
        let setup: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(setup["outline"]["premise"], "林越被家族抛弃后觉醒封印灵根");
        assert_eq!(setup["world_bible"]["rules"][0]["id"], "rule-1");
        assert_eq!(setup["characters"][0]["name"], "林越");
        assert_eq!(setup["initial_cross_validation"]["finding_count"], 0);
        assert_eq!(
            setup["initial_cross_validation"]["findings"],
            serde_json::json!([])
        );

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novelforge_core::ids::NovelId(
                novel_id.parse().expect("novel id should parse"),
            ))
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::MasterOutlineUpserted
        }));
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::WorldBibleUpserted
        }));
        let character_event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::CharacterUpserted
            })
            .expect("guided setup should write a character event");
        assert_eq!(character_event.payload_json["name"], "林越");
        assert_eq!(
            character_event.payload_json["traits"],
            serde_json::json!(["骄傲"])
        );
        assert_eq!(
            character_event.payload_json["rule_bindings"],
            serde_json::json!([])
        );
    }

    #[tokio::test]
    async fn guided_setup_route_returns_initial_cross_validation_findings() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");

        let setup_response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/guided-setup/complete"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"premise":"林越被家族抛弃后觉醒封印灵根","ending_anchor":"站在九霄之巅","characters":[],"world_bible":{"settings":[],"rules":[],"locations":[],"timeline":[]},"arcs":[{"index":1,"title":"深渊觉醒","summary":"废柴现世到传承觉醒","chapter_range_start":1,"chapter_range_end":15,"status":"Draft","beats":[{"beat_type":"Setup","chapter_slot":1,"anchored":true,"intensity":0.5,"summary":"深渊传承","constraints":[{"kind":"MustHappen","description":"护法者见证传承","params":{}}],"foreshadowing":[],"character_refs":[],"plotlines":[],"dependencies":[],"sort_order":1}]}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("guided setup request should succeed");
        let status = setup_response.status();
        let body = to_bytes(setup_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        assert_eq!(
            status,
            StatusCode::CREATED,
            "guided setup response body: {}",
            String::from_utf8_lossy(&body)
        );
        let setup: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(setup["initial_cross_validation"]["finding_count"], 1);
        assert_eq!(
            setup["initial_cross_validation"]["findings"][0]["severity"],
            "fatal"
        );
        assert_eq!(
            setup["initial_cross_validation"]["findings"][0]["category"],
            "BeatMissed"
        );
        assert_eq!(
            setup["initial_cross_validation"]["findings"][0]["message"],
            "缺少必须发生事件：护法者见证传承"
        );
    }

    #[tokio::test]
    async fn guided_setup_defer_cross_validation_creates_pending_intervention() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/guided-setup/defer-cross-validation",
                        novel_id.0
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"severity":"fatal","category":"BeatMissed","message":"缺少必须发生事件：护法者见证传承"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("defer cross validation request should succeed");

        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        assert_eq!(
            status,
            StatusCode::CREATED,
            "defer response body: {}",
            String::from_utf8_lossy(&body)
        );
        let deferred: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(deferred["point"], "cross_entity_validation");
        assert_eq!(deferred["status"], "pending");
        assert_eq!(deferred["actions"], serde_json::json!(["modify", "ignore"]));

        let rows = novelforge_store::interventions::list_interventions_for_novel(&pool, novel_id)
            .await
            .unwrap();
        let row = rows
            .iter()
            .find(|row| row.point == "cross_entity_validation")
            .expect("deferred finding should be stored");
        assert_eq!(row.status, "pending");
        assert!(row.description.contains("缺少必须发生事件"));

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::InterventionUpserted
                && event.payload_json["point"] == "cross_entity_validation"
        }));
    }

    #[tokio::test]
    async fn guided_setup_draft_roundtrips_for_recovery() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();

        let save_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{}/guided-setup/draft", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"current_step":"world","draft":{"premise":"废柴觉醒封印灵根","characters":"主角林越，护法者未定"}}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("save guided setup draft request should succeed");
        let status = save_response.status();
        let body = to_bytes(save_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        assert_eq!(
            status,
            StatusCode::OK,
            "save draft response body: {}",
            String::from_utf8_lossy(&body)
        );
        let saved: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(saved["current_step"], "world");
        assert_eq!(saved["draft"]["premise"], "废柴觉醒封印灵根");

        let get_response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{}/guided-setup/draft", novel_id.0))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("get guided setup draft request should succeed");
        assert_eq!(get_response.status(), StatusCode::OK);
        let body = to_bytes(get_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let loaded: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(loaded["current_step"], "world");
        assert_eq!(loaded["draft"]["characters"], "主角林越，护法者未定");

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::GuidedSetupDraftUpserted
                && event.payload_json["current_step"] == "world"
        }));
    }

    #[tokio::test]
    async fn upsert_world_bible_records_domain_event() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();

        let response = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{}/world-bible", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"settings":[{"name":"修仙体系","category":"power"}],"rules":[{"id":"rule-1","description":"强行突破消耗寿命"}],"locations":[],"timeline":[]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("world bible request should succeed");
        assert_eq!(response.status(), StatusCode::OK);

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::WorldBibleUpserted
            })
            .expect("world bible upsert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["version"], 1);
        assert_eq!(event.payload_json["rules"][0]["id"], "rule-1");
    }

    #[tokio::test]
    async fn upsert_world_bible_auto_binds_matching_rule_to_master_beat() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();

        let outline_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{}/outline", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"九霄之巅","premise":"废柴少年踏上巅峰","ending_anchor":"主角站在九霄之巅","arcs":[{"index":1,"title":"深渊觉醒","summary":"废柴现世到传承觉醒","chapter_range_start":1,"chapter_range_end":15,"status":"Draft","beats":[{"beat_type":"Setup","chapter_slot":1,"anchored":true,"intensity":0.3,"summary":"主角获得传承并承担代价","constraints":[],"foreshadowing":[],"character_refs":[{"ByRole":"protagonist"}],"plotlines":[],"dependencies":[],"sort_order":0}]}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("outline request should succeed");
        assert_eq!(outline_response.status(), StatusCode::OK);

        let response = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{}/world-bible", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"settings":[],"rules":[{"id":"rule-1","description":"传承代价","scope":"Hard","breakable":true,"break_condition":"燃烧十年寿元","forbidden_text":"无代价传承","auto_bind_beats":true}],"locations":[],"timeline":[]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("world bible request should succeed");
        assert_eq!(response.status(), StatusCode::OK);

        let outline = novelforge_store::master_outline::load_active_master_outline(&pool, novel_id)
            .await
            .unwrap()
            .expect("outline should exist");
        let arcs = novelforge_store::master_outline::list_arcs(&pool, outline.id)
            .await
            .unwrap();
        let beats = novelforge_store::master_outline::list_master_beats(&pool, arcs[0].id)
            .await
            .unwrap();
        let constraints: Value = serde_json::from_str(&beats[0].constraints_json).unwrap();
        let bound_rule = constraints
            .as_array()
            .unwrap()
            .iter()
            .find(|constraint| {
                constraint["kind"].as_str() == Some("WorldRule(rule-1)")
                    && constraint["description"].as_str() == Some("传承代价")
            })
            .expect("auto-bound world rule constraint should exist");

        assert_eq!(bound_rule["params"]["auto_bound"], true);
        assert_eq!(bound_rule["params"]["forbidden_text"], "无代价传承");
        assert_eq!(bound_rule["params"]["breakable"], true);
        assert_eq!(bound_rule["params"]["break_condition"], "燃烧十年寿元");

        let snapshots =
            novelforge_store::master_outline::list_master_outline_snapshots(&pool, outline.id)
                .await
                .unwrap();
        let snapshot = snapshots
            .iter()
            .find(|snapshot| snapshot.snapshot_type == "auto_world_rule_bind")
            .expect("auto-bound world rule should create an outline snapshot");
        let snapshot_json: Value =
            serde_json::from_str(&snapshot.outline_json).expect("snapshot should contain JSON");
        let snapshot_constraints = &snapshot_json["outline"]["arcs"][0]["beats"][0]["constraints"];
        assert!(snapshot_constraints
            .as_array()
            .unwrap()
            .iter()
            .any(
                |constraint| constraint["kind"].as_str() == Some("WorldRule(rule-1)")
                    && constraint["description"].as_str() == Some("传承代价")
            ));
        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        let snapshot_event = events
            .iter()
            .find(|event| {
                event.event_type
                    == novelforge_core::events::DomainEventType::MasterOutlineSnapshotUpserted
                    && event.payload_json["snapshot_type"] == "auto_world_rule_bind"
            })
            .expect("auto-bound world rule should record a snapshot domain event");
        assert_eq!(
            snapshot_event.payload_json["outline"]["outline"]["arcs"][0]["beats"][0]["constraints"]
                [0]["kind"],
            "WorldRule(rule-1)"
        );
    }

    #[tokio::test]
    async fn next_plan_pauses_for_auto_bound_world_rule_required_dead_character() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();
        let dead_character_id = uuid::Uuid::now_v7();

        let outline_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{}/outline", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"九霄之巅","premise":"废柴少年踏上巅峰","ending_anchor":"主角站在九霄之巅","arcs":[{"index":1,"title":"深渊觉醒","summary":"废柴现世到传承觉醒","chapter_range_start":1,"chapter_range_end":15,"status":"Draft","beats":[{"beat_type":"Setup","chapter_slot":1,"anchored":true,"intensity":0.3,"summary":"主角获得传承并承担代价","constraints":[],"foreshadowing":[],"character_refs":[{"ByRole":"protagonist"}],"plotlines":[],"dependencies":[],"sort_order":0}]}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("outline request should succeed");
        assert_eq!(outline_response.status(), StatusCode::OK);

        novelforge_store::characters::upsert_character_with_event(
            &pool,
            &novelforge_store::characters::CharacterRow {
                id: dead_character_id,
                novel_id,
                name: "苏长老".to_owned(),
                aliases_json: "[]".to_owned(),
                role: "mentor".to_owned(),
                traits_json: "[]".to_owned(),
                relationships_json: "[]".to_owned(),
                arc_stage: "past".to_owned(),
                arc_beats_json: "[]".to_owned(),
                rule_bindings_json: "[]".to_owned(),
                first_appearance_chapter: Some(1),
                status: "dead".to_owned(),
                died_in_chapter: Some(25),
                updated_at: "2026-07-01T12:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let world_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{}/world-bible", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(format!(
                        r#"{{"settings":[],"rules":[{{"id":"rule-1","description":"传承代价","scope":"Hard","breakable":true,"auto_bind_beats":true,"requires_characters":[{{"character_id":"{}","role_description":"护法者","must_be_alive":true}}]}}],"locations":[],"timeline":[]}}"#,
                        dead_character_id
                    )))
                    .expect("request should build"),
            )
            .await
            .expect("world bible request should succeed");
        assert_eq!(world_response.status(), StatusCode::OK);

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{}/chapters/next-plan", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"human_intervention_required":false}"#))
                    .expect("request should build"),
            )
            .await
            .expect("plan request should succeed");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let plan: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(plan["stages"], serde_json::json!(["paused_for_human"]));
        assert!(plan["pending_intervention"]["description"]
            .as_str()
            .unwrap()
            .contains("苏长老"));
        assert!(plan["pending_intervention"]["description"]
            .as_str()
            .unwrap()
            .contains("传承代价"));
    }

    #[tokio::test]
    async fn upsert_master_outline_records_domain_event() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();

        let response = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{}/outline", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"九霄之巅","premise":"废柴少年踏上巅峰","ending_anchor":"主角站在九霄之巅","arcs":[{"index":1,"title":"深渊觉醒","summary":"废柴现世到传承觉醒","chapter_range_start":1,"chapter_range_end":15,"status":"Draft","beats":[{"beat_type":"Setup","chapter_slot":1,"anchored":true,"intensity":0.3,"summary":"废柴现世","constraints":[{"kind":"MustHappen","description":"主角被抛弃","params":{}}],"foreshadowing":[],"character_refs":[{"ByRole":"protagonist"}],"plotlines":[],"dependencies":[],"sort_order":0}]}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("outline request should succeed");
        assert_eq!(response.status(), StatusCode::OK);

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::MasterOutlineUpserted
            })
            .expect("master outline upsert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["title"], "九霄之巅");
        assert_eq!(
            event.payload_json["arcs"][0]["beats"][0]["summary"],
            "废柴现世"
        );
    }

    #[tokio::test]
    async fn upsert_master_outline_persists_reordered_beats() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();

        let initial = r#"{"title":"九霄之巅","premise":"废柴少年踏上巅峰","ending_anchor":"主角站在九霄之巅","arcs":[{"index":1,"title":"深渊觉醒","summary":"废柴现世到传承觉醒","chapter_range_start":1,"chapter_range_end":15,"status":"Draft","beats":[{"beat_type":"Setup","chapter_slot":1,"anchored":true,"intensity":0.3,"summary":"废柴现世","constraints":[],"foreshadowing":[],"character_refs":[],"plotlines":[],"dependencies":[],"sort_order":0},{"beat_type":"Choice","chapter_slot":2,"anchored":true,"intensity":0.5,"summary":"选择黑化支线","constraints":[],"foreshadowing":[],"character_refs":[],"plotlines":[],"dependencies":[],"sort_order":1}]}]}"#;
        let reordered = r#"{"title":"九霄之巅","premise":"废柴少年踏上巅峰","ending_anchor":"主角站在九霄之巅","arcs":[{"index":1,"title":"深渊觉醒","summary":"废柴现世到传承觉醒","chapter_range_start":1,"chapter_range_end":15,"status":"Draft","beats":[{"beat_type":"Choice","chapter_slot":2,"anchored":true,"intensity":0.5,"summary":"选择黑化支线","constraints":[],"foreshadowing":[],"character_refs":[],"plotlines":[],"dependencies":[],"sort_order":0},{"beat_type":"Setup","chapter_slot":1,"anchored":true,"intensity":0.3,"summary":"废柴现世","constraints":[],"foreshadowing":[],"character_refs":[],"plotlines":[],"dependencies":[],"sort_order":1}]}]}"#;

        for body in [initial, reordered] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("PUT")
                        .uri(format!("/api/novels/{}/outline", novel_id.0))
                        .header("content-type", "application/json")
                        .header("x-novelforge-session", "local-dev-token")
                        .body(Body::from(body))
                        .expect("request should build"),
                )
                .await
                .expect("outline upsert should succeed");
            assert_eq!(response.status(), StatusCode::OK);
        }

        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{}/outline", novel_id.0))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("outline get should succeed");
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let outline: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(outline["version"], 2);
        assert_eq!(outline["arcs"][0]["beats"][0]["summary"], "选择黑化支线");
        assert_eq!(outline["arcs"][0]["beats"][0]["sort_order"], 0);
        assert_eq!(outline["arcs"][0]["beats"][1]["summary"], "废柴现世");
        assert_eq!(outline["arcs"][0]["beats"][1]["sort_order"], 1);

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::MasterOutlineUpserted
                && event.payload_json["version"] == 2
                && event.payload_json["arcs"][0]["beats"][0]["summary"] == "选择黑化支线"
        }));
    }

    #[tokio::test]
    async fn master_outline_branch_merge_route_updates_status_and_records_event() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();
        let outline = novelforge_store::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: None,
            version: 1,
            title: "九霄之巅".to_owned(),
            premise: "废柴少年踏上巅峰".to_owned(),
            ending_anchor: "主角站在九霄之巅".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline(&pool, &outline)
            .await
            .unwrap();
        let branch = novelforge_store::master_outline::MasterOutlineBranchRow {
            id: uuid::Uuid::now_v7(),
            parent_outline_id: outline.id,
            label: "主角黑化线".to_owned(),
            status: "Active".to_owned(),
            merged_from_branch_id: None,
            created_at: "2026-07-01T00:01:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline_branch_with_event(
            &pool, novel_id, &branch,
        )
        .await
        .unwrap();
        let branch_outline = novelforge_store::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: Some(branch.id),
            version: 2,
            title: "九霄之巅：黑化线".to_owned(),
            premise: "废柴少年踏上复仇线".to_owned(),
            ending_anchor: "主角以复仇代价登顶".to_owned(),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:02:00Z".to_owned(),
            updated_at: "2026-07-01T00:02:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline(&pool, &branch_outline)
            .await
            .unwrap();
        let branch_arc = novelforge_store::master_outline::ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: branch_outline.id,
            arc_index: 1,
            title: "黑化复仇".to_owned(),
            summary: "主角主动复仇".to_owned(),
            chapter_range_start: Some(16),
            chapter_range_end: Some(30),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:03:00Z".to_owned(),
            updated_at: "2026-07-01T00:03:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_arc(&pool, &branch_arc)
            .await
            .unwrap();

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/outline/branches/{}/merge",
                        novel_id.0, branch.id
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("merge request should succeed");
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(json["id"], branch.id.to_string());
        assert_eq!(json["status"], "Merged");
        assert_eq!(json["merged_from_branch_id"], branch.id.to_string());

        let branches =
            novelforge_store::master_outline::list_master_outline_branches(&pool, outline.id)
                .await
                .unwrap();
        assert_eq!(branches[0].status, "Merged");

        let outline_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{}/outline", novel_id.0))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("outline request should succeed");
        assert_eq!(outline_response.status(), StatusCode::OK);
        let body = to_bytes(outline_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let outline_json: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(outline_json["title"], "九霄之巅：黑化线");
        assert_eq!(outline_json["arcs"][0]["title"], "黑化复仇");

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let branch_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type
                    == novelforge_core::events::DomainEventType::MasterOutlineBranchUpserted
            })
            .collect();
        assert_eq!(branch_events.len(), 2);
        assert_eq!(branch_events[1].payload_json["status"], "Merged");
    }

    #[tokio::test]
    async fn master_outline_branch_create_route_forks_active_outline_tree() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();
        let outline = novelforge_store::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: None,
            version: 1,
            title: "九霄之巅".to_owned(),
            premise: "废柴少年踏上巅峰".to_owned(),
            ending_anchor: "主角站在九霄之巅".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline(&pool, &outline)
            .await
            .unwrap();
        let arc = novelforge_store::master_outline::ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: outline.id,
            arc_index: 1,
            title: "深渊觉醒".to_owned(),
            summary: "废柴现世到传承觉醒".to_owned(),
            chapter_range_start: Some(1),
            chapter_range_end: Some(15),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_arc(&pool, &arc)
            .await
            .unwrap();
        let beat = novelforge_store::master_outline::MasterBeatRow {
            id: uuid::Uuid::now_v7(),
            arc_id: arc.id,
            beat_type: "Setup".to_owned(),
            chapter_slot: Some(1),
            anchored: true,
            intensity: 0.5,
            summary: "废柴现世".to_owned(),
            constraints_json: r#"[{"kind":"MustHappen","description":"主角被抛弃"}]"#.to_owned(),
            foreshadowing_json: "[]".to_owned(),
            character_refs_json: "[]".to_owned(),
            plotlines_json: "[]".to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 1,
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_beat(&pool, &beat)
            .await
            .unwrap();

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{}/outline/branches", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"label":"主角黑化线"}"#))
                    .expect("request should build"),
            )
            .await
            .expect("create branch request should succeed");
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(json["label"], "主角黑化线");
        assert_eq!(json["status"], "Active");

        let branch_id = uuid::Uuid::parse_str(json["id"].as_str().unwrap()).unwrap();
        let branch_outline = novelforge_store::master_outline::load_master_outline_by_branch_id(
            &pool, novel_id, branch_id,
        )
        .await
        .unwrap();
        assert_eq!(branch_outline.branch_id, Some(branch_id));
        assert_eq!(branch_outline.title, "九霄之巅");
        let branch_arcs = novelforge_store::master_outline::list_arcs(&pool, branch_outline.id)
            .await
            .unwrap();
        assert_eq!(branch_arcs[0].title, "深渊觉醒");
        let branch_beats =
            novelforge_store::master_outline::list_master_beats(&pool, branch_arcs[0].id)
                .await
                .unwrap();
        assert_eq!(branch_beats[0].summary, "废柴现世");
    }

    #[tokio::test]
    async fn master_outline_branch_selected_merge_route_applies_chosen_diff_items() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();
        let outline = novelforge_store::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: None,
            version: 1,
            title: "九霄之巅".to_owned(),
            premise: "废柴少年踏上巅峰".to_owned(),
            ending_anchor: "主角站在九霄之巅".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline(&pool, &outline)
            .await
            .unwrap();
        let main_arc = novelforge_store::master_outline::ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: outline.id,
            arc_index: 1,
            title: "深渊觉醒".to_owned(),
            summary: "废柴现世到传承觉醒".to_owned(),
            chapter_range_start: Some(1),
            chapter_range_end: Some(15),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:00:30Z".to_owned(),
            updated_at: "2026-07-01T00:00:30Z".to_owned(),
        };
        novelforge_store::master_outline::insert_arc(&pool, &main_arc)
            .await
            .unwrap();
        let main_beat = novelforge_store::master_outline::MasterBeatRow {
            id: uuid::Uuid::now_v7(),
            arc_id: main_arc.id,
            beat_type: "Setup".to_owned(),
            chapter_slot: Some(1),
            anchored: true,
            intensity: 0.3,
            summary: "废柴现世".to_owned(),
            constraints_json:
                r#"[{"kind":"MustHappen","description":"主角被抛弃","params":{"cost":"寿命","place":"后山"}}]"#
                    .to_owned(),
            foreshadowing_json: r#"[{"kind":"Plant","description":"黑剑低鸣"}]"#.to_owned(),
            character_refs_json: r#"[{"ByRole":"protagonist"}]"#.to_owned(),
            plotlines_json: r#"["awakening"]"#.to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 0,
            created_at: "2026-07-01T00:00:40Z".to_owned(),
            updated_at: "2026-07-01T00:00:40Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_beat(&pool, &main_beat)
            .await
            .unwrap();
        let branch = novelforge_store::master_outline::MasterOutlineBranchRow {
            id: uuid::Uuid::now_v7(),
            parent_outline_id: outline.id,
            label: "主角黑化线".to_owned(),
            status: "Active".to_owned(),
            merged_from_branch_id: None,
            created_at: "2026-07-01T00:01:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline_branch_with_event(
            &pool, novel_id, &branch,
        )
        .await
        .unwrap();
        let branch_outline = novelforge_store::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: Some(branch.id),
            version: 2,
            title: "九霄之巅：黑化线".to_owned(),
            premise: "废柴少年踏上复仇线".to_owned(),
            ending_anchor: "主角以复仇代价登顶".to_owned(),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:02:00Z".to_owned(),
            updated_at: "2026-07-01T00:02:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline(&pool, &branch_outline)
            .await
            .unwrap();
        let branch_arc = novelforge_store::master_outline::ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: branch_outline.id,
            arc_index: 1,
            title: "黑化复仇".to_owned(),
            summary: "主角主动复仇".to_owned(),
            chapter_range_start: Some(16),
            chapter_range_end: Some(30),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:03:00Z".to_owned(),
            updated_at: "2026-07-01T00:03:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_arc(&pool, &branch_arc)
            .await
            .unwrap();
        let branch_beat = novelforge_store::master_outline::MasterBeatRow {
            id: uuid::Uuid::now_v7(),
            arc_id: branch_arc.id,
            beat_type: "Twist".to_owned(),
            chapter_slot: Some(2),
            anchored: true,
            intensity: 0.3,
            summary: "主角主动复仇".to_owned(),
            constraints_json:
                r#"[{"kind":"MustHappen","description":"不再被动受辱","params":{"cost":"灵力","place":"后山"}}]"#
                    .to_owned(),
            foreshadowing_json: r#"[{"kind":"Payoff","description":"黑剑认主"}]"#.to_owned(),
            character_refs_json: r#"[{"ByRole":"antagonist"}]"#.to_owned(),
            plotlines_json: r#"["revenge"]"#.to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 0,
            created_at: "2026-07-01T00:03:10Z".to_owned(),
            updated_at: "2026-07-01T00:03:10Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_beat(&pool, &branch_beat)
            .await
            .unwrap();
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/outline/branches/{}/merge-selected",
                        novel_id.0, branch.id
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"selections":[{"kind":"outline_title","label":"总纲标题","decision":"use_branch"},{"kind":"beat_summary","label":"Arc 1 / Beat 1","decision":"use_branch"},{"kind":"beat_type","label":"Arc 1 / Beat 1","decision":"use_branch"},{"kind":"beat_chapter_slot","label":"Arc 1 / Beat 1","decision":"use_branch"},{"kind":"beat_constraints","label":"Arc 1 / Beat 1","decision":"use_branch"}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("selected merge request should succeed");
        assert_eq!(response.status(), StatusCode::OK);

        let outline_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{}/outline", novel_id.0))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("outline request should succeed");
        let body = to_bytes(outline_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let outline_json: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(outline_json["title"], "九霄之巅：黑化线");
        assert_eq!(outline_json["arcs"][0]["title"], "深渊觉醒");
        assert_eq!(
            outline_json["arcs"][0]["beats"][0]["summary"],
            "主角主动复仇"
        );
        assert_eq!(outline_json["arcs"][0]["beats"][0]["beat_type"], "Twist");
        assert_eq!(outline_json["arcs"][0]["beats"][0]["chapter_slot"], 2);
        assert_eq!(
            outline_json["arcs"][0]["beats"][0]["constraints"][0]["description"],
            "不再被动受辱"
        );
        assert_eq!(
            outline_json["arcs"][0]["beats"][0]["foreshadowing"][0]["description"],
            "黑剑低鸣"
        );
    }

    #[tokio::test]
    async fn master_outline_branch_list_route_returns_diff_summary() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();
        let outline = novelforge_store::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: None,
            version: 1,
            title: "九霄之巅".to_owned(),
            premise: "废柴少年踏上巅峰".to_owned(),
            ending_anchor: "主角站在九霄之巅".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline(&pool, &outline)
            .await
            .unwrap();
        let main_arc = novelforge_store::master_outline::ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: outline.id,
            arc_index: 1,
            title: "深渊觉醒".to_owned(),
            summary: "废柴现世到传承觉醒".to_owned(),
            chapter_range_start: Some(1),
            chapter_range_end: Some(15),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:00:30Z".to_owned(),
            updated_at: "2026-07-01T00:00:30Z".to_owned(),
        };
        novelforge_store::master_outline::insert_arc(&pool, &main_arc)
            .await
            .unwrap();
        let main_beat = novelforge_store::master_outline::MasterBeatRow {
            id: uuid::Uuid::now_v7(),
            arc_id: main_arc.id,
            beat_type: "Setup".to_owned(),
            chapter_slot: Some(1),
            anchored: true,
            intensity: 0.3,
            summary: "废柴现世".to_owned(),
            constraints_json:
                r#"[{"kind":"MustHappen","description":"主角被抛弃","params":{"cost":"寿命","place":"后山"}}]"#
                    .to_owned(),
            foreshadowing_json: r#"[{"kind":"Plant","description":"黑剑低鸣"}]"#.to_owned(),
            character_refs_json: r#"[{"ByRole":"protagonist"}]"#.to_owned(),
            plotlines_json: r#"["awakening"]"#.to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 0,
            created_at: "2026-07-01T00:00:40Z".to_owned(),
            updated_at: "2026-07-01T00:00:40Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_beat(&pool, &main_beat)
            .await
            .unwrap();
        let branch = novelforge_store::master_outline::MasterOutlineBranchRow {
            id: uuid::Uuid::now_v7(),
            parent_outline_id: outline.id,
            label: "主角黑化线".to_owned(),
            status: "Active".to_owned(),
            merged_from_branch_id: None,
            created_at: "2026-07-01T00:01:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline_branch_with_event(
            &pool, novel_id, &branch,
        )
        .await
        .unwrap();
        let branch_outline = novelforge_store::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: Some(branch.id),
            version: 2,
            title: "九霄之巅：黑化线".to_owned(),
            premise: "废柴少年踏上复仇线".to_owned(),
            ending_anchor: "主角以复仇代价登顶".to_owned(),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:02:00Z".to_owned(),
            updated_at: "2026-07-01T00:02:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline(&pool, &branch_outline)
            .await
            .unwrap();
        let branch_arc = novelforge_store::master_outline::ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: branch_outline.id,
            arc_index: 1,
            title: "黑化复仇".to_owned(),
            summary: "主角主动复仇".to_owned(),
            chapter_range_start: Some(16),
            chapter_range_end: Some(30),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:03:00Z".to_owned(),
            updated_at: "2026-07-01T00:03:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_arc(&pool, &branch_arc)
            .await
            .unwrap();
        let branch_beat = novelforge_store::master_outline::MasterBeatRow {
            id: uuid::Uuid::now_v7(),
            arc_id: branch_arc.id,
            beat_type: "Twist".to_owned(),
            chapter_slot: Some(2),
            anchored: true,
            intensity: 0.3,
            summary: "主角主动复仇".to_owned(),
            constraints_json:
                r#"[{"kind":"MustHappen","description":"不再被动受辱","params":{"cost":"灵力","place":"后山"}}]"#
                    .to_owned(),
            foreshadowing_json: r#"[{"kind":"Payoff","description":"黑剑认主"}]"#.to_owned(),
            character_refs_json: r#"[{"ByRole":"antagonist"}]"#.to_owned(),
            plotlines_json: r#"["revenge"]"#.to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 0,
            created_at: "2026-07-01T00:03:10Z".to_owned(),
            updated_at: "2026-07-01T00:03:10Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_beat(&pool, &branch_beat)
            .await
            .unwrap();

        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{}/outline/branches", novel_id.0))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("branch list request should succeed");
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(json["branches"][0]["id"], branch.id.to_string());
        assert_eq!(json["branches"][0]["label"], "主角黑化线");
        assert_eq!(json["branches"][0]["parent_label"], "九霄之巅");
        assert!(json["branches"][0]["diff_summary"]
            .as_str()
            .expect("diff summary should be present")
            .contains("黑化复仇"));
        assert_eq!(json["branches"][0]["conflict_count"], 11);
        assert_eq!(
            json["branches"][0]["diff_items"][0]["kind"],
            "outline_title"
        );
        assert_eq!(json["branches"][0]["diff_items"][0]["before"], "九霄之巅");
        assert_eq!(
            json["branches"][0]["diff_items"][0]["after"],
            "九霄之巅：黑化线"
        );
        assert_eq!(json["branches"][0]["diff_items"][1]["kind"], "arc_title");
        assert_eq!(json["branches"][0]["diff_items"][1]["before"], "深渊觉醒");
        assert_eq!(json["branches"][0]["diff_items"][1]["after"], "黑化复仇");
        assert_eq!(json["branches"][0]["diff_items"][2]["kind"], "beat_summary");
        assert_eq!(
            json["branches"][0]["diff_items"][2]["label"],
            "Arc 1 / Beat 1"
        );
        assert_eq!(json["branches"][0]["diff_items"][2]["before"], "废柴现世");
        assert_eq!(
            json["branches"][0]["diff_items"][2]["after"],
            "主角主动复仇"
        );
        assert_eq!(json["branches"][0]["diff_items"][3]["kind"], "beat_type");
        assert_eq!(
            json["branches"][0]["diff_items"][3]["label"],
            "Arc 1 / Beat 1"
        );
        assert_eq!(json["branches"][0]["diff_items"][3]["before"], "Setup");
        assert_eq!(json["branches"][0]["diff_items"][3]["after"], "Twist");
        assert_eq!(
            json["branches"][0]["diff_items"][4]["kind"],
            "beat_chapter_slot"
        );
        assert_eq!(
            json["branches"][0]["diff_items"][4]["label"],
            "Arc 1 / Beat 1"
        );
        assert_eq!(json["branches"][0]["diff_items"][4]["before"], "1");
        assert_eq!(json["branches"][0]["diff_items"][4]["after"], "2");
        assert_eq!(
            json["branches"][0]["diff_items"][5]["kind"],
            "beat_constraints_item"
        );
        assert_eq!(
            json["branches"][0]["diff_items"][5]["label"],
            "Arc 1 / Beat 1 / constraints[0].description"
        );
        assert_eq!(json["branches"][0]["diff_items"][5]["before"], "主角被抛弃");
        assert_eq!(
            json["branches"][0]["diff_items"][5]["after"],
            "不再被动受辱"
        );
        assert_eq!(
            json["branches"][0]["diff_items"][6]["kind"],
            "beat_constraints_item"
        );
        assert_eq!(
            json["branches"][0]["diff_items"][6]["label"],
            "Arc 1 / Beat 1 / constraints[0].params.cost"
        );
        assert_eq!(json["branches"][0]["diff_items"][6]["before"], "寿命");
        assert_eq!(json["branches"][0]["diff_items"][6]["after"], "灵力");
        assert_eq!(
            json["branches"][0]["diff_items"][7]["kind"],
            "beat_foreshadowing_item"
        );
        assert_eq!(
            json["branches"][0]["diff_items"][7]["label"],
            "Arc 1 / Beat 1 / foreshadowing[0].description"
        );
        assert_eq!(json["branches"][0]["diff_items"][7]["before"], "黑剑低鸣");
        assert_eq!(json["branches"][0]["diff_items"][7]["after"], "黑剑认主");
        assert_eq!(
            json["branches"][0]["diff_items"][8]["kind"],
            "beat_foreshadowing_item"
        );
        assert_eq!(
            json["branches"][0]["diff_items"][8]["label"],
            "Arc 1 / Beat 1 / foreshadowing[0].kind"
        );
        assert_eq!(json["branches"][0]["diff_items"][8]["before"], "Plant");
        assert_eq!(json["branches"][0]["diff_items"][8]["after"], "Payoff");
        assert_eq!(
            json["branches"][0]["diff_items"][9]["kind"],
            "beat_character_refs_item"
        );
        assert_eq!(
            json["branches"][0]["diff_items"][9]["label"],
            "Arc 1 / Beat 1 / character_refs[0].ByRole"
        );
        assert_eq!(
            json["branches"][0]["diff_items"][9]["before"],
            "protagonist"
        );
        assert_eq!(json["branches"][0]["diff_items"][9]["after"], "antagonist");
        assert_eq!(
            json["branches"][0]["diff_items"][10]["kind"],
            "beat_plotlines_item"
        );
        assert_eq!(
            json["branches"][0]["diff_items"][10]["label"],
            "Arc 1 / Beat 1 / plotlines[0]"
        );
    }

    #[tokio::test]
    async fn upsert_world_bible_allows_repeated_updates() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();

        for rule_id in ["rule-1", "rule-2"] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("PUT")
                        .uri(format!("/api/novels/{}/world-bible", novel_id.0))
                        .header("content-type", "application/json")
                        .header("x-novelforge-session", "local-dev-token")
                        .body(Body::from(format!(
                            r#"{{"settings":[{{"name":"修仙体系","category":"power"}}],"rules":[{{"id":"{rule_id}","description":"强行突破消耗寿命"}}],"locations":[],"timeline":[]}}"#
                        )))
                        .expect("request should build"),
                )
                .await
                .expect("world bible request should succeed");
            assert_eq!(response.status(), StatusCode::OK);
        }

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let world_bible_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type == novelforge_core::events::DomainEventType::WorldBibleUpserted
            })
            .collect();

        assert_eq!(world_bible_events.len(), 2);
        assert_eq!(world_bible_events[0].aggregate_version, 1);
        assert_eq!(world_bible_events[1].aggregate_version, 2);
        assert_eq!(
            world_bible_events[1].payload_json["rules"][0]["id"],
            "rule-2"
        );
    }

    #[tokio::test]
    async fn create_character_records_domain_event() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{}/characters", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"name":"林越","aliases":["林少"],"role":"protagonist","traits":["骄傲"],"relationships":[{"target":"林家","kind":"仇敌"}],"arc_stage":"awakening","arc_beats":[],"rule_bindings":[{"rule_id":"rule-1","binding_type":"BoundBy","notes":"受封印规则约束"}],"first_appearance_chapter":1,"status":"active"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("character request should succeed");
        assert_eq!(response.status(), StatusCode::CREATED);

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::CharacterUpserted
            })
            .expect("character upsert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["name"], "林越");
        assert_eq!(event.payload_json["relationships"][0]["target"], "林家");
        assert_eq!(event.payload_json["rule_bindings"][0]["rule_id"], "rule-1");
    }

    #[tokio::test]
    async fn create_chapter_records_domain_event() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{}/chapters", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"第一章","draft":"林越被家族抛弃。","length_target_min":7000,"length_target_max":10000}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("chapter request should succeed");
        assert_eq!(response.status(), StatusCode::CREATED);

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let event = events
            .iter()
            .find(|event| {
                event.event_type == novelforge_core::events::DomainEventType::ChapterUpserted
            })
            .expect("chapter upsert should write a domain event");

        assert_eq!(event.aggregate_version, 1);
        assert_eq!(event.payload_json["chapter_number"], 1);
        assert_eq!(event.payload_json["title"], "第一章");
        assert_eq!(event.payload_json["status"], "draft");
        assert_eq!(event.payload_json["length_target_min"], 7000);
    }

    #[tokio::test]
    async fn update_and_publish_chapter_record_domain_events() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();

        let create_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{}/chapters", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"title":"第一章","draft":"初稿"}"#))
                    .expect("request should build"),
            )
            .await
            .expect("chapter request should succeed");
        assert_eq!(create_response.status(), StatusCode::CREATED);
        let body = to_bytes(create_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let chapter_id = created["chapter_id"]
            .as_str()
            .expect("chapter_id should exist");

        let update_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{}/chapters/{chapter_id}", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"content":"林越走出祠堂，风声如刀。"}"#))
                    .expect("request should build"),
            )
            .await
            .expect("update request should succeed");
        assert_eq!(update_response.status(), StatusCode::OK);

        let publish_response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/chapters/{chapter_id}/publish",
                        novel_id.0
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("publish request should succeed");
        assert_eq!(publish_response.status(), StatusCode::OK);

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        let chapter_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type == novelforge_core::events::DomainEventType::ChapterUpserted
            })
            .collect();

        assert_eq!(chapter_events.len(), 3);
        assert_eq!(chapter_events[0].aggregate_version, 1);
        assert_eq!(chapter_events[1].aggregate_version, 2);
        assert_eq!(chapter_events[1].payload_json["word_count"], 12);
        assert_eq!(chapter_events[2].aggregate_version, 3);
        assert_eq!(chapter_events[2].payload_json["status"], "published");
        assert!(chapter_events[2].payload_json["published_at"]
            .as_str()
            .is_some());

        let snapshot_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type
                    == novelforge_core::events::DomainEventType::ChapterSnapshotUpserted
            })
            .collect();

        assert_eq!(snapshot_events.len(), 2);
        assert_eq!(snapshot_events[0].aggregate_version, 4);
        assert_eq!(
            snapshot_events[0].payload_json["snapshot_type"],
            "pre_revise"
        );
        assert_eq!(snapshot_events[1].aggregate_version, 5);
        assert_eq!(
            snapshot_events[1].payload_json["snapshot_type"],
            "post_revise"
        );
    }

    #[tokio::test]
    async fn produce_next_chapter_plan_route_reports_closed_loop_or_pause() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");

        let _ = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{novel_id}/outline"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"九霄之巅","premise":"前提","ending_anchor":"结局","arcs":[]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("outline request should succeed");

        let plan_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/chapters/next-plan"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"human_intervention_required":false}"#))
                    .expect("request should build"),
            )
            .await
            .expect("plan request should succeed");
        assert_eq!(plan_response.status(), StatusCode::OK);
        let body = to_bytes(plan_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let plan: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(plan["mode"], "series_closed_loop");
        assert_eq!(plan["stages"][0], "plan");
        assert_eq!(plan["stages"][4], "publish");

        let paused_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/chapters/next-plan"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"human_intervention_required":true,"intervention_point":"pacing_allocation"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("paused request should succeed");
        let body = to_bytes(paused_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let paused: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(paused["stages"], serde_json::json!(["paused_for_human"]));
        assert_eq!(paused["history"][0]["status"], "waiting");
        assert_eq!(paused["pending_intervention"]["point"], "pacing_allocation");
        assert_eq!(paused["pending_intervention"]["label"], "节奏分配");
        let intervention_id = paused["pending_intervention"]["id"]
            .as_str()
            .expect("paused response should include persisted intervention id");
        assert_eq!(
            paused["pending_intervention"]["actions"],
            serde_json::json!(["approve", "modify", "reject"])
        );
        let novel_uuid = uuid::Uuid::parse_str(novel_id).unwrap();
        let interventions = novelforge_store::interventions::list_interventions_for_novel(
            &pool,
            novelforge_core::ids::NovelId(novel_uuid),
        )
        .await
        .unwrap();
        assert_eq!(interventions.len(), 1);
        assert_eq!(interventions[0].id.to_string(), intervention_id);
        assert_eq!(interventions[0].point, "pacing_allocation");
        assert_eq!(interventions[0].status, "pending");

        let list_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!(
                        "/api/novels/{novel_id}/interventions?status=pending"
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("list interventions request should succeed");
        assert_eq!(list_response.status(), StatusCode::OK);
        let body = to_bytes(list_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let listed: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(listed["interventions"].as_array().unwrap().len(), 1);
        assert_eq!(listed["interventions"][0]["id"], intervention_id);
        assert_eq!(listed["interventions"][0]["status"], "pending");
        assert_eq!(
            listed["interventions"][0]["actions"],
            serde_json::json!(["approve", "modify", "reject"])
        );

        let resolved_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{novel_id}/interventions/{intervention_id}/resolve"
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"decision":"modify","decision_note":"第二幕节奏放慢一章"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("resolve request should succeed");
        assert_eq!(resolved_response.status(), StatusCode::OK);
        let body = to_bytes(resolved_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let resolved_json: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(resolved_json["intervention_id"], intervention_id);
        assert_eq!(resolved_json["status"], "resolved");
        assert_eq!(resolved_json["decision"], "modify");
        assert_eq!(resolved_json["decision_note"], "第二幕节奏放慢一章");

        let resolved = novelforge_store::interventions::list_interventions_for_novel(
            &pool,
            novelforge_core::ids::NovelId(novel_uuid),
        )
        .await
        .unwrap();
        assert_eq!(resolved[0].status, "resolved");
        assert_eq!(resolved[0].decision.as_deref(), Some("modify"));
        assert_eq!(
            resolved[0].decision_note.as_deref(),
            Some("第二幕节奏放慢一章")
        );

        let events = novelforge_store::EventStore::new(pool)
            .load_all(novelforge_core::ids::NovelId(novel_uuid))
            .await
            .unwrap();
        let intervention_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type == novelforge_core::events::DomainEventType::InterventionUpserted
            })
            .collect();

        assert_eq!(intervention_events.len(), 2);
        assert_eq!(intervention_events[0].payload_json["status"], "pending");
        assert_eq!(intervention_events[1].payload_json["status"], "resolved");
        assert_eq!(intervention_events[1].payload_json["decision"], "modify");
    }

    #[tokio::test]
    async fn next_plan_pauses_when_cross_entity_validation_finds_dead_required_character() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();
        let now = "2026-07-01T12:00:00Z";
        let outline_id = uuid::Uuid::now_v7();
        let arc_id = uuid::Uuid::now_v7();
        let rule_id = uuid::Uuid::now_v7();
        let dead_character_id = uuid::Uuid::now_v7();

        novelforge_store::master_outline::insert_master_outline_tree_with_event(
            &pool,
            &novelforge_store::master_outline::MasterOutlineRow {
                id: outline_id,
                novel_id,
                branch_id: None,
                version: 1,
                title: "九霄之巅".to_owned(),
                premise: "前提".to_owned(),
                ending_anchor: "结局".to_owned(),
                status: "Active".to_owned(),
                created_at: now.to_owned(),
                updated_at: now.to_owned(),
            },
            &[(
                novelforge_store::master_outline::ArcRow {
                    id: arc_id,
                    outline_id,
                    arc_index: 1,
                    title: "深渊觉醒".to_owned(),
                    summary: "传承卷".to_owned(),
                    chapter_range_start: Some(1),
                    chapter_range_end: Some(10),
                    status: "Locked".to_owned(),
                    created_at: now.to_owned(),
                    updated_at: now.to_owned(),
                },
                vec![novelforge_store::master_outline::MasterBeatRow {
                    id: uuid::Uuid::now_v7(),
                    arc_id,
                    beat_type: "Setup".to_owned(),
                    chapter_slot: Some(1),
                    anchored: true,
                    intensity: 0.4,
                    summary: "主角接受传承".to_owned(),
                    constraints_json: serde_json::json!([
                        {
                            "kind": format!("WorldRule({rule_id})"),
                            "description": "传承必须有护法者见证",
                            "params": {
                                "requires_characters": [
                                    {
                                        "character_id": dead_character_id.to_string(),
                                        "role_description": "护法者",
                                        "must_be_alive": true
                                    }
                                ]
                            }
                        }
                    ])
                    .to_string(),
                    foreshadowing_json: "[]".to_owned(),
                    character_refs_json: "[]".to_owned(),
                    plotlines_json: "[]".to_owned(),
                    dependencies_json: "[]".to_owned(),
                    sort_order: 0,
                    created_at: now.to_owned(),
                    updated_at: now.to_owned(),
                }],
            )],
        )
        .await
        .unwrap();
        novelforge_store::characters::upsert_character_with_event(
            &pool,
            &novelforge_store::characters::CharacterRow {
                id: dead_character_id,
                novel_id,
                name: "苏长老".to_owned(),
                aliases_json: "[]".to_owned(),
                role: "mentor".to_owned(),
                traits_json: "[]".to_owned(),
                relationships_json: "[]".to_owned(),
                arc_stage: "past".to_owned(),
                arc_beats_json: "[]".to_owned(),
                rule_bindings_json: "[]".to_owned(),
                first_appearance_chapter: Some(1),
                status: "dead".to_owned(),
                died_in_chapter: Some(25),
                updated_at: now.to_owned(),
            },
        )
        .await
        .unwrap();

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{}/chapters/next-plan", novel_id.0))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"human_intervention_required":false}"#))
                    .expect("request should build"),
            )
            .await
            .expect("plan request should succeed");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let plan: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(plan["stages"], serde_json::json!(["paused_for_human"]));
        assert_eq!(plan["pending_intervention"]["point"], "outline_expansion");
        assert!(plan["pending_intervention"]["description"]
            .as_str()
            .unwrap()
            .contains("苏长老"));
        assert!(plan["pending_intervention"]["description"]
            .as_str()
            .unwrap()
            .contains("传承必须有护法者见证"));
    }

    #[tokio::test]
    async fn list_interventions_includes_unresolved_deviation_reviews() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId::new();
        let chapter_id = novelforge_core::ids::ChapterId::new();
        novelforge_store::chapters::upsert_chapter(
            &pool,
            &novelforge_store::chapters::ChapterRow {
                chapter_id,
                novel_id,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "published".to_owned(),
                plan_json: None,
                body_json: None,
                final_verdict: None,
                draft: None,
                content: Some("正文".to_owned()),
                annotations_json: "[]".to_owned(),
                word_count: 2,
                length_target_min: None,
                length_target_max: None,
                published_at: None,
            },
        )
        .await
        .unwrap();
        let outline = novelforge_store::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: None,
            version: 1,
            title: "总纲".to_owned(),
            premise: "前提".to_owned(),
            ending_anchor: "结局".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline(&pool, &outline)
            .await
            .unwrap();
        let arc = novelforge_store::master_outline::ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: outline.id,
            arc_index: 1,
            title: "第一卷".to_owned(),
            summary: "概要".to_owned(),
            chapter_range_start: Some(1),
            chapter_range_end: Some(10),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_arc(&pool, &arc)
            .await
            .unwrap();
        let beat = novelforge_store::master_outline::MasterBeatRow {
            id: uuid::Uuid::now_v7(),
            arc_id: arc.id,
            beat_type: "Setup".to_owned(),
            chapter_slot: Some(1),
            anchored: true,
            intensity: 0.3,
            summary: "觉醒".to_owned(),
            constraints_json: "[]".to_owned(),
            foreshadowing_json: "[]".to_owned(),
            character_refs_json: "[]".to_owned(),
            plotlines_json: "[]".to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 0,
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_beat(&pool, &beat)
            .await
            .unwrap();
        let deviation_id = uuid::Uuid::now_v7();
        novelforge_store::plotlines::insert_deviation_log(
            &pool,
            &novelforge_store::plotlines::DeviationLogRow {
                id: deviation_id,
                chapter_id,
                beat_id: beat.id,
                severity: "Major".to_owned(),
                category: "BeatMissed".to_owned(),
                description: "未兑现觉醒 Beat".to_owned(),
                resolution: "None".to_owned(),
                resolved_at: None,
                created_at: "2026-07-01T00:01:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!(
                        "/api/novels/{}/interventions?status=pending",
                        novel_id.0
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("list interventions request should succeed");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let listed: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let interventions = listed["interventions"].as_array().unwrap();
        assert_eq!(interventions.len(), 1);
        assert_eq!(interventions[0]["point"], "deviation_review");
        assert_eq!(interventions[0]["label"], "反向校验偏差");
        assert_eq!(interventions[0]["status"], "pending");
        assert_eq!(
            interventions[0]["actions"],
            serde_json::json!(["revise_chapter", "update_outline", "ignore"])
        );
        let intervention_id = interventions[0]["id"]
            .as_str()
            .expect("deviation intervention should have id");
        assert_eq!(intervention_id, format!("deviation:{deviation_id}"));
        assert!(interventions[0]["description"]
            .as_str()
            .is_some_and(|description| description.contains("未兑现觉醒 Beat")));

        let resolved_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/{intervention_id}/resolve",
                        novel_id.0
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"decision":"ignore"}"#))
                    .expect("request should build"),
            )
            .await
            .expect("resolve deviation request should succeed");
        assert_eq!(resolved_response.status(), StatusCode::OK);
        let body = to_bytes(resolved_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let resolved: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(resolved["intervention_id"], intervention_id);
        assert_eq!(resolved["status"], "resolved");
        assert_eq!(resolved["decision"], "ignore");

        let deviations =
            novelforge_store::plotlines::list_deviations_for_chapter(&pool, chapter_id)
                .await
                .unwrap();
        assert_eq!(deviations[0].resolution, "UserOverridden");
        assert!(deviations[0].resolved_at.is_some());

        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        let deviation_events: Vec<_> = events
            .iter()
            .filter(|event| {
                event.event_type == novelforge_core::events::DomainEventType::DeviationLogUpserted
            })
            .collect();
        assert_eq!(deviation_events.len(), 1);
        assert_eq!(
            deviation_events[0].payload_json["resolution"],
            "UserOverridden"
        );

        let pending_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!(
                        "/api/novels/{}/interventions?status=pending",
                        novel_id.0
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("list interventions request should succeed");
        let body = to_bytes(pending_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let pending: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert!(pending["interventions"].as_array().unwrap().is_empty());

        let revise_deviation_id = uuid::Uuid::now_v7();
        novelforge_store::plotlines::insert_deviation_log(
            &pool,
            &novelforge_store::plotlines::DeviationLogRow {
                id: revise_deviation_id,
                chapter_id,
                beat_id: beat.id,
                severity: "Major".to_owned(),
                category: "BeatMissed".to_owned(),
                description: "需要按总纲重写觉醒段落".to_owned(),
                resolution: "None".to_owned(),
                resolved_at: None,
                created_at: "2026-07-01T00:02:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let revise_intervention_id = format!("deviation:{revise_deviation_id}");

        let revise_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/{revise_intervention_id}/resolve",
                        novel_id.0
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"decision":"revise_chapter","decision_note":"{\"chapter_revision_instruction\":\"重写本章后半段，让主角进入秘境并拿到传承线索。\"}"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("resolve revise deviation request should succeed");
        assert_eq!(revise_response.status(), StatusCode::OK);

        let revised_deviations =
            novelforge_store::plotlines::list_deviations_for_chapter(&pool, chapter_id)
                .await
                .unwrap();
        let revised = revised_deviations
            .iter()
            .find(|deviation| deviation.id == revise_deviation_id)
            .unwrap();
        assert_eq!(revised.resolution, "ChapterRevised");
        assert!(revised.resolved_at.is_some());

        let repair_job_payload: String = sqlx::query_scalar(
            "SELECT payload_json FROM job_queue WHERE job_kind = 'revision_repair' ORDER BY rowid DESC LIMIT 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let repair_job: Value =
            serde_json::from_str(&repair_job_payload).expect("payload should be JSON");
        assert_eq!(repair_job["deviation_id"], revise_deviation_id.to_string());
        assert_eq!(repair_job["chapter_id"], chapter_id.0.to_string());
        assert_eq!(
            repair_job["instruction"],
            "重写本章后半段，让主角进入秘境并拿到传承线索。"
        );

        let outline_deviation_id = uuid::Uuid::now_v7();
        novelforge_store::plotlines::insert_deviation_log(
            &pool,
            &novelforge_store::plotlines::DeviationLogRow {
                id: outline_deviation_id,
                chapter_id,
                beat_id: beat.id,
                severity: "Moderate".to_owned(),
                category: "ToneShift".to_owned(),
                description: "实际走向更适合更新总纲".to_owned(),
                resolution: "None".to_owned(),
                resolved_at: None,
                created_at: "2026-07-01T00:03:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let outline_intervention_id = format!("deviation:{outline_deviation_id}");

        let outline_response = app.clone().oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/{outline_intervention_id}/resolve",
                        novel_id.0
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"decision":"update_outline","decision_note":"{\"outline_update_note\":\"把宗门试炼延后到第 8 章，并补一个过渡 Beat。\",\"target_node\":\"总纲标题\",\"merge_strategy\":\"总纲：试炼延后线\",\"dependency_impact\":\"影响第一卷节奏\"}"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("resolve outline deviation request should succeed");
        assert_eq!(outline_response.status(), StatusCode::OK);

        let outline_deviations =
            novelforge_store::plotlines::list_deviations_for_chapter(&pool, chapter_id)
                .await
                .unwrap();
        let outline_updated = outline_deviations
            .iter()
            .find(|deviation| deviation.id == outline_deviation_id)
            .unwrap();
        assert_eq!(outline_updated.resolution, "OutlineUpdated");
        assert!(outline_updated.resolved_at.is_some());

        let updated_outline =
            novelforge_store::master_outline::load_active_master_outline(&pool, novel_id)
                .await
                .unwrap()
                .expect("active outline should exist");
        assert_eq!(updated_outline.title, "总纲：试炼延后线");
        assert_eq!(updated_outline.version, outline.version + 1);

        let snapshots = novelforge_store::master_outline::list_master_outline_snapshots(
            &pool,
            updated_outline.id,
        )
        .await
        .unwrap();
        let outline_snapshot = snapshots
            .iter()
            .find(|snapshot| snapshot.triggered_by_chapter == Some(chapter_id))
            .expect("outline update should create a chapter-triggered snapshot");
        assert_eq!(outline_snapshot.snapshot_type, "auto_post_chapter");
        let snapshot_json: Value = serde_json::from_str(&outline_snapshot.outline_json)
            .expect("snapshot should contain JSON");
        assert_eq!(
            snapshot_json["outline"]["id"],
            updated_outline.id.to_string()
        );
        assert_eq!(
            snapshot_json["deviation"]["id"],
            outline_deviation_id.to_string()
        );
        assert_eq!(
            snapshot_json["deviation"]["description"],
            "实际走向更适合更新总纲"
        );
        assert_eq!(
            snapshot_json["outline_update_note"],
            "把宗门试炼延后到第 8 章，并补一个过渡 Beat。"
        );
        assert_eq!(snapshot_json["outline_update"]["target_node"], "总纲标题");
        assert_eq!(
            snapshot_json["outline_update"]["merge_strategy"],
            "总纲：试炼延后线"
        );
        assert_eq!(
            snapshot_json["outline_update"]["dependency_impact"],
            "影响第一卷节奏"
        );
        let events = novelforge_store::EventStore::new(pool.clone())
            .load_all(novel_id)
            .await
            .unwrap();
        let snapshot_event = events
            .iter()
            .find(|event| {
                event.event_type
                    == novelforge_core::events::DomainEventType::MasterOutlineSnapshotUpserted
            })
            .expect("outline update should write a snapshot domain event");
        assert_eq!(
            snapshot_event.payload_json["snapshot_type"],
            "auto_post_chapter"
        );
        assert_eq!(
            snapshot_event.payload_json["triggered_by_chapter"],
            chapter_id.0.to_string()
        );
        assert_eq!(
            snapshot_event.payload_json["outline"]["deviation"]["id"],
            outline_deviation_id.to_string()
        );

        let arc_update_deviation_id = uuid::Uuid::now_v7();
        novelforge_store::plotlines::insert_deviation_log(
            &pool,
            &novelforge_store::plotlines::DeviationLogRow {
                id: arc_update_deviation_id,
                chapter_id,
                beat_id: beat.id,
                severity: "Moderate".to_owned(),
                category: "BeatMissed".to_owned(),
                description: "第一卷需要跟随实际走向改名".to_owned(),
                resolution: "None".to_owned(),
                resolved_at: None,
                created_at: "2026-07-01T00:04:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let arc_update_intervention_id = format!("deviation:{arc_update_deviation_id}");
        let arc_update_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/{arc_update_intervention_id}/resolve",
                        novel_id.0
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"decision":"update_outline","decision_note":"{\"outline_update_note\":\"第一卷名称改为试炼延后线。\",\"target_node\":\"Arc 1\",\"merge_strategy\":\"第一卷：试炼延后\",\"dependency_impact\":\"保持原 Beat 顺序\"}"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("resolve arc outline deviation request should succeed");
        assert_eq!(arc_update_response.status(), StatusCode::OK);

        let arc_updated_outline =
            novelforge_store::master_outline::load_active_master_outline(&pool, novel_id)
                .await
                .unwrap()
                .expect("active outline should exist");
        assert_eq!(arc_updated_outline.title, "总纲：试炼延后线");
        assert_eq!(arc_updated_outline.version, outline.version + 2);
        let arc_updated_arcs =
            novelforge_store::master_outline::list_arcs(&pool, arc_updated_outline.id)
                .await
                .unwrap();
        assert_eq!(arc_updated_arcs[0].title, "第一卷：试炼延后");

        let beat_update_deviation_id = uuid::Uuid::now_v7();
        novelforge_store::plotlines::insert_deviation_log(
            &pool,
            &novelforge_store::plotlines::DeviationLogRow {
                id: beat_update_deviation_id,
                chapter_id,
                beat_id: beat.id,
                severity: "Moderate".to_owned(),
                category: "BeatMissed".to_owned(),
                description: "第一卷第一个 Beat 需要改成主动复仇".to_owned(),
                resolution: "None".to_owned(),
                resolved_at: None,
                created_at: "2026-07-01T00:05:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let beat_update_intervention_id = format!("deviation:{beat_update_deviation_id}");
        let beat_update_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/{beat_update_intervention_id}/resolve",
                        novel_id.0
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"decision":"update_outline","decision_note":"{\"outline_update_note\":\"把第一卷第一个 Beat 改为主动复仇。\",\"target_node\":\"Arc 1 / Beat 1\",\"merge_strategy\":\"主动复仇开端\",\"dependency_impact\":\"不移动章节位\"}"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("resolve beat outline deviation request should succeed");
        assert_eq!(beat_update_response.status(), StatusCode::OK);

        let beat_updated_outline =
            novelforge_store::master_outline::load_active_master_outline(&pool, novel_id)
                .await
                .unwrap()
                .expect("active outline should exist");
        assert_eq!(beat_updated_outline.title, "总纲：试炼延后线");
        assert_eq!(beat_updated_outline.version, outline.version + 3);
        let beat_updated_arcs =
            novelforge_store::master_outline::list_arcs(&pool, beat_updated_outline.id)
                .await
                .unwrap();
        assert_eq!(beat_updated_arcs[0].title, "第一卷：试炼延后");
        let beat_updated_beats =
            novelforge_store::master_outline::list_master_beats(&pool, beat_updated_arcs[0].id)
                .await
                .unwrap();
        assert_eq!(beat_updated_beats[0].summary, "主动复仇开端");

        let beat_type_deviation_id = uuid::Uuid::now_v7();
        novelforge_store::plotlines::insert_deviation_log(
            &pool,
            &novelforge_store::plotlines::DeviationLogRow {
                id: beat_type_deviation_id,
                chapter_id,
                beat_id: beat.id,
                severity: "Moderate".to_owned(),
                category: "BeatMissed".to_owned(),
                description: "第一卷第一个 Beat 类型需要改为反转".to_owned(),
                resolution: "None".to_owned(),
                resolved_at: None,
                created_at: "2026-07-01T00:06:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let beat_type_intervention_id = format!("deviation:{beat_type_deviation_id}");
        let beat_type_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/{beat_type_intervention_id}/resolve",
                        novel_id.0
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"decision":"update_outline","decision_note":"{\"outline_update_note\":\"把第一卷第一个 Beat 类型改为 Twist。\",\"target_node\":\"Arc 1 / Beat 1 / type\",\"merge_strategy\":\"Twist\",\"dependency_impact\":\"保持 Beat 摘要\"}"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("resolve beat type outline deviation request should succeed");
        assert_eq!(beat_type_response.status(), StatusCode::OK);

        let beat_type_outline =
            novelforge_store::master_outline::load_active_master_outline(&pool, novel_id)
                .await
                .unwrap()
                .expect("active outline should exist");
        assert_eq!(beat_type_outline.version, outline.version + 4);
        let beat_type_arcs =
            novelforge_store::master_outline::list_arcs(&pool, beat_type_outline.id)
                .await
                .unwrap();
        let beat_type_beats =
            novelforge_store::master_outline::list_master_beats(&pool, beat_type_arcs[0].id)
                .await
                .unwrap();
        assert_eq!(beat_type_beats[0].summary, "主动复仇开端");
        assert_eq!(beat_type_beats[0].beat_type, "Twist");
        assert_eq!(beat_type_beats[0].chapter_slot, Some(1));

        let beat_slot_deviation_id = uuid::Uuid::now_v7();
        novelforge_store::plotlines::insert_deviation_log(
            &pool,
            &novelforge_store::plotlines::DeviationLogRow {
                id: beat_slot_deviation_id,
                chapter_id,
                beat_id: beat.id,
                severity: "Moderate".to_owned(),
                category: "BeatMissed".to_owned(),
                description: "第一卷第一个 Beat 需要移动到第 2 章".to_owned(),
                resolution: "None".to_owned(),
                resolved_at: None,
                created_at: "2026-07-01T00:07:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let beat_slot_intervention_id = format!("deviation:{beat_slot_deviation_id}");
        let beat_slot_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/{beat_slot_intervention_id}/resolve",
                        novel_id.0
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"decision":"update_outline","decision_note":"{\"outline_update_note\":\"把第一卷第一个 Beat 移到第 2 章。\",\"target_node\":\"Arc 1 / Beat 1 / chapter_slot\",\"merge_strategy\":\"2\",\"dependency_impact\":\"影响第一卷节奏\"}"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("resolve beat slot outline deviation request should succeed");
        assert_eq!(beat_slot_response.status(), StatusCode::OK);

        let beat_slot_outline =
            novelforge_store::master_outline::load_active_master_outline(&pool, novel_id)
                .await
                .unwrap()
                .expect("active outline should exist");
        assert_eq!(beat_slot_outline.version, outline.version + 5);
        let beat_slot_arcs =
            novelforge_store::master_outline::list_arcs(&pool, beat_slot_outline.id)
                .await
                .unwrap();
        let beat_slot_beats =
            novelforge_store::master_outline::list_master_beats(&pool, beat_slot_arcs[0].id)
                .await
                .unwrap();
        assert_eq!(beat_slot_beats[0].summary, "主动复仇开端");
        assert_eq!(beat_slot_beats[0].beat_type, "Twist");
        assert_eq!(beat_slot_beats[0].chapter_slot, Some(2));

        let beat_constraints_deviation_id = uuid::Uuid::now_v7();
        novelforge_store::plotlines::insert_deviation_log(
            &pool,
            &novelforge_store::plotlines::DeviationLogRow {
                id: beat_constraints_deviation_id,
                chapter_id,
                beat_id: beat.id,
                severity: "Moderate".to_owned(),
                category: "ConstraintViolated".to_owned(),
                description: "第一卷第一个 Beat 需要改约束".to_owned(),
                resolution: "None".to_owned(),
                resolved_at: None,
                created_at: "2026-07-01T00:08:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let beat_constraints_intervention_id = format!("deviation:{beat_constraints_deviation_id}");
        let beat_constraints_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/{beat_constraints_intervention_id}/resolve",
                        novel_id.0
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"decision":"update_outline","decision_note":"{\"outline_update_note\":\"把第一卷第一个 Beat 约束改为主动出击。\",\"target_node\":\"Arc 1 / Beat 1 / constraints\",\"merge_strategy\":\"[{\\\"kind\\\":\\\"MustHappen\\\",\\\"description\\\":\\\"主角主动复仇\\\"}]\",\"dependency_impact\":\"保持章节位\"}"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("resolve beat constraints outline deviation request should succeed");
        assert_eq!(beat_constraints_response.status(), StatusCode::OK);

        let beat_constraints_outline =
            novelforge_store::master_outline::load_active_master_outline(&pool, novel_id)
                .await
                .unwrap()
                .expect("active outline should exist");
        assert_eq!(beat_constraints_outline.version, outline.version + 6);
        let beat_constraints_arcs =
            novelforge_store::master_outline::list_arcs(&pool, beat_constraints_outline.id)
                .await
                .unwrap();
        let beat_constraints_beats =
            novelforge_store::master_outline::list_master_beats(&pool, beat_constraints_arcs[0].id)
                .await
                .unwrap();
        assert_eq!(beat_constraints_beats[0].summary, "主动复仇开端");
        assert_eq!(beat_constraints_beats[0].beat_type, "Twist");
        assert_eq!(beat_constraints_beats[0].chapter_slot, Some(2));
        assert_eq!(
            beat_constraints_beats[0].constraints_json,
            r#"[{"kind":"MustHappen","description":"主角主动复仇"}]"#
        );

        let beat_foreshadowing_deviation_id = uuid::Uuid::now_v7();
        novelforge_store::plotlines::insert_deviation_log(
            &pool,
            &novelforge_store::plotlines::DeviationLogRow {
                id: beat_foreshadowing_deviation_id,
                chapter_id,
                beat_id: beat.id,
                severity: "Moderate".to_owned(),
                category: "ForeshadowMissing".to_owned(),
                description: "第一卷第一个 Beat 需要改伏笔".to_owned(),
                resolution: "None".to_owned(),
                resolved_at: None,
                created_at: "2026-07-01T00:09:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let beat_foreshadowing_intervention_id =
            format!("deviation:{beat_foreshadowing_deviation_id}");
        let beat_foreshadowing_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/{beat_foreshadowing_intervention_id}/resolve",
                        novel_id.0
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"decision":"update_outline","decision_note":"{\"outline_update_note\":\"把第一卷第一个 Beat 伏笔改为黑剑认主。\",\"target_node\":\"Arc 1 / Beat 1 / foreshadowing\",\"merge_strategy\":\"[{\\\"kind\\\":\\\"Payoff\\\",\\\"description\\\":\\\"黑剑认主\\\"}]\",\"dependency_impact\":\"关联复仇线\"}"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("resolve beat foreshadowing outline deviation request should succeed");
        assert_eq!(beat_foreshadowing_response.status(), StatusCode::OK);

        let beat_character_refs_deviation_id = uuid::Uuid::now_v7();
        novelforge_store::plotlines::insert_deviation_log(
            &pool,
            &novelforge_store::plotlines::DeviationLogRow {
                id: beat_character_refs_deviation_id,
                chapter_id,
                beat_id: beat.id,
                severity: "Moderate".to_owned(),
                category: "CharacterMismatch".to_owned(),
                description: "第一卷第一个 Beat 人物引用需要改为反派".to_owned(),
                resolution: "None".to_owned(),
                resolved_at: None,
                created_at: "2026-07-01T00:10:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let beat_character_refs_intervention_id =
            format!("deviation:{beat_character_refs_deviation_id}");
        let beat_character_refs_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/{beat_character_refs_intervention_id}/resolve",
                        novel_id.0
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"decision":"update_outline","decision_note":"{\"outline_update_note\":\"把第一卷第一个 Beat 人物引用改为反派。\",\"target_node\":\"Arc 1 / Beat 1 / character_refs\",\"merge_strategy\":\"[{\\\"ByRole\\\":\\\"antagonist\\\"}]\",\"dependency_impact\":\"影响人物出场\"}"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("resolve beat character refs outline deviation request should succeed");
        assert_eq!(beat_character_refs_response.status(), StatusCode::OK);

        let beat_plotlines_deviation_id = uuid::Uuid::now_v7();
        novelforge_store::plotlines::insert_deviation_log(
            &pool,
            &novelforge_store::plotlines::DeviationLogRow {
                id: beat_plotlines_deviation_id,
                chapter_id,
                beat_id: beat.id,
                severity: "Moderate".to_owned(),
                category: "PlotlineDrift".to_owned(),
                description: "第一卷第一个 Beat 主线绑定需要改为复仇线".to_owned(),
                resolution: "None".to_owned(),
                resolved_at: None,
                created_at: "2026-07-01T00:11:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let beat_plotlines_intervention_id = format!("deviation:{beat_plotlines_deviation_id}");
        let beat_plotlines_response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/{beat_plotlines_intervention_id}/resolve",
                        novel_id.0
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"decision":"update_outline","decision_note":"{\"outline_update_note\":\"把第一卷第一个 Beat 主线绑定改为复仇线。\",\"target_node\":\"Arc 1 / Beat 1 / plotlines\",\"merge_strategy\":\"[\\\"revenge\\\"]\",\"dependency_impact\":\"影响主线调度\"}"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("resolve beat plotlines outline deviation request should succeed");
        assert_eq!(beat_plotlines_response.status(), StatusCode::OK);

        let beat_plotlines_outline =
            novelforge_store::master_outline::load_active_master_outline(&pool, novel_id)
                .await
                .unwrap()
                .expect("active outline should exist");
        assert_eq!(beat_plotlines_outline.version, outline.version + 9);
        let beat_plotlines_arcs =
            novelforge_store::master_outline::list_arcs(&pool, beat_plotlines_outline.id)
                .await
                .unwrap();
        let beat_plotlines_beats =
            novelforge_store::master_outline::list_master_beats(&pool, beat_plotlines_arcs[0].id)
                .await
                .unwrap();
        assert_eq!(beat_plotlines_beats[0].summary, "主动复仇开端");
        assert_eq!(beat_plotlines_beats[0].beat_type, "Twist");
        assert_eq!(beat_plotlines_beats[0].chapter_slot, Some(2));
        assert_eq!(
            beat_plotlines_beats[0].constraints_json,
            r#"[{"kind":"MustHappen","description":"主角主动复仇"}]"#
        );
        assert_eq!(
            beat_plotlines_beats[0].foreshadowing_json,
            r#"[{"kind":"Payoff","description":"黑剑认主"}]"#
        );
        assert_eq!(
            beat_plotlines_beats[0].character_refs_json,
            r#"[{"ByRole":"antagonist"}]"#
        );
        assert_eq!(beat_plotlines_beats[0].plotlines_json, r#"["revenge"]"#);
    }

    #[tokio::test]
    async fn update_outline_deviation_can_update_arc_fields() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId(uuid::Uuid::now_v7());
        let chapter_id = novelforge_core::ids::ChapterId(uuid::Uuid::now_v7());
        novelforge_store::chapters::upsert_chapter(
            &pool,
            &novelforge_store::chapters::ChapterRow {
                chapter_id,
                novel_id,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "published".to_owned(),
                plan_json: None,
                body_json: None,
                final_verdict: None,
                draft: Some("草稿".to_owned()),
                content: Some("正文".to_owned()),
                annotations_json: "[]".to_owned(),
                word_count: 2,
                length_target_min: None,
                length_target_max: None,
                published_at: None,
            },
        )
        .await
        .unwrap();

        let outline = novelforge_store::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: None,
            version: 1,
            title: "总纲".to_owned(),
            premise: "旧前提".to_owned(),
            ending_anchor: "旧结局".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        let arc = novelforge_store::master_outline::ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: outline.id,
            arc_index: 1,
            title: "第一卷".to_owned(),
            summary: "旧摘要".to_owned(),
            chapter_range_start: Some(1),
            chapter_range_end: Some(10),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        let beat = novelforge_store::master_outline::MasterBeatRow {
            id: uuid::Uuid::now_v7(),
            arc_id: arc.id,
            beat_type: "Setup".to_owned(),
            chapter_slot: Some(1),
            anchored: true,
            intensity: 0.3,
            summary: "旧 Beat".to_owned(),
            constraints_json: "[]".to_owned(),
            foreshadowing_json: "[]".to_owned(),
            character_refs_json: "[]".to_owned(),
            plotlines_json: "[]".to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 0,
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline_tree_with_event(
            &pool,
            &outline,
            &[(arc.clone(), vec![beat.clone()])],
        )
        .await
        .unwrap();

        for (offset, target_node, merge_strategy) in [
            (1, "Arc 1 / summary", "新摘要"),
            (2, "Arc 1 / chapter_range_start", "3"),
            (3, "Arc 1 / chapter_range_end", "12"),
            (4, "Arc 1 / status", "Locked"),
        ] {
            let deviation_id = uuid::Uuid::now_v7();
            novelforge_store::plotlines::insert_deviation_log(
                &pool,
                &novelforge_store::plotlines::DeviationLogRow {
                    id: deviation_id,
                    chapter_id,
                    beat_id: beat.id,
                    severity: "Moderate".to_owned(),
                    category: "BeatMissed".to_owned(),
                    description: format!("更新 {target_node}"),
                    resolution: "None".to_owned(),
                    resolved_at: None,
                    created_at: format!("2026-07-01T00:0{offset}:00Z"),
                },
            )
            .await
            .unwrap();
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!(
                            "/api/novels/{}/interventions/deviation:{deviation_id}/resolve",
                            novel_id.0
                        ))
                        .header("content-type", "application/json")
                        .header("x-novelforge-session", "local-dev-token")
                        .body(Body::from(format!(
                            r#"{{"decision":"update_outline","decision_note":"{{\"outline_update_note\":\"更新 Arc 字段。\",\"target_node\":\"{target_node}\",\"merge_strategy\":\"{merge_strategy}\",\"dependency_impact\":\"保持 Beat\"}}"}}"#
                        )))
                        .expect("request should build"),
                )
                .await
                .expect("resolve arc field update should succeed");
            assert_eq!(response.status(), StatusCode::OK);
        }

        let updated_outline =
            novelforge_store::master_outline::load_active_master_outline(&pool, novel_id)
                .await
                .unwrap()
                .expect("active outline should exist");
        assert_eq!(updated_outline.version, outline.version + 4);
        let updated_arcs = novelforge_store::master_outline::list_arcs(&pool, updated_outline.id)
            .await
            .unwrap();
        assert_eq!(updated_arcs[0].title, "第一卷");
        assert_eq!(updated_arcs[0].summary, "新摘要");
        assert_eq!(updated_arcs[0].chapter_range_start, Some(3));
        assert_eq!(updated_arcs[0].chapter_range_end, Some(12));
        assert_eq!(updated_arcs[0].status, "Locked");
    }

    #[tokio::test]
    async fn update_outline_deviation_can_update_nested_beat_json_field() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let novel_id = novelforge_core::ids::NovelId(uuid::Uuid::now_v7());
        let chapter_id = novelforge_core::ids::ChapterId(uuid::Uuid::now_v7());
        novelforge_store::chapters::upsert_chapter(
            &pool,
            &novelforge_store::chapters::ChapterRow {
                chapter_id,
                novel_id,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "published".to_owned(),
                plan_json: None,
                body_json: None,
                final_verdict: None,
                draft: Some("草稿".to_owned()),
                content: Some("正文".to_owned()),
                annotations_json: "[]".to_owned(),
                word_count: 2,
                length_target_min: None,
                length_target_max: None,
                published_at: None,
            },
        )
        .await
        .unwrap();

        let outline = novelforge_store::master_outline::MasterOutlineRow {
            id: uuid::Uuid::now_v7(),
            novel_id,
            branch_id: None,
            version: 1,
            title: "总纲".to_owned(),
            premise: "旧前提".to_owned(),
            ending_anchor: "旧结局".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        let arc = novelforge_store::master_outline::ArcRow {
            id: uuid::Uuid::now_v7(),
            outline_id: outline.id,
            arc_index: 1,
            title: "第一卷".to_owned(),
            summary: "旧摘要".to_owned(),
            chapter_range_start: Some(1),
            chapter_range_end: Some(10),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        let beat = novelforge_store::master_outline::MasterBeatRow {
            id: uuid::Uuid::now_v7(),
            arc_id: arc.id,
            beat_type: "Setup".to_owned(),
            chapter_slot: Some(1),
            anchored: true,
            intensity: 0.3,
            summary: "旧 Beat".to_owned(),
            constraints_json:
                r#"[{"kind":"MustHappen","description":"主角被抛弃","params":{"cost":"寿命","place":"后山"}}]"#
                    .to_owned(),
            foreshadowing_json: "[]".to_owned(),
            character_refs_json: "[]".to_owned(),
            plotlines_json: "[]".to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 0,
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline_tree_with_event(
            &pool,
            &outline,
            &[(arc, vec![beat.clone()])],
        )
        .await
        .unwrap();

        let deviation_id = uuid::Uuid::now_v7();
        novelforge_store::plotlines::insert_deviation_log(
            &pool,
            &novelforge_store::plotlines::DeviationLogRow {
                id: deviation_id,
                chapter_id,
                beat_id: beat.id,
                severity: "Moderate".to_owned(),
                category: "ConstraintViolated".to_owned(),
                description: "第一卷第一个 Beat 代价需要改为灵力".to_owned(),
                resolution: "None".to_owned(),
                resolved_at: None,
                created_at: "2026-07-01T00:01:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/interventions/deviation:{deviation_id}/resolve",
                        novel_id.0
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"decision":"update_outline","decision_note":"{\"outline_update_note\":\"只修改第一个约束的代价。\",\"target_node\":\"Arc 1 / Beat 1 / constraints[0].params.cost\",\"merge_strategy\":\"灵力\",\"dependency_impact\":\"保留其他约束字段\"}"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("resolve nested beat JSON update should succeed");
        assert_eq!(response.status(), StatusCode::OK);

        let active = novelforge_store::master_outline::load_active_master_outline(&pool, novel_id)
            .await
            .unwrap()
            .expect("active outline should exist");
        assert_eq!(active.version, outline.version + 1);
        let active_arcs = novelforge_store::master_outline::list_arcs(&pool, active.id)
            .await
            .unwrap();
        let active_beats =
            novelforge_store::master_outline::list_master_beats(&pool, active_arcs[0].id)
                .await
                .unwrap();
        let constraints: serde_json::Value =
            serde_json::from_str(&active_beats[0].constraints_json).unwrap();
        assert_eq!(constraints[0]["kind"], "MustHappen");
        assert_eq!(constraints[0]["description"], "主角被抛弃");
        assert_eq!(constraints[0]["params"]["cost"], "灵力");
        assert_eq!(constraints[0]["params"]["place"], "后山");
    }

    #[tokio::test]
    async fn exports_created_novel_as_txt() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");

        let export_response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{novel_id}/export?format=txt"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("export request should succeed");

        assert_eq!(export_response.status(), StatusCode::OK);
        assert_eq!(
            export_response
                .headers()
                .get(axum::http::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("text/plain; charset=utf-8")
        );

        let body = to_bytes(export_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let text = String::from_utf8(body.to_vec()).expect("body should be text");

        assert!(text.contains("Ash Crown"));
        assert!(text.contains("第 1 章"));
    }

    async fn assert_error_response(
        response: axum::response::Response,
        status: StatusCode,
        error_code: &str,
    ) {
        assert_eq!(response.status(), status);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["error"], error_code);
    }

    #[tokio::test]
    async fn save_scene_draft_route_rejects_stale_revision() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let create_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        let body = to_bytes(create_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");
        let scene_id = "00000000-0000-0000-0000-000000000113";

        let first_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{novel_id}/scenes/{scene_id}/draft"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"base_revision":null,"draft_text":"first draft"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("save draft request should succeed");

        assert_eq!(first_response.status(), StatusCode::OK);

        let stale_response = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{novel_id}/scenes/{scene_id}/draft"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"base_revision":0,"draft_text":"stale draft"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("stale draft request should succeed");

        assert_eq!(stale_response.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn get_scene_draft_route_returns_empty_draft_when_missing() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let create_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"Ash Crown","target_reader":"Progression readers","long_term_promise":"A fallen heir rebuilds a flame empire."}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        let body = to_bytes(create_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");
        let scene_id = "00000000-0000-0000-0000-000000000113";

        let draft_response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/novels/{novel_id}/scenes/{scene_id}/draft"))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("get draft request should succeed");

        assert_eq!(draft_response.status(), StatusCode::OK);
        let body = to_bytes(draft_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(json["scene_id"], scene_id);
        assert_eq!(json["revision"], 0);
        assert_eq!(json["draft_text"], "");
    }

    #[tokio::test]
    async fn write_chapter_route_accepts_submitted_scene_drafts() {
        let _guard = with_team_pipeline_env_lock();
        set_team_pipeline_off();
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/write-chapter")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"scene_drafts":[{"scene_id":null,"text":"林辰把火种线索藏在心底。"}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["accepted_scene_count"], 1);
        assert_eq!(json["blocked_scene_count"], 0);
    }

    #[tokio::test]
    async fn v2_write_chapter_route_requires_existing_novel_and_chapter() {
        let _guard = with_team_pipeline_env_lock();
        std::env::set_var(
            novelforge_engine::team_runtime::TEAM_PIPELINE_FLAG,
            "primary",
        );
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);
        let novel_id = uuid::Uuid::now_v7();
        let chapter_id = uuid::Uuid::now_v7();

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{novel_id}/chapters/{chapter_id}/write"
                    ))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"scene_drafts":[{"scene_id":null,"text":"林辰把火种线索藏在心底。"}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn v2_write_chapter_route_uses_chapter_length_target_in_payload() {
        let _guard = with_team_pipeline_env_lock();
        std::env::set_var(
            novelforge_engine::team_runtime::TEAM_PIPELINE_FLAG,
            "primary",
        );
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let create_novel_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"刀客","target_reader":"热血武侠读者","long_term_promise":"刀客以凡身破局。"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        assert_eq!(create_novel_response.status(), StatusCode::CREATED);
        let body = to_bytes(create_novel_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");

        let create_chapter_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/chapters"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"第一章","draft":"刀客入城。","length_target_min":5200,"length_target_max":5600}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create chapter request should succeed");
        assert_eq!(create_chapter_response.status(), StatusCode::CREATED);
        let body = to_bytes(create_chapter_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let chapter: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let chapter_id = chapter["chapter_id"]
            .as_str()
            .expect("chapter_id should exist");

        let write_response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/chapters/{chapter_id}/write"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"idempotency_key":"v2-length-target","scene_drafts":[{"scene_id":null,"text":"刀客把断刃藏进袖中。"}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");
        assert_eq!(write_response.status(), StatusCode::OK);
        let body = to_bytes(write_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let write: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let job_id = write["job_id"].as_str().expect("job_id should exist");

        let payload: String = sqlx::query_scalar("SELECT payload_json FROM jobs WHERE job_id = ?")
            .bind(job_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        let payload: Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(payload["chapter_plan"]["length_target"]["min"], 5200);
        assert_eq!(payload["chapter_plan"]["length_target"]["max"], 5600);
    }

    #[tokio::test]
    async fn v2_write_chapter_route_inherits_novel_default_length_target() {
        let _guard = with_team_pipeline_env_lock();
        std::env::set_var(
            novelforge_engine::team_runtime::TEAM_PIPELINE_FLAG,
            "primary",
        );
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let create_novel_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"星火","target_reader":"热血读者","long_term_promise":"少年一路追光。"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        assert_eq!(create_novel_response.status(), StatusCode::CREATED);
        let body = to_bytes(create_novel_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");

        let settings_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/novels/{novel_id}/settings"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"default_length_target_min":5000,"default_length_target_max":6000}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("settings request should succeed");
        assert_eq!(settings_response.status(), StatusCode::OK);

        let create_chapter_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/chapters"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"title":"第一章","draft":"星火初燃。"}"#))
                    .expect("request should build"),
            )
            .await
            .expect("create chapter request should succeed");
        assert_eq!(create_chapter_response.status(), StatusCode::CREATED);
        let body = to_bytes(create_chapter_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let chapter: Value = serde_json::from_slice(&body).expect("body should be JSON");
        assert_eq!(chapter["length_target_min"], 5000);
        assert_eq!(chapter["length_target_max"], 6000);
        let chapter_id = chapter["chapter_id"]
            .as_str()
            .expect("chapter_id should exist");

        let write_response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/chapters/{chapter_id}/write"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"idempotency_key":"v2-novel-default-length-target","scene_drafts":[{"scene_id":null,"text":"星火在夜色里亮起。"}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");
        assert_eq!(write_response.status(), StatusCode::OK);
        let body = to_bytes(write_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let write: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let job_id = write["job_id"].as_str().expect("job_id should exist");

        let payload: String = sqlx::query_scalar("SELECT payload_json FROM jobs WHERE job_id = ?")
            .bind(job_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        let payload: Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(payload["chapter_plan"]["length_target"]["min"], 5000);
        assert_eq!(payload["chapter_plan"]["length_target"]["max"], 6000);
    }

    #[tokio::test]
    async fn v2_write_chapter_route_records_chapter_plan_constraints_and_post_write_state() {
        let _guard = with_team_pipeline_env_lock();
        std::env::set_var(
            novelforge_engine::team_runtime::TEAM_PIPELINE_FLAG,
            "primary",
        );
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let create_novel_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/novels")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"title":"九霄","target_reader":"修仙读者","long_term_promise":"废柴站上九霄之巅。"}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("create novel request should succeed");
        assert_eq!(create_novel_response.status(), StatusCode::CREATED);
        let body = to_bytes(create_novel_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let created: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let novel_id = created["novel_id"].as_str().expect("novel_id should exist");

        let setup_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/guided-setup/complete"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"premise":"林越被家族抛弃后觉醒封印灵根","ending_anchor":"站在九霄之巅","characters":[],"world_bible":{"settings":[{"kind":"power","name":"修仙体系"}],"rules":[{"id":"rule-1","description":"强行突破消耗寿命"}],"locations":[],"timeline":[]},"arcs":[{"index":1,"title":"深渊觉醒","summary":"废柴现世到传承觉醒","chapter_range_start":1,"chapter_range_end":15,"status":"Draft","beats":[{"beat_type":"Setup","chapter_slot":1,"anchored":true,"intensity":0.5,"summary":"深渊传承","constraints":[{"kind":"MustHappen","description":"护法者见证传承","params":{}}],"foreshadowing":[],"character_refs":[],"plotlines":[],"dependencies":[],"sort_order":1}]}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("guided setup request should succeed");
        assert_eq!(setup_response.status(), StatusCode::CREATED);

        let create_chapter_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/chapters"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"title":"第一章","draft":"深渊初醒。"}"#))
                    .expect("request should build"),
            )
            .await
            .expect("create chapter request should succeed");
        assert_eq!(create_chapter_response.status(), StatusCode::CREATED);
        let body = to_bytes(create_chapter_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let chapter: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let chapter_id = chapter["chapter_id"]
            .as_str()
            .expect("chapter_id should exist");

        let write_response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/novels/{novel_id}/chapters/{chapter_id}/write"))
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"idempotency_key":"v2-plan-state","scene_drafts":[{"scene_id":null,"text":"林越在深渊里护住灵根。"}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");
        assert_eq!(write_response.status(), StatusCode::OK);
        let body = to_bytes(write_response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let write: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let job_id = write["job_id"].as_str().expect("job_id should exist");

        let payload: String = sqlx::query_scalar("SELECT payload_json FROM jobs WHERE job_id = ?")
            .bind(job_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        let payload: Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(
            payload["chapter_plan"]["master_beat"]["summary"],
            "深渊传承"
        );
        assert_eq!(
            payload["chapter_plan"]["world_bible_rules"][0]["description"],
            "强行突破消耗寿命"
        );
        assert_eq!(
            payload["chapter_plan"]["anchor"]["constraints"][0]["description"],
            "护法者见证传承"
        );

        let anchor_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM chapter_anchor WHERE chapter_id = ?")
                .bind(chapter_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(anchor_count, 1);

        let series_state: String =
            sqlx::query_scalar("SELECT state_json FROM series_state WHERE novel_id = ?")
                .bind(novel_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        let series_state: Value = serde_json::from_str(&series_state).unwrap();
        assert_eq!(series_state["last_written_chapter_id"], chapter_id);
        assert_eq!(
            series_state["deviation_review"]["status"],
            "deviation_detected"
        );
        assert_eq!(series_state["deviation_review"]["deviation_count"], 1);

        let deviation_count: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*)
            FROM deviation_log d
            JOIN chapters c ON c.chapter_id = d.chapter_id
            WHERE c.novel_id = ?
            "#,
        )
        .bind(novel_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(deviation_count, 1);

        let anchor: (Option<i64>, Option<f64>) = sqlx::query_as(
            "SELECT was_satisfied, fidelity_score FROM chapter_anchor WHERE chapter_id = ?",
        )
        .bind(chapter_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(anchor.0, Some(0));
        assert!(anchor.1.is_some_and(|score| (score - 0.4).abs() < 0.0001));
    }

    #[tokio::test]
    async fn write_chapter_route_primary_mode_uses_team_publish_kernel() {
        let _guard = with_team_pipeline_env_lock();
        std::env::set_var(
            novelforge_engine::team_runtime::TEAM_PIPELINE_FLAG,
            "primary",
        );
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/write-chapter")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"idempotency_key":"primary-route-1","scene_drafts":[{"scene_id":null,"text":"林辰把火种线索藏在心底。"}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");
        let job_id = json["job_id"].as_str().expect("job_id should exist");

        let artifact_type: String = sqlx::query_scalar(
            "SELECT artifact_type FROM candidate_artifacts WHERE job_id = ? AND artifact_type = 'TeamPublish'",
        )
        .bind(job_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(artifact_type, "TeamPublish");

        let read_model_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM read_model_current")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(read_model_count, 1);

        let stage_count: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*)
            FROM workflow_events
            WHERE job_id = ?
              AND json_extract(payload_json, '$.stage') IN ('plan', 'publish')
            "#,
        )
        .bind(job_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(stage_count >= 2);
    }

    #[tokio::test]
    async fn write_chapter_route_reuses_duplicate_submitted_idempotency_key() {
        let _guard = with_team_pipeline_env_lock();
        set_team_pipeline_off();
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let body = r#"{"idempotency_key":"repeat-safe-submit","scene_drafts":[{"scene_id":null,"text":"林辰把火种线索藏在心底。"}]}"#;

        for _ in 0..2 {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/jobs/write-chapter")
                        .header("content-type", "application/json")
                        .header("x-novelforge-session", "local-dev-token")
                        .body(Body::from(body))
                        .expect("request should build"),
                )
                .await
                .expect("write chapter request should succeed");

            assert_eq!(response.status(), StatusCode::OK);
        }

        let submitted_scene_events: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM event_store WHERE idempotency_key LIKE 'phase-1c:%scene-0-submitted'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(submitted_scene_events, 1);
    }

    #[tokio::test]
    async fn write_chapter_route_rejects_blank_submitted_drafts_as_empty() {
        let _guard = with_team_pipeline_env_lock();
        set_team_pipeline_off();
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/write-chapter")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"scene_drafts":[{"scene_id":null,"text":"   "}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);

        let artifact_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM candidate_artifacts")
            .fetch_one(&pool)
            .await
            .unwrap();

        assert_eq!(artifact_count, 0);
    }

    #[tokio::test]
    async fn write_chapter_route_rejects_empty_submitted_scene_drafts() {
        let _guard = with_team_pipeline_env_lock();
        set_team_pipeline_off();
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/write-chapter")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"scene_drafts":[]}"#))
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);

        let artifact_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM candidate_artifacts")
            .fetch_one(&pool)
            .await
            .unwrap();

        assert_eq!(artifact_count, 0);
    }

    #[tokio::test]
    async fn write_chapter_route_rejects_malformed_submitted_json() {
        let _guard = with_team_pipeline_env_lock();
        set_team_pipeline_off();
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/write-chapter")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(r#"{"scene_drafts":["#))
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");

        assert_ne!(response.status(), StatusCode::OK);
        assert!(response.status().is_client_error());

        let artifact_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM candidate_artifacts")
            .fetch_one(&pool)
            .await
            .unwrap();

        assert_eq!(artifact_count, 0);
    }

    #[tokio::test]
    async fn write_chapter_route_ignores_blank_drafts_when_submitted_with_valid_drafts() {
        let _guard = with_team_pipeline_env_lock();
        set_team_pipeline_off();
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/write-chapter")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"scene_drafts":[{"scene_id":null,"text":"   "},{"scene_id":null,"text":"林辰把火种线索藏在心底。"}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["accepted_scene_count"], 1);
        assert_eq!(json["blocked_scene_count"], 0);
    }

    #[tokio::test]
    async fn write_chapter_route_blocks_submitted_scene_drafts_with_fatal_findings() {
        let _guard = with_team_pipeline_env_lock();
        set_team_pipeline_off();
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool);

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/write-chapter")
                    .header("content-type", "application/json")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::from(
                        r#"{"scene_drafts":[{"scene_id":null,"text":"The elder announces the hidden ember secret before the whole sect."}]}"#,
                    ))
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["accepted_scene_count"], 0);
        assert_eq!(json["blocked_scene_count"], 1);
    }

    #[tokio::test]
    async fn write_chapter_persists_artifacts_events_and_read_model_idempotently() {
        let _guard = with_team_pipeline_env_lock();
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/write-chapter")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("write chapter request should succeed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["accepted_scene_count"], 3);
        assert_eq!(json["blocked_scene_count"], 0);

        let artifact_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM candidate_artifacts")
            .fetch_one(&pool)
            .await
            .unwrap();
        let event_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM event_store")
            .fetch_one(&pool)
            .await
            .unwrap();
        let read_model_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM read_model_current")
            .fetch_one(&pool)
            .await
            .unwrap();

        assert!(artifact_count > 0);
        assert!(event_count > 0);
        assert_eq!(read_model_count, 1);

        let replay_response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/write-chapter")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("write chapter replay should succeed");

        assert_eq!(replay_response.status(), StatusCode::OK);

        let replay_event_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM event_store")
            .fetch_one(&pool)
            .await
            .unwrap();

        assert_eq!(replay_event_count, event_count);

        let read_model: Value =
            sqlx::query_scalar("SELECT model_json FROM read_model_current LIMIT 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        let target_chars = read_model["chapter_length"]["target_chars"]
            .as_u64()
            .expect("chapter length target should be persisted");
        assert!((7_000..=10_000).contains(&target_chars));
    }

    #[tokio::test]
    async fn current_read_model_route_returns_not_found_before_seed() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/read-model/current")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("read model request should succeed");

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn current_read_model_route_returns_phase_1a_story_state_after_seed() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        novelforge_engine::demo_runtime::seed_demo(&pool)
            .await
            .expect("demo seed should succeed");

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/read-model/current")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("read model request should succeed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["novel"]["title"], "Ember Ascendant");
        assert_eq!(json["plotlines"][0]["name"], "Hidden ember path");
    }

    #[tokio::test]
    async fn current_review_route_returns_blocked_fatal_count() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        novelforge_engine::demo_runtime::seed_demo(&pool)
            .await
            .expect("demo seed should succeed");

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/review/current")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("review request should succeed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["final_verdict"], "blocked");
        assert_eq!(json["fatal_findings"], 1);
    }

    #[tokio::test]
    async fn quality_report_route_returns_explanations() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        novelforge_engine::demo_runtime::seed_demo(&pool)
            .await
            .expect("demo seed should succeed");

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .uri("/api/quality-report/current")
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("quality report request should succeed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["final_verdict"], "blocked");
        assert_eq!(json["fatal_count"], 1);
        assert_eq!(json["human_confirmation_required"], true);
        assert_eq!(json["explanations"][0]["severity"], "fatal");
    }

    #[tokio::test]
    async fn quality_confirmation_route_updates_human_state() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        novelforge_engine::demo_runtime::seed_demo(&pool)
            .await
            .expect("demo seed should succeed");

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/quality-report/confirmation")
                    .header("x-novelforge-session", "local-dev-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"action":"mark_false_positive"}"#))
                    .expect("request should build"),
            )
            .await
            .expect("quality confirmation request should succeed");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body should read");
        let json: Value = serde_json::from_slice(&body).expect("body should be JSON");

        assert_eq!(json["false_positive_state"], "marked_false_positive");
        assert_eq!(json["human_confirmation_state"], "confirmed");
    }

    #[tokio::test]
    async fn quality_confirmation_persists_into_novel_quality_report() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let created = novelforge_engine::product_runtime::create_novel(
            &pool,
            novelforge_core::api::CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();

        let app = super::app_with_pool(pool);
        let confirm_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/novels/{}/quality-report/confirmation",
                        created.novel_id.0
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"action":"mark_false_positive"}"#))
                    .expect("request should build"),
            )
            .await
            .expect("confirmation request should succeed");
        assert_eq!(confirm_response.status(), StatusCode::OK);

        let report_response = app
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/novels/{}/quality-report/current",
                        created.novel_id.0
                    ))
                    .header("x-novelforge-session", "local-dev-token")
                    .body(Body::empty())
                    .expect("request should build"),
            )
            .await
            .expect("quality report request should succeed");

        let body = to_bytes(report_response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["false_positive_state"], "marked_false_positive");
        assert_eq!(json["human_confirmation_state"], "confirmed");
    }

    #[tokio::test]
    async fn quality_confirmation_route_rejects_unknown_action() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let response = super::app_with_pool(pool)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/quality-report/confirmation")
                    .header("x-novelforge-session", "local-dev-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"action":"skip_review"}"#))
                    .expect("request should build"),
            )
            .await
            .expect("quality confirmation request should succeed");

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
}
