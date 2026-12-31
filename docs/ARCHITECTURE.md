# RepoLens System Architecture

RepoLens is a local-first, read-only desktop Git repository explorer (`v0.1.0`) built with a pure Rust core engine (`repolens-core`), a Tauri v2 desktop runtime shell (`src-tauri`), and a React 19 + TypeScript frontend (`src/`).

## 1. Three-Layer Architectural Separation

RepoLens enforces strict unidirectional dependencies across three distinct layers:

```mermaid
flowchart TD
    UI["React 19 + TypeScript Frontend (src/)"]
    API["Typed IPC Client Boundary (src/services/tauriClient.ts)"]
    IPC["Tauri v2 IPC Commands (src-tauri/src/commands/)"]
    STATE["Session Registry & State (AppState / RepositorySessionRegistry)"]
    POOL["Blocking Worker Pool (tauri::async_runtime::spawn_blocking)"]
    CORE["Pure Git Domain Engine (crates/repolens-core)"]
    GIT["Local Git Repository (.git ODB & Refs)"]

    UI --> API
    API -->|"invoke(command, camelCase args)"| IPC
    IPC -->|"Validate Uuid & resolve PathBuf"| STATE
    IPC -->|"Offload synchronous git2 work"| POOL
    POOL --> CORE
    CORE -->|"Read-only libgit2 calls"| GIT
```

### Layer 1: Pure Domain Engine (`crates/repolens-core`)

`crates/repolens-core` is an independent Rust library crate with **no Tauri, WebView, or UI dependencies**. Its production dependency footprint in `crates/repolens-core/Cargo.toml` consists solely of:

- `git2` (`0.22`, `default-features = false` — local repository access without bundled SSH/HTTP/HTTPS transport features)
- `serde` (`1`, `features = ["derive"]`)
- `thiserror` (`2`)

Core modules:

| Module | Responsibility | Primary Entry Points |
| --- | --- | --- |
| `repository/loader.rs` | Directory validation, repository discovery, Windows verbatim prefix cleaning, and `HEAD` state resolution | `open_repository_at`, `canonicalize_clean_path`, `resolve_head` |
| `git/references.rs` | Local branches, remote-tracking branches (excluding symbolic pointers), lightweight/annotated tags, and commit decoration maps | `discover_references` |
| `git/history.rs` | Bounded topological/time commit traversal (`git2::Revwalk`), missing parent boundary tracking, and repository summaries | `read_commit_history`, `summarize_repository` |
| `git/graph.rs` | Deterministic DAG topological normalization and lane/edge layout calculation | `build_commit_graph`, `build_commit_graph_from_history` |
| `git/diff.rs` | Commit resolution (full OID or 4+ hex prefix), parent baseline selection, rename detection, and bounded unified diff generation | `inspect_commit_detail`, `compute_commit_diff` |
| `git/comparison.rs` | Two-reference comparison: merge-base discovery, exclusive ahead/behind revwalks, and bounded tree diff statistics | `compare_references` |
| `git/analytics.rs` | Contributor identity normalization, UTC daily/monthly activity aggregation, and bounded line-stat diffs | `compute_contributor_analytics` |
| `models/*.rs` | Owned, serializable DTOs (`#[serde(rename_all = "camelCase")]`) and safeguard constants | `RepositorySummary`, `CommitGraph`, `CommitDetail`, `CommitDiff`, `ReferenceComparison`, `ContributorAnalytics` |
| `errors.rs` | Structured `CoreError` enum and stable machine-readable `ErrorCode` variants | `CoreError`, `ErrorCode` |

### Layer 2: Tauri Desktop Shell (`src-tauri`)

The desktop binary (`src-tauri/src/main.rs`) delegates to `repolens_lib::run()` (`src-tauri/src/lib.rs`), which composes `configure_builder(...)`:

- **Plugin registration**: Attaches `tauri_plugin_dialog::init()` for native directory picking (`dialog:allow-open`).
- **Managed state (`src-tauri/src/state/sessions.rs`)**: Holds `AppState` containing a thread-safe `RepositorySessionRegistry` (`RwLock<HashMap<Uuid, RepositorySessionEntry>>`).
- **IPC Command Handlers (`src-tauri/src/commands/repository.rs`, `src-tauri/src/commands/inspection.rs`)**: Exposes 10 `#[tauri::command]` async handlers. Every command validates inputs (`parse_session_uuid`), resolves `session_id` to a `PathBuf`, and offloads synchronous `git2` execution onto Tauri's blocking thread pool via `tauri::async_runtime::spawn_blocking` (`run_blocking` and `with_open_repository`).
- **Structured Error Boundary (`src-tauri/src/error.rs`)**: Converts `CoreError` into `AppError { code: ErrorCode, message: String }` so the frontend always receives deterministic JSON error objects rather than raw strings or panics.

