# RepoLens System Architecture

RepoLens is a local-first, read-only desktop Git repository explorer (`v0.2.0`) built with a pure Rust core engine (`repolens-core`), a Tauri v2 desktop runtime shell (`src-tauri`), and a React 19 + TypeScript frontend (`src/`).

## 1. Three-Layer Architectural Separation

RepoLens enforces strict unidirectional dependencies across three distinct layers:

```mermaid
flowchart TD
    UI["React 19 + TypeScript Frontend (src/)"]
    API["Typed IPC Client Boundary (src/services/tauriClient.ts)"]
    IPC["Tauri v2 IPC Commands (12 handlers in src-tauri/src/commands/)"]
    STATE["Session Registry & Cache Handle (AppState / RepositorySessionRegistry / SqliteCache)"]
    POOL["Blocking Worker Pool (tauri::async_runtime::spawn_blocking)"]
    CORE["Pure Git & Cache Engine (crates/repolens-core)"]
    GIT["Local Git Repository (.git ODB & Refs, read-only)"]
    CACHE["OS App Cache SQLite DB (app_cache_dir, outside target repos)"]

    UI --> API
    API -->|"invoke(command, camelCase args)"| IPC
    IPC -->|"Validate Uuid & resolve PathBuf"| STATE
    IPC -->|"Offload synchronous work"| POOL
    POOL --> CORE
    CORE -->|"Read-only libgit2 calls"| GIT
    CORE -->|"Parameterized rusqlite WAL read/write"| CACHE
```

### Layer 1: Pure Domain Engine (`crates/repolens-core`)

`crates/repolens-core` is an independent Rust library crate with **no Tauri, WebView, or UI dependencies**. Its production dependency footprint in `crates/repolens-core/Cargo.toml` consists solely of:

- `git2` (`0.22`, `default-features = false` — local repository access without bundled SSH/HTTP/HTTPS transport features)
- `rusqlite` (`0.44`, `default-features = false, features = ["bundled"]` — native bundled C SQLite without external OS runtime libraries or wasm FFI)
- `serde` (`1`, `features = ["derive"]`) and `serde_json` (`1`)
- `thiserror` (`2`)

Core modules:

| Module | Responsibility | Primary Entry Points |
| --- | --- | --- |
| `cache/mod.rs`, `cache/sqlite.rs` | Persistent cross-session SQLite cache (`PRAGMA user_version = 1`, WAL, `busy_timeout = 2000ms`), pure-Rust FIPS 180-4 SHA-256 fingerprint invalidation, bounded LRU eviction (`64 MiB` / `128` entries), path-sanitized diagnostics, and live `git2` fallback | `SqliteCache`, `compute_repository_fingerprint`, `read_commit_history_cached`, `summarize_repository_cached`, `build_commit_graph_cached`, `compute_contributor_analytics_cached` |
| `repository/loader.rs` | Directory validation, repository discovery, Windows verbatim prefix cleaning, and `HEAD` state resolution | `open_repository_at`, `canonicalize_clean_path`, `resolve_head` |
| `git/references.rs` | Local branches, remote-tracking branches (excluding symbolic pointers), lightweight/annotated tags, and commit decoration maps | `discover_references` |
| `git/history.rs` | Bounded/paginated topological/time commit traversal (`git2::Revwalk`, `offset` + `limit`), `hasMore`/`nextOffset` computation, missing parent boundary tracking, and repository summaries | `read_commit_history`, `summarize_repository` |
| `git/graph.rs` | Deterministic DAG topological normalization and lane/edge layout calculation across initial or extended commit windows | `build_commit_graph`, `build_commit_graph_from_history` |
| `git/diff.rs` | Commit resolution (full OID or 4+ hex prefix), parent baseline selection, rename detection, and bounded unified diff generation | `inspect_commit_detail`, `compute_commit_diff` |
| `git/comparison.rs` | Two-reference comparison: merge-base discovery, exclusive ahead/behind revwalks, and bounded tree diff statistics | `compare_references` |
| `git/analytics.rs` | Contributor identity normalization, UTC daily/monthly activity aggregation, `TemporalCadence` 7×24 UTC heatmap & peaks, and bounded line-stat diffs + `RepositoryHotspots` (top 15 files, top 12 extensions) | `compute_contributor_analytics` |
| `models/*.rs` | Owned, serializable DTOs (`#[serde(rename_all = "camelCase")]`) and safeguard constants | `RepositorySummary`, `CommitHistory`, `CommitGraph`, `CommitDetail`, `CommitDiff`, `ReferenceComparison`, `ContributorAnalytics`, `TemporalCadence`, `RepositoryHotspots`, `RepositoryCacheStatus`, `CacheClearResult` |
| `errors.rs` | Structured `CoreError` enum and stable machine-readable `ErrorCode` variants | `CoreError`, `ErrorCode` |

