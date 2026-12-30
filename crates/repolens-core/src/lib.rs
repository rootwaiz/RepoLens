pub mod errors;
pub mod git;
pub mod models;
pub mod repository;

pub use errors::{CoreError, ErrorCode};
pub use git::{discover_references, read_commit_history, summarize_repository};
pub use models::{
    CommitHistory, CommitSummary, HeadState, HistoryOptions, ReferenceDecoration, ReferenceInfo,
    ReferenceKind, ReferencesSnapshot, RepositorySummary, DEFAULT_HISTORY_LIMIT, MAX_HISTORY_LIMIT,
};
pub use repository::{canonicalize_clean_path, open_repository_at, resolve_head, OpenedRepository};
