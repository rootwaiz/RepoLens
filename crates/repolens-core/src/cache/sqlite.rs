use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use git2::{ReferenceType, Repository};
use rusqlite::{ffi, params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};

use crate::errors::CoreError;
use crate::git::discover_references;
use crate::models::{
    AnalyticsOptions, CacheClearResult, CacheEntrySource, CommitHistory, ContributorAnalytics,
    HeadState, HistoryOptions, ReferenceInfo, ReferenceKind, RepositoryCacheStatus,
    CACHE_SCHEMA_VERSION, DEFAULT_ANALYTICS_LIMIT, DEFAULT_ANALYTICS_MAX_DIFF_COMMITS,
    DEFAULT_HISTORY_LIMIT, DEFAULT_MAX_CACHE_BYTES, DEFAULT_MAX_CACHE_ENTRIES,
    MAX_ANALYTICS_DIFF_COMMITS, MAX_CACHE_ENTRY_BYTES,
};
use crate::progress::CancellationFlag;
use crate::repository::canonicalize_clean_path;

const SQLITE_BUSY_TIMEOUT_MS: u64 = 2_000;

/// Description recorded in `schema_migrations` for the v1 cache schema.
const SCHEMA_V1_DESCRIPTION: &str = "Initial RepoLens v0.2.0 SQLite cache schema";

/// Maximum `indexing_runs` rows retained per repository.
const MAX_INDEXING_RUNS_PER_REPO: i64 = 32;

/// Maximum `indexing_runs` rows retained across all repositories.
const MAX_INDEXING_RUNS_TOTAL: i64 = 512;

/// Age after which an `in_progress` indexing run is treated as interrupted.
const STALE_INDEXING_RUN_SECS: i64 = 15 * 60;

/// Maximum stored length (in characters) of a sanitized indexing run error summary.
const MAX_RUN_ERROR_SUMMARY_CHARS: usize = 512;

const RUN_STATUS_IN_PROGRESS: &str = "in_progress";
const RUN_STATUS_COMPLETED: &str = "completed";
const RUN_STATUS_FAILED: &str = "failed";
const RUN_STATUS_CANCELLED: &str = "cancelled";

const SUPERSEDED_RUN_SUMMARY: &str =
    "Indexing run was interrupted or superseded before completion; no snapshot was committed.";
const CANCELLED_RUN_SUMMARY: &str =
    "Indexing run was cancelled before completion; no snapshot was committed.";

/// Process-local sequence used to keep generated `run_id` values unique.
static INDEXING_RUN_SEQ: AtomicU64 = AtomicU64::new(0);

/// Round constants for FIPS 180-4 SHA-256.
const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// Initial hash values for FIPS 180-4 SHA-256.
const SHA256_H0: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

/// Pure-Rust FIPS 180-4 SHA-256 streaming hasher (zero external dependencies).
#[derive(Debug, Clone)]
pub(crate) struct Sha256 {
    state: [u32; 8],
    total_bytes: u64,
    buffer: [u8; 64],
    buffer_len: usize,
}

impl Sha256 {
    pub(crate) fn new() -> Self {
        Self {
            state: SHA256_H0,
            total_bytes: 0,
            buffer: [0u8; 64],
            buffer_len: 0,
        }
    }

    pub(crate) fn update(&mut self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        self.total_bytes = self.total_bytes.saturating_add(data.len() as u64);

        let mut offset = 0usize;
        if self.buffer_len > 0 {
            let needed = 64 - self.buffer_len;
            let take = needed.min(data.len());
            self.buffer[self.buffer_len..self.buffer_len + take].copy_from_slice(&data[..take]);
            self.buffer_len += take;
            offset += take;

            if self.buffer_len == 64 {
                let block = self.buffer;
                Self::compress_block(&mut self.state, &block);
                self.buffer_len = 0;
            }
        }

        while offset + 64 <= data.len() {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[offset..offset + 64]);
            Self::compress_block(&mut self.state, &block);
            offset += 64;
        }

