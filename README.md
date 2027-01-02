# RepoLens

### See the history behind your code.

**RepoLens** is a **Source-Available**, cross-platform desktop application designed to make Git repository history easier to explore, visualize, and understand.

By transforming commit histories, branches, tags, diffs, and contributor activity into a fast, interactive desktop workspace, RepoLens helps developers understand not only what changed, but how their codebase evolved over time.

> **Status: `v0.3.0` Release**
>
> Phases 1–4 and the `v0.3.0` **Large Repository Support & Incremental History** milestone are implemented across the Rust analysis core (`crates/repolens-core`), Tauri 2 desktop runtime (`src-tauri`), and React 19 + TypeScript workspace (`src`). RepoLens delivers read-only local repository inspection, interactive commit graph visualization with `EDGE_BUCKET_SIZE = 32` SVG virtualization and `"rlc1:"` cursor-based incremental history pagination, cooperative background cancellation with real measurable progress reporting, non-blocking multi-session execution, commit/diff inspection, branch comparison, contributor analytics with UTC cadence and bounded file/extension hotspots, and persistent local SQLite caching stored outside target repositories.

---

## Overview

Git history contains rich insight into how software evolves, yet complex branching topologies, merge relationships, and long commit logs can be difficult to navigate from terminal output alone.

RepoLens makes that history accessible through a dedicated Rust Git analysis engine and a responsive desktop interface built around three core ideas:

- **Visualize:** Turn Git commit history into a deterministic, interactive DAG commit graph.
- **Explore:** Navigate commits, branches, remote-tracking refs, tags, and file-level diffs with bounded safeguards.
- **Understand:** Compare branches and inspect contributor leaderboards and UTC activity timelines across your repository.

## Features

- [x] **Local Git repository exploration (`git2`)**: Open standard working trees, bare repositories, shallow clones, detached `HEAD` states, and unborn/empty repositories across multi-tab sessions.
- [x] **Interactive SVG commit graph visualization**: Deterministic Fenwick-tree topological lane assignment, first-parent continuity, merge/boundary routing, `EDGE_BUCKET_SIZE = 32` interval-indexed SVG edge virtualization, memoized row/edge layers, `requestAnimationFrame`-throttled drag panning, `O(1)` keyboard navigation (`Split`, `Graph`, and `List` modes), and incremental cursor-based pagination (`HistoryOptions.cursor`, `"rlc1:"` `HistoryCursor`, `nextCursor`, `cursorStale` auto-reset, backward-compatible `offset`) with continuous graph reconstruction that preserves viewport pan/zoom and commit selection.
- [x] **Cooperative cancellation & measurable progress reporting**: Thread-safe `CancellationFlag` and throttled `OperationProgress` / `OperationStage` telemetry in `repolens-core`, `OperationRegistry` + RAII `OperationGuard` session/batch tracking and `cancel_repository_operation` IPC in `src-tauri`, live `"repolens://operation-progress"` event streaming with zero fake percentages, non-blocking multi-session isolation, SQLite `indexing_runs` `'cancelled'` rollback safety, and React Cancel/retry controls in header, history pagination, and analytics views.
- [x] **Multi-scale fixtures & reproducible benchmarks**: Deterministic synthetic Git fixtures (`crates/repolens-core/tests/common/mod.rs` across `100`–`50,000` commits), zero-dependency Rust benchmark runner (`crates/repolens-core/examples/bench_repolens.rs`), and frontend canvas virtualization micro-benchmarks (`tests/graphPerf.test.tsx`) documented in [docs/BENCHMARKS.md](docs/BENCHMARKS.md).
- [x] **Branch, tag, and remote-tracking explorer**: Live reference filtering, remote-branch and tag visibility toggles, commit search (message, author, email, full/short OID), and merge-only filtering.
- [x] **Commit inspection and metadata**: Full and short commit hashes, clickable parent links, reference decorations, author/committer timestamps with original timezone offsets, and baseline comparison mode (`parent`, `firstParent`, `emptyTree`).
- [x] **Bounded file-level diff viewer**: Unified hunks with old/new line numbers, rename/copy detection, binary file detection, collapsible file cards, and configurable safeguards (`200` files, `20,000` lines, and `2 MiB` default commit limits; `512 KiB` / `4,000` lines per file).
- [x] **Contributor analytics & repository insights**: Case-insensitive email identity normalization, commit share leaderboards, bounded line addition/deletion totals, UTC daily/monthly activity timelines, `TemporalCadence` 7×24 UTC weekday/hour heatmap and peak cadence, and bounded `RepositoryHotspots` (top 15 modified files and top 12 extensions with partial-history labels).
- [x] **Repository overview**: Dashboard summarizing `HEAD` status, branch/tag counts, visible commit bounds, contributor counts, active days, top contributors, insights snapshot, and local SQLite cache status/controls.
- [x] **Branch & reference comparison**: Base vs. target reference comparison with swap action, merge-base resolution, ahead/behind commit lists, and tree-to-tree changed file summaries.
- [x] **Local-first, read-only design**: Offline `git2` configuration (`default-features = false`) with zero Git repository mutations and zero remote uploads.
- [x] **SQLite local caching**: Persistent cross-session caching (`rusqlite` `0.44` bundled) stored in OS `app_cache_dir()` outside opened Git repositories, featuring SHA-256 fingerprint invalidation, bounded LRU eviction (`64 MiB` / `128` entries), `bypassCache` force refresh, per-repo/global clearing (`get_cache_status`, `clear_repository_cache`), and graceful live fallback.

