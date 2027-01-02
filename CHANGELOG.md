# Changelog

All notable changes to **RepoLens** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased]

*Post-`0.3.0` changes will be documented here.*

---

## [0.3.0] - 2027-01-02

Minor performance, scalability, and responsiveness release delivering Large Repository Support & Incremental History: cursor/frontier-based pagination with automatic stale-cursor recovery, interval-indexed SVG graph virtualization, cooperative background cancellation with real measurable progress reporting, non-blocking multi-session execution, synthetic multi-scale fixtures, and reproducible Rust/frontend benchmark suites.

### Added

- **Cursor / Frontier-Based Incremental History Pagination (`crates/repolens-core/src/models/commit.rs`, `git/history.rs`, `src/app/App.tsx`)**
  - Extended `HistoryOptions` with `cursor?: string | null` alongside backward-compatible `offset`, and extended `CommitHistory` and `CommitGraph` with `nextCursor` and `cursorStale`.
  - Implemented `"rlc1:"` URL-safe base64 JSON `HistoryCursor` encoding/decoding (`HISTORY_CURSOR_VERSION = 1`, `fingerprint`, `scopeHash`, `nextOffset`, `lastOid`, `frontierOids` capped at `MAX_CURSOR_FRONTIER_OIDS = 128`, and `frontierTruncated`) bound to the repository fingerprint (`compute_repository_fingerprint`) and traversal scope (`compute_history_scope_hash`).
  - Added automatic stale cursor invalidation when repository references/`HEAD`, filter scope, or boundary `lastOid` diverge (restarting traversal cleanly from offset `0` with `cursorStale: true`, and resetting from page 1 in `App.tsx` without merging stale pages while preserving `selectedCommitOid` when present).
  - Added `merge_commit_history_pages` in `crates/repolens-core/src/git/history.rs` to deduplicate pages, recompute boundary `missingParentIds`, and propagate pagination cursors, while `summarize_repository_with_control` clears `offset: None` and `cursor: None`.
  - Normalized cursor fields in SQLite `options_hash` keying and skipped caching `cursor_stale` responses so stale resets never poison persistent cache snapshots.

- **Interval-Indexed SVG Graph Virtualization & Responsive Canvas (`src/features/graph/layout.ts`, `CommitGraphCanvas.tsx`, `tests/graphPerf.test.tsx`)**
  - Added `EDGE_BUCKET_SIZE = 32` interval-indexed edge bucketing (`edgeBuckets`) in `computeGraphLayout` paired with `computeVisibleRowRange` and `sliceVisibleGraphRows` so pan/scroll slicing inspects only buckets intersecting the visible row window instead of scanning all edges.
  - Memoized `CommitGraphCanvas`, `GraphLaneGuides`, `GraphEdgeLayer`, `GraphEdgeItem`, and `GraphNodeRow` with `React.memo`, added direct `requestAnimationFrame`-throttled transform updates on `transformGroupRef` during pointer drags (flushing React viewport state on `pointerUp`), and kept `O(1)` keyboard navigation lookup via `layout.nodeByOid` and ASCII width estimation via `ASCII_WIDTH_CLASS`.
  - Preserved pan/zoom viewport coordinates and `selectedCommitOid` across incremental history page growth (`2,000` → `4,000+` nodes), backed by Fenwick-tree lane scoring in `crates/repolens-core/src/git/graph.rs`.

- **Cooperative Background Cancellation & Measurable Progress Reporting (`crates/repolens-core/src/progress.rs`, `src-tauri/src/state/operations.rs`, `src/`)**
  - Added `CancellationFlag`, `OperationStage` (`discoveringReferences`, `traversingHistory`, `buildingGraph`, `computingAnalytics`, `diffingCommits`, `readingCache`, `writingCache`), throttled `OperationProgress` emission (`OperationMonitor`), and `*_with_control` core entry points across history, summary, graph, analytics, and cached wrappers.
  - Added `ErrorCode::OperationCancelled` (`CoreError::OperationCancelled`), expanding the `ErrorCode` catalog to 11 variants across Rust and `src/types/repository.ts`.
  - Added `OperationRegistry` and RAII `OperationGuard` in `src-tauri/src/state/operations.rs` with instance tracking for shared logical `operationId` batches (such as `Promise.all` refreshes), `cancel_repository_operation` IPC command (`CancelOperationResult`), session cancellation inside `close_repository`, optional `operationId` parameters on `get_repository_summary`, `get_commit_history`, `get_commit_graph`, and `get_contributor_analytics`, and the `"repolens://operation-progress"` event channel (`OperationProgressEvent`), keeping multi-session `spawn_blocking` tasks lock-free and non-blocking.
  - Enforced SQLite `indexing_runs` `'cancelled'` safety in `crates/repolens-core/src/cache/sqlite.rs`: cancelled writes roll back uncommitted transactions and mark runs `'cancelled'` (`commit_count = NULL`) rather than `'completed'`.
  - Added per-session operation tracking, strict tab/session isolation, `OperationProgressReadout` (rendering `<progress>` only when `total !== null && total > 0` with zero fake percentages), and cooperative Cancel + retry UI in `WorkspaceHeader`, `CommitWorkspaceView`, and `ContributorAnalyticsView` (`tests/v03Features.test.tsx`).