### Layer 3: React 19 + TypeScript Frontend (`src/`)

The frontend (`react` `19.3.1`, `typescript` `6.0.3`, `vite` `8.4.6`) isolates all Tauri runtime coupling behind `RepoLensApi`:

- **IPC Boundary (`src/services/tauriClient.ts`)**: Exposes `tauriRepoLensApi` implementing `RepoLensApi`. Every method invokes `assertTauriRuntime()` (`isTauri()`), preventing silent failures when opened in a standalone browser.
- **Type Contract (`src/types/repository.ts`)**: Mirrors every `repolens-core` and `src-tauri` DTO in camelCase TypeScript interfaces, plus `isAppError` and `normalizeAppError`.
- **Workspace State & Multi-Tab Orchestration (`src/app/App.tsx`)**: Manages multiple open repository sessions (`SessionTab[]`) via `workspaceReducer`, coordinates lazy loading of commit inspections (`CommitDetail` + `CommitDiff`) and analytics (`ContributorAnalytics`), and persists up to 8 recent repositories (`MAX_RECENT`) in `localStorage` (`src/features/repository/recentRepositories.ts`).
- **Feature Modules**:
  - `src/features/repository/`: `WelcomeView`, `WorkspaceHeader`, `ReferencesSidebar`, `CommitWorkspaceView`, `CommitHistoryList`, `CommitDetailPanel`
  - `src/features/graph/`: `layout.ts` (coordinate projection, Bezier/elbow path builder, viewport math) and `CommitGraphCanvas.tsx` (virtualized interactive SVG canvas)
  - `src/features/inspection/`: `DiffViewer.tsx` (collapsible file diff cards, hunk tables, truncation banners)
  - `src/features/overview/`: `RepositoryOverviewView.tsx`
  - `src/features/compare/`: `BranchComparisonView.tsx`
  - `src/features/analytics/`: `ContributorAnalyticsView.tsx`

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

---

## 3. Security Boundaries & Safeguards

RepoLens operates under a **strict local-only, read-only threat model**:

1. **Zero Git Mutations & Zero Network Access**:
   - `crates/repolens-core` opens repositories only to read references, commits, trees, blobs, and diffs. It never writes objects, updates refs, modifies the index/working tree, or runs external `git` subprocesses in production code.
   - `git2` is configured with `default-features = false`, omitting built-in libgit2 network transport layers.
2. **Minimal Tauri Capability Scoping (`src-tauri/capabilities/default.json`)**:
   - Permissions are restricted solely to window `"main"` with `["core:default", "dialog:allow-open"]`.
   - No `fs`, `shell`, `http`, or process-spawning capabilities are granted to the WebView.
3. **Content Security Policy (`src-tauri/tauri.conf.json`)**:
   - Enforces `"default-src 'self'; base-uri 'self'; object-src 'none'; style-src 'self' 'unsafe-inline'; img-src 'self' asset: http://asset.localhost data:; font-src 'self' data:"`, blocking remote scripts, frames, and network fetches from the WebView.
4. **Opaque Session UUID Indirection**:
   - Except for `open_repository`, no IPC command accepts a filesystem path from the frontend. All subsequent queries pass an opaque UUID v4 `sessionId`, validated via `Uuid::parse_str` and resolved through `RepositorySessionRegistry`. Closed or unknown UUIDs fail immediately with `ErrorCode::RepositoryNotFound`.
5. **Path Validation & Canonicalization (`crates/repolens-core/src/repository/loader.rs`)**:
   - `open_repository_at` checks `std::fs::metadata(path)` and requires `metadata.is_dir()` before invoking `git2::Repository::discover`.
   - `canonicalize_clean_path` resolves symlinks/relative segments via `std::fs::canonicalize` and strips Windows verbatim prefixes (`\\?\UNC\` -> `\\...`, `\\?\` -> drive path) so paths remain canonical and cross-platform clean.
6. **Sanitized Errors & Bounded Resource Consumption**:
   - `CoreError::from_git_open` and `CoreError::from_git_operation` map raw `git2::Error` codes into safe `CoreError` / `AppError` payloads without leaking arbitrary internal stack traces.
   - Every traversal, unified diff, blob inspection, reference comparison, and analytics diff pass is governed by explicit upper bounds (`MAX_HISTORY_LIMIT`, `MAX_DIFF_FILES`, `MAX_DIFF_LINES`, `MAX_DIFF_BYTES`, `MAX_INSPECTABLE_BLOB_BYTES`, `MAX_COMPARE_COMMIT_LIMIT`, `MAX_COMPARE_DIFF_FILES`, `MAX_ANALYTICS_DIFF_COMMITS`) to prevent memory exhaustion on massive repositories or giant binary/generated blobs.