        if offset < data.len() {
            let remaining = data.len() - offset;
            self.buffer[..remaining].copy_from_slice(&data[offset..]);
            self.buffer_len = remaining;
        }
    }

    pub(crate) fn update_len_prefixed(&mut self, bytes: &[u8]) {
        self.update(&(bytes.len() as u64).to_be_bytes());
        self.update(bytes);
    }

    pub(crate) fn update_str(&mut self, value: &str) {
        self.update_len_prefixed(value.as_bytes());
    }

    pub(crate) fn update_u32(&mut self, value: u32) {
        self.update(&value.to_be_bytes());
    }

    pub(crate) fn update_u64(&mut self, value: u64) {
        self.update(&value.to_be_bytes());
    }

    pub(crate) fn update_usize(&mut self, value: usize) {
        self.update_u64(value as u64);
    }

    pub(crate) fn update_bool(&mut self, value: bool) {
        self.update(&[u8::from(value)]);
    }

    pub(crate) fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_bytes.wrapping_mul(8);

        self.buffer[self.buffer_len] = 0x80;
        self.buffer_len += 1;

        if self.buffer_len > 56 {
            self.buffer[self.buffer_len..64].fill(0);
            let block = self.buffer;
            Self::compress_block(&mut self.state, &block);
            self.buffer_len = 0;
        }

        self.buffer[self.buffer_len..56].fill(0);
        self.buffer[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let final_block = self.buffer;
        Self::compress_block(&mut self.state, &final_block);

        let mut out = [0u8; 32];
        for (idx, word) in self.state.iter().enumerate() {
            out[idx * 4..idx * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    pub(crate) fn finalize_hex(self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let digest = self.finalize();
        let mut out = String::with_capacity(64);
        for byte in digest {
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
        out
    }

    fn compress_block(state: &mut [u32; 8], block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let mut a = state[0];
        let mut b = state[1];
        let mut c = state[2];
        let mut d = state[3];
        let mut e = state[4];
        let mut f = state[5];
        let mut g = state[6];
        let mut h = state[7];

        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CacheKind {
    History,
    Analytics,
}

impl CacheKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::History => "history",
            Self::Analytics => "analytics",
        }
    }
}

/// Bundled parameters for a single snapshot write attempt.
struct PutRequest<'a> {
    kind: CacheKind,
    repo_key: &'a str,
    canonical_path: &'a str,
    repo_name: &'a str,
    fingerprint: &'a str,
    options_hash: &'a str,
    cache_key: &'a str,
    commit_count_i64: i64,
    payload_json: &'a str,
    payload_bytes_i64: i64,
    run_id: &'a str,
    now_secs: i64,
}

#[derive(Debug)]
pub(super) struct CacheReadOutcome<T> {
    pub value: Option<T>,
    pub had_error: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PutEntryOutcome {
    Written,
    SkippedBudget,
    Cancelled,
    Error,
}

#[derive(Debug)]
enum PutAbort {
    Cancelled,
    Sql(rusqlite::Error),
}

#[derive(Debug)]
enum CacheError {
    Corrupt(String),
    Other(String),
}

impl CacheError {
    fn message(&self) -> &str {
        match self {
            Self::Corrupt(msg) | Self::Other(msg) => msg,
        }
    }

    fn is_corrupt(&self) -> bool {
        matches!(self, Self::Corrupt(_))
    }
}

/// Persistent SQLite cache for cross-session commit history and contributor analytics.
#[derive(Debug, Clone)]
pub struct SqliteCache {
    db_path: PathBuf,
    max_cache_bytes: u64,
    max_cache_entries: usize,
    last_error: Arc<Mutex<Option<String>>>,
    last_history_sources: Arc<Mutex<HashMap<String, CacheEntrySource>>>,
    last_analytics_sources: Arc<Mutex<HashMap<String, CacheEntrySource>>>,
}

impl SqliteCache {
    /// Creates a cache handle backed by `db_path` with default storage limits.
    pub fn new(db_path: impl AsRef<Path>) -> Self {
        Self::with_limits(db_path, DEFAULT_MAX_CACHE_BYTES, DEFAULT_MAX_CACHE_ENTRIES)
    }

    /// Creates a cache handle backed by `db_path` with explicit byte and entry budgets.
    pub fn with_limits(
        db_path: impl AsRef<Path>,
        max_cache_bytes: u64,
        max_cache_entries: usize,
    ) -> Self {
        Self {
            db_path: db_path.as_ref().to_path_buf(),
            max_cache_bytes,
            max_cache_entries,
            last_error: Arc::new(Mutex::new(None)),
            last_history_sources: Arc::new(Mutex::new(HashMap::new())),
            last_analytics_sources: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Returns the filesystem path to the SQLite cache database file.
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// Returns the bundled SQLite engine version string.
    pub fn sqlite_version() -> &'static str {
        rusqlite::version()
    }

    /// Returns the configured maximum cache size in bytes.
    pub fn max_cache_bytes(&self) -> u64 {
        self.max_cache_bytes
    }

    /// Returns the configured maximum number of cached entries.
    pub fn max_cache_entries(&self) -> usize {
        self.max_cache_entries
    }

    /// Returns persistent cache status and storage usage metrics for `repo_path`.
    pub fn status_for_repository(&self, repo_path: &Path) -> RepositoryCacheStatus {
        let repo_key = compute_repo_key(repo_path);
        let last_history_source = {
            let guard = lock_mutex(&self.last_history_sources);
            guard.get(&repo_key).copied()
        };
        let last_analytics_source = {
            let guard = lock_mutex(&self.last_analytics_sources);
            guard.get(&repo_key).copied()
        };
        let recorded_error = lock_mutex(&self.last_error).clone();

        if !self.db_path.exists() {
            let parent_blocked = db_parent_blocked_by_file(&self.db_path);
            return RepositoryCacheStatus {
                cache_available: recorded_error.is_none() && !parent_blocked,
                schema_version: CACHE_SCHEMA_VERSION,
                repository_cached: false,
                history_entry_count: 0,
                analytics_entry_count: 0,
                repository_cache_bytes: 0,
                total_cache_entries: 0,
                total_cache_bytes: 0,
                max_cache_bytes: self.max_cache_bytes,
                last_cached_at: None,
                last_history_source,
                last_analytics_source,
                last_error: recorded_error,
            };
        }

        if self.db_path.is_dir() {
            let msg = self.record_error_message(
                "Cache database path points to a directory instead of a file.",
            );
            return RepositoryCacheStatus {
                cache_available: false,
                schema_version: CACHE_SCHEMA_VERSION,
                repository_cached: false,
                history_entry_count: 0,
                analytics_entry_count: 0,
                repository_cache_bytes: 0,
                total_cache_entries: 0,
                total_cache_bytes: 0,
                max_cache_bytes: self.max_cache_bytes,
                last_cached_at: None,
                last_history_source,
                last_analytics_source,
                last_error: Some(msg),
            };
        }

        match self.query_status_from_existing_db(&repo_key, recorded_error.as_deref()) {
            Ok(mut status) => {
                status.last_history_source = last_history_source;
                status.last_analytics_source = last_analytics_source;
                if status.last_error.is_none() {
                    status.last_error = recorded_error;
                }
                status
            }
            Err(cache_err) => {
                let sanitized = self.record_error_message(cache_err.message());
                RepositoryCacheStatus {
                    cache_available: false,
                    schema_version: CACHE_SCHEMA_VERSION,
                    repository_cached: false,
                    history_entry_count: 0,
                    analytics_entry_count: 0,
                    repository_cache_bytes: 0,
                    total_cache_entries: 0,
                    total_cache_bytes: 0,
                    max_cache_bytes: self.max_cache_bytes,
                    last_cached_at: None,
                    last_history_source,
                    last_analytics_source,
                    last_error: Some(sanitized),
                }
            }
        }
    }

    /// Clears cached entries associated with `repo_path`.
    pub fn clear_repository(&self, repo_path: &Path) -> Result<CacheClearResult, CoreError> {
        let repo_key = compute_repo_key(repo_path);
        {
            let mut guard = lock_mutex(&self.last_history_sources);
            guard.remove(&repo_key);
        }
        {
            let mut guard = lock_mutex(&self.last_analytics_sources);
            guard.remove(&repo_key);
        }

        if !self.db_path.exists() {
            self.clear_last_error();
            return Ok(CacheClearResult {
                cleared_history_entries: 0,
                cleared_analytics_entries: 0,
                cleared_repositories: 0,
                status: self.status_for_repository(repo_path),
            });
        }

        let mut conn = match self.prepare_rw_connection_for_clear() {
            Ok(Some(conn)) => conn,
            Ok(None) => {
                self.clear_last_error();
                return Ok(CacheClearResult {
                    cleared_history_entries: 0,
                    cleared_analytics_entries: 0,
                    cleared_repositories: 0,
                    status: self.status_for_repository(repo_path),
                });
            }
            Err(err) => {
                let msg = self.record_error_message(err.message());
                return Err(CoreError::InternalError(msg));
            }
        };

        let cleared = (|| -> Result<(usize, usize, usize), rusqlite::Error> {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let h = tx.execute(
                "DELETE FROM history_cache WHERE repo_key = ?1",
                params![&repo_key],
            )?;
            let a = tx.execute(
                "DELETE FROM analytics_cache WHERE repo_key = ?1",
                params![&repo_key],
            )?;
            tx.execute(
                "DELETE FROM indexing_runs WHERE repo_key = ?1",
                params![&repo_key],
            )?;
            let r = tx.execute(
                "DELETE FROM cache_repositories WHERE repo_key = ?1",
                params![&repo_key],
            )?;
            tx.commit()?;
            Ok((h, a, r))
        })();

        match cleared {
            Ok((h, a, r)) => {
                self.clear_last_error();
                Ok(CacheClearResult {
                    cleared_history_entries: h,
                    cleared_analytics_entries: a,
                    cleared_repositories: r,
                    status: self.status_for_repository(repo_path),
                })
            }
            Err(err) => {
                let classified = classify_rusqlite_error(&self.db_path, &err);
                let msg = self.record_error_message(classified.message());
                Err(CoreError::InternalError(msg))
            }
        }
    }

    /// Clears all cached repository entries in the SQLite database.
    pub fn clear_all(&self) -> Result<CacheClearResult, CoreError> {
        {
            let mut guard = lock_mutex(&self.last_history_sources);
            guard.clear();
        }
        {
            let mut guard = lock_mutex(&self.last_analytics_sources);
            guard.clear();
        }

        if !self.db_path.exists() {
            self.clear_last_error();
            return Ok(CacheClearResult {
                cleared_history_entries: 0,
                cleared_analytics_entries: 0,
                cleared_repositories: 0,
                status: self.status_for_repository(Path::new("")),
            });
        }

        let mut conn = match self.prepare_rw_connection_for_clear() {
            Ok(Some(conn)) => conn,
            Ok(None) => {
                self.clear_last_error();
                return Ok(CacheClearResult {
                    cleared_history_entries: 0,
                    cleared_analytics_entries: 0,
                    cleared_repositories: 0,
                    status: self.status_for_repository(Path::new("")),
                });
            }
            Err(err) => {
                let msg = self.record_error_message(err.message());
                return Err(CoreError::InternalError(msg));
            }
        };

        let cleared = (|| -> Result<(usize, usize, usize), rusqlite::Error> {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let h = tx.execute("DELETE FROM history_cache", [])?;
            let a = tx.execute("DELETE FROM analytics_cache", [])?;
            tx.execute("DELETE FROM indexing_runs", [])?;
            let r = tx.execute("DELETE FROM cache_repositories", [])?;
            tx.commit()?;
            Ok((h, a, r))
        })();

        match cleared {
            Ok((h, a, r)) => {
                self.clear_last_error();
                Ok(CacheClearResult {
                    cleared_history_entries: h,
                    cleared_analytics_entries: a,
                    cleared_repositories: r,
                    status: self.status_for_repository(Path::new("")),
                })
            }
            Err(err) => {
                let classified = classify_rusqlite_error(&self.db_path, &err);
                let msg = self.record_error_message(classified.message());
                Err(CoreError::InternalError(msg))
            }
        }
    }

    pub(super) fn get_history(
        &self,
        repo_key: &str,
        fingerprint: &str,
        options_hash: &str,
        cache_key: &str,
    ) -> CacheReadOutcome<CommitHistory> {
        self.get_entry(
            CacheKind::History,
            repo_key,
            fingerprint,
            options_hash,
            cache_key,
        )
    }

    pub(super) fn get_analytics(
        &self,
        repo_key: &str,
        fingerprint: &str,
        options_hash: &str,
        cache_key: &str,
    ) -> CacheReadOutcome<ContributorAnalytics> {
        self.get_entry(
            CacheKind::Analytics,
            repo_key,
            fingerprint,
            options_hash,
            cache_key,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn put_history_with_cancel(
        &self,
        repo_path: &Path,
        repo_name: &str,
        repo_key: &str,
        fingerprint: &str,
        options_hash: &str,
        cache_key: &str,
        history: &CommitHistory,
        cancel: Option<&CancellationFlag>,
    ) -> PutEntryOutcome {
        let mut to_store = history.clone();
        to_store.cache_hit = None;
        let payload_json = match serde_json::to_string(&to_store) {
            Ok(json) => json,
            Err(_) => {
                self.record_error_message(
                    "Failed to serialize commit history payload for SQLite cache.",
                );
                return PutEntryOutcome::Error;
            }
        };

        self.put_entry_with_cancel(
            CacheKind::History,
            repo_path,
            repo_name,
            repo_key,
            fingerprint,
            options_hash,
            cache_key,
            history.commits.len(),
            &payload_json,
            cancel,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn put_analytics_with_cancel(
        &self,
        repo_path: &Path,
        repo_name: &str,
        repo_key: &str,
        fingerprint: &str,
        options_hash: &str,
        cache_key: &str,
        analytics: &ContributorAnalytics,
        cancel: Option<&CancellationFlag>,
    ) -> PutEntryOutcome {
        let mut to_store = analytics.clone();
        to_store.cache_hit = None;
        let payload_json = match serde_json::to_string(&to_store) {
            Ok(json) => json,
            Err(_) => {
                self.record_error_message(
                    "Failed to serialize contributor analytics payload for SQLite cache.",
                );
                return PutEntryOutcome::Error;
            }
        };

        self.put_entry_with_cancel(
            CacheKind::Analytics,
            repo_path,
            repo_name,
            repo_key,
            fingerprint,
            options_hash,
            cache_key,
            analytics.total_commits_analyzed,
            &payload_json,
            cancel,
        )
    }

    /// Best-effort recording of a cancelled indexing run (`status = 'cancelled'`) without
    /// committing any snapshot payload.
    pub fn record_cancelled_run(
        &self,
        repo_path: &Path,
        repo_name: &str,
        kind: &str,
        fingerprint: &str,
        error_summary: Option<&str>,
    ) {
        let parsed_kind = match kind.trim().to_ascii_lowercase().as_str() {
            "analytics" => CacheKind::Analytics,
            _ => CacheKind::History,
        };
        let repo_key = compute_repo_key(repo_path);
        self.record_cancelled_run_with_key(
            repo_path,
            repo_name,
            &repo_key,
            parsed_kind,
            fingerprint,
            error_summary,
        );
    }

    pub(super) fn record_cancelled_run_with_key(
        &self,
        repo_path: &Path,
        repo_name: &str,
        repo_key: &str,
        kind: CacheKind,
        fingerprint: &str,
        error_summary: Option<&str>,
    ) {
        let Ok(mut conn) = self.open_rw_and_ensure_schema() else {
            return;
        };

        let canonical_path = canonical_repo_path_string(repo_path);
        let now_secs = unix_timestamp_secs();
        let run_id = generate_run_id(kind, repo_key, fingerprint);
        let custom_summary = error_summary.map(str::trim).filter(|s| !s.is_empty());
        let sanitized_input = match custom_summary {
            Some(summary) => redact_repo_path_from_summary(repo_path, &canonical_path, summary),
            None => CANCELLED_RUN_SUMMARY.to_string(),
        };
        let bounded_summary: String = sanitize_error_message(&self.db_path, &sanitized_input)
            .chars()
            .take(MAX_RUN_ERROR_SUMMARY_CHARS)
            .collect();

        let _ = (|| -> Result<(), rusqlite::Error> {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "INSERT INTO cache_repositories (repo_key, canonical_path, repo_name, last_fingerprint, last_accessed_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5) \
                 ON CONFLICT(repo_key) DO NOTHING",
                params![repo_key, canonical_path, repo_name, fingerprint, now_secs],
            )?;
            tx.execute(
                "INSERT INTO indexing_runs ( \
                     run_id, repo_key, kind, fingerprint, status, started_at, finished_at, \
                     commit_count, error_summary \
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, NULL, ?7)",
                params![
                    run_id,
                    repo_key,
                    kind.as_str(),
                    fingerprint,
                    RUN_STATUS_CANCELLED,
                    now_secs,
                    bounded_summary,
                ],
            )?;
            enforce_indexing_run_caps(&tx, repo_key, &run_id)?;
            tx.commit()
        })();
    }

    pub(super) fn record_history_source(&self, repo_key: &str, source: CacheEntrySource) {
        let mut guard = lock_mutex(&self.last_history_sources);
        guard.insert(repo_key.to_string(), source);
    }

    pub(super) fn record_analytics_source(&self, repo_key: &str, source: CacheEntrySource) {
        let mut guard = lock_mutex(&self.last_analytics_sources);
        guard.insert(repo_key.to_string(), source);
    }

    pub(super) fn clear_last_error(&self) {
        let mut guard = lock_mutex(&self.last_error);
        *guard = None;
    }

    fn record_error_message(&self, raw: &str) -> String {
        let sanitized = sanitize_error_message(&self.db_path, raw);
        eprintln!("[repolens-core][sqlite-cache] {sanitized}");
        let mut guard = lock_mutex(&self.last_error);
        *guard = Some(sanitized.clone());
        sanitized
    }

    fn get_entry<T: serde::de::DeserializeOwned>(
        &self,
        kind: CacheKind,
        repo_key: &str,
        fingerprint: &str,
        options_hash: &str,
        cache_key: &str,
    ) -> CacheReadOutcome<T> {
        if !self.db_path.exists() {
            return CacheReadOutcome {
                value: None,
                had_error: false,
            };
        }

        if self.db_path.is_dir() {
            self.record_error_message(
                "Cache database path points to a directory instead of a file.",
            );
            return CacheReadOutcome {
                value: None,
                had_error: true,
            };
        }

        let conn = match self.open_existing_rw_connection() {
            Ok(conn) => conn,
            Err(err) => {
                self.record_error_message(err.message());
                if err.is_corrupt() && self.quarantine_corrupt_db() {
                    let _ = self.open_rw_and_ensure_schema();
                }
                return CacheReadOutcome {
                    value: None,
                    had_error: true,
                };
            }
        };

        let user_version = match read_user_version(&conn) {
            Ok(v) => v,
            Err(err) => {
                let classified = classify_rusqlite_error(&self.db_path, &err);
                self.record_error_message(classified.message());
                drop(conn);
                if classified.is_corrupt() && self.quarantine_corrupt_db() {
                    let _ = self.open_rw_and_ensure_schema();
                }
                return CacheReadOutcome {
                    value: None,
                    had_error: true,
                };
            }
        };

        let schema_ok = if user_version == CACHE_SCHEMA_VERSION {
            match has_valid_cache_schema(&conn) {
                Ok(ok) => ok,
                Err(err) => {
                    let classified = classify_rusqlite_error(&self.db_path, &err);
                    self.record_error_message(classified.message());
                    drop(conn);
                    if classified.is_corrupt() && self.quarantine_corrupt_db() {
                        let _ = self.open_rw_and_ensure_schema();
                    }
                    return CacheReadOutcome {
                        value: None,
                        had_error: true,
                    };
                }
            }
        } else {
            false
        };

        if user_version == 0 || user_version != CACHE_SCHEMA_VERSION || !schema_ok {
            drop(conn);
            return match self.open_rw_and_ensure_schema() {
                Ok(_) => CacheReadOutcome {
                    value: None,
                    had_error: false,
                },
                Err(err) => {
                    self.record_error_message(err.message());
                    CacheReadOutcome {
                        value: None,
                        had_error: true,
                    }
                }
            };
        }

        let select_sql = match kind {
            CacheKind::History => {
                "SELECT payload_json FROM history_cache \
                 WHERE cache_key = ?1 AND repo_key = ?2 AND fingerprint = ?3 AND options_hash = ?4"
            }
            CacheKind::Analytics => {
                "SELECT payload_json FROM analytics_cache \
                 WHERE cache_key = ?1 AND repo_key = ?2 AND fingerprint = ?3 AND options_hash = ?4"
            }
        };

        let payload_res: Result<Option<String>, rusqlite::Error> = conn
            .query_row(
                select_sql,
                params![cache_key, repo_key, fingerprint, options_hash],
                |row| row.get(0),
            )
            .optional();

        let payload_json = match payload_res {
            Ok(Some(json)) => json,
            Ok(None) => {
                return CacheReadOutcome {
                    value: None,
                    had_error: false,
                };
            }
            Err(err) => {
                let classified = classify_rusqlite_error(&self.db_path, &err);
                self.record_error_message(classified.message());
                drop(conn);
                if classified.is_corrupt() && self.quarantine_corrupt_db() {
                    let _ = self.open_rw_and_ensure_schema();
                }
                return CacheReadOutcome {
                    value: None,
                    had_error: true,
                };
            }
        };

        let parsed: T = match serde_json::from_str(&payload_json) {
            Ok(val) => val,
            Err(_) => {
                self.record_error_message(
                    "Cached payload JSON could not be deserialized; falling back to live repository read.",
                );
                let delete_sql = match kind {
                    CacheKind::History => "DELETE FROM history_cache WHERE cache_key = ?1",
                    CacheKind::Analytics => "DELETE FROM analytics_cache WHERE cache_key = ?1",
                };
                let _ = conn.execute(delete_sql, params![cache_key]);
                return CacheReadOutcome {
                    value: None,
                    had_error: true,
                };
            }
        };

        // Best-effort LRU timestamp refresh on hit.
        let now_secs = unix_timestamp_secs();
        let touch_entry_sql = match kind {
            CacheKind::History => {
                "UPDATE history_cache SET last_accessed_at = ?1 WHERE cache_key = ?2"
            }
            CacheKind::Analytics => {
                "UPDATE analytics_cache SET last_accessed_at = ?1 WHERE cache_key = ?2"
            }
        };
        let _ = conn.execute(touch_entry_sql, params![now_secs, cache_key]);
        let _ = conn.execute(
            "UPDATE cache_repositories SET last_accessed_at = ?1 WHERE repo_key = ?2",
            params![now_secs, repo_key],
        );

        CacheReadOutcome {
            value: Some(parsed),
            had_error: false,
        }
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn put_entry(
        &self,
        kind: CacheKind,
        repo_path: &Path,
        repo_name: &str,
        repo_key: &str,
        fingerprint: &str,
        options_hash: &str,
        cache_key: &str,
        commit_count: usize,
        payload_json: &str,
    ) -> bool {
        matches!(
            self.put_entry_with_cancel(
                kind,
                repo_path,
                repo_name,
                repo_key,
                fingerprint,
                options_hash,
                cache_key,
                commit_count,
                payload_json,
                None,
            ),
            PutEntryOutcome::Written | PutEntryOutcome::SkippedBudget
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn put_entry_with_cancel(
        &self,
        kind: CacheKind,
        repo_path: &Path,
        repo_name: &str,
        repo_key: &str,
        fingerprint: &str,
        options_hash: &str,
        cache_key: &str,
        commit_count: usize,
        payload_json: &str,
        cancel: Option<&CancellationFlag>,
    ) -> PutEntryOutcome {
        if cancel.is_some_and(CancellationFlag::is_cancelled) {
            self.record_cancelled_run_with_key(
                repo_path,
                repo_name,
                repo_key,
                kind,
                fingerprint,
                None,
            );
            return PutEntryOutcome::Cancelled;
        }

        let payload_bytes = payload_json.len();
        if payload_bytes > MAX_CACHE_ENTRY_BYTES
            || self.max_cache_entries == 0
            || self.max_cache_bytes == 0
            || (payload_bytes as u64) > self.max_cache_bytes
        {
            if self.db_path.exists() {
                if let Ok(mut conn) = self.open_rw_and_ensure_schema() {
                    let _ = prune_stale_for_repo(&mut conn, repo_key, fingerprint);
                }
            }
            if cancel.is_some_and(CancellationFlag::is_cancelled) {
                self.record_cancelled_run_with_key(
                    repo_path,
                    repo_name,
                    repo_key,
                    kind,
                    fingerprint,
                    None,
                );
                return PutEntryOutcome::Cancelled;
            }
            return PutEntryOutcome::SkippedBudget;
        }

        let mut conn = match self.open_rw_and_ensure_schema() {
            Ok(conn) => conn,
            Err(err) => {
                self.record_error_message(err.message());
                if cancel.is_some_and(CancellationFlag::is_cancelled) {
                    self.record_cancelled_run_with_key(
                        repo_path,
                        repo_name,
                        repo_key,
                        kind,
                        fingerprint,
                        None,
                    );
                    return PutEntryOutcome::Cancelled;
                }
                return PutEntryOutcome::Error;
            }
        };

        let canonical_path = canonical_repo_path_string(repo_path);
        let now_secs = unix_timestamp_secs();
        let commit_count_i64 = i64::try_from(commit_count).unwrap_or(i64::MAX);
        let payload_bytes_i64 = i64::try_from(payload_bytes).unwrap_or(i64::MAX);
        let run_id = generate_run_id(kind, repo_key, cache_key);

        let request = PutRequest {
            kind,
            repo_key,
            canonical_path: &canonical_path,
            repo_name,
            fingerprint,
            options_hash,
            cache_key,
            commit_count_i64,
            payload_json,
            payload_bytes_i64,
            run_id: &run_id,
            now_secs,
        };

        match self.attempt_put(&mut conn, &request, cancel) {
            Ok(()) => PutEntryOutcome::Written,
            Err(PutAbort::Cancelled) => PutEntryOutcome::Cancelled,
            Err(PutAbort::Sql(err)) => {
                let classified = classify_rusqlite_error(&self.db_path, &err);
                self.record_error_message(classified.message());
                drop(conn);
                if classified.is_corrupt() && self.quarantine_corrupt_db() {
                    if let Ok(mut healed) = self.open_rw_and_ensure_schema() {
                        match self.attempt_put(&mut healed, &request, cancel) {
                            Ok(()) => return PutEntryOutcome::Written,
                            Err(PutAbort::Cancelled) => return PutEntryOutcome::Cancelled,
                            Err(PutAbort::Sql(retry_err)) => {
                                let retry_classified =
                                    classify_rusqlite_error(&self.db_path, &retry_err);
                                self.record_error_message(retry_classified.message());
                            }
                        }
                    }
                }
                if cancel.is_some_and(CancellationFlag::is_cancelled) {
                    self.record_cancelled_run_with_key(
                        repo_path,
                        repo_name,
                        repo_key,
                        kind,
                        fingerprint,
                        None,
                    );
                    return PutEntryOutcome::Cancelled;
                }
                PutEntryOutcome::Error
            }
        }
    }

    /// Records an `in_progress` indexing run, then atomically writes the snapshot and
    /// finalizes the run as `completed`. On cancellation or non-corrupt failure the run is
    /// marked `cancelled` / `failed` (best effort) so the aborted attempt never commits or
    /// looks like a completed cache.
    fn attempt_put(
        &self,
        conn: &mut Connection,
        request: &PutRequest<'_>,
        cancel: Option<&CancellationFlag>,
    ) -> Result<(), PutAbort> {
        begin_indexing_run(conn, request).map_err(PutAbort::Sql)?;

        if cancel.is_some_and(CancellationFlag::is_cancelled) {
            let now = unix_timestamp_secs();
            let _ = mark_indexing_run_cancelled(conn, request.run_id, now, CANCELLED_RUN_SUMMARY);
            let _ = delete_orphan_repositories(conn, now);
            return Err(PutAbort::Cancelled);
        }

        match self.execute_put_transaction(conn, request, cancel) {
            Ok(()) => Ok(()),
            Err(PutAbort::Cancelled) => {
                let now = unix_timestamp_secs();
                let _ =
                    mark_indexing_run_cancelled(conn, request.run_id, now, CANCELLED_RUN_SUMMARY);
                let _ = delete_orphan_repositories(conn, now);
                Err(PutAbort::Cancelled)
            }
            Err(PutAbort::Sql(err)) => {
                let classified = classify_rusqlite_error(&self.db_path, &err);
                if !classified.is_corrupt() {
                    let summary = sanitize_error_message(&self.db_path, classified.message());
                    let _ = mark_indexing_run_failed(
                        conn,
                        request.run_id,
                        unix_timestamp_secs(),
                        &summary,
                    );
                }
                Err(PutAbort::Sql(err))
            }
        }
    }

    fn execute_put_transaction(
        &self,
        conn: &mut Connection,
        request: &PutRequest<'_>,
        cancel: Option<&CancellationFlag>,
    ) -> Result<(), PutAbort> {
        let PutRequest {
            kind,
            repo_key,
            canonical_path,
            repo_name,
            fingerprint,
            options_hash,
            cache_key,
            commit_count_i64,
            payload_json,
            payload_bytes_i64,
            run_id,
            now_secs,
        } = *request;

        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(PutAbort::Sql)?;

        tx.execute(
            "DELETE FROM history_cache WHERE repo_key = ?1 AND fingerprint != ?2",
            params![repo_key, fingerprint],
        )
        .map_err(PutAbort::Sql)?;
        tx.execute(
            "DELETE FROM analytics_cache WHERE repo_key = ?1 AND fingerprint != ?2",
            params![repo_key, fingerprint],
        )
        .map_err(PutAbort::Sql)?;
        tx.execute(
            "DELETE FROM indexing_runs WHERE repo_key = ?1 AND fingerprint != ?2",
            params![repo_key, fingerprint],
        )
        .map_err(PutAbort::Sql)?;

        tx.execute(
            "INSERT INTO cache_repositories (repo_key, canonical_path, repo_name, last_fingerprint, last_accessed_at) \
             VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT(repo_key) DO UPDATE SET \
                 canonical_path = excluded.canonical_path, \
                 repo_name = excluded.repo_name, \
                 last_fingerprint = excluded.last_fingerprint, \
                 last_accessed_at = excluded.last_accessed_at",
            params![repo_key, canonical_path, repo_name, fingerprint, now_secs],
        )
        .map_err(PutAbort::Sql)?;

        let upsert_sql = match kind {
            CacheKind::History => {
                "INSERT INTO history_cache ( \
                     cache_key, repo_key, fingerprint, options_hash, commit_count, \
                     payload_json, payload_bytes, created_at, last_accessed_at \
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
                 ON CONFLICT(cache_key) DO UPDATE SET \
                     repo_key = excluded.repo_key, \
                     fingerprint = excluded.fingerprint, \
                     options_hash = excluded.options_hash, \
                     commit_count = excluded.commit_count, \
                     payload_json = excluded.payload_json, \
                     payload_bytes = excluded.payload_bytes, \
                     created_at = excluded.created_at, \
                     last_accessed_at = excluded.last_accessed_at"
            }
            CacheKind::Analytics => {
                "INSERT INTO analytics_cache ( \
                     cache_key, repo_key, fingerprint, options_hash, commit_count, \
                     payload_json, payload_bytes, created_at, last_accessed_at \
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
                 ON CONFLICT(cache_key) DO UPDATE SET \
                     repo_key = excluded.repo_key, \
                     fingerprint = excluded.fingerprint, \
                     options_hash = excluded.options_hash, \
                     commit_count = excluded.commit_count, \
                     payload_json = excluded.payload_json, \
                     payload_bytes = excluded.payload_bytes, \
                     created_at = excluded.created_at, \
                     last_accessed_at = excluded.last_accessed_at"
            }
        };

        tx.execute(
            upsert_sql,
            params![
                cache_key,
                repo_key,
                fingerprint,
                options_hash,
                commit_count_i64,
                payload_json,
                payload_bytes_i64,
                now_secs,
                now_secs,
            ],
        )
        .map_err(PutAbort::Sql)?;

        enforce_lru_budgets(&tx, self.max_cache_entries, self.max_cache_bytes)
            .map_err(PutAbort::Sql)?;

        // Interrupted or concurrently superseded runs for the same snapshot identity never
        // stay `in_progress` once a snapshot for that identity has been committed.
        tx.execute(
            "UPDATE indexing_runs SET status = ?1, finished_at = ?2, error_summary = ?3 \
             WHERE repo_key = ?4 AND kind = ?5 AND fingerprint = ?6 AND status = ?7 AND run_id != ?8",
            params![
                RUN_STATUS_FAILED,
                now_secs,
                SUPERSEDED_RUN_SUMMARY,
                repo_key,
                kind.as_str(),
                fingerprint,
                RUN_STATUS_IN_PROGRESS,
                run_id,
            ],
        )
        .map_err(PutAbort::Sql)?;

        // Upsert (not UPDATE) so the run is recorded even if a concurrent cleanup removed
        // the `in_progress` marker between `begin_indexing_run` and this transaction.
        tx.execute(
            "INSERT INTO indexing_runs ( \
                 run_id, repo_key, kind, fingerprint, status, started_at, finished_at, \
                 commit_count, error_summary \
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, NULL) \
             ON CONFLICT(run_id) DO UPDATE SET \
                 status = excluded.status, \
                 finished_at = excluded.finished_at, \
                 commit_count = excluded.commit_count, \
                 error_summary = NULL",
            params![
                run_id,
                repo_key,
                kind.as_str(),
                fingerprint,
                RUN_STATUS_COMPLETED,
                now_secs,
                commit_count_i64,
            ],
        )
        .map_err(PutAbort::Sql)?;

        enforce_indexing_run_caps(&tx, repo_key, run_id).map_err(PutAbort::Sql)?;
        delete_orphan_repositories(&tx, now_secs).map_err(PutAbort::Sql)?;

        if cancel.is_some_and(CancellationFlag::is_cancelled) {
            drop(tx);
            return Err(PutAbort::Cancelled);
        }

        tx.commit().map_err(PutAbort::Sql)?;
        Ok(())
    }

    fn query_status_from_existing_db(
        &self,
        repo_key: &str,
        recorded_error: Option<&str>,
    ) -> Result<RepositoryCacheStatus, CacheError> {
        let (conn, cache_available, status_error) = if self.is_file_marked_readonly() {
            let err = read_only_cache_error();
            let msg = recorded_error
                .map(str::to_string)
                .unwrap_or_else(|| self.record_error_message(err.message()));
            let ro_conn = self.open_existing_ro_connection().map_err(|ro_err| {
                if ro_err.is_corrupt() {
                    ro_err
                } else {
                    err
                }
            })?;
            (ro_conn, false, Some(msg))
        } else {
            match self.open_existing_rw_connection() {
                Ok(rw_conn) => {
                    // Probe user_version on RW handle to catch unreadable headers early.
                    let _ = read_user_version(&rw_conn)
                        .map_err(|err| classify_rusqlite_error(&self.db_path, &err))?;
                    (rw_conn, true, recorded_error.map(str::to_string))
                }
                Err(rw_err) if rw_err.is_corrupt() => return Err(rw_err),
                Err(rw_err) => {
                    let msg = recorded_error
                        .map(str::to_string)
                        .unwrap_or_else(|| self.record_error_message(rw_err.message()));
                    let ro_conn = self.open_existing_ro_connection().map_err(|ro_err| {
                        if ro_err.is_corrupt() {
                            ro_err
                        } else {
                            rw_err
                        }
                    })?;
                    (ro_conn, false, Some(msg))
                }
            }
        };

        let user_version =
            read_user_version(&conn).map_err(|err| classify_rusqlite_error(&self.db_path, &err))?;

        let schema_ok = if user_version == CACHE_SCHEMA_VERSION {
            has_valid_cache_schema(&conn)
                .map_err(|err| classify_rusqlite_error(&self.db_path, &err))?
        } else {
            false
        };

        if user_version != CACHE_SCHEMA_VERSION || !schema_ok {
            return Ok(RepositoryCacheStatus {
                cache_available,
                schema_version: user_version,
                repository_cached: false,
                history_entry_count: 0,
                analytics_entry_count: 0,
                repository_cache_bytes: 0,
                total_cache_entries: 0,
                total_cache_bytes: 0,
                max_cache_bytes: self.max_cache_bytes,
                last_cached_at: None,
                last_history_source: None,
                last_analytics_source: None,
                last_error: status_error,
            });
        }

        let (history_count, history_bytes, history_max_ts): (i64, i64, Option<i64>) = conn
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(payload_bytes), 0), MAX(last_accessed_at) \
                 FROM history_cache WHERE repo_key = ?1",
                params![repo_key],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(|err| classify_rusqlite_error(&self.db_path, &err))?;

        let (analytics_count, analytics_bytes, analytics_max_ts): (i64, i64, Option<i64>) = conn
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(payload_bytes), 0), MAX(last_accessed_at) \
                 FROM analytics_cache WHERE repo_key = ?1",
                params![repo_key],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(|err| classify_rusqlite_error(&self.db_path, &err))?;

        let (total_history_count, total_history_bytes): (i64, i64) = conn
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(payload_bytes), 0) FROM history_cache",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|err| classify_rusqlite_error(&self.db_path, &err))?;

        let (total_analytics_count, total_analytics_bytes): (i64, i64) = conn
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(payload_bytes), 0) FROM analytics_cache",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|err| classify_rusqlite_error(&self.db_path, &err))?;

        let repo_row_exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM cache_repositories WHERE repo_key = ?1)",
                params![repo_key],
                |row| row.get(0),
            )
            .map_err(|err| classify_rusqlite_error(&self.db_path, &err))?;

        let history_entry_count = usize::try_from(history_count).unwrap_or(0);
        let analytics_entry_count = usize::try_from(analytics_count).unwrap_or(0);
        let repository_cache_bytes = u64::try_from(history_bytes)
            .unwrap_or(0)
            .saturating_add(u64::try_from(analytics_bytes).unwrap_or(0));
        let total_cache_entries = usize::try_from(total_history_count)
            .unwrap_or(0)
            .saturating_add(usize::try_from(total_analytics_count).unwrap_or(0));
        let total_cache_bytes = u64::try_from(total_history_bytes)
            .unwrap_or(0)
            .saturating_add(u64::try_from(total_analytics_bytes).unwrap_or(0));

        let last_cached_at = match (history_max_ts, analytics_max_ts) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };

        let repository_cached =
            repo_row_exists && (history_entry_count > 0 || analytics_entry_count > 0);

        Ok(RepositoryCacheStatus {
            cache_available,
            schema_version: CACHE_SCHEMA_VERSION,
            repository_cached,
            history_entry_count,
            analytics_entry_count,
            repository_cache_bytes,
            total_cache_entries,
            total_cache_bytes,
            max_cache_bytes: self.max_cache_bytes,
            last_cached_at,
            last_history_source: None,
            last_analytics_source: None,
            last_error: status_error,
        })
    }

    fn is_file_marked_readonly(&self) -> bool {
        std::fs::metadata(&self.db_path)
            .is_ok_and(|meta| meta.is_file() && meta.permissions().readonly())
    }

    fn prepare_rw_connection_for_clear(&self) -> Result<Option<Connection>, CacheError> {
        let conn = match self.open_existing_rw_connection() {
            Ok(conn) => conn,
            Err(err) => {
                if err.is_corrupt() && self.quarantine_corrupt_db() {
                    let _ = self.open_rw_and_ensure_schema();
                    return Ok(None);
                }
                return Err(err);
            }
        };

        let user_version = match read_user_version(&conn) {
            Ok(v) => v,
            Err(err) => {
                let classified = classify_rusqlite_error(&self.db_path, &err);
                drop(conn);
                if classified.is_corrupt() && self.quarantine_corrupt_db() {
                    let _ = self.open_rw_and_ensure_schema();
                    return Ok(None);
                }
                return Err(classified);
            }
        };

        let schema_ok = if user_version == CACHE_SCHEMA_VERSION {
            match has_valid_cache_schema(&conn) {
                Ok(ok) => ok,
                Err(err) => {
                    let classified = classify_rusqlite_error(&self.db_path, &err);
                    drop(conn);
                    if classified.is_corrupt() && self.quarantine_corrupt_db() {
                        let _ = self.open_rw_and_ensure_schema();
                        return Ok(None);
                    }
                    return Err(classified);
                }
            }
        } else {
            false
        };

        if user_version == 0 || user_version != CACHE_SCHEMA_VERSION || !schema_ok {
            drop(conn);
            self.open_rw_and_ensure_schema()?;
            return Ok(None);
        }

        Ok(Some(conn))
    }

    fn open_existing_ro_connection(&self) -> Result<Connection, CacheError> {
        let ro_flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(&self.db_path, ro_flags)
            .map_err(|err| classify_rusqlite_error(&self.db_path, &err))?;
        let _ = conn.busy_timeout(Duration::from_millis(SQLITE_BUSY_TIMEOUT_MS));
        read_user_version(&conn).map_err(|err| classify_rusqlite_error(&self.db_path, &err))?;
        Ok(conn)
    }

    fn open_existing_rw_connection(&self) -> Result<Connection, CacheError> {
        if self.is_file_marked_readonly() {
            return Err(read_only_cache_error());
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(&self.db_path, flags)
            .map_err(|err| classify_rusqlite_error(&self.db_path, &err))?;
        configure_connection(&self.db_path, &conn)?;
        Ok(conn)
    }

    fn open_rw_and_ensure_schema(&self) -> Result<Connection, CacheError> {
        if self.is_file_marked_readonly() {
            return Err(read_only_cache_error());
        }
        if let Some(parent) = self.db_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|io_err| {
                    CacheError::Other(classify_io_error("create cache directory", &io_err))
                })?;
            }
        }

        let open_and_init = || -> Result<Connection, CacheError> {
            let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX;
            let mut conn = Connection::open_with_flags(&self.db_path, flags)
                .map_err(|err| classify_rusqlite_error(&self.db_path, &err))?;
            configure_connection(&self.db_path, &conn)?;
            ensure_schema(&self.db_path, &mut conn)?;
            Ok(conn)
        };

        match open_and_init() {
            Ok(conn) => Ok(conn),
            Err(err) if err.is_corrupt() => {
                let _ = self.record_error_message(err.message());
                if self.quarantine_corrupt_db() {
                    open_and_init()
                } else {
                    Err(err)
                }
            }
            Err(err) => Err(err),
        }
    }

    fn quarantine_corrupt_db(&self) -> bool {
        if !self.db_path.exists() || self.db_path.is_dir() {
            return false;
        }

        let Some(file_name) = self.db_path.file_name() else {
            return false;
        };

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let mut quarantine_name = file_name.to_os_string();
        quarantine_name.push(format!(".corrupt-{stamp}"));
        let quarantine_path = self.db_path.with_file_name(quarantine_name);

        let moved_or_removed = if std::fs::rename(&self.db_path, &quarantine_path).is_ok() {
            true
        } else {
            std::fs::remove_file(&self.db_path).is_ok()
        };

        for suffix in ["-wal", "-shm", "-journal"] {
            let sidecar = append_os_suffix(&self.db_path, suffix);
            if sidecar.exists() {
                let _ = std::fs::remove_file(sidecar);
            }
        }

        moved_or_removed
    }
}