### Layer 2: Tauri Desktop Shell (`src-tauri`)

The desktop binary (`src-tauri/src/main.rs`) delegates to `repolens_lib::run()` (`src-tauri/src/lib.rs`), which composes `configure_builder(...)`:

- **Plugin registration**: Attaches `tauri_plugin_dialog::init()` for native directory picking (`dialog:allow-open`).
- **Managed state (`src-tauri/src/state/sessions.rs` & cache handle)**: Holds `AppState` containing the thread-safe `RepositorySessionRegistry` (`RwLock<HashMap<Uuid, RepositorySessionEntry>>`) and configures `SqliteCache` strictly inside the OS local application cache directory resolved via `app.path().app_cache_dir()` (never inside opened Git repositories).
- **IPC Command Handlers (`src-tauri/src/commands/`)**: Exposes 12 `#[tauri::command]` async handlers (the 10 core repository/inspection commands plus `get_cache_status` and `clear_repository_cache`). Every command validates inputs (`parse_session_uuid` when session-scoped), resolves `session_id` to a `PathBuf`, and offloads synchronous `git2`/SQLite execution onto Tauri's blocking thread pool via `tauri::async_runtime::spawn_blocking`.
- **Structured Error Boundary (`src-tauri/src/error.rs`)**: Converts `CoreError` into `AppError { code: ErrorCode, message: String }` so the frontend always receives deterministic JSON error objects rather than raw strings or panics.

### Layer 3: React 19 + TypeScript Frontend (`src/`)

The frontend (`react` `19.3.1`, `typescript` `6.0.3`, `vite` `8.4.6`) isolates all Tauri runtime coupling behind `RepoLensApi`:

- **IPC Boundary (`src/services/tauriClient.ts`)**: Exposes `tauriRepoLensApi` implementing `RepoLensApi` across all 12 IPC commands. Every method invokes `assertTauriRuntime()` (`isTauri()`), preventing silent failures when opened in a standalone browser.
- **Type Contract (`src/types/repository.ts`)**: Mirrors every `repolens-core` and `src-tauri` DTO in camelCase TypeScript interfaces (including pagination, `TemporalCadence`, `RepositoryHotspots`, `RepositoryCacheStatus`, `CacheClearResult`, and `CacheEntrySource`), plus `isAppError` and `normalizeAppError`.
- **Workspace State & Multi-Tab Orchestration (`src/app/App.tsx`)**: Manages multiple open repository sessions (`SessionTab[]`) via `workspaceReducer`, coordinates incremental `Load More` history pagination with continuous graph recomputation, manages per-tab `cacheStatus` / `bypassCache` force-refresh / cache-clear workflows, lazily loads commit inspections (`CommitDetail` + `CommitDiff`) and analytics (`ContributorAnalytics`), and persists up to 8 recent repositories (`MAX_RECENT`) in `localStorage` (`src/features/repository/recentRepositories.ts`).
- **Feature Modules**:
  - `src/features/repository/`: `WelcomeView`, `WorkspaceHeader` (with cache indicator & refresh/clear controls), `ReferencesSidebar`, `CommitWorkspaceView` (with truthful partial/loaded counts and Load More pagination footer), `CommitHistoryList`, `CommitDetailPanel`
  - `src/features/graph/`: `layout.ts` (coordinate projection, Bezier/elbow path builder, viewport math) and `CommitGraphCanvas.tsx` (virtualized interactive SVG canvas)
  - `src/features/inspection/`: `DiffViewer.tsx` (collapsible file diff cards, hunk tables, truncation banners)
  - `src/features/overview/`: `RepositoryOverviewView.tsx` (insights snapshot & local SQLite cache card)
  - `src/features/compare/`: `BranchComparisonView.tsx`
  - `src/features/analytics/`: `ContributorAnalyticsView.tsx` (contributor leaderboard, timelines, 7×24 UTC `TemporalCadence` heatmap, and bounded `RepositoryHotspots` file/extension panels)

---

## 2. Data & Control Flow

### 2.1 End-to-End Repository Lifecycle

