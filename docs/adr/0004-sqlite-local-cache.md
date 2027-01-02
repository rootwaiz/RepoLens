# ADR-0004: Persistent Cross-Session SQLite Local Cache (`crates/repolens-core/src/cache/`)

## Status
Accepted (`v0.2.0`)

## Context
Reopening large Git repositories across desktop sessions—or recomputing commit history traversals, topological graph builds, and bounded contributor analytics (`TemporalCadence` and `RepositoryHotspots`) on unchanged repositories—repeats substantial `git2` ODB and tree-diff work. Any caching layer for RepoLens needed to:
- Preserve strict zero-`.git`-write and read-only repository guarantees (never creating files inside opened Git repositories or requiring write access to target repos).
- Keep all cache logic, schema management, and invalidation inside `crates/repolens-core`, decoupled from Tauri and React.
- Ship deterministically across Windows, macOS, and Linux without external OS SQLite shared-library dependencies or WebView storage bottlenecks.
- Detect repository mutations, shallow-boundary changes, and moved or copied repositories accurately, while failing gracefully back to live `git2` reads on any cache I/O, lock, permission, or corruption error.

## Decision
Implement a bounded, cross-session local cache (`SqliteCache`) inside `crates/repolens-core/src/cache/` wired to the desktop OS user cache directory in `src-tauri`:
1. **Bundled `rusqlite` Dependency (`crates/repolens-core/Cargo.toml`)**:
   - Link SQLite via `rusqlite = { version = "0.44", default-features = false, features = ["bundled"] }` paired with `serde_json` for serialized DTO payloads (`CommitHistory`, `ContributorAnalytics`).
   - Compiling native C SQLite directly eliminates external runtime library drift and avoids WebView/wasm SQLite bindings.
2. **OS User-Scoped Storage Isolation & Unencrypted Security Boundary**:
   - On desktop startup (`src-tauri/src/lib.rs`, `src-tauri/src/state/sessions.rs`), resolve the cache directory exclusively through `app.path().app_cache_dir()` and store the database at `repolens-cache.sqlite3`—completely isolated outside `.git` and opened repositories (`AppState::with_cache_dir` and `SqliteCache::new` accept explicit paths for isolated tests).
   - Cached commit history and contributor analytics payloads are stored **unencrypted** on disk and rely on OS user directory permissions as the local confidentiality boundary. Raw repository source trees and file blobs are **never** cached in SQLite.
   - All SQLite statements use parameterized SQL (`rusqlite::params!`), and diagnostic messages (`RepositoryCacheStatus.lastError`) redact `db_path`, parent directories, environment directory variables (`USERPROFILE`, `HOME`, `LOCALAPPDATA`, `APPDATA`, `XDG_CACHE_HOME`, `TMP`, `TEMP`), and path-like tokens.
3. **Schema v1, Migrations, Indexing Runs & Connection Reliability (`crates/repolens-core/src/cache/sqlite.rs`)**:
   - Enforce `PRAGMA user_version = 1` (`CACHE_SCHEMA_VERSION = 1`) and validate table presence and columns via `PRAGMA table_info(...)` (`has_valid_cache_schema`) across all five schema tables: `schema_migrations`, `cache_repositories`, `history_cache`, `analytics_cache`, and `indexing_runs`. Missing tables, column drift, or version mismatches trigger an atomic drop-and-recreate inside `TransactionBehavior::Immediate` (`ensure_schema`), recording version `1` in `schema_migrations`.
   - Track cache write lifecycle in `indexing_runs` (`in_progress` before/during cache persistence, atomically finalized to `completed` with `finished_at` and `commit_count` in the same `Immediate` transaction as the cache upsert, or best-effort `failed` on abort); reads consult only `history_cache` and `analytics_cache` so interrupted runs never produce false cache hits.
   - Configure read-write connections with `busy_timeout = 2000ms` (`SQLITE_BUSY_TIMEOUT_MS`), best-effort `PRAGMA journal_mode = WAL`, `PRAGMA synchronous = NORMAL`, `PRAGMA temp_store = MEMORY`, and `PRAGMA foreign_keys = ON`.