## Screenshots

RepoLens organizes repository exploration into a dedicated Welcome screen and four tabbed workspace views:

### Welcome Screen

Open local Git repositories via native folder picker or path entry, inspect read-only guarantees, and reopen recent workspaces.

![RepoLens Welcome Screen](docs/screenshots/welcome.png)

### Repository Overview (`RepositoryOverviewView`)

Displays repository identity, `HEAD` / bare / shallow / partial-history badges, local/remote/tag counts, visible commit span, top contributors preview, and one-click navigation into History, Compare, and Analytics.

![RepoLens Repository Overview](docs/screenshots/overview.png)

### Commit Graph & Inspector (`CommitWorkspaceView` + `CommitDetailPanel`)

Pairs a filterable reference sidebar and `Split` / `Graph` / `List` history canvas with an expandable commit inspector showing metadata, parent commits, decorations, and changed-file summaries.

![RepoLens Commit Graph and Inspector](docs/screenshots/commit-graph.png)

### Unified Diff Viewer (`DiffViewer`)

Renders collapsible per-file unified diff cards with added/removed line highlighting, binary detection, truncation guards, and explicit merge-parent comparison notices.

![RepoLens Unified Diff Viewer](docs/screenshots/diff-viewer.png)

### Compare (`BranchComparisonView`)

Lets you pick or swap any two local branches, remote-tracking branches, or tags to inspect their merge base, exclusive ahead/behind commit lists, and file-level change totals.

![RepoLens Branch and Reference Comparison](docs/screenshots/compare.png)

### Analytics (`ContributorAnalyticsView`)

Presents repository activity summaries, normalized contributor leaderboards with commit share percentages and line stats, and interactive UTC monthly and daily activity charts and tables.

![RepoLens Contributor Analytics](docs/screenshots/analytics.png)

## Technology Stack

RepoLens separates pure Git analysis, native desktop IPC, and UI rendering across focused tools and libraries:

| Layer / Technology | Package / Version | Purpose |
|---|---|---|
| Rust Core Engine | `repolens-core` `0.3.0` (Edition 2021) | Pure Git inspection, cursor pagination, cooperative cancellation, measurable progress, graph layout, diff, comparison, analytics, and local caching |
| Git Library | `git2` `0.22` (`default-features = false`) | Offline, read-only local Git object, reference, revwalk, and tree diff access |
| Serialization & Errors | `serde` `1`, `serde_json` `1`, `thiserror` `2` | Strongly typed Rust/IPC DTOs, cache payload serialization, and structured `ErrorCode` mapping |
| Desktop Runtime | `Tauri` `2.13.1` (`src-tauri`) | Cross-platform desktop shell, `AppState` UUID session registry, `spawn_blocking` IPC, native folder dialog (`tauri-plugin-dialog` `2.9.0`) |
| Frontend UI | `React` `19.3.1` + `TypeScript` `6.0.3` | Multi-tab workspace, virtualized commit list, interactive SVG graph, diff & analytics views |
| Icons & Build Tooling | `lucide-react` `1.97.0`, `Vite` `8.4.6` | Crisp iconography and fast frontend bundling |
| Frontend Testing & Linting | `Vitest` `5.1.2`, Testing Library, `ESLint` `10.17.0` | Component, layout, accessibility, and strict TypeScript verification |
| Local Cache | `SQLite` via `rusqlite` `0.44` (`default-features = false`, `features = ["bundled"]`) | Persistent cross-session history/analytics cache in OS `app_cache_dir()` with WAL, SHA-256 invalidation, and bounded LRU eviction |

## Architecture

RepoLens enforces a strict three-layer architecture so Git domain logic remains testable and independent of desktop or UI frameworks:

