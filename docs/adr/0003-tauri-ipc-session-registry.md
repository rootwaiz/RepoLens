# ADR-0003: Tauri v2 IPC Session Registry & `spawn_blocking` Execution Model

## Status
Accepted (`v0.1.0`)

## Context
RepoLens supports opening multiple local Git repositories simultaneously in workspace tabs while keeping the Tauri WebView responsive and upholding least-privilege desktop security boundaries. Furthermore, `git2::Repository` performs synchronous filesystem/ODB I/O and is `!Sync`, making it unsafe to share directly across async Tokio tasks without locking or blocking the async executor.

## Decision
Adopt an opaque session-registry pattern paired with per-command `spawn_blocking` execution in `src-tauri`:
1. **`AppState` & `RepositorySessionRegistry` (`src-tauri/src/state/sessions.rs`)**:
   - Store active sessions in `RwLock<HashMap<Uuid, RepositorySessionEntry>>`, mapping generated `Uuid` v4 handles to `{ id, canonical_path: PathBuf, name }`—never storing raw `git2::Repository` instances in shared state.
   - `open_repository` validates and canonicalizes the directory on a blocking thread, computes initial `RepositorySummary`, and registers `(canonical_path, name)`—deduplicating and reusing any existing `Uuid` for the same canonical path.
   - All subsequent 9 commands accept `sessionId: String` rather than filesystem paths, validate the UUID (`parse_session_uuid`), resolve `canonical_path` under a brief read lock, and drop the lock before executing work.
2. **Blocking Thread Pool Offloading (`run_blocking` / `with_open_repository`)**:
   - Every repository and inspection command runs inside `tauri::async_runtime::spawn_blocking`, opening a fresh `OpenedRepository` via `open_repository_at(&canonical_path)` and converting `CoreError` to structured `AppError { code: ErrorCode, message }` (`src-tauri/src/error.rs`).
3. **Minimal Tauri Capabilities (`src-tauri/capabilities/default.json`)**:
   - Restrict window `"main"` strictly to `"core:default"` and `"dialog:allow-open"`, paired with a strict CSP in `src-tauri/tauri.conf.json`.

## Consequences
### Positive
- **No async runtime starvation**: Heavy revwalks, tree diffs, and contributor analytics execute on Tauri's blocking pool without stalling IPC dispatch or WebView frames.
- **Parallelism per repository**: Concurrent commands for the same repository (e.g., `get_commit_history` + `get_commit_graph`, or `get_commit_detail` + `get_commit_diff`) run concurrently without contending on a single `Mutex<git2::Repository>`.
- **Automatic freshness**: External changes to `.git` (new commits, branch updates) are picked up cleanly on refresh without stale libgit2 caches.
- **Narrow IPC trust surface**: Once opened, frontend components hold only an opaque UUID; closed sessions immediately return `ErrorCode::RepositoryNotFound`, and capabilities grant zero direct filesystem or shell permissions to the WebView.

### Trade-offs
- **Per-call `Repository::discover` overhead**: Each IPC command incurs a small repository open/canonicalize step (~sub-millisecond on local SSDs). Acceptable given the coarse granularity of user-driven IPC commands and client-side inspection caching in `App.tsx`.
- **In-memory session registry**: Sessions exist only for the app process lifetime; persisted session restoration relies on `recentRepositories.ts` (`localStorage`) calling `open_repository` again on demand.

## Alternatives Considered
1. **Storing `Arc<Mutex<git2::Repository>>` inside `AppState`**: Rejected because a single mutex serializes parallel frontend requests (`history` + `graph`, `detail` + `diff`) and risks stale libgit2 state when the repo changes on disk.
2. **Passing raw filesystem `path` on every IPC command**: Rejected to avoid repeating arbitrary path input across 9 commands and to give closed tabs deterministic lifecycle invalidation (`RepositoryNotFound`).
3. **Granting `@tauri-apps/plugin-fs` capabilities directly to the frontend**: Rejected to preserve the strict boundary where only `repolens-core` touches local repository files.
