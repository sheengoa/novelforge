use axum::{
    extract::{Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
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
        .route("/api/jobs/write-chapter", post(routes::write_chapter))
        .route("/api/read-model/current", get(routes::current_read_model))
        .route("/api/review/current", get(routes::current_review))
        .route("/api/settings", get(routes::settings))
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
}