- **Synthetic Multi-Scale Git Fixtures & Reproducible Benchmark Suites**
  - Added `crates/repolens-core/tests/common/mod.rs` generating deterministic synthetic repositories across `100`, `500`, `2,000`, `10,000`, and `50,000` commits (`SyntheticScale`, multi-branch divergence/convergence, normal/nested merges, lightweight/annotated tags, and an orphan root branch).
  - Added zero-dependency Rust benchmark runner `crates/repolens-core/examples/bench_repolens.rs` (`--scales`, `--stress`, `--all`, `--verify`) reporting fixture generation, cold/warm history & SQLite cache timings, `limit=2000` cursor pagination, graph layout, analytics, SQLite DB sizes, and OS RSS/peak memory.
  - Added frontend performance and virtualization benchmark suite `tests/graphPerf.test.tsx` and documented measured methodology, baseline comparisons, and capacity limits in [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md) and [`docs/adr/0005-cursor-pagination-cancellation-virtualization.md`](docs/adr/0005-cursor-pagination-cancellation-virtualization.md).

### Changed

- Bumped Cargo workspace (`repolens-core`, `repolens`), `package.json`, `src-tauri/tauri.conf.json`, `src/app/version.ts`, and project documentation from `0.2.0` to `0.3.0`.

---

## [0.2.0] - 2027-01-01

Minor feature and performance release adding persistent cross-session local SQLite caching, paginated/incremental commit history loading with continuous topological graph reconstruction, and extended offline repository insights while preserving strict offline, read-only, and security guarantees.

### Added

- **Persistent SQLite Local Cross-Session Caching (`crates/repolens-core/src/cache/`, `src-tauri`, `src/`)**
  - Added `SqliteCache`, `compute_repository_fingerprint`, `read_commit_history_cached`, `summarize_repository_cached`, `build_commit_graph_cached`, and `compute_contributor_analytics_cached` backed by `rusqlite` `0.44` (`default-features = false, features = ["bundled"]`), compiling native C SQLite cleanly across Windows, macOS, and Linux without external OS SQLite runtime dependencies.
  - Stored cache databases strictly inside the OS local application cache directory (`app.path().app_cache_dir()`), never creating files or mutations inside opened Git repositories.
  - Configured parameterized SQLite persistence (`rusqlite::params!`), schema versioning (`PRAGMA user_version = 1` via `CACHE_SCHEMA_VERSION`), best-effort `WAL` journaling (`PRAGMA synchronous = NORMAL`, `PRAGMA temp_store = MEMORY`, `PRAGMA foreign_keys = ON`), and `busy_timeout = 2000ms` across `cache_repositories`, `history_cache`, and `analytics_cache`.
  - Implemented deterministic pure-Rust FIPS 180-4 SHA-256 keying (`repo_key`, `options_hash` excluding `bypassCache`, `cache_key`) and repository fingerprint invalidation covering raw `HEAD` state, shallow boundaries (`.git/shallow`), sorted `discover_references` output, and raw `repo.references()` targets.
  - Enforced bounded storage (`MAX_CACHE_ENTRY_BYTES = 16 MiB` single-entry cap, `DEFAULT_MAX_CACHE_BYTES = 64 MiB`, `DEFAULT_MAX_CACHE_ENTRIES = 128`) with cross-table LRU eviction and automatic corrupt-database quarantine/recreation plus graceful fallback to live `git2` reads on I/O, lock, or corruption failures.
  - Added `get_cache_status` and `clear_repository_cache` Tauri IPC commands (`tauriRepoLensApi.getCacheStatus`, `tauriRepoLensApi.clearRepositoryCache`), `bypassCache` options on `HistoryOptions` and `AnalyticsOptions`, cache diagnostics DTOs (`RepositoryCacheStatus`, `CacheClearResult`, `CacheEntrySource`), and workspace cache status, bypass-refresh, and clear controls.

