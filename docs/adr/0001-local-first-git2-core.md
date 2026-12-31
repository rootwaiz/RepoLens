# ADR-0001: Local-First Pure `git2` Core Engine (`crates/repolens-core`)

## Status
Accepted (`v0.1.0`)

## Context
RepoLens inspects local Git repositories—potentially large histories with thousands of commits, binary blobs, shallow boundaries, and cross-platform filesystem paths (Windows, macOS, Linux). The inspection engine needed to:
- Remain completely decoupled from desktop runtime (`tauri`) and UI (`react`) concerns so domain logic can be tested directly and reused across interfaces.
- Guarantee strict read-only local access without spawning external `git` child processes for routine queries or introducing network transport attack surface.
- Enforce deterministic memory and latency limits regardless of repository scale.

## Decision
Isolate all Git inspection, traversal, graph layout, diff computation, reference comparison, and contributor analytics inside a standalone library crate, `crates/repolens-core`:
- Link directly against libgit2 via `git2 = { version = "0.22", default-features = false }`, omitting HTTP/HTTPS/SSH transport features.
- Keep `repolens-core` dependencies minimal (`git2`, `serde`, `thiserror`; `tempfile` only in `[dev-dependencies]`).
- Perform zero repository mutations (no index writes, ref updates, checkouts, or object writes).
- Expose owned, `#[serde(rename_all = "camelCase")]` DTOs and a machine-readable `ErrorCode` enum alongside `CoreError`, plus explicit safeguard constants (`DEFAULT_*` and `MAX_*` caps for history, diffs, blob reads, comparisons, and analytics).
- Normalize opened repository paths through `canonicalize_clean_path` to resolve symlinks/subdirectories and strip Windows `\\?\` / `\\?\UNC\` verbatim prefixes cleanly.

## Consequences
### Positive
- **Zero subprocess overhead**: Direct in-process ODB/tree/revwalk calls eliminate shell quoting bugs, PATH resolution failures, and per-query process spawn latency—especially significant on Windows.
- **Independent testability**: Core invariants and edge cases (shallow clones, renames, binary files, cycles) run fast under `cargo test -p repolens-core` without booting Tauri or WebView.
- **Portable core**: A future CLI, server, or alternate GUI can consume `repolens-core` directly without pulling in Tauri.
- **Predictable memory**: Header-first blob checks (`MAX_INSPECTABLE_BLOB_BYTES`) and bounded diff/history caps prevent OOMs on giant assets or monorepos.

### Trade-offs
- **libgit2 structural constraints**: `git2::Repository` is `!Sync`, requiring callers (such as `src-tauri` `spawn_blocking` tasks) to open lightweight repository handles per blocking task rather than sharing one instance across threads.
- **Shallow clone semantics**: libgit2 reports shallow boundary commits as having zero parents (`commit.parent_count() == 0`) while raw commit headers still contain `parent <oid>`; `repolens-core` compensates explicitly via `find_shallow_missing_parent` (`crates/repolens-core/src/git/diff.rs`) to surface `ErrorCode::DiffUnavailable` rather than misleadingly diffing shallow tips against an empty tree.

## Alternatives Considered
1. **Spawning the `git` CLI subprocess**: Rejected due to fragile stdout parsing, OS process-spawn overhead on Windows, localization/config interference, and reliance on a user-installed `git` binary.
2. **Embedding `git2` logic inside `src-tauri` command handlers**: Rejected because coupling domain traversal with Tauri `State` and IPC types slows down tests and prevents clean architectural separation.
3. **Pure JavaScript / Node Git libraries**: Rejected due to substantially slower native object parsing, weaker memory control, and reliance on Node runtime sidecars.
