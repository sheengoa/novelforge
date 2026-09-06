//! 健康检查、就绪探针、运行时配置下发、诊断导出、操作历史与恢复操作端点。

use crate::app::AppState;
use axum::extract::State;
use axum::http::header;
use axum::http::HeaderMap;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use novelforge_core::api::RecoveryActionResponse;
use novelforge_core::api::SettingsResponse;
use serde::Serialize;
use sqlx::SqlitePool;
use uuid::Uuid;

use super::default_provider_settings;
use super::settings_response;
use super::ErrorResponse;

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    status: &'static str,
}

#[derive(Debug, Serialize)]
pub struct OperationHistoryResponse {
    operations: Vec<OperationHistoryItem>,
}

#[derive(Debug, Serialize)]
pub struct OperationHistoryItem {
    operation_kind: String,
    status: String,
    message: String,
    created_at: String,
}

#[derive(Debug, Serialize)]
pub struct DiagnosticsExportResponse {
    trace_id: String,
    settings: SettingsResponse,
    diagnostics: novelforge_core::api::DiagnosticsResponse,
    recent_operations: Vec<OperationHistoryItem>,
    job_summary: JobSummary,
    migration_version: i64,
}

#[derive(Debug, Serialize)]
pub struct JobSummary {
    total_jobs: u64,
    queued_jobs: u64,
    running_jobs: u64,
    failed_jobs: u64,
    cancelled_jobs: u64,
}

pub async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

/// 仅接受本机回环来源的请求：`Host` 必须是 localhost/127.0.0.1/[::1]，
/// 且携带 `Sec-Fetch-Site` 时必须是同源/同站（阻断 DNS rebinding 与跨站脚本包含）。
fn runtime_config_request_is_local(headers: &HeaderMap) -> bool {
    if let Some(site) = headers
        .get("sec-fetch-site")
        .and_then(|value| value.to_str().ok())
    {
        if !matches!(site, "same-origin" | "same-site" | "none") {
            return false;
        }
    }

    headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(is_loopback_host_header)
        .unwrap_or(false)
}

fn is_loopback_host_header(value: &str) -> bool {
    let value = value.trim();
    if let Some(stripped) = value.strip_prefix('[') {
        let host = stripped.split(']').next().unwrap_or("");
        return host == "::1";
    }
    match value.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
            matches!(host, "localhost" | "127.0.0.1")
        }
        _ => matches!(value, "localhost" | "127.0.0.1"),
    }
}

