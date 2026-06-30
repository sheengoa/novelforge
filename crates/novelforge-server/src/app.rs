use axum::{
    extract::{ConnectInfo, Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::Response,
    routing::{get, get_service, post, put},
    Router,
};
use novelforge_core::ids::JobId;
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Instant,
};
use tower::limit::ConcurrencyLimitLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

use crate::{routes, ws};

const DEFAULT_DATABASE_URL: &str = "sqlite:.novelforge/novelforge.sqlite";
const DEFAULT_BIND_ADDR: &str = "127.0.0.1:3000";
const DEFAULT_ENV: &str = "development";
const DEFAULT_SESSION_TOKEN: &str = "local-dev-token";
const DEFAULT_DB_MAX_CONNECTIONS: u32 = 3;
const DEFAULT_MAX_CONCURRENT_REQUESTS: usize = 50;
const DEFAULT_INTERRUPTED_JOB_THRESHOLD_SECS: i128 = 5 * 60;
const JOB_WATCHDOG_INTERVAL_SECS: u64 = 60;
const WAL_CHECKPOINT_INTERVAL_SECS: u64 = 300;

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub ws_tickets: Arc<Mutex<HashMap<String, JobWsTicket>>>,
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
    novelforge_store::job_queue::mark_interrupted_running_jobs(
        &pool,
        config.interrupted_job_threshold_nanos,
    )
    .await?;

    // Background: periodic job watchdog
    let watchdog_pool = pool.clone();
    let watchdog_threshold = config.interrupted_job_threshold_nanos;
    tokio::spawn(async move {
        let mut interval =
            tokio::time::interval(std::time::Duration::from_secs(JOB_WATCHDOG_INTERVAL_SECS));
        loop {
            interval.tick().await;
            if let Err(err) = novelforge_store::job_queue::mark_interrupted_running_jobs(
                &watchdog_pool,
                watchdog_threshold,
            )
            .await
            {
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
            if let Err(err) = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
                .execute(&wal_pool)
                .await
            {
                tracing::warn!(error = %err, "WAL checkpoint failed");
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
        ws_tickets: Arc::new(Mutex::new(HashMap::new())),
    };
    let protected = Router::new()
        .route(
            "/api/novels",
            get(routes::list_novels).post(routes::create_novel),
        )
        .route(
            "/api/novels/:novel_id/scenes/:scene_id/draft",
            get(routes::get_scene_draft).put(routes::save_scene_draft),
        )
        .route(
            "/api/novels/:novel_id/read-model/current",
            get(routes::novel_read_model),
        )
        .route(
            "/api/novels/:novel_id/review/current",
            get(routes::novel_review),
        )
        .route(
            "/api/novels/:novel_id/quality-report/current",
            get(routes::novel_quality_report),
        )
        .route(
            "/api/novels/:novel_id/quality-report/confirmation",
            post(routes::confirm_novel_quality_report),
        )
        .route("/api/novels/:novel_id/export", get(routes::export_novel))
        .route("/api/jobs", post(routes::create_queue_job))
        .route("/api/jobs/generate-preview", post(routes::generate_preview))
        .route("/api/jobs/:queue_job_id", get(routes::get_queue_job))
        .route(
            "/api/jobs/:queue_job_id/cancel",
            post(routes::cancel_queue_job),
        )
        .route(
            "/api/jobs/:queue_job_id/retry",
            post(routes::retry_queue_job),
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
            "/api/ws/jobs/:job_id/ticket",
            post(ws::create_job_ws_ticket),
        )
        .route_layer(middleware::from_fn_with_state(
            session_token,
            require_session,
        ))
        .with_state(state.clone());

    let router = Router::new()
        .route("/api/health", get(routes::health))
        .route(
            "/api/ws/jobs/:job_id",
            get(ws::job_ws).with_state(state.clone()),
        )
        .merge(protected)
        .layer(ConcurrencyLimitLayer::new(DEFAULT_MAX_CONCURRENT_REQUESTS))
        .layer(TraceLayer::new_for_http());

    if let Some(static_dir) = static_dir {
        return router
            .route(
                "/",
                get_service(ServeFile::new(static_dir.join("index.html")))
                    .handle_error(|_| async { StatusCode::NOT_FOUND }),
            )
            .nest_service("/assets", ServeDir::new(static_dir.join("assets")));
    }

    router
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

    let authorized = token_value.is_some_and(|value| value == expected_token);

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
mod tests {
    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
    };
    use serde_json::Value;
    use std::sync::{Mutex, MutexGuard};
    use tower::ServiceExt;

    static TEAM_PIPELINE_ENV_LOCK: Mutex<()> = Mutex::new(());

    fn with_team_pipeline_env_lock() -> MutexGuard<'static, ()> {
        let guard = TEAM_PIPELINE_ENV_LOCK.lock().unwrap();
        std::env::remove_var(novelforge_engine::team_runtime::TEAM_PIPELINE_FLAG);
        guard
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
        let app = super::app_with_pool(pool);
        let job_id = uuid::Uuid::now_v7();

        let response = app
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
        let app = super::app_with_pool(pool);
        let job_id = uuid::Uuid::now_v7();

        let response = app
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
        let app = super::app_with_pool(pool);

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
        let app = super::app_with_pool(pool);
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
        novelforge_store::settings::save_provider_settings(
            &pool,
            &novelforge_core::api::ProviderSettingsRequest {
                provider_kind: "openai_compatible".to_owned(),
                base_url: Some("https://api.example.test/v1".to_owned()),
                model: "writer".to_owned(),
                api_key_env: Some("NOVELFORGE_REAL_PROVIDER_API_KEY".to_owned()),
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

        assert_eq!(json["api_key_env"], "NOVELFORGE_REAL_PROVIDER_API_KEY");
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
        let app = super::app_with_pool(pool);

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
        novelforge_store::operation_history::record_operation(
            &pool,
            "backup",
            "ok",
            "backup created",
            serde_json::json!({ "path": "backup-a" }),
        )
        .await
        .unwrap();
        let app = super::app_with_pool(pool);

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
                        r#"{"job_kind":"write_chapter","payload_json":{"source":"test"}}"#,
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
                        r#"{"scene_drafts":[{"scene_id":null,"text":"Lin Chen hides the ember clue."}]}"#,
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
                        r#"{"idempotency_key":"primary-route-1","scene_drafts":[{"scene_id":null,"text":"Lin Chen hides the ember clue."}]}"#,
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

        let read_model_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM read_model_current")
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
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let app = super::app_with_pool(pool.clone());
        let body = r#"{"idempotency_key":"repeat-safe-submit","scene_drafts":[{"scene_id":null,"text":"Lin Chen hides the ember clue."}]}"#;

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
                        r#"{"scene_drafts":[{"scene_id":null,"text":"   "},{"scene_id":null,"text":"Lin Chen hides the ember clue."}]}"#,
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
