pub mod analytics;
pub mod cache;
pub mod commit;
pub mod comparison;
pub mod diff;
pub mod graph;
pub mod reference;
pub mod repository;

pub use analytics::{
    ActivityBucket, AnalyticsOptions, ContributorAnalytics, ContributorStat, ExtensionHotspot,
    FileHotspot, HourActivity, RepositoryHotspots, RepositoryOverview, TemporalCadence,
    WeekdayActivity, DEFAULT_ANALYTICS_LIMIT, DEFAULT_ANALYTICS_MAX_DIFF_COMMITS,
    DEFAULT_EXTENSION_HOTSPOTS_LIMIT, DEFAULT_FILE_HOTSPOTS_LIMIT, MAX_ANALYTICS_DIFF_COMMITS,
};
pub use cache::{
    CacheClearResult, CacheEntrySource, RepositoryCacheStatus, CACHE_SCHEMA_VERSION,
    DEFAULT_MAX_CACHE_BYTES, DEFAULT_MAX_CACHE_ENTRIES, MAX_CACHE_ENTRY_BYTES,
};
pub use commit::{
    CommitHistory, CommitSummary, HistoryCursor, HistoryOptions, DEFAULT_HISTORY_LIMIT,
    HISTORY_CURSOR_VERSION, MAX_CURSOR_FRONTIER_OIDS, MAX_HISTORY_LIMIT,
};
pub use comparison::{
    CompareOptions, ReferenceComparison, DEFAULT_COMPARE_COMMIT_LIMIT, DEFAULT_COMPARE_DIFF_FILES,
    MAX_COMPARE_COMMIT_LIMIT, MAX_COMPARE_DIFF_FILES,
};
pub use diff::{
    ChangedFileSummary, CommitDetail, CommitDiff, DiffHunk, DiffLine, DiffLineKind, DiffOptions,
    FileChangeStatus, FileDiff, ParentComparisonMode, DEFAULT_MAX_DIFF_BYTES,
    DEFAULT_MAX_DIFF_FILES, DEFAULT_MAX_DIFF_LINES, DEFAULT_MAX_FILE_DIFF_BYTES,
    DEFAULT_MAX_FILE_DIFF_LINES, MAX_DIFF_BYTES, MAX_DIFF_FILES, MAX_DIFF_LINES,
};
pub use graph::{CommitGraph, GraphEdge, GraphNode};
pub use reference::{ReferenceDecoration, ReferenceInfo, ReferenceKind, ReferencesSnapshot};
pub use repository::{HeadState, RepositorySummary};
