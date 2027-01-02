# Contributing to RepoLens

This guide covers repository structure, cross-layer extension workflows, Rust/TypeScript standards, and RepoLens's three-tier testing suite.

---

## 1. Repository & Module Layout

```text
RepoLens/
├── Cargo.toml                     # Cargo workspace: crates/repolens-core, src-tauri
├── package.json                   # Frontend dependencies & pnpm scripts
├── tsconfig.json                  # Strict TypeScript 6 compiler settings
├── eslint.config.js               # ESLint 10 + typescript-eslint + react-hooks
├── vite.config.ts                 # Vite 8 + Vitest 5 + jsdom build & test configuration
├── crates/
│   └── repolens-core/             # Layer 1: Pure git2 + SQLite cache domain engine (no Tauri/UI deps)
│       ├── src/
│       │   ├── lib.rs             # Public crate exports
│       │   ├── errors.rs          # CoreError & ErrorCode (11 variants)
│       │   ├── progress.rs        # CancellationFlag, OperationStage, OperationProgress & OperationMonitor
│       │   ├── cache/             # SqliteCache, SHA-256 fingerprint invalidation, WAL & LRU eviction
│       │   ├── repository/        # loader.rs (open_repository_at, resolve_head, canonicalize_clean_path)
│       │   ├── models/            # Serializable DTOs (incl. HistoryCursor) & bounded safeguard constants
│       │   └── git/               # references, history, graph, diff, comparison, analytics
│       ├── examples/
│       │   └── bench_repolens.rs  # Zero-dependency multi-scale Rust core benchmark runner
│       └── tests/                 # Tier 1 Rust integration tests (8 integration suites + common/mod.rs fixtures)
├── src-tauri/                     # Layer 2: Tauri v2 desktop runtime shell
│   ├── capabilities/default.json  # Minimal window permissions (core:default, dialog:allow-open)
│   ├── tauri.conf.json            # Window config, CSP, bundle metadata
│   └── src/
│       ├── main.rs                # Desktop binary entrypoint
│       ├── lib.rs                 # configure_builder, run(), Tier 2 tauri::test suite (13 IPC commands)
│       ├── error.rs               # AppError IPC wrapper
│       ├── state/
│       │   ├── mod.rs             # State re-exports
│       │   ├── sessions.rs        # AppState, RepositorySessionRegistry & SqliteCache handle
│       │   └── operations.rs      # OperationRegistry & RAII OperationGuard (instance-tracked cancellation)
│       └── commands/              # mod.rs (run_controlled_repository_task), repository.rs & inspection.rs IPC handlers
├── src/                           # Layer 3: React 19 + TypeScript UI
│   ├── types/repository.ts        # TS DTO mirrors & AppError helpers
│   ├── services/tauriClient.ts    # RepoLensApi interface & tauriRepoLensApi (13 IPC commands + progress listener)
│   ├── app/                       # App.tsx (workspaceReducer, multi-tab & operation state) & App.css
│   ├── components/                # Shared ErrorBanner & StatusBadge
│   ├── features/                  # overview, repository, graph (EDGE_BUCKET_SIZE = 32 virtualization), inspection, compare, analytics
│   └── styles/tokens.css          # Theme CSS tokens
└── tests/                         # Tier 3 Vitest + React Testing Library suite (10 test files)
```

---

## 2. Adding a Vertical Feature (Core -> IPC -> UI)

Every repository capability flows vertically across all three layers without skipping boundaries:

### Step 1: Core Model & Engine (`crates/repolens-core`)
1. Define owned, serializable request/response structs and bounded constants in `crates/repolens-core/src/models/<domain>.rs` using `#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]` and `#[serde(rename_all = "camelCase")]` (add `default` on option structs so partial JSON from the frontend deserializes cleanly).
2. Re-export the new DTOs and constants in `crates/repolens-core/src/models/mod.rs` and `crates/repolens-core/src/lib.rs`.
3. Implement the pure `git2` query function in `crates/repolens-core/src/git/<domain>.rs`, accepting `&Repository` or `&OpenedRepository` and returning `Result<T, CoreError>`. For potentially long-running traversals or diffs, expose a `*_with_control` variant accepting `Option<&CancellationFlag>` and `Option<&(dyn Fn(OperationProgress) + Send + Sync)>` backed by `OperationMonitor` (`crates/repolens-core/src/progress.rs`). Re-export it from `git/mod.rs` and `lib.rs`.
4. Add integration tests in `crates/repolens-core/tests/` covering normal paths, boundary limits, shallow clones, cancellation/progress, and invalid inputs.