const EXPECTED_CACHE_SCHEMA: &[(&str, &[&str])] = &[
    (
        "schema_migrations",
        &["version", "description", "applied_at"],
    ),
    (
        "cache_repositories",
        &[
            "repo_key",
            "canonical_path",
            "repo_name",
            "last_fingerprint",
            "last_accessed_at",
        ],
    ),
    (
        "history_cache",
        &[
            "cache_key",
            "repo_key",
            "fingerprint",
            "options_hash",
            "commit_count",
            "payload_json",
            "payload_bytes",
            "created_at",
            "last_accessed_at",
        ],
    ),
    (
        "analytics_cache",
        &[
            "cache_key",
            "repo_key",
            "fingerprint",
            "options_hash",
            "commit_count",
            "payload_json",
            "payload_bytes",
            "created_at",
            "last_accessed_at",
        ],
    ),
    (
        "indexing_runs",
        &[
            "run_id",
            "repo_key",
            "kind",
            "fingerprint",
            "status",
            "started_at",
            "finished_at",
            "commit_count",
            "error_summary",
        ],
    ),
];

fn read_only_cache_error() -> CacheError {
    CacheError::Other(
        "SQLite cache storage is read-only or permission was denied; falling back to live repository reads."
            .to_string(),
    )
}

fn is_read_only_rusqlite_error(err: &rusqlite::Error) -> bool {
    matches!(
        err,
        rusqlite::Error::SqliteFailure(ffi_err, _)
            if matches!(
                ffi_err.code,
                ffi::ErrorCode::ReadOnly | ffi::ErrorCode::PermissionDenied
            )
    )
}

