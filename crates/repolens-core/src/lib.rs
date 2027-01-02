pub mod cache;
pub mod errors;
pub mod git;
pub mod models;
pub mod progress;
pub mod repository;

pub use cache::{
    build_commit_graph_cached, build_commit_graph_cached_with_control,
    compute_contributor_analytics_cached, compute_contributor_analytics_cached_with_control,
    compute_repository_fingerprint, read_commit_history_cached,
    read_commit_history_cached_with_control, summarize_repository_cached,
    summarize_repository_cached_with_control, SqliteCache,
};
pub use errors::{CoreError, ErrorCode};
pub use git::{
    build_commit_graph, build_commit_graph_from_history,
    build_commit_graph_from_history_with_control, build_commit_graph_with_control,
    compare_references, compute_commit_diff, compute_contributor_analytics,
    compute_contributor_analytics_with_control, discover_references, inspect_commit_detail,
    merge_commit_history_pages, read_commit_history, read_commit_history_with_control,
    summarize_repository, summarize_repository_with_control,
};
pub use models::{
    ActivityBucket, AnalyticsOptions, CacheClearResult, CacheEntrySource, ChangedFileSummary,
    CommitDetail, CommitDiff, CommitGraph, CommitHistory, CommitSummary, CompareOptions,
    ContributorAnalytics, ContributorStat, DiffHunk, DiffLine, DiffLineKind, DiffOptions,
    ExtensionHotspot, FileChangeStatus, FileDiff, FileHotspot, GraphEdge, GraphNode, HeadState,
    HistoryCursor, HistoryOptions, HourActivity, ParentComparisonMode, ReferenceComparison,
    ReferenceDecoration, ReferenceInfo, ReferenceKind, ReferencesSnapshot, RepositoryCacheStatus,
    RepositoryHotspots, RepositoryOverview, RepositorySummary, TemporalCadence, WeekdayActivity,
    CACHE_SCHEMA_VERSION, DEFAULT_ANALYTICS_LIMIT, DEFAULT_ANALYTICS_MAX_DIFF_COMMITS,
    DEFAULT_COMPARE_COMMIT_LIMIT, DEFAULT_COMPARE_DIFF_FILES, DEFAULT_EXTENSION_HOTSPOTS_LIMIT,
    DEFAULT_FILE_HOTSPOTS_LIMIT, DEFAULT_HISTORY_LIMIT, DEFAULT_MAX_CACHE_BYTES,
    DEFAULT_MAX_CACHE_ENTRIES, DEFAULT_MAX_DIFF_BYTES, DEFAULT_MAX_DIFF_FILES,
    DEFAULT_MAX_DIFF_LINES, DEFAULT_MAX_FILE_DIFF_BYTES, DEFAULT_MAX_FILE_DIFF_LINES,
    HISTORY_CURSOR_VERSION, MAX_ANALYTICS_DIFF_COMMITS, MAX_CACHE_ENTRY_BYTES,
    MAX_COMPARE_COMMIT_LIMIT, MAX_COMPARE_DIFF_FILES, MAX_CURSOR_FRONTIER_OIDS, MAX_DIFF_BYTES,
    MAX_DIFF_FILES, MAX_DIFF_LINES, MAX_HISTORY_LIMIT,
};
pub use progress::{CancellationFlag, OperationProgress, OperationStage};
pub use repository::{canonicalize_clean_path, open_repository_at, resolve_head, OpenedRepository};