4. **Deterministic Pure-Rust SHA-256 Fingerprinting & Post-Traversal TOCTOU Check (`crates/repolens-core/src/cache/mod.rs`)**:
   - Implement a zero-dependency FIPS 180-4 `Sha256` hasher to derive `repo_key` (from the canonical repository path, isolating moved and copied repositories), `options_hash` (excluding `bypass_cache` so forced refreshes update the standard entry), `cache_key`, and `fingerprint` (`compute_repository_fingerprint` covering raw `HEAD` state, `repo.is_shallow()`, `.git/shallow` / `commondir/shallow` bytes, sorted `discover_references` snapshot, and sorted raw `repo.references()` entries).
   - Perform a post-traversal TOCTOU check (`finish_cached_write`): after computing live `CommitHistory` or `ContributorAnalytics`, recompute `compute_repository_fingerprint(&opened.repo)` before writing to SQLite; if the repository mutated mid-traversal or fingerprint verification fails, skip caching and return the live result.
5. **Bounded LRU Eviction, Controls & Graceful Fallback**:
   - Enforce `MAX_CACHE_ENTRY_BYTES` (`16 MiB`) per entry and cross-table LRU eviction (`last_accessed_at ASC, created_at ASC`) under `DEFAULT_MAX_CACHE_BYTES` (`64 MiB`) and `DEFAULT_MAX_CACHE_ENTRIES` (`128`), deleting stale fingerprints (`fingerprint != ?2`) on write and pruning orphaned `cache_repositories` rows.
   - Expose status and clearing controls via IPC (`get_cache_status`, `clear_repository_cache`) and UI refresh/clear actions (`bypassCache`), while automatically quarantining corrupt databases (`<db>.corrupt-<nanos>` + sidecars) and falling back seamlessly to live `git2` execution on I/O, lock, read-only (`conn.is_readonly(rusqlite::MAIN_DB)` / file permissions), or deserialization failures.

## Consequences
### Positive
- **Faster warm reopens**: Unchanged repositories serve persisted `CommitHistory`, `CommitGraph` (built from cached history), `RepositorySummary`, and `ContributorAnalytics` snapshots immediately across desktop restarts.
- **Zero repository contamination**: Opened repositories remain untouched on disk (`.git` is never written to, enabling read-only mounts and clean repository directories).
- **Predictable storage & clean failure modes**: Strict byte/entry caps prevent unbounded disk growth, and any SQLite failure degrades transparently to live `git2` reads with path-sanitized status reporting.
- **TOCTOU & clone-isolation safety**: Moved/copied repositories receive distinct `repo_key` digests, and concurrent mid-traversal repository mutations never persist stale payloads.

### Trade-offs
- **Unencrypted local disk storage**: Cached commit summaries, author names/emails, and analytics payloads sit unencrypted in the OS user's local cache directory, relying on OS account permissions rather than an application-managed cipher.
- **Coarse repository-wide fingerprint**: Any branch, tag, `HEAD`, or shallow-file change updates the repository fingerprint and invalidates all cached entries for that repository rather than invalidating individual commits incrementally.
- **Whole-payload JSON storage**: Storing serialized `CommitHistory` and `ContributorAnalytics` blobs (`payload_json`) keeps schema migrations simple and matches IPC DTOs, at the cost of JSON serialization/deserialization overhead and skipping payloads above `16 MiB`.

## Alternatives Considered
1. **Storing cache files inside `.git/`**: Rejected because writing inside opened Git repositories breaks RepoLens's zero-mutation contract, pollutes user repositories, and fails when inspecting read-only directories.
2. **In-memory cache only or unbounded JSON flat files**: Rejected because in-memory caches do not persist across desktop restarts, while raw JSON files lack transactional atomicity, `busy_timeout` lock coordination, and deterministic cross-repository LRU eviction.
3. **SQLCipher / encrypted local cache database**: Rejected for `v0.2.0` because managing encryption keys or triggering OS keychain prompts adds friction and complexity for metadata derived from already-local plaintext `.git` objects; omitting raw source blobs and scoping storage to `app_cache_dir()` keeps the local security model straightforward.
4. **System-linked SQLite or WebView IndexedDB**: Rejected because relying on OS-provided SQLite libraries introduces cross-platform version skew, while storing large history/analytics caches in WebView IndexedDB would move cache invalidation across the IPC boundary into the renderer.
