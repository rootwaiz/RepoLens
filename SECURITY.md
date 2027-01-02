# Security Policy

## Supported Versions

| Version | Supported |
|---|---|
| `0.3.x` | Yes |
| `0.2.x` | Yes |
| `0.1.x` | Yes |

---

## Security Model & Threat Boundaries

RepoLens is engineered as a **local-first, read-only desktop application** for inspecting Git repositories on your machine. Its core security controls are built directly into the Rust workspace and Tauri configuration:

### 1. Offline-Only `git2` Configuration (Zero Network Transport)

- In the workspace `Cargo.toml`, `git2` is configured with `default-features = false`:
  ```toml
  git2 = { version = "0.22", default-features = false }
  ```
- Network transport features (HTTPS, SSH, remote fetch/push) are disabled at compile time.
- RepoLens never spawns `git` subprocesses (`Command::new("git")` is prohibited) and does not transmit repository contents, commit metadata, or analytics over the network.

### 2. Strict Read-Only Repository Operations

- `crates/repolens-core` only invokes read-only Git operations (repository discovery, `HEAD` and reference inspection, `revwalk` traversal, object/blob reads, merge-base lookup, and tree-to-tree diffs).
- RepoLens never creates commits, modifies branches or tags, checks out files, writes to the working tree or Git index, or alters `.git/config`.

### 3. Minimal Tauri Capabilities & Content Security Policy

- **`src-tauri/capabilities/default.json`** grants only the minimal permissions required for the `main` window:
  - `core:default`
  - `dialog:allow-open` (native directory selection dialog)
- No filesystem write capabilities, shell execution plugins, or unrestricted HTTP plugins are enabled.
- **`src-tauri/tauri.conf.json`** enforces a restrictive Content Security Policy (CSP) anchored to `default-src 'self'` and local bundle assets (`style-src 'self' 'unsafe-inline'`, local `asset:`/`data:` images and fonts), blocking external script execution and remote origins.

### 4. Path Canonicalization, UUID Session Isolation & Operation Registry

