# Security Policy

## Supported Versions

| Version | Supported |
|---|---|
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

### 4. Path Canonicalization & UUID Session Isolation

- When opening a repository (`open_repository`), `crates/repolens-core/src/repository/loader.rs` validates that the target path exists and is a directory, discovers the Git repository root via `git2::Repository::discover`, and canonicalizes the path with `canonicalize_clean_path` (stripping Windows `\\?\` and `\\?\UNC\` verbatim prefixes cleanly).
- `src-tauri/src/state/sessions.rs` (`RepositorySessionRegistry`) maps each opened canonical `PathBuf` to a random UUID v4 session identifier (`Uuid::new_v4()`).
- All subsequent IPC commands (`get_repository_summary`, `get_references`, `get_commit_history`, `get_commit_graph`, `get_commit_detail`, `get_commit_diff`, `compare_references`, `get_contributor_analytics`, `close_repository`) accept only the opaque UUID session handle rather than arbitrary filesystem paths, and reject unknown or closed sessions with `ErrorCode::RepositoryNotFound`.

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

- The Welcome screen stores up to 8 recently opened repository entries (`name`, `path`, `lastOpenedAt`) in the WebView's local storage (`repolens.recentRepos.v1`), which can be cleared entry-by-entry from the UI. No telemetry or analytics are transmitted externally.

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
- Your operating system, architecture, and RepoLens version (`0.1.0` or commit hash).

We appreciate responsible disclosure and will acknowledge valid reports, work on a fix, and credit reporters (unless anonymity is requested) once a patched release is available.
