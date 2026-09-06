//! 模型服务商设置：读取、保存与连通性健康检查。

use crate::app::AppState;
use axum::extract::Json as ExtractJson;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use novelforge_core::api::ProviderHealthResponse;
use novelforge_core::api::ProviderSettingsRequest;

use super::bad_request;
use super::default_provider_settings;
use super::settings_response;
use super::validation_error;
use super::ErrorResponse;

pub async fn settings(State(state): State<AppState>) -> Response {
    match novelforge_store::settings::load_provider_settings(&state.pool).await {
        Ok(Some(settings)) => (StatusCode::OK, Json(settings_response(settings))).into_response(),
        Ok(None) => (
            StatusCode::OK,
            Json(settings_response(default_provider_settings())),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "load settings failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "settings_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn save_provider_settings(
    State(state): State<AppState>,
    ExtractJson(request): ExtractJson<ProviderSettingsRequest>,
) -> Response {
    if let Err(error) = request.validate() {
        return validation_error(error);
    }

    let config = novelforge_llm::config::ProviderConfig {
        provider_kind: request.provider_kind.clone(),
        base_url: request.base_url.clone(),
        model: request.model.clone(),
        api_key_env: request.api_key_env.clone(),
        allow_local_base_url: request.allow_local_base_url,
    };

    if let Err(error) = novelforge_llm::config::validate_provider_config(&config) {
        tracing::warn!(error = %error, "provider settings rejected");
        return bad_request("invalid_provider_settings");
    }

    match novelforge_store::settings::save_provider_settings(&state.pool, &request).await {
        Ok(()) => (StatusCode::OK, Json(settings_response(request))).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "save provider settings failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "save_provider_settings_failed",
                }),
            )
                .into_response()
        }
    }
}

pub async fn provider_health(State(state): State<AppState>) -> Response {
    let settings = match novelforge_store::settings::load_provider_settings(&state.pool).await {
        Ok(Some(settings)) => settings,
        Ok(None) => default_provider_settings(),
        Err(error) => {
            tracing::error!(error = %error, "load settings for provider health failed");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "settings_unavailable",
                }),
            )
                .into_response();
        }
    };

    if settings.provider_kind == "mock" {
        return Json(ProviderHealthResponse {
            status: "ready".to_owned(),
            provider_kind: settings.provider_kind,
            model: settings.model,
        })
        .into_response();
    }

    // Not configured: report as "unconfigured" rather than "ok"
    if settings.api_key_env.is_none() {
        return Json(ProviderHealthResponse {
            status: "unconfigured".to_owned(),
            provider_kind: settings.provider_kind,
            model: settings.model,
        })
        .into_response();
    }

    // Check if the actual API key env var is set
    let api_key_set = std::env::var(settings.api_key_env.as_deref().unwrap_or("")).is_ok();

    let status = if api_key_set {
        "configured".to_owned()
    } else {
        "missing_credentials".to_owned()
    };

    Json(ProviderHealthResponse {
        status,
        provider_kind: settings.provider_kind,
        model: settings.model,
    })
    .into_response()
}