fn configure_connection(db_path: &Path, conn: &Connection) -> Result<(), CacheError> {
    conn.busy_timeout(Duration::from_millis(SQLITE_BUSY_TIMEOUT_MS))
        .map_err(|err| classify_rusqlite_error(db_path, &err))?;

    if conn.is_readonly(rusqlite::MAIN_DB).unwrap_or(false) {
        return Err(read_only_cache_error());
    }

    if let Err(err) = conn.pragma_update(None, "journal_mode", "WAL") {
        let classified = classify_rusqlite_error(db_path, &err);
        if classified.is_corrupt() || is_read_only_rusqlite_error(&err) {
            return Err(classified);
        }
        // Best-effort WAL: allow fallback journal mode on restricted filesystems.
    }

    if let Err(err) = conn.pragma_update(None, "synchronous", "NORMAL") {
        let classified = classify_rusqlite_error(db_path, &err);
        if classified.is_corrupt() {
            return Err(classified);
        }
    }

    if let Err(err) = conn.pragma_update(None, "temp_store", "MEMORY") {
        let classified = classify_rusqlite_error(db_path, &err);
        if classified.is_corrupt() {
            return Err(classified);
        }
    }

    conn.pragma_update(None, "foreign_keys", "ON")
        .map_err(|err| classify_rusqlite_error(db_path, &err))?;

    Ok(())
}