```text
RepoLens
├── src/                                  (React 19 + TypeScript 6 Frontend)
│   ├── app/                              Multi-tab session workspace & state reducer
│   ├── features/
│   │   ├── overview/                     Repository overview dashboard
│   │   ├── repository/                   Welcome view, header, reference sidebar, list, inspector
│   │   ├── graph/                        SVG viewport, virtualization & pan/zoom layout
│   │   ├── inspection/                   Collapsible unified diff viewer
│   │   ├── compare/                      Branch & reference comparison view
│   │   └── analytics/                    Contributor leaderboard & UTC timelines
│   ├── services/tauriClient.ts           Typed Tauri IPC wrapper (13 commands + progress listener)
│   └── types/repository.ts               Mirrored camelCase TypeScript contracts
│
├── src-tauri/                            (Tauri 2 Desktop Runtime)
│   ├── capabilities/default.json         Minimal window permissions (core:default, dialog:allow-open)
│   ├── tauri.conf.json                   Window configuration, CSP, and native bundler settings
│   └── src/
│       ├── state/
│       │   ├── operations.rs             Thread-safe OperationRegistry & RAII OperationGuard
│       │   └── sessions.rs             Thread-safe UUID -> canonical PathBuf session registry
│       ├── commands/                     Async IPC handlers offloading work via spawn_blocking
│       └── error.rs                      Structured AppError serialization
│
└── crates/repolens-core/                 (Pure Rust Git Engine — zero Tauri/React deps)
    ├── examples/bench_repolens.rs        Reproducible multi-scale Rust core benchmark runner
    ├── tests/common/mod.rs               Synthetic Git repository fixtures (100–50,000 commits)
    └── src/
        ├── cache/                        SqliteCache, SHA-256 fingerprint invalidation, WAL & LRU eviction
        ├── progress.rs                   CancellationFlag, OperationStage & OperationProgress monitor
        ├── repository/loader.rs          Path canonicalization, repo discovery, HEAD resolution
        ├── git/
        │   ├── references.rs             Local branches, remote branches, lightweight/annotated tags
        │   ├── history.rs                Cursor-paginated topological revwalk, page merge & summaries
        │   ├── graph.rs                  Deterministic lane allocator, merge routing & boundary stubs
        │   ├── diff.rs                   Bounded diffs, rename/copy detection, binary/blob guards
        │   ├── comparison.rs             Merge-base & ahead/behind reference comparison
        │   └── analytics.rs              Email normalization, UTC buckets, 7x24 cadence & bounded hotspots
        ├── models/                       Serializable DTOs, HistoryCursor & safeguard constants
        └── errors.rs                     CoreError & 11-variant ErrorCode catalog
```

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/TECHNICAL_SPEC.md](docs/TECHNICAL_SPEC.md), and [docs/GRAPH_ENGINE.md](docs/GRAPH_ENGINE.md) for full architectural and protocol documentation.

## Design Principles

RepoLens follows five fundamental principles:

**Local-first**

Repository analysis runs locally on your machine. Your source code and repository history do not need to be uploaded to an external service.

**Read-only by design**

RepoLens inspects Git repositories without modifying branches, commits, working trees, indexes, or Git configuration.

**Cross-platform**

The application targets Windows, macOS, and Linux using Rust, Tauri 2, and standard web technologies.

**Performance-oriented**

Repository traversal, graph topology, diff computation, and analytics run off the UI thread in `crates/repolens-core` with explicit bounds, while the frontend virtualizes commit rows and SVG graph slices.

**Source-Available**

Source code is publicly accessible under the [PolyForm Noncommercial License 1.0.0](LICENSE) (`SPDX: PolyForm-Noncommercial-1.0.0`) with an emphasis on clarity, testability, and noncommercial collaboration.

## Supported Platforms

- **Windows**: Windows 10 / 11 (x64) with WebView2
- **macOS**: macOS on Apple Silicon and Intel (Xcode Command Line Tools required for building from source)
- **Linux**: Ubuntu/Debian and modern distributions with WebKitGTK 4.1 (`libwebkit2gtk-4.1`)

## Installation