### Step 2: Tauri IPC Command (`src-tauri`)
1. Add an `async fn` annotated with `#[tauri::command]` in `src-tauri/src/commands/repository.rs` or `inspection.rs`.
2. Parse `session_id` via `parse_session_uuid`, resolve `canonical_path` from `state.sessions.resolve_path(uuid)`, and run the blocking `repolens_core` call inside `tauri::async_runtime::spawn_blocking` (reusing `run_controlled_repository_task` for cancellable/progress-emitting commands backed by `OperationRegistry` in `src-tauri/src/state/operations.rs`, or `run_blocking` / `with_open_repository`).
3. Register the command inside `tauri::generate_handler![...]` in `configure_common_builder` (`src-tauri/src/lib.rs`).
4. Add an end-to-end IPC roundtrip test case in `src-tauri/src/lib.rs` using `build_mock_app()` and `tauri::test::get_ipc_response`.

### Step 3: Frontend Contract & View (`src/`)
1. Mirror the Rust DTOs in `src/types/repository.ts` using matching camelCase property names.
2. Add the method signature to `RepoLensApi` and implement it in `tauriRepoLensApi` (`src/services/tauriClient.ts`), calling `assertTauriRuntime()` and `invoke(...)` (passing `options ?? null` and `operationId ?? null` for optional Rust parameters).
3. Wire state updates, sequence-number race protection, per-session operation progress/cancellation tracking, and cache invalidation in `src/app/App.tsx` (or a feature component under `src/features/`).
4. Add mocked `RepoLensApi` unit/component tests under `tests/`.

---

## 3. Coding Standards

### 3.1 Rust Standards (`crates/repolens-core` & `src-tauri`)