pub async fn runtime_config(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !runtime_config_request_is_local(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let token = state.session_token;
    let token_json =
        serde_json::to_string(&token).unwrap_or_else(|_| "\"local-dev-token\"".to_owned());
    let body =
        format!("globalThis.__NOVELFORGE_RUNTIME_CONFIG__ = {{ sessionToken: {token_json} }};\n");

    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/javascript; charset=utf-8")
        .header("cache-control", "no-store")
        .header("x-content-type-options", "nosniff")
        .body(body.into())
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub async fn readiness(State(state): State<AppState>) -> (StatusCode, Json<serde_json::Value>) {
    // Keep the local mock provider usable when optional infrastructure is absent.
    // Other provider kinds remain unavailable
    // until their configured credentials are verified by the provider flow.
    let provider_check = match novelforge_store::settings::load_provider_settings(&state.pool).await
    {
        Ok(Some(settings)) if settings.provider_kind == "mock" => {
            serde_json::json!({
                "ready": true,
                "status": "mock",
                "message": "mock provider ready"
            })
        }
        Ok(None) => serde_json::json!({
            "ready": true,
            "status": "mock",
            "message": "mock provider ready"
        }),
        Ok(Some(_)) => serde_json::json!({
            "ready": false,
            "status": "not_configured",
            "message": "模型服务未配置"
        }),
        Err(error) => {
            tracing::warn!(error = %error, "failed to load provider readiness");
            serde_json::json!({
                "ready": false,
                "status": "unavailable",
                "message": "模型服务状态不可用"
            })
        }
    };
    let database_ready = sqlx::query("SELECT 1").execute(&state.pool).await.is_ok();
    let provider_ready = provider_check
        .get("ready")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let ready = database_ready && provider_ready;
    let status = if ready { "ready" } else { "degraded" };

    (
        if ready {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        },
        Json(serde_json::json!({
            "status": status,
            "checks": {
                "database": {
                    "ready": database_ready,
                    "message": if database_ready { serde_json::Value::Null } else { serde_json::json!("本地数据库不可用") }
                },
                "cache": { "ready": true, "optional": true },
                "object_storage": { "ready": true, "optional": true },
                "artifacts": { "ready": true, "optional": true },
                "search": { "ready": true, "optional": true },
                "provider": provider_check,
                "worker_queue": { "ready": true, "mode": "in_process" },
            }
        })),
    )
}

pub async fn diagnostics(State(state): State<AppState>) -> Response {
    match novelforge_store::telemetry::load_diagnostics(&state.pool).await {
        Ok(diagnostics) => (StatusCode::OK, Json(diagnostics)).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "load diagnostics failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "diagnostics_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn diagnostics_export(State(state): State<AppState>) -> Response {
    let trace_id = Uuid::now_v7().to_string();

    match load_diagnostics_export(&state.pool, &trace_id).await {
        Ok(export) => {
            let mut response = (StatusCode::OK, Json(export)).into_response();
            if let Ok(header_value) = HeaderValue::from_str(&trace_id) {
                response
                    .headers_mut()
                    .insert("x-novelforge-trace-id", header_value);
            }
            response
        }
        Err(error) => {
            tracing::error!(trace_id = %trace_id, error = %error, "load diagnostics export failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "diagnostics_export_unavailable",
                }),
            )
                .into_response()
        }
    }
}

async fn load_diagnostics_export(
    pool: &SqlitePool,
    trace_id: &str,
) -> anyhow::Result<DiagnosticsExportResponse> {
    let settings = novelforge_store::settings::load_provider_settings(pool)
        .await?
        .unwrap_or_else(default_provider_settings);
    let diagnostics = novelforge_store::telemetry::load_diagnostics(pool).await?;
    let recent_operations = novelforge_store::operation_history::list_operations(pool, 50)
        .await?
        .into_iter()
        .map(|operation| OperationHistoryItem {
            operation_kind: operation.operation_kind,
            status: operation.status,
            message: operation.message,
            created_at: operation.created_at,
        })
        .collect();
    let job_summary = load_job_summary(pool).await?;
    let migration_version = sqlx::query_scalar::<_, i64>("PRAGMA user_version")
        .fetch_one(pool)
        .await?;

    Ok(DiagnosticsExportResponse {
        trace_id: trace_id.to_owned(),
        settings: settings_response(settings),
        diagnostics,
        recent_operations,
        job_summary,
        migration_version,
    })
}

async fn load_job_summary(pool: &SqlitePool) -> anyhow::Result<JobSummary> {
    let (total_jobs, queued_jobs, running_jobs, failed_jobs, cancelled_jobs) =
        sqlx::query_as::<_, (i64, i64, i64, i64, i64)>(
            r#"
            SELECT
                COUNT(*) AS total_jobs,
                COALESCE(SUM(CASE WHEN status IN ('queued', 'retry_queued') THEN 1 ELSE 0 END), 0) AS queued_jobs,
                COALESCE(SUM(CASE WHEN status = 'running' THEN 1 ELSE 0 END), 0) AS running_jobs,
                COALESCE(SUM(CASE WHEN status = 'failed' THEN 1 ELSE 0 END), 0) AS failed_jobs,
                COALESCE(SUM(CASE WHEN status = 'cancelled' THEN 1 ELSE 0 END), 0) AS cancelled_jobs
            FROM job_queue
            "#,
        )
        .fetch_one(pool)
        .await?;

    Ok(JobSummary {
        total_jobs: total_jobs as u64,
        queued_jobs: queued_jobs as u64,
        running_jobs: running_jobs as u64,
        failed_jobs: failed_jobs as u64,
        cancelled_jobs: cancelled_jobs as u64,
    })
}

pub async fn operations(State(state): State<AppState>) -> Response {
    match novelforge_store::operation_history::list_operations(&state.pool, 50).await {
        Ok(operations) => {
            let operations = operations
                .into_iter()
                .map(|operation| OperationHistoryItem {
                    operation_kind: operation.operation_kind,
                    status: operation.status,
                    message: operation.message,
                    created_at: operation.created_at,
                })
                .collect();

            (
                StatusCode::OK,
                Json(OperationHistoryResponse { operations }),
            )
                .into_response()
        }
        Err(error) => {
            tracing::error!(error = %error, "load operations failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "operations_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn recover_provider_config(State(state): State<AppState>) -> Response {
    let settings = match novelforge_store::settings::load_provider_settings(&state.pool).await {
        Ok(Some(settings)) => settings,
        Ok(None) => default_provider_settings(),
        Err(error) => {
            tracing::error!(error = %error, "failed to load provider recovery settings");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "recovery_unavailable",
                }),
            )
                .into_response();
        }
    };

    let response = match settings
        .api_key_env
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        Some(env_name) if std::env::var(env_name).is_err() => RecoveryActionResponse {
            action: "provider-config".to_owned(),
            status: "needs_user_action".to_owned(),
            message: format!(
                "Set environment variable {env_name} and retry provider health check."
            ),
        },
        _ => RecoveryActionResponse {
            action: "provider-config".to_owned(),
            status: "ok".to_owned(),
            message: "Provider configuration is ready.".to_owned(),
        },
    };

    (StatusCode::OK, Json(response)).into_response()
}

pub async fn recover_draft_conflict() -> Response {
    (
        StatusCode::OK,
        Json(RecoveryActionResponse {
            action: "draft-conflict".to_owned(),
            status: "needs_user_action".to_owned(),
            message: "Reload scene or keep local copy before saving again.".to_owned(),
        }),
    )
        .into_response()
}

pub async fn recover_backup_restore(State(state): State<AppState>) -> Response {
    let operations =
        match novelforge_store::operation_history::list_operations(&state.pool, 50).await {
            Ok(operations) => operations,
            Err(error) => {
                tracing::error!(error = %error, "load backup recovery operation failed");
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse {
                        error: "recovery_unavailable",
                    }),
                )
                    .into_response();
            }
        };

    let response = operations
        .into_iter()
        .find(|operation| {
            operation.operation_kind == "backup" || operation.operation_kind == "restore"
        })
        .map(|operation| RecoveryActionResponse {
            action: "backup-restore".to_owned(),
            status: operation.status,
            message: format!(
                "Latest {} operation: {}",
                operation.operation_kind, operation.message
            ),
        })
        .unwrap_or_else(|| RecoveryActionResponse {
            action: "backup-restore".to_owned(),
            status: "not_available".to_owned(),
            message: "Operation history is not available yet.".to_owned(),
        });

    (StatusCode::OK, Json(response)).into_response()
}
