use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Stable machine-readable error codes returned across crate and IPC boundaries.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ErrorCode {
    RepositoryNotFound,
    InvalidRepository,
    RepositoryAccessDenied,
    EmptyRepository,
    CommitNotFound,
    ReferenceNotFound,
    DiffUnavailable,
    HistoryLimitReached,
    UnsupportedRepositoryState,
    OperationCancelled,
    InternalError,
}

/// Structured core domain error type for RepoLens.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("The selected repository directory does not exist.")]
    RepositoryNotFound,

    #[error("The selected directory is not a valid Git repository: {0}")]
    InvalidRepository(String),

    #[error("Permission denied while accessing the repository: {0}")]
    RepositoryAccessDenied(String),

    #[error("The repository does not contain any commits yet.")]
    EmptyRepository,

    #[error("Commit '{0}' was not found in this repository.")]
    CommitNotFound(String),

    #[error("Reference '{0}' was not found in this repository.")]
    ReferenceNotFound(String),

    #[error("Diff is unavailable: {0}")]
    DiffUnavailable(String),

    #[error("Requested history limit exceeds the maximum supported limit of {limit} commits.")]
    HistoryLimitReached { limit: usize },

    #[error("Repository is in an unsupported state: {0}")]
    UnsupportedRepositoryState(String),

    #[error("The repository operation was cancelled.")]
    OperationCancelled,

    #[error("An unexpected internal repository error occurred: {0}")]
    InternalError(String),
}

impl CoreError {
    /// Returns the stable error code corresponding to this error.
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::RepositoryNotFound => ErrorCode::RepositoryNotFound,
            Self::InvalidRepository(_) => ErrorCode::InvalidRepository,
            Self::RepositoryAccessDenied(_) => ErrorCode::RepositoryAccessDenied,
            Self::EmptyRepository => ErrorCode::EmptyRepository,
            Self::CommitNotFound(_) => ErrorCode::CommitNotFound,
            Self::ReferenceNotFound(_) => ErrorCode::ReferenceNotFound,
            Self::DiffUnavailable(_) => ErrorCode::DiffUnavailable,
            Self::HistoryLimitReached { .. } => ErrorCode::HistoryLimitReached,
            Self::UnsupportedRepositoryState(_) => ErrorCode::UnsupportedRepositoryState,
            Self::OperationCancelled => ErrorCode::OperationCancelled,
            Self::InternalError(_) => ErrorCode::InternalError,
        }
    }

    /// Maps a `git2::Error` into an appropriate `CoreError` without leaking raw OS internals.
    pub(crate) fn from_git_open(err: git2::Error) -> Self {
        match err.code() {
            git2::ErrorCode::NotFound => Self::InvalidRepository(
                "No Git repository was found at or above the selected directory.".to_string(),
            ),
            git2::ErrorCode::UnbornBranch => Self::EmptyRepository,
            git2::ErrorCode::Owner => {
                Self::RepositoryAccessDenied("Repository ownership check failed.".to_string())
            }
            _ => {
                let message = err.message().to_string();
                let lower = message.to_ascii_lowercase();
                if lower.contains("permission denied") || lower.contains("access is denied") {
                    Self::RepositoryAccessDenied(
                        "Access to the repository directory was denied.".to_string(),
                    )
                } else {
                    Self::InvalidRepository(message)
                }
            }
        }
    }

    pub(crate) fn from_git_operation(err: git2::Error) -> Self {
        match err.code() {
            git2::ErrorCode::UnbornBranch => Self::EmptyRepository,
            git2::ErrorCode::NotFound => Self::InternalError(err.message().to_string()),
            git2::ErrorCode::Owner => {
                Self::RepositoryAccessDenied("Repository ownership check failed.".to_string())
            }
            _ => Self::InternalError(err.message().to_string()),
        }
    }
}
