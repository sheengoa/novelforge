//! 读模型、审阅、质量报告及其确认、导出等评审域端点。

use crate::app::AppState;
use axum::extract::Json as ExtractJson;
use axum::extract::Path;
use axum::extract::State;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use novelforge_core::api::CurrentReadModel;
use novelforge_core::api::NovelExportFormat;
use novelforge_core::api::QualityConfirmationRequest;
use novelforge_core::api::QualityConfirmationResponse;
use novelforge_core::ids::NovelId;
use novelforge_core::models::AuditSeverity;
use novelforge_core::models::FinalVerdict;
use novelforge_core::models::RiskAction;
use novelforge_engine::demo_runtime::load_or_rebuild_demo_read_model;
use serde::Serialize;
use sqlx::SqlitePool;

use super::bad_request;
use super::ErrorResponse;

#[derive(Debug, Serialize)]
pub struct ReviewResponse {
    final_verdict: &'static str,
    fatal_findings: usize,
    risk_score: Option<u8>,
    risk_action: Option<&'static str>,
}

pub async fn current_read_model(State(state): State<AppState>) -> Response {
    match load_current_read_model_response(&state.pool).await {
        Ok(read_model) => (StatusCode::OK, Json(read_model)).into_response(),
        Err(response) => response,
    }
}

pub async fn novel_read_model(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };

    match novelforge_engine::product_runtime::load_read_model(&state.pool, NovelId(uuid)).await {
        Ok(Some(read_model)) => (StatusCode::OK, Json(read_model)).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "novel_not_found",
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to load novel read model");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "read_model_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn current_review(State(state): State<AppState>) -> Response {
    let read_model = match load_current_read_model_response(&state.pool).await {
        Ok(read_model) => read_model,
        Err(response) => return response,
    };
    review_response(read_model)
}

pub async fn novel_review(State(state): State<AppState>, Path(novel_id): Path<String>) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };

    match novelforge_engine::product_runtime::load_read_model(&state.pool, NovelId(uuid)).await {
        Ok(Some(read_model)) => review_response(read_model),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "novel_not_found",
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to load novel review");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "review_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn current_quality_report(State(state): State<AppState>) -> Response {
    let read_model = match load_current_read_model_response(&state.pool).await {
        Ok(read_model) => read_model,
        Err(response) => return response,
    };

    quality_report_response(read_model)
}

pub async fn novel_quality_report(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };

    let novel_id = NovelId(uuid);
    match novelforge_engine::product_runtime::load_read_model(&state.pool, NovelId(uuid)).await {
        Ok(Some(read_model)) => {
            let confirmation =
                match novelforge_store::quality_confirmation::load_quality_confirmation(
                    &state.pool,
                    novel_id,
                )
                .await
                {
                    Ok(confirmation) => confirmation,
                    Err(error) => {
                        tracing::error!(error = %error, "failed to load quality confirmation");
                        return (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(ErrorResponse {
                                error: "quality_report_unavailable",
                            }),
                        )
                            .into_response();
                    }
                };

            let report = novelforge_engine::quality_report::build_quality_report(&read_model);
            (
                StatusCode::OK,
                Json(apply_quality_confirmation(report, confirmation)),
            )
                .into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "novel_not_found",
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to load novel quality report");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "quality_report_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn confirm_current_quality_report(
    ExtractJson(request): ExtractJson<QualityConfirmationRequest>,
) -> Response {
    quality_confirmation_response(&request.action)
}

pub async fn confirm_novel_quality_report(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    ExtractJson(request): ExtractJson<QualityConfirmationRequest>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };

    if !matches!(
        request.action.as_str(),
        "confirm_human_review" | "mark_false_positive"
    ) {
        return bad_request("invalid_quality_confirmation_action");
    }

    let novel_id = NovelId(uuid);
    match novelforge_engine::product_runtime::load_read_model(&state.pool, novel_id).await {
        Ok(Some(_)) => {
            let state = match novelforge_store::quality_confirmation::save_quality_confirmation(
                &state.pool,
                novel_id,
                &request.action,
            )
            .await
            {
                Ok(state) => state,
                Err(error) => {
                    tracing::error!(error = %error, "failed to save quality confirmation");
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ErrorResponse {
                            error: "quality_confirmation_unavailable",
                        }),
                    )
                        .into_response();
                }
            };

            quality_confirmation_state_response(&request.action, state)
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "novel_not_found",
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to confirm novel quality report");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "quality_confirmation_unavailable",
                }),
            )
                .into_response()
        }
    }
}