fn read_user_version(conn: &Connection) -> Result<u32, rusqlite::Error> {
    let raw: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    Ok(u32::try_from(raw).unwrap_or(0))
}

fn has_valid_cache_schema(conn: &Connection) -> Result<bool, rusqlite::Error> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master \
         WHERE type = 'table' AND name IN ( \
             'schema_migrations', 'cache_repositories', 'history_cache', 'analytics_cache', \
             'indexing_runs' \
         )",
        [],
        |row| row.get(0),
    )?;
    let expected_tables = i64::try_from(EXPECTED_CACHE_SCHEMA.len()).unwrap_or(i64::MAX);
    if count != expected_tables {
        return Ok(false);
    }

    for &(table_name, expected_columns) in EXPECTED_CACHE_SCHEMA {
        let pragma_sql = format!("PRAGMA table_info({table_name})");
        let mut stmt = conn.prepare(&pragma_sql)?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
        let mut actual_columns = Vec::new();
        for col_res in rows {
            actual_columns.push(col_res?);
        }

        if actual_columns.len() != expected_columns.len() {
            return Ok(false);
        }
        if !expected_columns
            .iter()
            .all(|expected| actual_columns.iter().any(|actual| actual == expected))
        {
            return Ok(false);
        }
    }

    Ok(true)
}

fn ensure_schema(db_path: &Path, conn: &mut Connection) -> Result<(), CacheError> {
    let current_version =
        read_user_version(conn).map_err(|err| classify_rusqlite_error(db_path, &err))?;
    if current_version == CACHE_SCHEMA_VERSION {
        let schema_ok =
            has_valid_cache_schema(conn).map_err(|err| classify_rusqlite_error(db_path, &err))?;
        if schema_ok {
            let migration_recorded = has_schema_migration_row(conn)
                .map_err(|err| classify_rusqlite_error(db_path, &err))?;
            if migration_recorded {
                return Ok(());
            }
        }
    }

    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| classify_rusqlite_error(db_path, &err))?;

    // Re-check inside BEGIN IMMEDIATE in case a concurrent thread already migrated schema v1.
    let tx_version =
        read_user_version(&tx).map_err(|err| classify_rusqlite_error(db_path, &err))?;
    let tx_schema_ok = if tx_version == CACHE_SCHEMA_VERSION {
        has_valid_cache_schema(&tx).map_err(|err| classify_rusqlite_error(db_path, &err))?
    } else {
        false
    };
    if tx_version != CACHE_SCHEMA_VERSION || !tx_schema_ok {
        tx.execute_batch(
            "DROP TABLE IF EXISTS indexing_runs;
             DROP TABLE IF EXISTS history_cache;
             DROP TABLE IF EXISTS analytics_cache;
             DROP TABLE IF EXISTS cache_repositories;
             DROP TABLE IF EXISTS schema_migrations;

             CREATE TABLE schema_migrations (
                 version INTEGER PRIMARY KEY,
                 description TEXT NOT NULL,
                 applied_at INTEGER NOT NULL
             );

             CREATE TABLE cache_repositories (
                 repo_key TEXT PRIMARY KEY,
                 canonical_path TEXT NOT NULL,
                 repo_name TEXT NOT NULL,
                 last_fingerprint TEXT NOT NULL,
                 last_accessed_at INTEGER NOT NULL
             );

             CREATE TABLE history_cache (
                 cache_key TEXT PRIMARY KEY,
                 repo_key TEXT NOT NULL,
                 fingerprint TEXT NOT NULL,
                 options_hash TEXT NOT NULL,
                 commit_count INTEGER NOT NULL,
                 payload_json TEXT NOT NULL,
                 payload_bytes INTEGER NOT NULL,
                 created_at INTEGER NOT NULL,
                 last_accessed_at INTEGER NOT NULL,
                 FOREIGN KEY (repo_key) REFERENCES cache_repositories(repo_key) ON DELETE CASCADE
             );

             CREATE TABLE analytics_cache (
                 cache_key TEXT PRIMARY KEY,
                 repo_key TEXT NOT NULL,
                 fingerprint TEXT NOT NULL,
                 options_hash TEXT NOT NULL,
                 commit_count INTEGER NOT NULL,
                 payload_json TEXT NOT NULL,
                 payload_bytes INTEGER NOT NULL,
                 created_at INTEGER NOT NULL,
                 last_accessed_at INTEGER NOT NULL,
                 FOREIGN KEY (repo_key) REFERENCES cache_repositories(repo_key) ON DELETE CASCADE
             );

             CREATE TABLE indexing_runs (
                 run_id TEXT PRIMARY KEY,
                 repo_key TEXT NOT NULL,
                 kind TEXT NOT NULL,
                 fingerprint TEXT NOT NULL,
                 status TEXT NOT NULL,
                 started_at INTEGER NOT NULL,
                 finished_at INTEGER,
                 commit_count INTEGER,
                 error_summary TEXT,
                 FOREIGN KEY (repo_key) REFERENCES cache_repositories(repo_key) ON DELETE CASCADE
             );

             CREATE INDEX idx_history_cache_repo_fp ON history_cache (repo_key, fingerprint);
             CREATE INDEX idx_history_cache_lru ON history_cache (last_accessed_at ASC, created_at ASC);
             CREATE INDEX idx_analytics_cache_repo_fp ON analytics_cache (repo_key, fingerprint);
             CREATE INDEX idx_analytics_cache_lru ON analytics_cache (last_accessed_at ASC, created_at ASC);
             CREATE INDEX idx_indexing_runs_identity ON indexing_runs (repo_key, kind, fingerprint, status);
             CREATE INDEX idx_indexing_runs_started ON indexing_runs (started_at DESC);

             PRAGMA user_version = 1;",
        )
        .map_err(|err| classify_rusqlite_error(db_path, &err))?;
    }

    tx.execute(
        "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3) \
         ON CONFLICT(version) DO UPDATE SET \
             description = excluded.description, \
             applied_at = excluded.applied_at",
        params![
            CACHE_SCHEMA_VERSION,
            SCHEMA_V1_DESCRIPTION,
            unix_timestamp_secs()
        ],
    )
    .map_err(|err| classify_rusqlite_error(db_path, &err))?;

    tx.commit()
        .map_err(|err| classify_rusqlite_error(db_path, &err))?;
    Ok(())
}

fn has_schema_migration_row(conn: &Connection) -> Result<bool, rusqlite::Error> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = ?1)",
        params![CACHE_SCHEMA_VERSION],
        |row| row.get(0),
    )
}

/// Generates a unique, opaque `run_id` for an indexing run (no paths embedded).
fn generate_run_id(kind: CacheKind, repo_key: &str, cache_key: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = INDEXING_RUN_SEQ.fetch_add(1, Ordering::Relaxed);
    let thread_id = format!("{:?}", std::thread::current().id());

    let mut hasher = Sha256::new();
    hasher.update_str("repolens:indexing-run:v1");
    hasher.update_str(kind.as_str());
    hasher.update_str(repo_key);
    hasher.update_str(cache_key);
    hasher.update(&nanos.to_be_bytes());
    hasher.update_u64(seq);
    hasher.update_u32(std::process::id());
    hasher.update_str(&thread_id);
    hasher.finalize_hex()
}

/// Ensures the repository row exists and records an `in_progress` indexing run before
/// any snapshot payload is written.
fn begin_indexing_run(
    conn: &mut Connection,
    request: &PutRequest<'_>,
) -> Result<(), rusqlite::Error> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "INSERT INTO cache_repositories (repo_key, canonical_path, repo_name, last_fingerprint, last_accessed_at) \
         VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT(repo_key) DO NOTHING",
        params![
            request.repo_key,
            request.canonical_path,
            request.repo_name,
            request.fingerprint,
            request.now_secs
        ],
    )?;
    tx.execute(
        "INSERT INTO indexing_runs ( \
             run_id, repo_key, kind, fingerprint, status, started_at, finished_at, \
             commit_count, error_summary \
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, NULL)",
        params![
            request.run_id,
            request.repo_key,
            request.kind.as_str(),
            request.fingerprint,
            RUN_STATUS_IN_PROGRESS,
            request.now_secs
        ],
    )?;
    tx.commit()
}