- When opening a repository (`open_repository`), `crates/repolens-core/src/repository/loader.rs` validates that the target path exists and is a directory, discovers the Git repository root via `git2::Repository::discover`, and canonicalizes the path with `canonicalize_clean_path` (stripping Windows `\\?\` and `\\?\UNC\` verbatim prefixes cleanly).
- `src-tauri/src/state/sessions.rs` (`RepositorySessionRegistry`) maps each opened canonical `PathBuf` to a random UUID v4 session identifier (`Uuid::new_v4()`).
- All subsequent session-scoped IPC commands (`get_repository_summary`, `get_references`, `get_commit_history`, `get_commit_graph`, `get_commit_detail`, `get_commit_diff`, `compare_references`, `get_contributor_analytics`, `get_cache_status`, `close_repository`), as well as repository-scoped `clear_repository_cache` calls (`clearAll` unset or `false`), accept only the opaque UUID session handle rather than arbitrary filesystem paths, and reject unknown or closed sessions with `ErrorCode::RepositoryNotFound`. (`clear_repository_cache` with `clearAll: true` clears the local SQLite cache store globally and still validates any optionally supplied `sessionId`.)
- `cancel_repository_operation` cancels active background tasks by `operationId` or `sessionId` (validating the UUID whenever `sessionId` is supplied, and rejecting calls that omit both identifiers with `ErrorCode::InvalidRepository`). Cooperative cancellation propagates via `src-tauri/src/state/operations.rs` (`OperationRegistry` + RAII `OperationGuard`) and `crates/repolens-core/src/progress.rs` (`CancellationFlag`), returning `ErrorCode::OperationCancelled` cleanly without leaking entries or blocking concurrent repository sessions (`spawn_blocking` per task, lock-free across `.await`); `close_repository` cancels all active operations for the closed session.
- **Cursor Integrity Token (`HistoryCursor`):** The `"rlc1:"` pagination token emitted in `nextCursor` is a local integrity-scoped pagination state bound to `repo_fingerprint` + `scope_hash` (not a security, authentication, or authorization credential). `HistoryCursor::decode` strictly validates the `"rlc1:"` prefix, URL-safe base64 encoding, `version == 1`, and non-empty `fingerprint`/`scopeHash`, while `read_commit_history` automatically invalidates mismatched or stale cursors (`cursorStale: true`) and restarts safely at offset `0`.

### 5. Bounded Resource Safeguards (DoS / Memory Exhaustion Defense)

Untrusted or massive repositories (e.g., large monorepos, huge binary blobs, or generated commits) are strictly bounded inside `crates/repolens-core`:

- **Commit History (`models/commit.rs`)**: `DEFAULT_HISTORY_LIMIT = 2,000`, hard upper bound `MAX_HISTORY_LIMIT = 50,000` (returns `ErrorCode::HistoryLimitReached` if exceeded).
- **Commit Detail & Unified Diffs (`models/diff.rs`, `git/diff.rs`)**:
  - Defaults: `DEFAULT_MAX_DIFF_FILES = 200`, `DEFAULT_MAX_DIFF_LINES = 20,000`, `DEFAULT_MAX_DIFF_BYTES = 2 MiB`.
  - Per-file caps: `DEFAULT_MAX_FILE_DIFF_LINES = 4,000`, `DEFAULT_MAX_FILE_DIFF_BYTES = 512 KiB`.
  - Hard upper clamps: `MAX_DIFF_FILES = 1,000`, `MAX_DIFF_LINES = 100,000`, `MAX_DIFF_BYTES = 8 MiB`.
  - Inspectable blob guard: `MAX_INSPECTABLE_BLOB_BYTES = 1 MiB` (checked via `odb.read_header` before loading full blobs into memory), plus binary file detection and bounded rename detection (`RENAME_DETECTION_MAX_DELTAS = 500`, `RENAME_DETECTION_LIMIT = 200`).
- **Reference Comparison (`models/comparison.rs`)**: `DEFAULT_COMPARE_COMMIT_LIMIT = 200` (clamped to `MAX_COMPARE_COMMIT_LIMIT = 2,000`), `DEFAULT_COMPARE_DIFF_FILES = 200` (clamped to `MAX_COMPARE_DIFF_FILES = 1,000`).
- **Contributor Analytics (`models/analytics.rs`)**: `DEFAULT_ANALYTICS_LIMIT = 2,000` (bounded by `MAX_HISTORY_LIMIT`), `DEFAULT_ANALYTICS_MAX_DIFF_COMMITS = 200` (clamped to `MAX_ANALYTICS_DIFF_COMMITS = 500`), and `MAX_ANALYTICS_DELTAS_PER_COMMIT = 500`.

### 6. Local Storage Footprint

- **WebView recent repositories (`localStorage`)**: The Welcome screen stores up to 8 recently opened repository entries (`name`, `path`, `lastOpenedAt`) in the WebView's local storage (`repolens.recentRepos.v1`), which can be cleared entry-by-entry from the UI.
- **Persistent SQLite local cache (`repolens-cache.sqlite3`)**: For faster warm reopens, RepoLens stores serialized commit history and contributor analytics snapshots in `repolens-cache.sqlite3` inside the OS user-scoped local application cache directory (`app.path().app_cache_dir()`), powered by `rusqlite` `0.44` (`default-features = false, features = ["bundled"]`).
  - **Unencrypted local storage**: Cached commit metadata and analytics in `repolens-cache.sqlite3` are stored **unencrypted** on disk and rely on OS user directory permissions for confidentiality.
  - **Zero `.git` writes & no source blob caching**: RepoLens writes zero files inside `.git` or opened repository directories, and raw repository source trees, working-tree files, and file blobs are **not** cached.
  - **Parameterized SQL & diagnostic redaction**: All cache queries use parameterized SQL (`rusqlite::params!`), and status diagnostics (`RepositoryCacheStatus.lastError`) redact database paths, parent directories, environment directory paths, and path-like tokens.
  - **SQLite transaction & cancellation safety**: Aborted or cancelled indexing runs roll back uncommitted snapshot transactions and record `'cancelled'` (`commit_count = NULL`) in `indexing_runs` rather than `'completed'`, and `cursor_stale` fallback responses are never persisted as normal cached pages.
  - **User control**: Cached snapshots are bounded (`64 MiB` / `128` entries / `16 MiB` max entry) and can be cleared per repository or globally from the UI (`clear_repository_cache`)—triggering live Git recomputation on demand—or by removing `repolens-cache.sqlite3` from the OS cache directory.
- No telemetry or analytics are transmitted externally.

---

## Reporting a Vulnerability

If you discover a security vulnerability in RepoLens (for example, a crash or memory safety issue when parsing malformed Git objects, a Tauri IPC/capability bypass, or a rendering injection bug in commit/diff metadata):

1. **Please do not disclose it in a public GitHub issue or pull request.**
2. Report it privately through **GitHub Security Advisories** on the repository:
   - [https://github.com/rootwaiz/RepoLens/security/advisories/new](https://github.com/rootwaiz/RepoLens/security/advisories/new)
3. If private advisories are unavailable, contact the project maintainer **Waiz** ([@rootwaiz](https://github.com/rootwaiz)) via GitHub before sharing details publicly.

When submitting a report, please include:

- A clear description of the vulnerability and its potential impact.
- Step-by-step reproduction instructions (and a minimal synthetic Git repository or test fixture if applicable).
- Your operating system, architecture, and RepoLens version (`0.3.0` or commit hash).

We appreciate responsible disclosure and will acknowledge valid reports, work on a fix, and credit reporters (unless anonymity is requested) once a patched release is available.