Prebuilt desktop installers (`.msi` / `.exe` on Windows, `.dmg` / `.app` on macOS, `.deb` / `.AppImage` on Linux) will be published on the [GitHub Releases](https://github.com/rootwaiz/RepoLens/releases) page when tagged releases are distributed.

Until you install a release binary, you can run or package RepoLens directly from source using the instructions below.

## Development

### Prerequisites

Install the shared toolchain on all platforms:

- **Rust toolchain** (`rustup`, `rustc`, and `cargo` supporting Rust Edition 2021)
- **Node.js** (LTS) and **pnpm**

Plus the native Tauri 2 prerequisites for your operating system:

- **Windows**:
  - Microsoft C++ Build Tools (MSVC) and Windows 10/11 SDK
  - Microsoft Edge WebView2 Runtime (pre-installed on Windows 10/11)
- **macOS**:
  - Xcode Command Line Tools (`xcode-select --install`)
- **Linux (Ubuntu / Debian)**:
  - System libraries required by Tauri 2 and `git2`:
    ```bash
    sudo apt update
    sudo apt install -y \
      libwebkit2gtk-4.1-dev \
      build-essential \
      libssl-dev \
      libayatana-appindicator3-dev \
      librsvg2-dev
    ```

### Getting Started

1. Clone the repository and install JavaScript dependencies:

   ```bash
   git clone https://github.com/rootwaiz/RepoLens.git
   cd RepoLens
   pnpm install
   ```

2. Start the full Tauri desktop application in development mode (launches Vite on `http://127.0.0.1:1420` and attaches the native desktop shell):

   ```bash
   pnpm tauri dev
   ```

   *(Note: `pnpm dev` starts only the standalone Vite frontend server; opening local repositories requires the Tauri desktop runtime via `pnpm tauri dev`.)*

3. Run the verification suite:

   ```bash
   pnpm typecheck
   pnpm lint
   pnpm test
   cargo test --workspace
   ```

## Building

To typecheck and bundle only the frontend assets (`dist/`):

```bash
pnpm build
```

To compile the release Rust binary and package the native desktop application/installer for your host OS (`bundle.targets: "all"` in `src-tauri/tauri.conf.json`):

```bash
pnpm tauri build
```

## Roadmap

| Milestone | Description | Status |
|---|---|---|
| `v0.1.0` | Repository foundation, `git2` core engine, interactive SVG commit graph, commit inspection & bounded diff viewer, overview, branch comparison, contributor analytics, and accessibility polish | Implemented |
| `v0.2.0` | Persistent SQLite local caching (`rusqlite` `0.44` bundled), cache status & clear controls, paginated commit history loading with continuous graph reconstruction, and extended repository insights (UTC temporal cadence & bounded file/extension hotspots) | Implemented |
| `v0.3.0` | Large repository support & incremental history: `"rlc1:"` fingerprint/scope-bound cursor pagination with stale recovery, `EDGE_BUCKET_SIZE = 32` SVG virtualization & RAF drag throttling, cooperative background cancellation (`OperationRegistry`, `cancel_repository_operation`, SQLite `'cancelled'` safety) & real measurable progress (`repolens://operation-progress`), synthetic multi-scale fixtures, and Rust/frontend benchmark suites | Implemented |
| `v1.0.0` | Stable cross-platform packaged releases and expanded workflow polish | Planned |

## Documentation

- [Architecture Overview](docs/ARCHITECTURE.md)
- [IPC & Data Model Technical Spec](docs/TECHNICAL_SPEC.md)
- [Commit Graph Engine Deep Dive](docs/GRAPH_ENGINE.md)
- [Benchmarks & Performance Report](docs/BENCHMARKS.md)
- [ADR 0005: Cursor Pagination, Cancellation & Graph Virtualization](docs/adr/0005-cursor-pagination-cancellation-virtualization.md)
- [Developer Architecture Guide](docs/CONTRIBUTING.md)
- [Licensing Policy & Migration Notes](docs/LICENSING.md)
- [Changelog](CHANGELOG.md)
- [Security Policy](SECURITY.md)
- [Code of Conduct](CODE_OF_CONDUCT.md)

## Contributing

Contributions, bug reports, ideas, and technical discussions are welcome.

Please read [CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) before opening a pull request. For major architectural changes, consider opening an issue first to discuss the design.

## License

RepoLens is **Source-Available** software: its source code is publicly accessible for inspection and noncommercial use.

- **Noncommercial use:** Governed by the **PolyForm Noncommercial License 1.0.0** (`SPDX: PolyForm-Noncommercial-1.0.0`); see [LICENSE](LICENSE).
- **Commercial use:** Any use for a commercial purpose requires separate authorization from the copyright holder.
- **Modifications and redistribution:** Permitted for noncommercial purposes subject to [LICENSE](LICENSE), including preserving `Required Notice: Copyright (c) 2026 Waiz` and a copy of the license text or its URL (`https://polyformproject.org/licenses/noncommercial/1.0.0`).
- **Commercial inquiries:** Direct inquiries regarding commercial licensing to the copyright holder (**Waiz**) via [https://github.com/rootwaiz](https://github.com/rootwaiz).

See [docs/LICENSING.md](docs/LICENSING.md) for migration history, third-party dependency licensing, and contributor licensing policy.

## Author

**Waiz**

GitHub: [@rootwaiz](https://github.com/rootwaiz)

---

<p align="center">
  <strong>RepoLens</strong>
  <br />
  <em>See the history behind your code.</em>
</p>