/// Best-effort: marks an aborted run as `failed` with a sanitized, bounded summary.
fn mark_indexing_run_failed(
    conn: &Connection,
    run_id: &str,
    finished_at: i64,
    error_summary: &str,
) -> Result<usize, rusqlite::Error> {
    let bounded: String = error_summary
        .chars()
        .take(MAX_RUN_ERROR_SUMMARY_CHARS)
        .collect();
    conn.execute(
        "UPDATE indexing_runs SET status = ?1, finished_at = ?2, error_summary = ?3 \
         WHERE run_id = ?4 AND status = ?5",
        params![
            RUN_STATUS_FAILED,
            finished_at,
            bounded,
            run_id,
            RUN_STATUS_IN_PROGRESS
        ],
    )
}

/// Best-effort: marks an aborted run as `cancelled` with `commit_count = NULL` and a bounded summary.
fn mark_indexing_run_cancelled(
    conn: &Connection,
    run_id: &str,
    finished_at: i64,
    error_summary: &str,
) -> Result<usize, rusqlite::Error> {
    let bounded: String = error_summary
        .chars()
        .take(MAX_RUN_ERROR_SUMMARY_CHARS)
        .collect();
    conn.execute(
        "UPDATE indexing_runs SET status = ?1, finished_at = ?2, commit_count = NULL, error_summary = ?3 \
         WHERE run_id = ?4 AND status != ?5",
        params![
            RUN_STATUS_CANCELLED,
            finished_at,
            bounded,
            run_id,
            RUN_STATUS_COMPLETED
        ],
    )
}

/// Keeps `indexing_runs` bounded per repository and globally (never removing `keep_run_id`).
fn enforce_indexing_run_caps(
    conn: &Connection,
    repo_key: &str,
    keep_run_id: &str,
) -> Result<(), rusqlite::Error> {
    conn.execute(
        "DELETE FROM indexing_runs \
         WHERE repo_key = ?1 AND run_id != ?2 AND run_id NOT IN ( \
             SELECT run_id FROM indexing_runs WHERE repo_key = ?1 \
             ORDER BY started_at DESC, rowid DESC LIMIT ?3 \
         )",
        params![repo_key, keep_run_id, MAX_INDEXING_RUNS_PER_REPO],
    )?;
    conn.execute(
        "DELETE FROM indexing_runs \
         WHERE run_id != ?1 AND run_id NOT IN ( \
             SELECT run_id FROM indexing_runs ORDER BY started_at DESC, rowid DESC LIMIT ?2 \
         )",
        params![keep_run_id, MAX_INDEXING_RUNS_TOTAL],
    )?;
    Ok(())
}

/// Removes repository rows without cached snapshots. Rows with a `failed`/`cancelled` run
/// or a recent `in_progress` run are retained so diagnostics stay inspectable and concurrent
/// writers are not disturbed; `enforce_indexing_run_caps` bounds how long such rows can linger.
fn delete_orphan_repositories(conn: &Connection, now_secs: i64) -> Result<(), rusqlite::Error> {
    let stale_cutoff = now_secs.saturating_sub(STALE_INDEXING_RUN_SECS);
    conn.execute(
        "DELETE FROM cache_repositories \
         WHERE NOT EXISTS ( \
             SELECT 1 FROM history_cache h WHERE h.repo_key = cache_repositories.repo_key \
         ) AND NOT EXISTS ( \
             SELECT 1 FROM analytics_cache a WHERE a.repo_key = cache_repositories.repo_key \
         ) AND NOT EXISTS ( \
             SELECT 1 FROM indexing_runs r WHERE r.repo_key = cache_repositories.repo_key \
             AND (r.status IN (?1, ?2) OR (r.status = ?3 AND r.started_at >= ?4)) \
         )",
        params![
            RUN_STATUS_FAILED,
            RUN_STATUS_CANCELLED,
            RUN_STATUS_IN_PROGRESS,
            stale_cutoff
        ],
    )?;
    // Explicit cleanup in case foreign key enforcement is unavailable on this connection.
    conn.execute(
        "DELETE FROM indexing_runs WHERE NOT EXISTS ( \
             SELECT 1 FROM cache_repositories c WHERE c.repo_key = indexing_runs.repo_key \
         )",
        [],
    )?;
    Ok(())
}

fn prune_stale_for_repo(
    conn: &mut Connection,
    repo_key: &str,
    fingerprint: &str,
) -> Result<(), rusqlite::Error> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "DELETE FROM history_cache WHERE repo_key = ?1 AND fingerprint != ?2",
        params![repo_key, fingerprint],
    )?;
    tx.execute(
        "DELETE FROM analytics_cache WHERE repo_key = ?1 AND fingerprint != ?2",
        params![repo_key, fingerprint],
    )?;
    tx.execute(
        "DELETE FROM indexing_runs WHERE repo_key = ?1 AND fingerprint != ?2",
        params![repo_key, fingerprint],
    )?;
    delete_orphan_repositories(&tx, unix_timestamp_secs())?;
    tx.commit()
}

fn enforce_lru_budgets(
    tx: &rusqlite::Transaction<'_>,
    max_entries: usize,
    max_bytes: u64,
) -> Result<(), rusqlite::Error> {
    struct EntryMeta {
        tbl_id: i64,
        cache_key: String,
        payload_bytes: u64,
    }

    let mut stmt = tx.prepare(
        "SELECT 0 AS tbl_id, cache_key, payload_bytes, last_accessed_at, created_at, rowid AS row_seq \
         FROM history_cache \
         UNION ALL \
         SELECT 1 AS tbl_id, cache_key, payload_bytes, last_accessed_at, created_at, rowid AS row_seq \
         FROM analytics_cache \
         ORDER BY last_accessed_at ASC, created_at ASC, row_seq ASC, tbl_id ASC, cache_key ASC",
    )?;

    let rows_iter = stmt.query_map([], |row| {
        let tbl_id: i64 = row.get(0)?;
        let cache_key: String = row.get(1)?;
        let payload_bytes_i64: i64 = row.get(2)?;
        Ok(EntryMeta {
            tbl_id,
            cache_key,
            payload_bytes: u64::try_from(payload_bytes_i64).unwrap_or(0),
        })
    })?;

    let mut entries = Vec::new();
    let mut total_bytes: u64 = 0;
    for row_res in rows_iter {
        let entry = row_res?;
        total_bytes = total_bytes.saturating_add(entry.payload_bytes);
        entries.push(entry);
    }
    drop(stmt);

    let mut total_entries = entries.len();
    let mut evict_history_keys = Vec::new();
    let mut evict_analytics_keys = Vec::new();

    for entry in entries {
        if total_entries <= max_entries && total_bytes <= max_bytes {
            break;
        }
        total_entries = total_entries.saturating_sub(1);
        total_bytes = total_bytes.saturating_sub(entry.payload_bytes);
        if entry.tbl_id == 0 {
            evict_history_keys.push(entry.cache_key);
        } else {
            evict_analytics_keys.push(entry.cache_key);
        }
    }

    if !evict_history_keys.is_empty() {
        let mut del = tx.prepare("DELETE FROM history_cache WHERE cache_key = ?1")?;
        for key in evict_history_keys {
            del.execute(params![key])?;
        }
    }
    if !evict_analytics_keys.is_empty() {
        let mut del = tx.prepare("DELETE FROM analytics_cache WHERE cache_key = ?1")?;
        for key in evict_analytics_keys {
            del.execute(params![key])?;
        }
    }

    Ok(())
}

/// Computes a deterministic SHA-256 fingerprint from repository HEAD state, shallow state, and refs.
pub fn compute_repository_fingerprint(repo: &Repository) -> Result<String, CoreError> {
    let mut hasher = Sha256::new();
    hasher.update_str("repolens:repo-fingerprint:v1");

    // 1. Raw HEAD reference state (symbolic target name OR direct OID OR unborn/missing).
    match repo.find_reference("HEAD") {
        Ok(head_ref) => {
            hasher.update_u32(1);
            match head_ref.kind() {
                Some(ReferenceType::Symbolic) => {
                    hasher.update_u32(1);
                    let sym = head_ref.symbolic_target_bytes().unwrap_or(&[]);
                    hasher.update_len_prefixed(sym);
                }
                Some(ReferenceType::Direct) => {
                    hasher.update_u32(2);
                    let oid_str = head_ref
                        .target()
                        .map(|oid| oid.to_string())
                        .unwrap_or_default();
                    hasher.update_str(&oid_str);
                }
                None => {
                    hasher.update_u32(0);
                }
            }
        }
        Err(err) if err.code() == git2::ErrorCode::UnbornBranch => {
            hasher.update_u32(2);
        }
        Err(err) if err.code() == git2::ErrorCode::NotFound => {
            hasher.update_u32(3);
        }
        Err(err) => return Err(CoreError::from_git_operation(err)),
    }

    // 2. Shallow flag and raw `.git/shallow` file bytes.
    hasher.update_bool(repo.is_shallow());
    hash_shallow_file(&mut hasher, &repo.path().join("shallow"));
    let commondir_shallow = repo.commondir().join("shallow");
    if commondir_shallow != repo.path().join("shallow") {
        hash_shallow_file(&mut hasher, &commondir_shallow);
    }

    // 3. Discovered references & resolved HEAD state in deterministic sorted order.
    let (snapshot, _) = discover_references(repo)?;
    match &snapshot.head {
        HeadState::Unborn { branch_name } => {
            hasher.update_u32(0);
            hasher.update_bool(branch_name.is_some());
            if let Some(name) = branch_name {
                hasher.update_str(name);
            }
        }
        HeadState::Attached {
            full_name,
            shorthand,
            oid,
        } => {
            hasher.update_u32(1);
            hasher.update_str(full_name);
            hasher.update_str(shorthand);
            hasher.update_str(oid);
        }
        HeadState::Detached { oid } => {
            hasher.update_u32(2);
            hasher.update_str(oid);
        }
    }

    let mut discovered: Vec<&ReferenceInfo> = Vec::with_capacity(
        snapshot.local_branches.len() + snapshot.remote_branches.len() + snapshot.tags.len(),
    );
    discovered.extend(snapshot.local_branches.iter());
    discovered.extend(snapshot.remote_branches.iter());
    discovered.extend(snapshot.tags.iter());

    discovered.sort_by(|a, b| {
        a.full_name
            .cmp(&b.full_name)
            .then_with(|| ref_kind_rank(a.kind).cmp(&ref_kind_rank(b.kind)))
            .then_with(|| a.target_oid.cmp(&b.target_oid))
            .then_with(|| a.is_annotated_tag.cmp(&b.is_annotated_tag))
            .then_with(|| a.is_head.cmp(&b.is_head))
    });

    hasher.update_usize(discovered.len());
    for info in discovered {
        hasher.update_str(&info.full_name);
        hasher.update_u32(u32::from(ref_kind_rank(info.kind)));
        hasher.update_str(&info.target_oid);
        hasher.update_bool(info.is_annotated_tag);
        hasher.update_bool(info.is_head);
    }

    // 4. Raw direct ref target OIDs & symbolic targets via `repo.references()`
    // so annotated tag object updates (even targeting the same commit) invalidate cache.
    struct RawRefEntry {
        name_bytes: Vec<u8>,
        kind_code: u8,
        direct_oid: String,
        symbolic_target: Vec<u8>,
    }

    let mut raw_refs = Vec::new();
    let refs_iter = repo.references().map_err(CoreError::from_git_operation)?;
    for ref_res in refs_iter {
        let reference = ref_res.map_err(CoreError::from_git_operation)?;
        let kind_code = match reference.kind() {
            Some(ReferenceType::Direct) => 1,
            Some(ReferenceType::Symbolic) => 2,
            None => 0,
        };
        let direct_oid = reference
            .target()
            .map(|oid| oid.to_string())
            .unwrap_or_default();
        let symbolic_target = reference
            .symbolic_target_bytes()
            .map(|b| b.to_vec())
            .unwrap_or_default();
        raw_refs.push(RawRefEntry {
            name_bytes: reference.name_bytes().to_vec(),
            kind_code,
            direct_oid,
            symbolic_target,
        });
    }

    raw_refs.sort_by(|a, b| {
        a.name_bytes
            .cmp(&b.name_bytes)
            .then_with(|| a.kind_code.cmp(&b.kind_code))
            .then_with(|| a.direct_oid.cmp(&b.direct_oid))
            .then_with(|| a.symbolic_target.cmp(&b.symbolic_target))
    });

    hasher.update_usize(raw_refs.len());
    for entry in raw_refs {
        hasher.update_len_prefixed(&entry.name_bytes);
        hasher.update(&[entry.kind_code]);
        hasher.update_str(&entry.direct_oid);
        hasher.update_len_prefixed(&entry.symbolic_target);
    }

    Ok(hasher.finalize_hex())
}

