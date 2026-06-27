use axum::{
    extract::{Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::Response,
    routing::{get, post, put},
    Router,
};
use sqlx::SqlitePool;
use tower_http::trace::TraceLayer;

use crate::{routes, ws};

const DEFAULT_DATABASE_URL: &str = "sqlite:.novelforge/novelforge.sqlite";
const DEFAULT_SESSION_TOKEN: &str = "local-dev-token";

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub session_token: String,
}

pub async fn app() -> anyhow::Result<Router> {
    let database_url = std::env::var("NOVELFORGE_DATABASE_URL")
        .unwrap_or_else(|_| DEFAULT_DATABASE_URL.to_owned());
    let pool = novelforge_store::db::connect(&database_url).await?;

    Ok(app_with_pool_and_token(pool, session_token()))
}

#[cfg(test)]
pub fn app_with_pool(pool: SqlitePool) -> Router {
    app_with_pool_and_token(pool, DEFAULT_SESSION_TOKEN.to_owned())
}

fn app_with_pool_and_token(pool: SqlitePool, session_token: String) -> Router {
    let state = AppState {
        pool,
        session_token: session_token.clone(),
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
        .route_layer(middleware::from_fn_with_state(
            session_token,
            require_session,
        ))
        .with_state(state.clone());

    Router::new()
        .route("/api/health", get(routes::health))
        .route(
            "/api/ws/jobs/:job_id",
            get(ws::job_ws).with_state(state.clone()),
        )
        .merge(protected)
        .layer(TraceLayer::new_for_http())
}

async fn require_session(
    State(expected_token): State<String>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let authorized = request
        .headers()
        .get("x-novelforge-session")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value == expected_token);

    if authorized {
        Ok(next.run(request).await)
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

fn session_token() -> String {
    std::env::var("NOVELFORGE_SESSION_TOKEN").unwrap_or_else(|_| DEFAULT_SESSION_TOKEN.to_owned())
}

#[cfg(test)]
mod tests {
    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
    };
    use serde_json::Value;
    use tower::ServiceExt;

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
        assert_eq!(json["status"], "queued");
    }

    #[tokio::test]
    async fn write_chapter_uses_configured_openai_provider() {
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
    async fn write_chapter_records_provider_telemetry() {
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
        assert_eq!(json["total_tokens"], 1200);
        assert_eq!(json["error_count"], 0);
    }

    #[tokio::test]
    async fn write_chapter_route_returns_scene_counts() {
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

        assert_eq!(json["accepted_scene_count"], 2);
        assert_eq!(json["blocked_scene_count"], 1);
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
        assert!(!json["audit_records"].as_array().unwrap().is_empty());
        assert!(!json["plotlines"].as_array().unwrap().is_empty());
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
    async fn write_chapter_route_accepts_submitted_scene_drafts() {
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
    async fn write_chapter_route_reuses_duplicate_submitted_idempotency_key() {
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

        assert_eq!(json["accepted_scene_count"], 2);
        assert_eq!(json["blocked_scene_count"], 1);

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
