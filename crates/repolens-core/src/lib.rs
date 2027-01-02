pub mod cache;
pub mod errors;
pub mod git;
pub mod models;
pub mod repository;

pub use cache::{
    build_commit_graph_cached, compute_contributor_analytics_cached,
    compute_repository_fingerprint, read_commit_history_cached, summarize_repository_cached,
    SqliteCache,
};
pub use errors::{CoreError, ErrorCode};
pub use git::{
    build_commit_graph, build_commit_graph_from_history, compare_references, compute_commit_diff,
    compute_contributor_analytics, discover_references, inspect_commit_detail, read_commit_history,
    summarize_repository,
};
pub use models::{
    ActivityBucket, AnalyticsOptions, CacheClearResult, CacheEntrySource, ChangedFileSummary,
    CommitDetail, CommitDiff, CommitGraph, CommitHistory, CommitSummary, CompareOptions,
    ContributorAnalytics, ContributorStat, DiffHunk, DiffLine, DiffLineKind, DiffOptions,
    ExtensionHotspot, FileChangeStatus, FileDiff, FileHotspot, GraphEdge, GraphNode, HeadState,
    HistoryOptions, HourActivity, ParentComparisonMode, ReferenceComparison, ReferenceDecoration,
    ReferenceInfo, ReferenceKind, ReferencesSnapshot, RepositoryCacheStatus, RepositoryHotspots,
    RepositoryOverview, RepositorySummary, TemporalCadence, WeekdayActivity, CACHE_SCHEMA_VERSION,
    DEFAULT_ANALYTICS_LIMIT, DEFAULT_ANALYTICS_MAX_DIFF_COMMITS, DEFAULT_COMPARE_COMMIT_LIMIT,
    DEFAULT_COMPARE_DIFF_FILES, DEFAULT_EXTENSION_HOTSPOTS_LIMIT, DEFAULT_FILE_HOTSPOTS_LIMIT,
    DEFAULT_HISTORY_LIMIT, DEFAULT_MAX_CACHE_BYTES, DEFAULT_MAX_CACHE_ENTRIES,
    DEFAULT_MAX_DIFF_BYTES, DEFAULT_MAX_DIFF_FILES, DEFAULT_MAX_DIFF_LINES,
    DEFAULT_MAX_FILE_DIFF_BYTES, DEFAULT_MAX_FILE_DIFF_LINES, MAX_ANALYTICS_DIFF_COMMITS,
    MAX_CACHE_ENTRY_BYTES, MAX_COMPARE_COMMIT_LIMIT, MAX_COMPARE_DIFF_FILES, MAX_DIFF_BYTES,
    MAX_DIFF_FILES, MAX_DIFF_LINES, MAX_HISTORY_LIMIT,
};
pub use repository::{canonicalize_clean_path, open_repository_at, resolve_head, OpenedRepository};
