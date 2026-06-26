use axum::{
    routing::{get, post},
    Router,
};
use tower_http::trace::TraceLayer;

use crate::{routes, ws};

pub fn app() -> Router {
    Router::new()
        .route("/api/health", get(routes::health))
        .route("/api/jobs/write-chapter", post(routes::write_chapter))
        .route("/api/read-model/current", get(routes::read_model_current))
        .route("/api/review/current", get(routes::review_current))
        .route("/api/settings", get(routes::settings))
        .route("/api/ws/jobs/:job_id", get(ws::job_ws))
        .layer(TraceLayer::new_for_http())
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
        let response = super::app()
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
    async fn write_chapter_route_returns_scene_counts() {
        let response = super::app()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/jobs/write-chapter")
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
}
