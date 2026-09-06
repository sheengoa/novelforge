//! 核心错误族：store/engine 侧产生的用户可见错误统一用 [`CoreError`] 表达，
//! server 侧通过 `From<CoreError>` 实现把错误类别映射为 HTTP 状态码，
//! 错误响应体固定为 `{"error": <code()>}`。
//!
//! 约定：[`CoreError::code`] 返回的字符串即对外 API 错误码契约，
//! 一经发布不得变更（由下方快照测试守护）。

use crate::api::ValidationError;
use thiserror::Error;

pub type CoreResult<T> = Result<T, CoreError>;

/// API 错误码族枚举：变体对应错误类别，携带构造错误所需的最小上下文。
#[derive(Debug, Clone, Error)]
pub enum CoreError {
    /// 请求参数未通过校验（HTTP 400）。
    #[error("validation failed: {code}")]
    Validation {
        /// 对外错误码，如 `invalid_novel_title`、`empty_draft_text`。
        code: &'static str,
    },
    /// 请求体超出大小限制（HTTP 413）。
    #[error("payload too large: {code}")]
    PayloadTooLarge {
        /// 对外错误码，如 `draft_too_large`、`job_payload_too_large`。
        code: &'static str,
    },
    /// 目标资源不存在（HTTP 404）。
    #[error("not found: {code}")]
    NotFound {
        /// 对外错误码，如 `novel_not_found`、`chapter_not_found`。
        code: &'static str,
    },
    /// 场景草稿基于过期修订提交（HTTP 409）。
    #[error("draft revision conflict: {current_revision}")]
    DraftConflict {
        /// 服务端当前修订号，供重试时对齐版本。
        current_revision: u64,
    },
    /// 模型服务商配置无法构造或暂不可用（HTTP 503）。
    #[error("provider unavailable: {code}")]
    ProviderUnavailable {
        /// 对外错误码，当前固定为 `provider_unavailable`。
        code: &'static str,
    },
    /// 其余用户可见的服务端错误（HTTP 500）；底层细节只进日志，
    /// 对外仅暴露 `code`。
    #[error("internal error: {code}")]
    Internal {
        /// 对外错误码，如 `novel_unavailable`、`chapter_unavailable`。
        code: &'static str,
    },
}

impl CoreError {
    /// 返回 API 错误响应中使用的错误码字符串（对外契约，保持稳定）。
    pub fn code(&self) -> &'static str {
        match self {
            Self::Validation { code } => code,
            Self::PayloadTooLarge { code } => code,
            Self::NotFound { code } => code,
            Self::DraftConflict { .. } => "draft_revision_conflict",
            Self::ProviderUnavailable { code } => code,
            Self::Internal { code } => code,
        }
    }
}

impl From<ValidationError> for CoreError {
    fn from(error: ValidationError) -> Self {
        match error {
            ValidationError::BadRequest(code) => Self::Validation { code },
            ValidationError::PayloadTooLarge(code) => Self::PayloadTooLarge { code },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 快照断言：全部变体的 `code()` 字符串与 HTTP 映射类别保持稳定，
    /// 意外改动对外错误码时在此失败。
    #[test]
    fn error_codes_are_stable() {
        let cases: Vec<(CoreError, &str)> = vec![
            (
                CoreError::Validation {
                    code: "invalid_novel_title",
                },
                "invalid_novel_title",
            ),
            (
                CoreError::PayloadTooLarge {
                    code: "draft_too_large",
                },
                "draft_too_large",
            ),
            (
                CoreError::NotFound {
                    code: "novel_not_found",
                },
                "novel_not_found",
            ),
            (
                CoreError::DraftConflict {
                    current_revision: 3,
                },
                "draft_revision_conflict",
            ),
            (
                CoreError::ProviderUnavailable {
                    code: "provider_unavailable",
                },
                "provider_unavailable",
            ),
            (
                CoreError::Internal {
                    code: "chapter_unavailable",
                },
                "chapter_unavailable",
            ),
        ];

        for (error, code) in cases {
            assert_eq!(error.code(), code);
        }
    }

    /// 固定错误码契约：这些字符串已被前端与既有 e2e 断言依赖。
    #[test]
    fn fixed_contract_codes_do_not_drift() {
        assert_eq!(
            CoreError::DraftConflict {
                current_revision: 0
            }
            .code(),
            "draft_revision_conflict"
        );
        assert_eq!(
            CoreError::ProviderUnavailable {
                code: "provider_unavailable"
            }
            .code(),
            "provider_unavailable"
        );
    }

    /// 校验错误码随 `ValidationError` 类别归入 400/413 两类变体。
    #[test]
    fn validation_error_maps_by_category() {
        let bad_request = CoreError::from(ValidationError::BadRequest("invalid_novel_id"));
        assert!(
            matches!(bad_request, CoreError::Validation { code } if code == "invalid_novel_id")
        );

        let too_large = CoreError::from(ValidationError::PayloadTooLarge("job_payload_too_large"));
        assert!(
            matches!(too_large, CoreError::PayloadTooLarge { code } if code == "job_payload_too_large")
        );
    }

    /// 携带 `code` 字段的变体，其 Display 必须包含错误码本身，保证日志与
    /// 既有 `to_string().contains(code)` 类断言可用；DraftConflict 的
    /// Display 保持原有文本格式并携带修订号。
    #[test]
    fn display_contains_code() {
        let error = CoreError::DraftConflict {
            current_revision: 7,
        };
        assert_eq!(error.to_string(), "draft revision conflict: 7");

        let error = CoreError::Validation {
            code: "invalid_novel_id",
        };
        assert!(error.to_string().contains("invalid_novel_id"));

        let error = CoreError::PayloadTooLarge {
            code: "draft_too_large",
        };
        assert!(error.to_string().contains("draft_too_large"));
    }
}
