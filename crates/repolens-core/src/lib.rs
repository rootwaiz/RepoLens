pub mod errors;
pub mod git;
pub mod models;
pub mod repository;

pub use errors::{CoreError, ErrorCode};
pub use git::{
    build_commit_graph, build_commit_graph_from_history, compare_references, compute_commit_diff,
    compute_contributor_analytics, discover_references, inspect_commit_detail, read_commit_history,
    summarize_repository,
};
pub use models::{
    ActivityBucket, AnalyticsOptions, ChangedFileSummary, CommitDetail, CommitDiff, CommitGraph,
    CommitHistory, CommitSummary, CompareOptions, ContributorAnalytics, ContributorStat, DiffHunk,
    DiffLine, DiffLineKind, DiffOptions, FileChangeStatus, FileDiff, GraphEdge, GraphNode,
    HeadState, HistoryOptions, ParentComparisonMode, ReferenceComparison, ReferenceDecoration,
    ReferenceInfo, ReferenceKind, ReferencesSnapshot, RepositoryOverview, RepositorySummary,
    DEFAULT_ANALYTICS_LIMIT, DEFAULT_ANALYTICS_MAX_DIFF_COMMITS, DEFAULT_COMPARE_COMMIT_LIMIT,
    DEFAULT_COMPARE_DIFF_FILES, DEFAULT_HISTORY_LIMIT, DEFAULT_MAX_DIFF_BYTES,
    DEFAULT_MAX_DIFF_FILES, DEFAULT_MAX_DIFF_LINES, DEFAULT_MAX_FILE_DIFF_BYTES,
    DEFAULT_MAX_FILE_DIFF_LINES, MAX_ANALYTICS_DIFF_COMMITS, MAX_COMPARE_COMMIT_LIMIT,
    MAX_COMPARE_DIFF_FILES, MAX_DIFF_BYTES, MAX_DIFF_FILES, MAX_DIFF_LINES, MAX_HISTORY_LIMIT,
};
pub use repository::{canonicalize_clean_path, open_repository_at, resolve_head, OpenedRepository};
