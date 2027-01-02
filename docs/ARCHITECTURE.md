# RepoLens System Architecture

RepoLens is a local-first, read-only desktop Git repository explorer (`v0.3.0`) built with a pure Rust core engine (`repolens-core`), a Tauri v2 desktop runtime shell (`src-tauri`), and a React 19 + TypeScript frontend (`src/`).

## 1. Three-Layer Architectural Separation

RepoLens enforces strict unidirectional dependencies across three distinct layers:

```mermaid
flowchart TD
    UI["React 19 + TypeScript Frontend (src/)"]
    API["Typed IPC Client Boundary (src/services/tauriClient.ts)"]
    IPC["Tauri v2 IPC Commands (13 handlers in src-tauri/src/commands/)"]
    EVENTS["Event Stream: repolens://operation-progress"]
    STATE["Session, Operation & Cache State (AppState / RepositorySessionRegistry / OperationRegistry / SqliteCache)"]
    POOL["Blocking Worker Pool (tauri::async_runtime::spawn_blocking)"]
    CORE["Pure Git & Cache Engine (crates/repolens-core)"]
    GIT["Local Git Repository (.git ODB & Refs, read-only)"]
    CACHE["OS App Cache SQLite DB (app_cache_dir, outside target repos)"]

    UI --> API
    API -->|"invoke(command, camelCase args)"| IPC
    IPC -->|"Validate Uuid, register OperationGuard & resolve PathBuf"| STATE
    IPC -->|"Offload non-blocking synchronous work"| POOL
    POOL --> CORE
    CORE -->|"Throttled OperationProgress & CancellationFlag checks"| POOL
    POOL -.->|"app.emit when operationId supplied"| EVENTS
    EVENTS -.->|"listen() routed by sessionId + operationId"| API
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
| `progress.rs` | Cooperative atomic cancellation flags, execution stages, measurable progress payloads, and internal throttled `OperationMonitor` (`DEFAULT_PROGRESS_INTERVAL = 64`) | `CancellationFlag`, `OperationStage`, `OperationProgress` |
| `cache/mod.rs`, `cache/sqlite.rs` | Persistent cross-session SQLite cache (`PRAGMA user_version = 1`, WAL, `busy_timeout = 2000ms`), pure-Rust FIPS 180-4 SHA-256 fingerprint invalidation, cursor-normalized `options_hash`, `'cancelled'` `indexing_runs` recording, bounded LRU eviction (`64 MiB` / `128` entries), path-sanitized diagnostics, and live `git2` fallback | `SqliteCache`, `compute_repository_fingerprint`, `read_commit_history_cached`, `read_commit_history_cached_with_control`, `summarize_repository_cached`, `summarize_repository_cached_with_control`, `build_commit_graph_cached`, `build_commit_graph_cached_with_control`, `compute_contributor_analytics_cached`, `compute_contributor_analytics_cached_with_control` |
| `repository/loader.rs` | Directory validation, repository discovery, Windows verbatim prefix cleaning, and `HEAD` state resolution | `open_repository_at`, `canonicalize_clean_path`, `resolve_head` |
| `git/references.rs` | Local branches, remote-tracking branches (excluding symbolic pointers), lightweight/annotated tags, and commit decoration maps | `discover_references` |
| `git/history.rs` | Bounded/paginated topological/time commit traversal (`git2::Revwalk`, `"rlc1:"` `HistoryCursor` + `offset`/`limit`), stale-cursor auto-invalidation, page merging, missing parent boundary tracking, and repository summaries | `read_commit_history`, `read_commit_history_with_control`, `merge_commit_history_pages`, `summarize_repository`, `summarize_repository_with_control` |
| `git/graph.rs` | Deterministic DAG topological normalization and Fenwick-tree lane/edge layout calculation across initial or extended commit windows, propagating `nextCursor` and `cursorStale` | `build_commit_graph`, `build_commit_graph_with_control`, `build_commit_graph_from_history`, `build_commit_graph_from_history_with_control` |
| `git/diff.rs` | Commit resolution (full OID or 4+ hex prefix), parent baseline selection, rename detection, and bounded unified diff generation | `inspect_commit_detail`, `compute_commit_diff` |
| `git/comparison.rs` | Two-reference comparison: merge-base discovery, exclusive ahead/behind revwalks, and bounded tree diff statistics | `compare_references` |
| `git/analytics.rs` | Contributor identity normalization, UTC daily/monthly activity aggregation, `TemporalCadence` 7×24 UTC heatmap & peaks, and bounded line-stat diffs + `RepositoryHotspots` (top 15 files, top 12 extensions) with cooperative cancellation and progress | `compute_contributor_analytics`, `compute_contributor_analytics_with_control` |
| `models/*.rs` | Owned, serializable DTOs (`#[serde(rename_all = "camelCase")]`) and safeguard constants (`HISTORY_CURSOR_VERSION = 1`, `MAX_CURSOR_FRONTIER_OIDS = 128`) | `RepositorySummary`, `HistoryCursor`, `CommitHistory`, `CommitGraph`, `CommitDetail`, `CommitDiff`, `ReferenceComparison`, `ContributorAnalytics`, `TemporalCadence`, `RepositoryHotspots`, `RepositoryCacheStatus`, `CacheClearResult` |
| `errors.rs` | Structured `CoreError` enum and stable 11-variant machine-readable `ErrorCode` catalog (including `OperationCancelled`) | `CoreError`, `ErrorCode` |

### Layer 2: Tauri Desktop Shell (`src-tauri`)

The desktop binary (`src-tauri/src/main.rs`) delegates to `repolens_lib::run()` (`src-tauri/src/lib.rs`), which composes `configure_builder(...)`:

- **Plugin registration**: Attaches `tauri_plugin_dialog::init()` for native directory picking (`dialog:allow-open`).
- **Managed state (`src-tauri/src/state/sessions.rs`, `src-tauri/src/state/operations.rs`)**: Holds `AppState` containing:
  - `RepositorySessionRegistry` (`RwLock<HashMap<Uuid, RepositorySessionEntry>>`) mapping opaque session UUIDs to canonical paths.
  - `OperationRegistry` (`RwLock<HashMap<(Option<Uuid>, String), ActiveOperationEntry>>`) and RAII `OperationGuard` tracking active operations with session-isolated composite keys and per-instance `u64` refcounting (`instances: Vec<u64>`) so concurrent sub-operations sharing one logical `operationId` within a session share a `CancellationFlag` without cross-session collisions, and only drop the entry when the final guard exits.
  - `SqliteCache` handle configured strictly inside the OS local application cache directory resolved via `app.path().app_cache_dir()` (never inside opened Git repositories).
- **IPC Command Handlers (`src-tauri/src/commands/`)**: Exposes **13 `#[tauri::command]` async handlers** (the 12 `v0.2.0` commands plus `cancel_repository_operation`). Long-running commands (`get_repository_summary`, `get_commit_history`, `get_commit_graph`, `get_contributor_analytics`) accept optional `operationId?: string | null` and execute through shared `run_controlled_repository_task` (`commands/mod.rs`), which registers an `OperationGuard`, generates an internal `Uuid::new_v4()` if `operationId` is omitted (so `close_repository` still cancels it), emits `OperationProgressEvent` payloads onto the `"repolens://operation-progress"` event channel when `operationId` is supplied, and runs synchronous `git2`/SQLite work inside `tauri::async_runtime::spawn_blocking` without holding locks across `.await`.
- **Structured Error Boundary (`src-tauri/src/error.rs`)**: Converts `CoreError` into `AppError { code: ErrorCode, message: String }` (including `ErrorCode::OperationCancelled`) so the frontend always receives deterministic JSON error objects rather than raw strings or panics.

### Layer 3: React 19 + TypeScript Frontend (`src/`)

The frontend (`react` `19.3.1`, `typescript` `6.0.3`, `vite` `8.4.6`) isolates all Tauri runtime coupling behind `RepoLensApi`:

- **IPC Boundary (`src/services/tauriClient.ts`)**: Exposes `tauriRepoLensApi` implementing `RepoLensApi` across all **13 IPC commands** plus `onOperationProgress` subscribing to `"repolens://operation-progress"`. Every method invokes `assertTauriRuntime()` (`isTauri()`), preventing silent failures when opened in a standalone browser.
- **Type Contract (`src/types/repository.ts`)**: Mirrors every `repolens-core` and `src-tauri` DTO in camelCase TypeScript interfaces (including `OperationStage`, `OperationProgressEvent`, `ActiveOperationState`, `CancelOperationResult`, `HistoryOptions.cursor`, `CommitHistory.nextCursor` / `cursorStale`, `CommitGraph.nextCursor` / `cursorStale`, `OperationCancelled`, `TemporalCadence`, `RepositoryHotspots`, `RepositoryCacheStatus`, and `CacheClearResult`), plus `isAppError` and `normalizeAppError`.
- **Workspace State & Multi-Tab Orchestration (`src/app/App.tsx`)**: Manages multiple open repository sessions (`SessionTab[]`) via `workspaceReducer`, routes `"repolens://operation-progress"` events strictly per `(sessionId, operationId)` across `activeOperations` (`refresh`, `loadMore`, `analytics`), coordinates cursor-backed `Load More` pagination with automatic stale-cursor page-1 reload (`cursorStale: true`) and continuous graph recomputation, handles `ErrorCode::OperationCancelled` non-destructively (preserving loaded commits and showing dismissible `role="status"` notices or Retry panels), cancels in-flight session tasks on `handleCloseSession`, manages per-tab `cacheStatus` / `bypassCache` force-refresh / cache-clear workflows, lazily loads commit inspections and analytics, and persists up to 8 recent repositories (`MAX_RECENT`) in `localStorage` (`src/features/repository/recentRepositories.ts`).
- **Feature Modules**:
  - `src/features/repository/`: `WelcomeView`, `WorkspaceHeader` (with inline `OperationProgressReadout`, Cancel control, cache indicator & refresh/clear controls), `ReferencesSidebar`, `CommitWorkspaceView` (with truthful partial/loaded counts, pagination footer progress/Cancel, and `Load More Commits`), `CommitHistoryList`, `CommitDetailPanel`
  - `src/features/graph/`: `layout.ts` (`EDGE_BUCKET_SIZE = 32` interval-indexed edge buckets, `computeVisibleRowRange` / `sliceVisibleGraphRows`, single-pass node projection, `Uint8Array(128)` ASCII width lookup table, viewport math) and `CommitGraphCanvas.tsx` (memoized `GraphLaneGuides` / `GraphEdgeLayer` / `GraphEdgeItem` / `GraphNodeRow`, `requestAnimationFrame` drag throttling, `O(1)` `nodeByOid` keyboard navigation)
  - `src/features/inspection/`: `DiffViewer.tsx` (collapsible file diff cards, hunk tables, truncation banners)
  - `src/features/overview/`: `RepositoryOverviewView.tsx` (insights snapshot, local SQLite cache card, and `OperationProgressReadout` / Cancel / cancelled Retry controls)
  - `src/features/compare/`: `BranchComparisonView.tsx`
  - `src/features/analytics/`: `ContributorAnalyticsView.tsx` (contributor leaderboard, timelines, 7×24 UTC `TemporalCadence` heatmap, bounded `RepositoryHotspots` file/extension panels, and measurable progress/Cancel/Retry states)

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

### 2.2 Non-Blocking Multi-Session Concurrency & Per-Task `git2::Repository` Re-Opening

`RepositorySessionEntry` stores `{ id: Uuid, canonical_path: PathBuf, name: String }` rather than a live `git2::Repository` handle, and `AppState` manages `sessions`, `operations`, and `cache` behind short-lived `RwLock` locks:

1. **Thread safety without global contention**: `git2::Repository` is `!Sync`, so storing it in shared state would serialize all concurrent IPC requests behind a single `Mutex`. Every command clones the session's `PathBuf` and `Option<SqliteCache>` handle, drops all `RwLock` guards immediately (never holding locks across `.await` or blocking work), and executes `open_repository_at(&canonical_path)` inside `tauri::async_runtime::spawn_blocking`. Session A and Session B—and parallel operations within the same session—never block each other.
2. **Cooperative cancellation across shared batches (`OperationRegistry`)**: `run_controlled_repository_task` registers an `OperationGuard` on `AppState.operations`. Because `App.tsx` launches logical batches with `Promise.all` (for example, `refresh` invokes `getCommitHistory`, `getCommitGraph`, and `getRepositorySummary` under one `operationId`), `OperationRegistry` tracks active `instances: Vec<u64>` per `operationId` (`src-tauri/src/state/operations.rs`). All sub-calls share one `CancellationFlag`, and the entry is removed only when the final `OperationGuard` exits (including on error or panic unwind). `close_repository` invokes `state.operations.cancel_session(uuid)` so closing a tab immediately signals cancellation to any in-flight tasks for that session.
3. **Fresh repository state & executor protection**: Re-opening per task surfaces external Git operations immediately on refresh while keeping synchronous libgit2 and SQLite I/O off Tauri's Tokio async runtime and WebView UI threads.

### 2.3 Frontend State Synchronization, Progress & Cancellation Isolation

Because users can rapidly switch tabs, change `historyLimit`, toggle filters, cancel background work, or click commits before earlier IPC calls resolve, `App.tsx` isolates state strictly per `SessionTab`:

- **Sequence counters & stale-open cleanup**: `openSeqRef`, `reloadSeqMapRef`, `loadMoreSeqMapRef`, `inspectSeqMapRef`, `analyticsSeqMapRef`, `compareSeqMapRef`, `cacheStatusSeqMapRef`, and `clearCacheSeqMapRef` discard superseded responses. Superseded `openPath` calls cancel (`cancelRepositoryOperation(null, openedSessionId)`) and close any newly opened session before returning.
- **Per-session operation progress & cancellation**: `App.tsx` subscribes once to `"repolens://operation-progress"` (`api.onOperationProgress`) and routes `OperationProgressEvent` updates strictly by `(sessionId, operationId)` into `tab.activeOperations` (`refresh`, `loadMore`, `analytics`). Background tab progress events or cancellations never leak into the active tab.
- **Honest progress & non-destructive cancel UX**: `OperationProgressReadout` (`WorkspaceHeader.tsx`) renders stage text plus processed counts and displays a deterministic `<progress>` bar **only** when `total !== null && total > 0`—emitting zero fake percentages during indeterminate `git2::Revwalk` stages (`total === null`). Receiving `ErrorCode::OperationCancelled` preserves previously loaded history/graph state and surfaces a dismissible `role="status"` notice (or a Cancelled + Retry state in `ContributorAnalyticsView`).
- **Per-tab lazy caching & invalidation**: `commitDetailCache` and `commitDiffCache` keep a 30-entry LRU cache per tab; `analytics` loads lazily for `'overview'` / `'analytics'` and marks `analyticsStale: true` on full refresh, window changes, or page appends; `comparison` clears on cache invalidation.

### 2.4 Persistent SQLite Caching (`crates/repolens-core/src/cache/`)

`SqliteCache` (`crates/repolens-core/src/cache/sqlite.rs` + `mod.rs`; see [ADR-0004](adr/0004-sqlite-local-cache.md)) persists serialized `CommitHistory` and `ContributorAnalytics` payloads across desktop sessions while preserving strict repository isolation, cancellation safety, and live fallback:

- **OS Cache Directory Isolation & Unencrypted Storage Boundary**: The desktop runtime resolves the cache directory through `app.path().app_cache_dir()` (`repolens-cache.sqlite3`), completely separate from any opened Git repository (**zero files are ever written inside `.git`** or target repositories). Cached commit metadata and analytics payloads are stored **unencrypted** on disk under OS user directory permissions, and raw repository source trees or file blobs are never cached.
- **Schema & Connection Reliability**: Uses `PRAGMA user_version = 1` (`CACHE_SCHEMA_VERSION = 1`) across five tables (`schema_migrations`, `cache_repositories`, `history_cache`, `analytics_cache`, and `indexing_runs`) with foreign key cascades, `PRAGMA table_info` column validation (`has_valid_cache_schema`), best-effort `WAL` journaling (`synchronous = NORMAL`, `temp_store = MEMORY`, `foreign_keys = ON`), and `busy_timeout = 2000ms`. Any schema mismatch or column drift drops and recreates schema v1 inside an `IMMEDIATE` transaction.
- **Deterministic SHA-256 Keying, Cursor Normalization & TOCTOU Check**: A pure-Rust FIPS 180-4 `Sha256` hasher computes:
  - `repo_key`: SHA-256 of canonical repository path (isolating moved and copied repositories).
  - `fingerprint` (`compute_repository_fingerprint`): hashes raw `HEAD` reference state, `repo.is_shallow()`, `.git/shallow` / `commondir/shallow` bytes, sorted `discover_references` snapshot, and sorted raw `repo.references()` entries.
  - `options_hash`: hashes schema version and normalized query options—normalizing `options.cursor` (trimmed non-empty token only, preserving exact `v0.2.0` keys when `None`/empty) and deliberately excluding `bypass_cache`.
  - **Stale-cursor skip & post-traversal TOCTOU verification**: Responses with `cursor_stale: true` are never written to `history_cache`, and `finish_cached_write` recomputes `compute_repository_fingerprint(&opened.repo)` after live traversal so mid-traversal repository mutations never persist stale snapshots.
- **Cooperative Cancellation & `indexing_runs` `'cancelled'` Lifecycle**: `put_entry_with_cancel` and `execute_put_transaction` check `CancellationFlag` right before committing; if cancelled mid-read, mid-compute, or pre-commit, `SqliteCache` never commits the snapshot or marks `status = 'completed'`, instead recording `status = 'cancelled'` with `commit_count = NULL` and a path-sanitized `error_summary` (retained across `delete_orphan_repositories` up to run history caps).
- **Bounded LRU Storage & Graceful Fallback**: Rejects single payloads exceeding `MAX_CACHE_ENTRY_BYTES` (`16 MiB`) and enforces `DEFAULT_MAX_CACHE_ENTRIES` (`128`) and `DEFAULT_MAX_CACHE_BYTES` (`64 MiB`) via cross-table LRU eviction (`last_accessed_at ASC`). Corrupt databases are quarantined (`<db>.corrupt-<timestamp>`) and recreated; any SQLite error logs to `stderr`, records a path-redacted `lastError`, and falls back seamlessly to live `git2` reads.

### 2.5 Cursor-Based Paginated History Loading & Continuous Graph Reconstruction

`read_commit_history` (`crates/repolens-core/src/git/history.rs`; see [docs/adr/0005-cursor-pagination-cancellation-virtualization.md](adr/0005-cursor-pagination-cancellation-virtualization.md)) supports `"rlc1:"` `HistoryCursor` tokens alongside backward-compatible `HistoryOptions.offset` + `limit` (clamped so `offset + commits.len() <= MAX_HISTORY_LIMIT = 50,000`):

- **Fingerprint- & scope-bound DAG cursors**: When `has_more` is `true`, `read_commit_history` emits a URL-safe base64 JSON `HistoryCursor` (`"rlc1:"`, `HISTORY_CURSOR_VERSION = 1`) encoding `fingerprint`, `scope_hash` (SHA-256 of `include_remote_branches`, `include_tags`, and trimmed `reference_filter`), `next_offset`, `last_oid`, and up to `MAX_CURSOR_FRONTIER_OIDS = 128` boundary parent OIDs (`frontier_truncated`).
- **Automatic stale-cursor invalidation**: Valid `"rlc1:"` tokens whose `fingerprint`, `scope_hash`, or `revwalk` boundary `last_oid` no longer match the repository or query automatically set `cursor_stale: true` and restart cleanly from `offset = 0` (whereas malformed `"rlc1:"` tokens fail explicitly with `ErrorCode::UnsupportedRepositoryState`).
- **Continuous graph & page merging**: `merge_commit_history_pages` deduplicates overlapping commits by OID, recomputes `missing_parent_ids`, and returns `next_page` directly if `next_page.cursor_stale && next_page.offset == 0`. In `App.tsx`, `handleLoadMoreCommits` sends `history.nextCursor` (and `offset`), automatically reloads from page 1 via `reloadSession` while preserving `selectedCommitOid` when `page.cursorStale === true`, and otherwise merges pages alongside a continuous `CommitGraph` (`offset: 0, limit: currentCount + pageSize`) whose `build_commit_graph_from_history` propagates `nextCursor` and `cursorStale`.
- **Anchored summaries**: `summarize_repository` and `summarize_repository_cached` (and their `*_with_control` wrappers) always clear `offset: None` and `cursor: None` so repository summaries stay anchored at the tip window.

### 2.6 Extended Offline Repository Insights (`TemporalCadence` & `RepositoryHotspots`)

`compute_contributor_analytics` (`crates/repolens-core/src/git/analytics.rs`) produces two additional offline insight structures alongside contributor leaderboards and daily/monthly series:

- **`TemporalCadence`**: Buckets every analyzed commit's author timestamp in UTC into 7 weekdays (`Mon`..`Sun`, handling epoch and pre-1970 negative timestamps via Euclidean division), 24 hours (`0..=23`), and a `7x24` `weekdayHourMatrix`, reporting earliest-tie-broken `peakWeekday` and `peakHourUtc`.
- **`RepositoryHotspots`**: Reuses the single bounded analytics tree-diff loop (`idx < max_diff_commits`, `MAX_ANALYTICS_DELTAS_PER_COMMIT = 500`, `MAX_HOTSPOT_TRACKED_FILES = 20_000`) with zero duplicate diff passes, ranking up to `15` top modified files (`DEFAULT_FILE_HOTSPOTS_LIMIT`) and `12` top file extensions (`DEFAULT_EXTENSION_HOTSPOTS_LIMIT`, normalizing lowercase extensions and `(no ext)`), with explicit `available`, `commitsAnalyzed`, and `truncated` flags.

### 2.7 `EDGE_BUCKET_SIZE = 32` SVG Graph Virtualization & Benchmark Baseline

To render 10,000+ commit graphs smoothly in the WebView (see [GRAPH_ENGINE.md](GRAPH_ENGINE.md), [docs/BENCHMARKS.md](BENCHMARKS.md), and [docs/adr/0005-cursor-pagination-cancellation-virtualization.md](adr/0005-cursor-pagination-cancellation-virtualization.md)):

- **Interval-indexed edge slicing (`src/features/graph/layout.ts`)**: `computeGraphLayout` partitions positioned edges into `EDGE_BUCKET_SIZE = 32`-row interval buckets (`[floor(minRow / 32) .. floor(maxRow / 32)]`). `computeVisibleRowRange` + `sliceVisibleGraphRows` slice only visible `[startRow, endRow]` rows (`overscanRows = 8`) and scan only intersecting buckets with `Set` deduplication across bucket boundaries (falling back to full `layout.edges.filter(...)` when `edgeBuckets` is absent). Single-pass node layout, `Uint8Array(128)` ASCII width lookup + surrogate-pair-safe `truncateGraphText`, and direct SVG string assembly eliminate per-frame allocations.
- **Memoized layers & RAF drag throttling (`src/features/graph/CommitGraphCanvas.tsx`)**: `GraphLaneGuides`, `GraphEdgeLayer`, `GraphEdgeItem`, and `GraphNodeRow` are wrapped in `React.memo` with primitive row-window props so sub-row wheel panning skips subtree re-renders. Rapid `pointerMove` drags update `transformGroupRef.setAttribute('transform', ...)` directly and throttle React state updates via `requestAnimationFrame` (flushing synchronously on `pointerUp`), while keyboard navigation resolves the active row in `O(1)` via `layout.nodeByOid` and preserves pan/zoom and `selectedCommitOid` across incremental page growth (`2,000` -> `4,000`+ nodes).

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
4. **Opaque Session UUID & Operation Indirection**:
   - Except for `open_repository` (and `clear_repository_cache` with `clearAll: true` or `cancel_repository_operation` by `operationId`), IPC commands accept an opaque UUID v4 `sessionId`, validated via `Uuid::parse_str` and resolved through `RepositorySessionRegistry`. Closed or unknown UUIDs fail immediately with `ErrorCode::RepositoryNotFound`.
   - `HistoryCursor` (`"rlc1:"`) tokens are local integrity-scoped pagination state bound to `fingerprint` and `scope_hash` (not security credentials) and are strictly validated on decode, returning `ErrorCode::UnsupportedRepositoryState` if malformed.
5. **Path Validation, Canonicalization & Diagnostic Redaction**:
   - `open_repository_at` checks `std::fs::metadata(path)` and requires `metadata.is_dir()` before invoking `git2::Repository::discover`.
   - `canonicalize_clean_path` resolves symlinks/relative segments via `std::fs::canonicalize` and strips Windows verbatim prefixes (`\\?\UNC\` -> `\\...`, `\\?\` -> drive path) so paths remain canonical and cross-platform clean.
   - `SqliteCache` sanitizes diagnostic messages (`lastError`) by redacting `db_path`, parent directory, environment directory variables (`USERPROFILE`, `HOME`, `LOCALAPPDATA`, `APPDATA`, `XDG_CACHE_HOME`, `TMP`, `TEMP`), and path-like tokens so cache status DTOs never expose raw OS home paths.
6. **Sanitized Errors & Bounded Resource Consumption**:
   - `CoreError::from_git_open` and `CoreError::from_git_operation` map raw `git2::Error` codes into safe `CoreError` / `AppError` payloads without leaking arbitrary internal stack traces.
   - Every traversal, unified diff, blob inspection, reference comparison, analytics/hotspot diff pass, and SQLite cache write is governed by explicit upper bounds (`MAX_HISTORY_LIMIT`, `MAX_DIFF_FILES`, `MAX_DIFF_LINES`, `MAX_DIFF_BYTES`, `MAX_INSPECTABLE_BLOB_BYTES`, `MAX_COMPARE_COMMIT_LIMIT`, `MAX_COMPARE_DIFF_FILES`, `MAX_ANALYTICS_DIFF_COMMITS`, `DEFAULT_FILE_HOTSPOTS_LIMIT`, `DEFAULT_EXTENSION_HOTSPOTS_LIMIT`, `MAX_CACHE_ENTRY_BYTES`, `DEFAULT_MAX_CACHE_BYTES`, `DEFAULT_MAX_CACHE_ENTRIES`) to prevent memory or disk exhaustion.