fn hash_shallow_file(hasher: &mut Sha256, path: &Path) {
    match std::fs::read(path) {
        Ok(bytes) => {
            hasher.update(&[1]);
            hasher.update_len_prefixed(&bytes);
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            hasher.update(&[0]);
        }
        Err(_) => {
            hasher.update(&[2]);
        }
    }
}

fn ref_kind_rank(kind: ReferenceKind) -> u8 {
    match kind {
        ReferenceKind::LocalBranch => 1,
        ReferenceKind::RemoteBranch => 2,
        ReferenceKind::Tag => 3,
    }
}

pub(super) fn compute_repo_key(repo_path: &Path) -> String {
    let canonical_str = canonical_repo_path_string(repo_path);
    let mut hasher = Sha256::new();
    hasher.update_str("repolens:repo-key:v1");
    hasher.update_str(&canonical_str);
    hasher.finalize_hex()
}

pub(super) fn compute_history_options_hash(options: &HistoryOptions) -> String {
    let limit = options.limit.unwrap_or(DEFAULT_HISTORY_LIMIT);
    let ref_filter = options
        .reference_filter
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let cursor = options
        .cursor
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let offset = if cursor.is_some() {
        0
    } else {
        options.offset.unwrap_or(0)
    };

    let mut hasher = Sha256::new();
    hasher.update_u32(CACHE_SCHEMA_VERSION);
    hasher.update_str("history");
    hasher.update_usize(limit);
    hasher.update_usize(offset);
    hasher.update_bool(options.include_remote_branches);
    hasher.update_bool(options.include_tags);
    hasher.update_bool(ref_filter.is_some());
    if let Some(rf) = ref_filter {
        hasher.update_str(rf);
    }
    if let Some(c) = cursor {
        hasher.update_str("cursor");
        hasher.update_str(c);
    }
    // `bypass_cache` is deliberately excluded so bypass refreshes the normal cache key.
    hasher.finalize_hex()
}

pub(super) fn compute_analytics_options_hash(options: &AnalyticsOptions) -> String {
    let limit = options.limit.unwrap_or(DEFAULT_ANALYTICS_LIMIT);
    let ref_filter = options
        .reference_filter
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let max_diff_commits = options
        .max_diff_commits
        .unwrap_or(DEFAULT_ANALYTICS_MAX_DIFF_COMMITS)
        .min(MAX_ANALYTICS_DIFF_COMMITS);

    let mut hasher = Sha256::new();
    hasher.update_u32(CACHE_SCHEMA_VERSION);
    hasher.update_str("analytics");
    hasher.update_usize(limit);
    hasher.update_bool(options.include_remote_branches);
    hasher.update_bool(options.include_tags);
    hasher.update_bool(ref_filter.is_some());
    if let Some(rf) = ref_filter {
        hasher.update_str(rf);
    }
    hasher.update_bool(options.include_line_stats);
    hasher.update_usize(max_diff_commits);
    // `bypass_cache` is deliberately excluded so bypass refreshes the normal cache key.
    hasher.finalize_hex()
}

pub(super) fn compute_cache_key(
    kind: CacheKind,
    repo_key: &str,
    fingerprint: &str,
    options_hash: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update_u32(CACHE_SCHEMA_VERSION);
    hasher.update_str(kind.as_str());
    hasher.update_str(repo_key);
    hasher.update_str(fingerprint);
    hasher.update_str(options_hash);
    hasher.finalize_hex()
}

fn canonical_repo_path_string(repo_path: &Path) -> String {
    if repo_path.as_os_str().is_empty() {
        return String::new();
    }
    if let Ok(canonical) = canonicalize_clean_path(repo_path) {
        return canonical.to_string_lossy().into_owned();
    }
    normalize_fallback_path(repo_path)
}

fn normalize_fallback_path(path: &Path) -> String {
    #[cfg(windows)]
    let cleaned_path = {
        let raw = path.to_string_lossy();
        if let Some(unc_tail) = raw.strip_prefix(r"\\?\UNC\") {
            PathBuf::from(format!(r"\\{unc_tail}"))
        } else if let Some(drive_tail) = raw.strip_prefix(r"\\?\") {
            PathBuf::from(drive_tail)
        } else {
            path.to_path_buf()
        }
    };
    #[cfg(not(windows))]
    let cleaned_path = path.to_path_buf();

    let mut normalized = PathBuf::new();
    for comp in cleaned_path.components() {
        match comp {
            Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized.to_string_lossy().into_owned()
}

fn db_parent_blocked_by_file(db_path: &Path) -> bool {
    let mut ancestor = db_path.parent();
    while let Some(dir) = ancestor {
        if dir.as_os_str().is_empty() {
            break;
        }
        if let Ok(meta) = std::fs::metadata(dir) {
            return !meta.is_dir();
        }
        ancestor = dir.parent();
    }
    false
}

fn append_os_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = OsString::from(path.as_os_str());
    os.push(suffix);
    PathBuf::from(os)
}

fn unix_timestamp_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn lock_mutex<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn classify_io_error(action: &str, err: &std::io::Error) -> String {
    match err.kind() {
        std::io::ErrorKind::PermissionDenied => {
            format!("Permission denied while attempting to {action}.")
        }
        std::io::ErrorKind::ReadOnlyFilesystem => {
            format!("Cache filesystem is read-only while attempting to {action}.")
        }
        std::io::ErrorKind::NotFound => {
            format!("Required parent directory was unavailable while attempting to {action}.")
        }
        std::io::ErrorKind::AlreadyExists => {
            format!("Path conflict prevented cache storage from attempting to {action}.")
        }
        _ => format!(
            "Filesystem error ({:?}) while attempting to {action}.",
            err.kind()
        ),
    }
}

fn classify_rusqlite_error(db_path: &Path, err: &rusqlite::Error) -> CacheError {
    match err {
        rusqlite::Error::SqliteFailure(ffi_err, _) => match ffi_err.code {
            ffi::ErrorCode::NotADatabase | ffi::ErrorCode::DatabaseCorrupt => CacheError::Corrupt(
                "SQLite cache database is corrupt or invalid; falling back to live repository reads."
                    .to_string(),
            ),
            ffi::ErrorCode::DatabaseBusy | ffi::ErrorCode::DatabaseLocked => CacheError::Other(
                "SQLite cache database is locked or busy; falling back to live repository reads."
                    .to_string(),
            ),
            ffi::ErrorCode::ReadOnly | ffi::ErrorCode::PermissionDenied => {
                CacheError::Other(
                    "SQLite cache storage is read-only or permission was denied; falling back to live repository reads."
                        .to_string(),
                )
            }
            ffi::ErrorCode::CannotOpen => CacheError::Other(
                "Unable to open SQLite cache database; falling back to live repository reads."
                    .to_string(),
            ),
            ffi::ErrorCode::DiskFull | ffi::ErrorCode::SystemIoFailure => CacheError::Other(
                "SQLite cache I/O or disk-space error occurred; falling back to live repository reads."
                    .to_string(),
            ),
            _ => {
                let fallback = format!(
                    "SQLite cache operation failed (code {}); falling back to live repository reads.",
                    ffi_err.extended_code
                );
                CacheError::Other(sanitize_error_message(db_path, &fallback))
            }
        },
        rusqlite::Error::InvalidColumnType(..) | rusqlite::Error::InvalidColumnName(_) => {
            CacheError::Corrupt(
                "SQLite cache schema mismatch detected; falling back to live repository reads."
                    .to_string(),
            )
        }
        _ => CacheError::Other(
            "SQLite cache operation failed; falling back to live repository reads.".to_string(),
        ),
    }
}

fn sanitize_error_message(db_path: &Path, raw: &str) -> String {
    let mut sanitized = raw.to_string();

    let db_str = db_path.to_string_lossy();
    if !db_str.is_empty() {
        sanitized = sanitized.replace(db_str.as_ref(), "<cache-db>");
    }

    if let Some(parent) = db_path.parent() {
        let parent_str = parent.to_string_lossy();
        if !parent_str.is_empty() {
            sanitized = sanitized.replace(parent_str.as_ref(), "<cache-dir>");
        }
    }

    for var in [
        "USERPROFILE",
        "HOME",
        "LOCALAPPDATA",
        "APPDATA",
        "XDG_CACHE_HOME",
        "TMP",
        "TEMP",
    ] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if trimmed.len() >= 3 {
                sanitized = sanitized.replace(trimmed, "<user-dir>");
            }
        }
    }

    redact_path_tokens(&sanitized)
}

fn redact_repo_path_from_summary(repo_path: &Path, canonical_path: &str, raw: &str) -> String {
    let mut out = raw.to_string();
    let repo_str = repo_path.to_string_lossy();
    let mut candidates: Vec<&str> = Vec::with_capacity(2);
    if !repo_str.is_empty() {
        candidates.push(repo_str.as_ref());
    }
    if !canonical_path.is_empty() && canonical_path != repo_str.as_ref() {
        candidates.push(canonical_path);
    }
    candidates.sort_by_key(|s| std::cmp::Reverse(s.len()));
    for candidate in candidates {
        let has_separator = candidate.contains('/') || candidate.contains('\\');
        if candidate.len() >= 3 || (has_separator && candidate.len() >= 2) {
            out = out.replace(candidate, "<repo-path>");
        }
    }
    out
}