- **Zero `.unwrap()` or `.expect()` in production code**: Propagate failures with `?`, `.map_err(...)`, `ok_or_else(...)`, or explicit fallback handling. Reserve `.unwrap()` / `.expect()` strictly for `#[cfg(test)]` and `tests/`. (Note: `src-tauri/src/lib.rs::run()` uses `.unwrap_or_else(|err| { eprintln!(...); std::process::exit(1); })` on fatal startup failure.)
- **Explicit error mapping**: Translate `git2::Error` via `CoreError::from_git_open` / `CoreError::from_git_operation` (or targeted `CoreError::DiffUnavailable` / `CommitNotFound` / `ReferenceNotFound`), never exposing raw OS/libgit2 debug dumps or panics across IPC.
- **No blocking on async threads**: Always wrap `open_repository_at` and `git2` queries inside `tauri::async_runtime::spawn_blocking`. Never store `git2::Repository` in `AppState` or hold `RwLock` guards across `.await`.
- **Cross-platform filesystem safety**: Always build paths with `std::path::Path` / `PathBuf` rather than hardcoded `/` or `\\` string concatenation. Use `canonicalize_clean_path` when returning paths to the UI so Windows verbatim prefixes (`\\?\` and `\\?\UNC\`) are stripped cleanly.
- **Bounded operations**: Enforce explicit upper limits (`MAX_*`) and blob/delta caps on every traversal, diff, comparison, and analytics computation.
- **Strict crate separation**: Never add `tauri`, `tokio`, or UI crates as dependencies of `repolens-core`.

### 3.2 TypeScript & React Standards (`src/`)

- **Strict compiler compliance (`tsconfig.json`)**:
  - `strict: true`
  - `noUnusedLocals: true`
  - `noUnusedParameters: true`
  - `noFallthroughCasesInSwitch: true`
  - `noUncheckedIndexedAccess: true` (guard array/index lookups before access)
- **ESLint rules (`eslint.config.js`)**: Zero errors/warnings under `@eslint/js`, `typescript-eslint` recommended, and `eslint-plugin-react-hooks` (`@typescript-eslint/no-unused-vars` allows `_`-prefixed parameters).
- **Serde symmetry**: Keep TypeScript property names and enum string literals (`'localBranch'`, `'attached'`, `'firstParent'`, etc.) identical to Rust's `#[serde(rename_all = "camelCase")]` output.
- **Race-safe async effects**: Guard asynchronous `RepoLensApi` requests with monotonic sequence refs (`*SeqRef`) and clean up stale state on session close.
- **Testability via `RepoLensApi` injection**: Accept `api?: RepoLensApi` (defaulting to `tauriRepoLensApi`, as in `App`) or pure DTO props so React components can be verified in jsdom without requiring a native Tauri window.

---

## 4. Three-Tier Testing Architecture

RepoLens verifies correctness across all three architectural boundaries independently:

### Tier 1: Core Engine Integration Tests & Multi-Scale Benchmarks (`crates/repolens-core/`)

Real local Git repositories built per test inside isolated `tempfile::TempDir` directories across **8 integration suites** (plus shared deterministic multi-scale fixture helpers in `tests/common/mod.rs`):

- `tests/common/mod.rs`: Deterministic SplitMix64 + `git2` `mempack` + `Indexer` synthetic Git fixture generator (`SyntheticScale`: `Small100`, `Small500`, `Medium2k`, `Large10k`, `Stress50k`, `Custom(usize)`), multi-branch/merge/tag/orphan topology builder, `verify_synthetic_repo_sanity`, and smoke unit tests.
- `tests/repository_integration.rs`: Discovery from nested subdirectories, bare repositories, unborn/detached HEAD, reference sorting, and `HistoryOptions` limits/filters.
- `tests/graph_integration.rs`: Topological normalization, mainline continuity, Octopus/multi-branch merges, crossing minimization, boundary stubs, and structural `assert_graph_invariants`.
- `tests/edge_cases.rs`: Shallow clones (`git clone --depth 1`), annotated tags, non-UTF-8/empty messages, and Windows verbatim prefix cleaning.
- `tests/phase3_integration.rs`: `inspect_commit_detail`, `compute_commit_diff` (binary, rename, typechange, empty, root, merge, byte/line/file truncation, shallow boundary `DiffUnavailable`), `compare_references`, and `compute_contributor_analytics` (UTC day/month bucketing, identity normalization, bounded line stats).
- `tests/cache_integration.rs`: Persistent SQLite cache hits across sessions, zero files created inside `.git`, SHA-256 fingerprint invalidation, `bypass_cache`, `clear_repository` / `clear_all`, cross-table LRU eviction, corrupt/locked/read-only/schema-drift auto-healing & fallback, `schema_migrations` & `indexing_runs` lifecycle, and moved/copied repo isolation.
- `tests/pagination_integration.rs`: Multi-branch offset/limit commit pagination, `hasMore`/`nextOffset` truthfulness, continuous graph lane continuity across merged pages, and `MAX_HISTORY_LIMIT` (`50,000`) boundary clamping.
- `tests/insights_integration.rs`: `TemporalCadence` UTC weekday/hour bucketing (epoch, leap day, pre-1970 timestamps, tie-breaking), `RepositoryHotspots` top files/extensions ranking (no-extension, binary, huge, deleted, renamed), and delta/hotspot truncation truthfulness.
- `tests/v03_cursor_cancel_integration.rs`: `"rlc1:"` `HistoryCursor` pagination & `merge_commit_history_pages` boundary resolution, `MAX_CURSOR_FRONTIER_OIDS` (`128`) truncation, stale-cursor auto-invalidation on fingerprint/scope/`last_oid` changes, skipping SQLite writes on stale-cursor responses, malformed cursor errors (`ErrorCode::UnsupportedRepositoryState`), cooperative mid-operation cancellation (`ErrorCode::OperationCancelled`), throttled `OperationProgress` (honest `total: None` during `revwalk`), and SQLite `indexing_runs` `'cancelled'` rollback/retention safety.

Run Tier 1 tests and the reproducible Rust core benchmark suite (`examples/bench_repolens.rs`):
```powershell
cargo test -p repolens-core
cargo run --release -p repolens-core --example bench_repolens
# Optional: include 50,000-commit stress scale and synthetic topology sanity checks:
cargo run --release -p repolens-core --example bench_repolens -- --stress --verify
```

### Tier 2: Tauri IPC, Operation Registry & Session Tests (`src-tauri/src/`)

Combines unit tests and full in-process Tauri IPC testing without launching a GUI window (**18 tests** across `src-tauri/src/`):

- `src-tauri/src/state/sessions.rs`: `RepositorySessionRegistry` registration, canonical-path session reuse, lookup, removal, and `AppState` cache directory configuration.
- `src-tauri/src/state/operations.rs`: `OperationRegistry` (`(Option<Uuid>, String)` session-isolated composite keys), single-op and session-wide cancellation, and RAII `OperationGuard` cleanup on scope exit, panic unwind, and shared multi-guard batches (`instances: Vec<u64>`).
- `src-tauri/src/commands/repository.rs`: Session open/reopen pipelines, UUID parsing, and `CoreError` -> `AppError` conversion.
- `src-tauri/src/lib.rs`: Full `tauri::test::mock_builder()` harness (`build_mock_app()`, `tauri::test::get_ipc_response`) exercising real `#[tauri::command]` serialization, `#[serde(default)]` partial JSON options, `AppState`, capabilities context, and error responses for all **13 IPC commands** (`open_repository`, `close_repository`, `cancel_repository_operation`, `get_repository_summary`, `get_references`, `get_commit_history`, `get_commit_graph`, `get_commit_detail`, `get_commit_diff`, `compare_references`, `get_contributor_analytics`, `get_cache_status`, `clear_repository_cache`), including cache lifecycle/bypass/invalidation, offset & `"rlc1:"` cursor pagination, stale-cursor reset, live `"repolens://operation-progress"` event emission (`app.listen(...)` on `MockRuntime`), cooperative cancellation (`OperationCancelled`), multi-session non-blocking concurrency, insights, shallow-clone edge cases, and fallback when `cache_dir` is `None`.

Run Tier 2 tests (or full Cargo workspace):
```powershell
cargo test -p repolens
cargo test --workspace
```

### Tier 3: Frontend Unit, Virtualization & Component Tests (`tests/`)

Powered by Vitest (`environment: 'jsdom'`), `@testing-library/react`, and `@testing-library/jest-dom` (`src/test/setup.ts`) across **10 test files (77 tests)**:

- `tests/accessibilityPolish.test.tsx`: Skip-link (`#main-content`) and semantic landmarks, `aria-controls`/`aria-labelledby` tablist keyboard navigation, stateful `aria-pressed`/SVG titles, and 30-entry LRU inspection cache eviction.
- `tests/app.test.tsx`: Full `App` multi-session workspace lifecycle with mocked `RepoLensApi`, error banners, recent repositories, filtering, and switching views.
- `tests/graphLayout.test.ts`: Pure `layout.ts` geometry, Bezier/elbow/boundary SVG paths, zoom anchoring, fit viewport, and `sliceVisibleGraph` virtualization bounds.
- `tests/graphPerf.test.tsx`: `EDGE_BUCKET_SIZE = 32` bucket-indexed vs brute-force slicing equivalence and surrogate-pair width parity, `computeGraphLayout` (2k/10k) and 100-step `sliceVisibleGraph` micro-benchmarks, `CommitGraphCanvas` 10k jsdom virtualization (`<= 60` nodes, `<= 150` edges), memoized sub-row pan DOM identity, RAF drag throttling, `O(1)` keyboard navigation, and 2k -> 4k incremental growth viewport preservation.
- `tests/graphView.test.tsx`: Interactive `CommitGraphCanvas` wheel zoom/pan, pointer drag suppression, keyboard arrow/Home/End navigation, and match jumping.
- `tests/inspectionDiff.test.tsx`: `CommitDetailPanel` tabs, parent navigation, `DiffViewer` hunk rendering, expand/collapse controls, and truncation banners.
- `tests/v02Features.test.tsx`: `v0.2.0` cache status/clear/bypass workflows, paginated history `Load More Commits` + continuous graph sync, `TemporalCadence` / `RepositoryHotspots` UI, race guards, per-tab error isolation, drift recovery, and window-limit consistency.
- `tests/v03Features.test.tsx`: `"rlc1:"` `nextCursor` pagination & deduplication, `cursorStale` page-1 reload preserving `selectedCommitOid`, measurable progress readouts (`total: null` vs `total > 0` vs `0` with zero fake percentages), cooperative cancellation + retry + close cancellation across Refresh/Load More/Analytics, and strict multi-tab progress/cancellation isolation.
- `tests/versionConsistency.test.ts`: Fails loudly if the `0.3.0` version drifts across `Cargo.toml`, `package.json`, `src-tauri/tauri.conf.json`, `README.md`, `CHANGELOG.md`, `SECURITY.md`, and `APP_VERSION` (`src/app/version.ts`).
- `tests/workspaceViews.test.tsx`: `RepositoryOverviewView`, `BranchComparisonView`, and `ContributorAnalyticsView` interactions, partial-history warnings, and error recovery.

Run frontend checks (including the graph virtualization micro-benchmark):
```powershell
pnpm typecheck
pnpm lint
pnpm test
pnpm test tests/graphPerf.test.tsx
```