pub async fn export_novel(
    State(state): State<AppState>,
    Path(novel_id): Path<String>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let Ok(uuid) = novel_id.parse() else {
        return bad_request("invalid_novel_id");
    };

    match novelforge_engine::product_runtime::export_novel(&state.pool, NovelId(uuid)).await {
        Ok(Some(export)) => {
            match NovelExportFormat::from_query(query.get("format").map(String::as_str)) {
                NovelExportFormat::Json => (StatusCode::OK, Json(export)).into_response(),
                NovelExportFormat::Txt => (
                    StatusCode::OK,
                    [(
                        axum::http::header::CONTENT_TYPE,
                        HeaderValue::from_static("text/plain; charset=utf-8"),
                    )],
                    novelforge_engine::product_runtime::render_novel_export_txt(&export),
                )
                    .into_response(),
                NovelExportFormat::Md => (
                    StatusCode::OK,
                    [(
                        axum::http::header::CONTENT_TYPE,
                        HeaderValue::from_static("text/markdown; charset=utf-8"),
                    )],
                    novelforge_engine::product_runtime::render_novel_export_md(&export),
                )
                    .into_response(),
            }
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "novel_not_found",
            }),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(error = %error, "failed to export novel");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "export_unavailable",
                }),
            )
                .into_response()
        }
    }
}

fn quality_report_response(read_model: CurrentReadModel) -> Response {
    (
        StatusCode::OK,
        Json(novelforge_engine::quality_report::build_quality_report(
            &read_model,
        )),
    )
        .into_response()
}

fn apply_quality_confirmation(
    mut report: novelforge_core::api::QualityReportResponse,
    state: Option<novelforge_store::quality_confirmation::QualityConfirmationState>,
) -> novelforge_core::api::QualityReportResponse {
    if let Some(state) = state {
        report.false_positive_state = state.false_positive_state;
        report.human_confirmation_state = state.human_confirmation_state;
    }

    report
}

fn quality_confirmation_response(action: &str) -> Response {
    let response = match action {
        "confirm_human_review" => QualityConfirmationResponse {
            false_positive_state: "unreviewed".to_owned(),
            human_confirmation_state: "confirmed".to_owned(),
            message: "Human review confirmed.".to_owned(),
        },
        "mark_false_positive" => QualityConfirmationResponse {
            false_positive_state: "marked_false_positive".to_owned(),
            human_confirmation_state: "confirmed".to_owned(),
            message: "Finding marked as false positive after human review.".to_owned(),
        },
        _ => return bad_request("invalid_quality_confirmation_action"),
    };

    (StatusCode::OK, Json(response)).into_response()
}

fn quality_confirmation_state_response(
    action: &str,
    state: novelforge_store::quality_confirmation::QualityConfirmationState,
) -> Response {
    let message = match action {
        "confirm_human_review" => "Human review confirmed.",
        "mark_false_positive" => "Finding marked as false positive after human review.",
        _ => return bad_request("invalid_quality_confirmation_action"),
    };

    (
        StatusCode::OK,
        Json(QualityConfirmationResponse {
            false_positive_state: state.false_positive_state,
            human_confirmation_state: state.human_confirmation_state,
            message: message.to_owned(),
        }),
    )
        .into_response()
}

fn review_response(read_model: CurrentReadModel) -> Response {
    let verdict = read_model.latest_verdict.as_ref();
    let fatal_findings = verdict
        .map(|verdict| {
            verdict
                .accepted_findings
                .iter()
                .filter(|finding| finding.severity == AuditSeverity::Fatal)
                .count()
        })
        .unwrap_or(0);

    (
        StatusCode::OK,
        Json(ReviewResponse {
            final_verdict: verdict
                .map(|verdict| final_verdict_label(&verdict.final_verdict))
                .unwrap_or("pass"),
            fatal_findings,
            risk_score: read_model.latest_risk.as_ref().map(|risk| risk.score),
            risk_action: read_model
                .latest_risk
                .as_ref()
                .map(|risk| risk_action_label(&risk.action)),
        }),
    )
        .into_response()
}

fn final_verdict_label(verdict: &FinalVerdict) -> &'static str {
    match verdict {
        FinalVerdict::Pass => "pass",
        FinalVerdict::Revise => "revise",
        FinalVerdict::HumanReview => "human_review",
        FinalVerdict::Blocked => "blocked",
    }
}

fn risk_action_label(action: &RiskAction) -> &'static str {
    match action {
        RiskAction::AutoContinue => "auto_continue",
        RiskAction::AutoReview => "auto_review",
        RiskAction::EscalateAudit => "escalate_audit",
        RiskAction::PauseForHuman => "pause_for_human",
    }
}

async fn load_current_read_model_response(pool: &SqlitePool) -> Result<CurrentReadModel, Response> {
    match load_or_rebuild_demo_read_model(pool).await {
        Ok(Some(model)) => Ok(model),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "demo_not_seeded",
            }),
        )
            .into_response()),
        Err(error) => {
            tracing::error!(error = %error, "failed to load current read model");
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "read_model_unavailable",
                }),
            )
                .into_response())
        }
    }
}