```mermaid
sequenceDiagram
    participant User as User
    participant App as App.tsx - workspaceReducer
    participant Client as tauriRepoLensApi
    participant IPC as Tauri IPC Commands
    participant Reg as RepositorySessionRegistry
    participant Pool as spawn_blocking + repolens-core

    User->>App: Select local repository folder
    App->>Client: openRepository path
    Client->>IPC: invoke open_repository
    IPC->>Pool: open_repository_at & summarize_repository
    Pool-->>IPC: canonical_path & RepositorySummary
    IPC->>Reg: register canonical_path and name
    Reg-->>IPC: Uuid new or existing
    IPC-->>App: OpenedSessionDto sessionId and summary

    par Initial History & Graph Load
        App->>Client: getCommitHistory
        Client->>IPC: invoke get_commit_history
        IPC->>Reg: resolve_path uuid
        IPC->>Pool: read_commit_history
        Pool-->>App: CommitHistory
    and
        App->>Client: getCommitGraph
        Client->>IPC: invoke get_commit_graph
        IPC->>Reg: resolve_path uuid
        IPC->>Pool: build_commit_graph
        Pool-->>App: CommitGraph
    end

    Note over App: History view selects first commit OID
    App->>Client: getCommitDetail & getCommitDiff
    Client->>IPC: invoke get_commit_detail and get_commit_diff
    IPC->>Pool: inspect_commit_detail and compute_commit_diff
    Pool-->>App: CommitDetail & CommitDiff cached per tab

    User->>App: Close repository tab
    App->>Client: closeRepository sessionId
    Client->>IPC: invoke close_repository
    IPC->>Reg: remove uuid
```

### 2.2 Re-Opening `git2::Repository` Per Blocking Task

`RepositorySessionEntry` stores `{ id: Uuid, canonical_path: PathBuf, name: String }` rather than a live `git2::Repository` handle. Every command resolves the `canonical_path` under a short-lived `RwLock` read lock, drops the guard immediately, and calls `open_repository_at(&canonical_path)` inside `tauri::async_runtime::spawn_blocking`:

1. **Thread safety without global contention**: `git2::Repository` is `!Sync`, so storing it in shared state would serialize all concurrent IPC requests behind a single `Mutex`. Re-opening per task allows independent commands (such as parallel `get_commit_history` and `get_commit_graph`, or concurrent `get_commit_detail` and `get_commit_diff`) to execute concurrently on the blocking thread pool.
2. **Fresh repository state**: External Git operations performed outside RepoLens (new commits, branch switches, fetches, rebases) are immediately visible on refresh or subsequent inspection without stale libgit2 reference or pack caches.
3. **Async executor protection**: Synchronous libgit2 disk and ODB traversal never blocks Tauri's Tokio async runtime threads or the WebView UI thread.

### 2.3 Frontend State Synchronization & Race Guards

Because users can rapidly switch repositories, adjust `historyLimit`, toggle filters, or click commits before earlier IPC calls resolve, `App.tsx` applies monotonic sequence counters and in-flight deduplication:

- **Sequence counters**: `openSeqRef`, `reloadSeqMapRef`, `inspectSeqMapRef`, `analyticsSeqMapRef`, and `compareSeqMapRef` track the latest request per operation or per `sessionId`. Out-of-date responses are discarded before dispatching to `workspaceReducer`.
- **Stale open cleanup**: If a newer `openPath` call supersedes an earlier one while `open_repository` is still resolving, the superseded handler calls `api.closeRepository(openedSessionId)` if that session was not already open in the workspace.
- **Per-tab lazy caching & invalidation**:
  - `commitDetailCache` and `commitDiffCache` cache inspection results keyed by commit OID within each `SessionTab`.
  - `analytics` is fetched lazily only when entering `'overview'` or `'analytics'` and marked `analyticsStale: true` on full refresh or history-limit change (`invalidateCaches: refreshSummary || limitChanged`).
  - `comparison` is computed explicitly on user action via `compare_references` and cleared when caches invalidate.

### 2.4 Persistent SQLite Caching (`crates/repolens-core/src/cache/`)

`SqliteCache` (`crates/repolens-core/src/cache/sqlite.rs` + `mod.rs`; see [ADR-0004](adr/0004-sqlite-local-cache.md)) persists serialized `CommitHistory` and `ContributorAnalytics` payloads across desktop sessions while preserving strict repository isolation and live fallback:

- **OS Cache Directory Isolation & Unencrypted Storage Boundary**: The desktop runtime resolves the cache directory through `app.path().app_cache_dir()` (`repolens-cache.sqlite3`), completely separate from any opened Git repository (**zero files are ever written inside `.git`** or target repositories). Cached commit metadata and analytics payloads are stored **unencrypted** on disk under OS user directory permissions, and raw repository source trees or file blobs are never cached. Tests inject isolated `TempDir` paths via `SqliteCache::new` / `SqliteCache::with_limits`.
- **Schema & Connection Reliability**: Uses `PRAGMA user_version = 1` (`CACHE_SCHEMA_VERSION = 1`) across five tables (`schema_migrations`, `cache_repositories`, `history_cache`, `analytics_cache`, and `indexing_runs`) with foreign key cascades, `PRAGMA table_info` column validation (`has_valid_cache_schema`), best-effort `WAL` journaling (`synchronous = NORMAL`, `temp_store = MEMORY`, `foreign_keys = ON`), and `busy_timeout = 2000ms`. Any schema mismatch, column drift, or missing table drops and recreates schema v1 inside an `IMMEDIATE` transaction.
- **Deterministic SHA-256 Fingerprint Invalidation & TOCTOU Check**: A pure-Rust FIPS 180-4 `Sha256` hasher computes:
  - `repo_key`: SHA-256 of canonical repository path (isolating moved and copied repositories).
  - `fingerprint` (`compute_repository_fingerprint`): hashes raw `HEAD` reference state, `repo.is_shallow()`, `.git/shallow` / `commondir/shallow` bytes, sorted `discover_references` snapshot, and sorted raw `repo.references()` entries (detecting new commits, branch/tag movements, `HEAD` switches, shallow boundary changes, and annotated tag retargeting).
  - `options_hash`: hashes schema version and normalized query options while deliberately excluding `bypass_cache` so a forced refresh overwrites the standard cache entry key.
  - Post-traversal verification (`finish_cached_write`) re-computes `compute_repository_fingerprint(&opened.repo)` after live `git2` traversal and skips persisting to SQLite if the repository changed mid-traversal.
- **Bounded LRU Storage & Graceful Fallback**: Rejects single payloads exceeding `MAX_CACHE_ENTRY_BYTES` (`16 MiB`) and enforces `DEFAULT_MAX_CACHE_ENTRIES` (`128`) and `DEFAULT_MAX_CACHE_BYTES` (`64 MiB`) via cross-table LRU eviction (`last_accessed_at ASC`). Corrupt databases are quarantined (`<db>.corrupt-<timestamp>`) and recreated; any SQLite open, read, read-only, deserialize, or write error logs to `stderr`, records a path-redacted `lastError`, and falls back seamlessly to live `git2` reads.

### 2.5 Paginated History Loading & Continuous Graph Reconstruction

`read_commit_history` (`crates/repolens-core/src/git/history.rs`) supports `HistoryOptions.offset` alongside `limit` (clamped so `offset + commits.len() <= MAX_HISTORY_LIMIT = 50,000`), returning `offset`, `hasMore`, `nextOffset`, and per-slice `missingParentIds`. When loading additional pages in the History workspace:

- The frontend requests the next `CommitHistory` slice (`offset: loadedCommits.length`) and simultaneously requests a continuous `CommitGraph` (`offset: 0, limit: loadedCommits.length + pageSize`) via `get_commit_graph`.
- Merged commits are deduplicated by `oid` in traversal order, `missingParentIds` is recomputed over the combined commit OID set, and `build_commit_graph_from_history` preserves deterministic lane continuity while reconnecting boundary edges as deeper history pages arrive.
- `summarize_repository` always evaluates from `offset: None` so repository summaries remain anchored to the tip window regardless of UI pagination depth.

### 2.6 Extended Offline Repository Insights (`TemporalCadence` & `RepositoryHotspots`)

`compute_contributor_analytics` (`crates/repolens-core/src/git/analytics.rs`) produces two additional offline insight structures alongside contributor leaderboards and daily/monthly series:

- **`TemporalCadence`**: Buckets every analyzed commit's author timestamp in UTC into 7 weekdays (`Mon`..`Sun`, handling epoch and pre-1970 negative timestamps via Euclidean division), 24 hours (`0..=23`), and a `7x24` `weekdayHourMatrix`, reporting earliest-tie-broken `peakWeekday` and `peakHourUtc`.
- **`RepositoryHotspots`**: Reuses the single bounded analytics tree-diff loop (`idx < max_diff_commits`, `MAX_ANALYTICS_DELTAS_PER_COMMIT = 500`, `MAX_HOTSPOT_TRACKED_FILES = 20_000`) with zero duplicate diff passes, ranking up to `15` top modified files (`DEFAULT_FILE_HOTSPOTS_LIMIT`) and `12` top file extensions (`DEFAULT_EXTENSION_HOTSPOTS_LIMIT`, normalizing lowercase extensions and `(no ext)`), with explicit `available`, `commitsAnalyzed`, and `truncated` flags.

---

## 3. Security Boundaries & Safeguards

RepoLens operates under a **strict local-only, read-only threat model**:

1. **Zero Git Mutations, Zero Subprocesses & Zero Network Access**:
   - `crates/repolens-core` opens repositories only to read references, commits, trees, blobs, and diffs. It never writes objects, updates refs, modifies the index/working tree, or runs external `git` subprocesses (`Command::new("git")`) in production code.
   - `git2` and `rusqlite` are both configured with `default-features = false`, omitting network transport layers and wasm bindings.
   - `repolens-cache.sqlite3` lives strictly in OS user-scoped `app_cache_dir()`, **never** inside opened Git repositories (zero `.git` writes); cached commit metadata/analytics are **unencrypted** on disk under OS user directory permissions and never include raw source trees or file blobs (see [ADR-0004](adr/0004-sqlite-local-cache.md)).
2. **Minimal Tauri Capability Scoping (`src-tauri/capabilities/default.json`)**:
   - Permissions are restricted solely to window `"main"` with `["core:default", "dialog:allow-open"]`.
   - No `fs`, `shell`, `http`, or process-spawning capabilities are granted to the WebView.
3. **Content Security Policy (`src-tauri/tauri.conf.json`)**:
   - Enforces `"default-src 'self'; base-uri 'self'; object-src 'none'; style-src 'self' 'unsafe-inline'; img-src 'self' asset: http://asset.localhost data:; font-src 'self' data:"`, blocking remote scripts, frames, and network fetches from the WebView.
4. **Opaque Session UUID Indirection**:
   - Except for `open_repository` (and global `clear_repository_cache` with `clearAll: true`), IPC commands accept an opaque UUID v4 `sessionId`, validated via `Uuid::parse_str` and resolved through `RepositorySessionRegistry`. Closed or unknown UUIDs fail immediately with `ErrorCode::RepositoryNotFound`.
5. **Path Validation, Canonicalization & Diagnostic Redaction**:
   - `open_repository_at` checks `std::fs::metadata(path)` and requires `metadata.is_dir()` before invoking `git2::Repository::discover`.
   - `canonicalize_clean_path` resolves symlinks/relative segments via `std::fs::canonicalize` and strips Windows verbatim prefixes (`\\?\UNC\` -> `\\...`, `\\?\` -> drive path) so paths remain canonical and cross-platform clean.
   - `SqliteCache` sanitizes diagnostic messages (`lastError`) by redacting `db_path`, parent directory, environment directory variables (`USERPROFILE`, `HOME`, `LOCALAPPDATA`, `APPDATA`, `XDG_CACHE_HOME`, `TMP`, `TEMP`), and path-like tokens so cache status DTOs never expose raw OS home paths.
6. **Sanitized Errors & Bounded Resource Consumption**:
   - `CoreError::from_git_open` and `CoreError::from_git_operation` map raw `git2::Error` codes into safe `CoreError` / `AppError` payloads without leaking arbitrary internal stack traces.
   - Every traversal, unified diff, blob inspection, reference comparison, analytics/hotspot diff pass, and SQLite cache write is governed by explicit upper bounds (`MAX_HISTORY_LIMIT`, `MAX_DIFF_FILES`, `MAX_DIFF_LINES`, `MAX_DIFF_BYTES`, `MAX_INSPECTABLE_BLOB_BYTES`, `MAX_COMPARE_COMMIT_LIMIT`, `MAX_COMPARE_DIFF_FILES`, `MAX_ANALYTICS_DIFF_COMMITS`, `DEFAULT_FILE_HOTSPOTS_LIMIT`, `DEFAULT_EXTENSION_HOTSPOTS_LIMIT`, `MAX_CACHE_ENTRY_BYTES`, `DEFAULT_MAX_CACHE_BYTES`, `DEFAULT_MAX_CACHE_ENTRIES`) to prevent memory or disk exhaustion.
