# Changelog

All notable changes to **RepoLens** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased]

### Changed

- **Licensing Migration (Effective December 31, 2026):** Migrated RepoLens from the MIT License (which governed historical commits `71832d7` through `4a9ba35`) to the **PolyForm Noncommercial License 1.0.0** (`SPDX: PolyForm-Noncommercial-1.0.0`) with `Required Notice: Copyright (c) 2026 Waiz`. RepoLens is **Source-Available** software for noncommercial use; commercial use requires separate authorization from the copyright holder ([`docs/LICENSING.md`](docs/LICENSING.md)).

### Planned

- Persistent SQLite local caching for cross-session commit metadata and contributor analytics indexing.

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