fn redact_path_tokens(input: &str) -> String {
    let mut out = Vec::new();
    for token in input.split_whitespace() {
        let stripped = token.trim_matches(|c| {
            matches!(
                c,
                '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '<' | '>' | ',' | ';'
            )
        });
        let bytes = stripped.as_bytes();
        let lower = stripped.to_ascii_lowercase();
        let looks_like_windows_path = bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/');
        let looks_like_unc_path = stripped
            .strip_prefix(r"\\")
            .and_then(|rest| rest.split_once('\\'))
            .is_some_and(|(server, share)| !server.is_empty() && !share.is_empty());
        let looks_like_unix_home = lower.starts_with("/users/")
            || lower.starts_with("/home/")
            || lower.starts_with("/var/")
            || lower.starts_with("/tmp/");
        if looks_like_windows_path
            || looks_like_unc_path
            || looks_like_unix_home
            || stripped.contains(r"\\?\")
        {
            out.push("<path>");
        } else {
            out.push(token);
        }
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha256_hex(input: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(input);
        h.finalize_hex()
    }

    #[test]
    fn sha256_matches_nist_fips_180_4_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            sha256_hex(
                b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"
            ),
            "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1"
        );

        let million_a = vec![b'a'; 1_000_000];
        assert_eq!(
            sha256_hex(&million_a),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn options_hash_excludes_bypass_cache_and_normalizes_defaults() {
        let a = HistoryOptions::default();
        let b = HistoryOptions {
            limit: None,
            offset: Some(0),
            reference_filter: Some("   ".to_string()),
            bypass_cache: true,
            ..HistoryOptions::default()
        };
        assert_eq!(
            compute_history_options_hash(&a),
            compute_history_options_hash(&b)
        );

        let c = HistoryOptions {
            offset: Some(10),
            ..HistoryOptions::default()
        };
        assert_ne!(
            compute_history_options_hash(&a),
            compute_history_options_hash(&c)
        );

        let d_empty_cursor = HistoryOptions {
            cursor: Some("   ".to_string()),
            ..HistoryOptions::default()
        };
        assert_eq!(
            compute_history_options_hash(&a),
            compute_history_options_hash(&d_empty_cursor)
        );

        let e_with_cursor = HistoryOptions {
            cursor: Some("rlc1:abc".to_string()),
            ..HistoryOptions::default()
        };
        assert_ne!(
            compute_history_options_hash(&a),
            compute_history_options_hash(&e_with_cursor)
        );
        let f_cursor_with_offset = HistoryOptions {
            offset: Some(123),
            cursor: Some("  rlc1:abc  ".to_string()),
            ..HistoryOptions::default()
        };
        assert_eq!(
            compute_history_options_hash(&e_with_cursor),
            compute_history_options_hash(&f_cursor_with_offset)
        );

        let aa = AnalyticsOptions::default();
        let ab = AnalyticsOptions {
            limit: None,
            reference_filter: Some("  ".to_string()),
            max_diff_commits: Some(MAX_ANALYTICS_DIFF_COMMITS + 500),
            bypass_cache: true,
            ..AnalyticsOptions::default()
        };
        let ac = AnalyticsOptions {
            max_diff_commits: Some(MAX_ANALYTICS_DIFF_COMMITS),
            ..AnalyticsOptions::default()
        };
        assert_eq!(
            compute_analytics_options_hash(&aa),
            compute_analytics_options_hash(&aa)
        );
        assert_eq!(
            compute_analytics_options_hash(&ab),
            compute_analytics_options_hash(&ac)
        );
        assert_ne!(
            compute_analytics_options_hash(&aa),
            compute_analytics_options_hash(&ab)
        );
    }

    #[test]
    fn sanitize_error_message_redacts_paths() {
        let db = Path::new(r"C:\Users\Alice\AppData\Local\RepoLens\cache.sqlite");
        let raw = r"unable to open C:\Users\Alice\AppData\Local\RepoLens\cache.sqlite in /home/alice/.cache";
        let sanitized = sanitize_error_message(db, raw);
        assert!(!sanitized.contains("Alice"));
        assert!(!sanitized.contains("cache.sqlite"));
        assert!(!sanitized.contains("/home/alice"));

        let quoted_and_unc = concat!(
            r#"failed at "'C:\Secret\Repo'", ('D:/Other/Path'); [`E:\Build`], "#,
            r#"<\\?\F:\Ext\Repo> \\fileserver\shares\repo "\\nas01\team\repo" "#,
            r#""/users/alice/x" '/home/bob/y' (/var/log/z) [/tmp/work]"#
        );
        let redacted = redact_path_tokens(quoted_and_unc);
        for sensitive in [
            "Secret",
            "Other",
            "Build",
            "Ext",
            "fileserver",
            "nas01",
            "alice",
            "bob",
            "/var/",
            "/tmp/",
        ] {
            assert!(
                !redacted.contains(sensitive),
                "expected `{sensitive}` to be redacted in `{redacted}`"
            );
        }
        assert!(redacted.contains("<path>"));
    }

    #[test]
    fn mark_indexing_run_cancelled_updates_superseded_but_not_completed() {
        let temp_dir = tempfile::TempDir::new().expect("tempdir");
        let db_path = temp_dir.path().join("race.sqlite");
        let cache = SqliteCache::new(&db_path);
        let mut conn = cache.open_rw_and_ensure_schema().expect("open");

        let req_a = PutRequest {
            kind: CacheKind::History,
            repo_key: "rk",
            canonical_path: "/repo",
            repo_name: "repo",
            fingerprint: "fp1",
            options_hash: "opt1",
            cache_key: "ck1",
            commit_count_i64: 10,
            payload_json: "{}",
            payload_bytes_i64: 2,
            run_id: "run-a",
            now_secs: 100,
        };
        let req_b = PutRequest {
            run_id: "run-b",
            now_secs: 101,
            ..req_a
        };

        begin_indexing_run(&mut conn, &req_a).expect("begin a");
        begin_indexing_run(&mut conn, &req_b).expect("begin b");

        // Winning run B supersedes run A to 'failed' inside execute_put_transaction.
        cache
            .execute_put_transaction(&mut conn, &req_b, None)
            .expect("commit b");

        let status_a_before: String = conn
            .query_row(
                "SELECT status FROM indexing_runs WHERE run_id = 'run-a'",
                [],
                |row| row.get(0),
            )
            .expect("status a before");
        assert_eq!(status_a_before, RUN_STATUS_FAILED);

        // Superseded run A subsequently records cancellation cleanly.
        let updated_a = mark_indexing_run_cancelled(&conn, "run-a", 102, CANCELLED_RUN_SUMMARY)
            .expect("mark a");
        assert_eq!(updated_a, 1);
        let status_a_after: String = conn
            .query_row(
                "SELECT status FROM indexing_runs WHERE run_id = 'run-a'",
                [],
                |row| row.get(0),
            )
            .expect("status a after");
        assert_eq!(status_a_after, RUN_STATUS_CANCELLED);

        // Completed run B is never overwritten.
        let updated_b = mark_indexing_run_cancelled(&conn, "run-b", 103, CANCELLED_RUN_SUMMARY)
            .expect("mark b");
        assert_eq!(updated_b, 0);
        let status_b_after: String = conn
            .query_row(
                "SELECT status FROM indexing_runs WHERE run_id = 'run-b'",
                [],
                |row| row.get(0),
            )
            .expect("status b after");
        assert_eq!(status_b_after, RUN_STATUS_COMPLETED);
    }

    #[test]
    fn put_entry_with_cancel_corrupt_heal_propagates_cancel_and_written() {
        let temp_dir = tempfile::TempDir::new().expect("tempdir");
        let repo_path = temp_dir.path().join("repo");

        // 1. Corrupt `history_cache` rootpage so `open_rw_and_ensure_schema` passes but
        //    `attempt_put` hits `DatabaseCorrupt`, heals via quarantine, and returns `Written`.
        let db_ok = temp_dir.path().join("heal-ok.sqlite");
        let cache_ok = SqliteCache::new(&db_ok);
        assert_eq!(
            cache_ok.put_entry_with_cancel(
                CacheKind::History,
                &repo_path,
                "repo",
                "rk",
                "fp",
                "oh",
                "ck",
                1,
                "{}",
                None,
            ),
            PutEntryOutcome::Written
        );
        let (rootpage, page_size): (usize, usize) = {
            let conn = cache_ok.open_rw_and_ensure_schema().expect("open");
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
                .expect("checkpoint");
            let rootpage: i64 = conn
                .query_row(
                    "SELECT rootpage FROM sqlite_master WHERE type = 'table' AND name = 'history_cache'",
                    [],
                    |row| row.get(0),
                )
                .expect("rootpage");
            let page_size: i64 = conn
                .query_row("PRAGMA page_size", [], |row| row.get(0))
                .expect("page_size");
            (
                usize::try_from(rootpage).expect("rootpage usize"),
                usize::try_from(page_size).expect("page_size usize"),
            )
        };
        let mut bytes = std::fs::read(&db_ok).expect("read sqlite bytes");
        let corrupt_offset = (rootpage - 1) * page_size;
        bytes[corrupt_offset] = 0xff;
        std::fs::write(&db_ok, &bytes).expect("write corrupt rootpage");

        let out_ok = cache_ok.put_entry_with_cancel(
            CacheKind::History,
            &repo_path,
            "repo",
            "rk",
            "fp",
            "oh",
            "ck2",
            2,
            "{}",
            None,
        );
        assert_eq!(out_ok, PutEntryOutcome::Written);
        let quarantined = std::fs::read_dir(temp_dir.path())
            .expect("read dir")
            .filter_map(Result::ok)
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("heal-ok.sqlite.corrupt-")
            });
        assert!(quarantined, "expected mid-put corrupt DB to be quarantined");

        // 2. Direct `attempt_put` on healed DB with cancelled flag returns `Err(PutAbort::Cancelled)`
        //    and records `cancelled` run.
        let db_cancel = temp_dir.path().join("heal-cancel.sqlite");
        let cache_cancel = SqliteCache::new(&db_cancel);
        let mut healed = cache_cancel
            .open_rw_and_ensure_schema()
            .expect("init healed");
        let flag = CancellationFlag::new();
        flag.cancel();
        let req = PutRequest {
            kind: CacheKind::History,
            repo_key: "rk",
            canonical_path: "/repo",
            repo_name: "repo",
            fingerprint: "fp",
            options_hash: "oh",
            cache_key: "ck",
            commit_count_i64: 1,
            payload_json: "{}",
            payload_bytes_i64: 2,
            run_id: "run-heal-cancel",
            now_secs: 100,
        };
        assert!(matches!(
            cache_cancel.attempt_put(&mut healed, &req, Some(&flag)),
            Err(PutAbort::Cancelled)
        ));
        let status: String = healed
            .query_row(
                "SELECT status FROM indexing_runs WHERE run_id = 'run-heal-cancel'",
                [],
                |row| row.get(0),
            )
            .expect("status");
        assert_eq!(status, RUN_STATUS_CANCELLED);

        // 3. `SkippedBudget` & `open_rw_and_ensure_schema` error return `Cancelled` when cancelled.
        let db_budget = temp_dir.path().join("budget.sqlite");
        let cache_budget = SqliteCache::with_limits(&db_budget, 4, 4);
        let out_budget = cache_budget.put_entry_with_cancel(
            CacheKind::History,
            &repo_path,
            "repo",
            "rk",
            "fp",
            "oh",
            "ck",
            1,
            "{\"long\":\"payload\"}",
            Some(&flag),
        );
        assert_eq!(out_budget, PutEntryOutcome::Cancelled);

        let blocker = temp_dir.path().join("blocker.txt");
        std::fs::write(&blocker, b"blocker").expect("write blocker");
        let blocked_cache = SqliteCache::new(blocker.join("blocked.sqlite"));
        let out_blocked = blocked_cache.put_entry_with_cancel(
            CacheKind::History,
            &repo_path,
            "repo",
            "rk",
            "fp",
            "oh",
            "ck",
            1,
            "{}",
            Some(&flag),
        );
        assert_eq!(out_blocked, PutEntryOutcome::Cancelled);
    }

    #[test]
    fn skips_entries_exceeding_max_cache_entry_bytes() {
        let temp_dir = tempfile::TempDir::new().expect("tempdir");
        let db_path = temp_dir.path().join("oversized.sqlite");
        let cache = SqliteCache::new(&db_path);
        let oversized = "x".repeat(MAX_CACHE_ENTRY_BYTES + 1);
        let repo_path = temp_dir.path().join("repo");

        let ok = cache.put_entry(
            CacheKind::History,
            &repo_path,
            "repo",
            "repo_key",
            "fp",
            "opts",
            "cache_key",
            1,
            &oversized,
        );
        assert!(ok);
        assert!(!db_path.exists());
    }
}