- **Paginated / Incremental Commit History Loading & Continuous Graph Reconstruction**
  - Extended `HistoryOptions` (`offset`, `bypassCache`), `CommitHistory` (`offset`, `hasMore`, `nextOffset`, `cacheHit`), and `CommitGraph` (`hasMore`, `cacheHit`) across Rust models and `src/types/repository.ts`.
  - Updated `read_commit_history` in `crates/repolens-core/src/git/history.rs` with offset skipping, 1-step `more_available` detection, hard-cap clamping at `MAX_HISTORY_LIMIT` (`50,000`), truthful pagination flags (`isEmpty`, `historyTruncated`, `hasMore`, `nextOffset`, per-page `missingParentIds`), and `offset: None` summary isolation in `summarize_repository`.
  - Added incremental workspace history pagination ("Load More Commits") that merges deduplicated commits across pages, recomputes `missingParentIds`, and reconstructs a continuous topological `CommitGraph` across the extended window with deterministic lane continuity.

- **Extended Offline Repository Insights (`TemporalCadence` & Bounded `RepositoryHotspots`)**
  - Added `TemporalCadence` (`WeekdayActivity`, `HourActivity`, 7×24 UTC `weekdayHourMatrix`, `peakWeekday`, `peakHourUtc`) computed across analyzed commits in UTC (including epoch and pre-1970 negative timestamps).
  - Added bounded `RepositoryHotspots` (`FileHotspot`, `ExtensionHotspot`) reusing the single bounded analytics tree-diff pass (`maxDiffCommits`, `MAX_ANALYTICS_DELTAS_PER_COMMIT = 500`, `MAX_HOTSPOT_TRACKED_FILES = 20_000`) to surface up to `15` top modified files (`DEFAULT_FILE_HOTSPOTS_LIMIT`) and `12` top file extensions (`DEFAULT_EXTENSION_HOTSPOTS_LIMIT`, normalizing lowercase extensions and `(no ext)`), with explicit `available`, `commitsAnalyzed`, and `truncated` partial-history labels.

### Changed

- **Licensing Migration (Effective December 31, 2026):** Migrated RepoLens from the MIT License (which governed historical commits `71832d7` through `4a9ba35`) to the **PolyForm Noncommercial License 1.0.0** (`SPDX: PolyForm-Noncommercial-1.0.0`) with `Required Notice: Copyright (c) 2026 Waiz`. RepoLens is **Source-Available** software for noncommercial use; commercial use requires separate authorization from the copyright holder ([`docs/LICENSING.md`](docs/LICENSING.md)).
- Bumped Cargo workspace (`repolens-core`, `repolens`), `package.json`, and `src-tauri/tauri.conf.json` package versions from `0.1.0` to `0.2.0`.

### Security

- Preserved strict offline, read-only invariants across all v0.2.0 features: zero `Command::new("git")` subprocess invocations, zero network requests (`git2` and `rusqlite` both built with `default-features = false`), and zero file writes or mutations inside opened Git repositories.
- Redacted cache database paths, parent directories, user/cache environment variables (`USERPROFILE`, `HOME`, `LOCALAPPDATA`, `APPDATA`, `XDG_CACHE_HOME`, `TMP`, `TEMP`), and filesystem path tokens inside `SqliteCache` diagnostics so `RepositoryCacheStatus.lastError` never exposes raw OS home paths.

---

## [0.1.0] - 2026-12-31

Initial `v0.1.0` desktop foundation implementing local-first, read-only Git repository inspection, deterministic commit graph visualization, bounded diff inspection, branch comparison, contributor analytics, and accessibility polish across Windows, macOS, and Linux.

### Added

