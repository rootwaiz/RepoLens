use serde::{Deserialize, Serialize};

/// Current SQLite cache schema version stored in `PRAGMA user_version`.
pub const CACHE_SCHEMA_VERSION: u32 = 1;

/// Default maximum total SQLite cache payload budget in bytes (64 MiB).
pub const DEFAULT_MAX_CACHE_BYTES: u64 = 64 * 1024 * 1024;

/// Default maximum number of cached entries retained across repositories.
pub const DEFAULT_MAX_CACHE_ENTRIES: usize = 128;

/// Maximum serialized payload size in bytes for a single cache entry (16 MiB).
pub const MAX_CACHE_ENTRY_BYTES: usize = 16 * 1024 * 1024;

/// Origin of a cached or live repository query response.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CacheEntrySource {
    Live,
    SqliteCache,
    Unavailable,
}

/// Persistent SQLite cache diagnostics and storage usage for an opened repository.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryCacheStatus {
    pub cache_available: bool,
    pub schema_version: u32,
    pub repository_cached: bool,
    pub history_entry_count: usize,
    pub analytics_entry_count: usize,
    pub repository_cache_bytes: u64,
    pub total_cache_entries: usize,
    pub total_cache_bytes: u64,
    pub max_cache_bytes: u64,
    pub last_cached_at: Option<i64>,
    pub last_history_source: Option<CacheEntrySource>,
    pub last_analytics_source: Option<CacheEntrySource>,
    pub last_error: Option<String>,
}

impl Default for RepositoryCacheStatus {
    fn default() -> Self {
        Self {
            cache_available: false,
            schema_version: CACHE_SCHEMA_VERSION,
            repository_cached: false,
            history_entry_count: 0,
            analytics_entry_count: 0,
            repository_cache_bytes: 0,
            total_cache_entries: 0,
            total_cache_bytes: 0,
            max_cache_bytes: DEFAULT_MAX_CACHE_BYTES,
            last_cached_at: None,
            last_history_source: None,
            last_analytics_source: None,
            last_error: None,
        }
    }
}

/// Summary returned after clearing repository-scoped or global cache entries.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CacheClearResult {
    pub cleared_history_entries: usize,
    pub cleared_analytics_entries: usize,
    pub cleared_repositories: usize,
    pub status: RepositoryCacheStatus,
}
