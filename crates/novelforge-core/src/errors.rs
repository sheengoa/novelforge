use thiserror::Error;

pub type CoreResult<T> = Result<T, CoreError>;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("validation failed: {0}")]
    Validation(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("draft revision conflict: {current_revision}")]
    DraftConflict { current_revision: u64 },
}

impl CoreError {
    /// Returns a static error code string for API responses.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Validation(_) => "validation_error",
            Self::NotFound(_) => "not_found",
            Self::DraftConflict { .. } => "draft_revision_conflict",
        }
    }
}