- **Core Repository & Session Foundation (Phase 1)**
  - Created `crates/repolens-core` (`repolens-core`) backed by offline `git2` (`0.22`, `default-features = false`), `serde`, and `thiserror`.
  - Implemented `open_repository_at`, `canonicalize_clean_path` (including Windows `\\?\` and `\\?\UNC\` prefix normalization), and `resolve_head` supporting standard working trees, bare repositories, shallow clones, detached `HEAD`, and unborn/empty repositories.
  - Implemented `discover_references` for local branches, remote-tracking branches, and lightweight/annotated tags, plus `read_commit_history` and `summarize_repository` with bounded topological traversal (`DEFAULT_HISTORY_LIMIT = 2,000`, `MAX_HISTORY_LIMIT = 50,000`).
  - Built the `src-tauri` Tauri 2 runtime with `AppState` / `RepositorySessionRegistry` UUID v4 session handles, `tauri::async_runtime::spawn_blocking` execution, structured `AppError` / `ErrorCode` mapping (10 error variants), and `tauri-plugin-dialog` folder selection.
  - Implemented the React 19 + TypeScript 6 multi-tab workspace (`WelcomeView`, local recent repository list, `WorkspaceHeader`, `ReferencesSidebar`, and virtualized `CommitHistoryList`).

- **Deterministic Commit Graph Engine & Visualization (Phase 2)**
  - Implemented `build_commit_graph` and `build_commit_graph_from_history` in `crates/repolens-core/src/git/graph.rs` with Kahn topological normalization (`BinaryHeap<Reverse<usize>>`), deterministic lane allocation and reuse, first-parent continuity, merge routing, and boundary stubs.
  - Built `CommitGraphCanvas` and `src/features/graph/layout.ts` providing row-sliced SVG virtualization, pointer drag/pan, anchor zoom (`0.35x`–`2.5x`), fit-to-view, reset, center-on-selected, keyboard navigation, and synchronized `Split` / `Graph` / `List` history modes with search and reference filtering.

- **Commit Inspection, Bounded Diff Viewer, Overview, Comparison & Analytics (Phase 3)**
  - Implemented `inspect_commit_detail` and `compute_commit_diff` in `crates/repolens-core/src/git/diff.rs` supporting full/prefix OID resolution, `Parent` / `FirstParent` / `EmptyTree` baseline selection, shallow-boundary detection, rename/copy detection (`DiffFindOptions`), binary detection, and size safeguards (`DEFAULT_MAX_DIFF_FILES = 200` / `MAX_DIFF_FILES = 1,000`, `DEFAULT_MAX_DIFF_LINES = 20,000` / `MAX_DIFF_LINES = 100,000`, `DEFAULT_MAX_DIFF_BYTES = 2 MiB` / `MAX_DIFF_BYTES = 8 MiB`, per-file limits `4,000` lines / `512 KiB`, and `MAX_INSPECTABLE_BLOB_BYTES = 1 MiB`).
  - Added `CommitDetailPanel` (`All` / `Metadata` / `Files` / `Diff` inspector tabs, expandable layout) and collapsible unified `DiffViewer` file cards.
  - Implemented `compare_references` (`BranchComparisonView`) with merge-base discovery, bounded ahead/behind commit lists (`DEFAULT_COMPARE_COMMIT_LIMIT = 200` / `MAX_COMPARE_COMMIT_LIMIT = 2,000`), and tree-to-tree changed-file summaries (`DEFAULT_COMPARE_DIFF_FILES = 200` / `MAX_COMPARE_DIFF_FILES = 1,000`).
  - Implemented `compute_contributor_analytics` (`RepositoryOverviewView` and `ContributorAnalyticsView`) with case-insensitive email identity normalization, commit share leaderboards, bounded line addition/deletion counts (`DEFAULT_ANALYTICS_MAX_DIFF_COMMITS = 200` / `MAX_ANALYTICS_DIFF_COMMITS = 500`), and UTC daily (`YYYY-MM-DD`) and monthly (`YYYY-MM`) activity buckets.

- **Accessibility, Performance, Cross-Platform Polish & Documentation (Phase 4)**
  - Refined keyboard accessibility and semantic landmarks (`#main-content` skip link, banner/nav/aside/main structure, `tablist`/`tab` keyboard navigation across workspace views, history modes, and commit inspector tabs, `aria-pressed` states, and accessible SVG titles/labels).
  - Included `@media (forced-colors: active)` high-contrast support in `src/styles/tokens.css`, virtualized commit list and SVG graph row slicing, cross-platform `PathBuf` / Windows verbatim prefix normalization, and the root and `docs/` documentation suite.

### Security

- Configured `git2` with `default-features = false` so no HTTP/SSH network transport code is included, enforcing offline-only repository access.
- Scoped `src-tauri/capabilities/default.json` to `core:default` and `dialog:allow-open` for the `main` window only, paired with a restrictive `default-src 'self'` Content Security Policy in `src-tauri/tauri.conf.json`.
- Isolated repository filesystem paths behind opaque UUID v4 session handles in `RepositorySessionRegistry` and enforced bounded memory/CPU safeguards across history, diff, blob, comparison, and analytics commands.
