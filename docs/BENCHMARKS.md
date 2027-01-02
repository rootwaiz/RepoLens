# RepoLens Benchmarks (`v0.3.0`)

This document records reproducible, measured performance benchmarks for RepoLens `v0.3.0` across the pure-Rust core engine ([`crates/repolens-core`](../crates/repolens-core/Cargo.toml)) and the React SVG graph virtualization layer ([`src/features/graph/`](../src/features/graph/layout.ts)), together with methodology, baseline optimization comparisons (`v0.2.0` vs `v0.3.0`), and an honest capacity analysis at `10,000` vs `50,000` commits.

> [!NOTE]
> All numbers below are verbatim measurements observed on the reference machine listed in Section 1 using deterministic synthetic Git fixtures and Vitest micro-benchmarks. No synthetic extrapolation or interpolated figures are included.

---

## 1. Reference Machine & Toolchain

| Component | Measured Specification |
| --- | --- |
| **OS / Architecture** | Windows (`Microsoft Windows Server 2019 Standard Evaluation`), `x86_64` |
| **CPU** | `Intel(R) Xeon(R) CPU E5-2699 v4 @ 2.20GHz` (`8` cores / `8` logical processors) |
| **Memory** | `9.93 GiB` RAM |
| **Rust Toolchain** | `rustc 1.101.0`, `cargo 1.101.0` |
| **Node / Package Manager** | `node v24.17.0`, `pnpm 12.31.0` |
| **Bundled SQLite** | `3.55.0` (compiled via `rusqlite` `0.44` with `features = ["bundled"]`) |
| **Frontend Test Runner** | `Vitest 5.1.2` + `jsdom` (`31.3.0`) |

---

## 2. Reproducibility Instructions

### 2.1 Rust Core Multi-Scale Benchmark

The core benchmark binary lives at [`crates/repolens-core/examples/bench_repolens.rs`](../crates/repolens-core/examples/bench_repolens.rs). Always pass `--release` to benchmark optimized Rust/`libgit2`/`rusqlite` code, and separate Cargo flags from example arguments with `--`:

```bash
# Exact command used for the multi-scale dataset in Section 3 (100 to 50,000 commits + sanity assertions)
cargo run --release -p repolens-core --example bench_repolens -- --verify --scales 100,500,2000,10000,50000
```

Supported CLI options implemented in `parse_cli_args()`:

- **Default run (100, 500, 2,000, 10,000 commits):**
  ```bash
  cargo run --release -p repolens-core --example bench_repolens
  ```
- **Include the 50,000-commit stress tier (`--stress` or `--all`):**
  ```bash
  cargo run --release -p repolens-core --example bench_repolens -- --stress
  ```
- **Enable synthetic repository topology & reference sanity assertions (`--verify`):**
  ```bash
  cargo run --release -p repolens-core --example bench_repolens -- --verify --stress
  ```
- **Custom comma-separated scales (`--scales <csv>`):**
  ```bash
  cargo run --release -p repolens-core --example bench_repolens -- --scales 100,2000,10000
  ```

### 2.2 Frontend Graph Layout & Canvas Virtualization Micro-Benchmark

The frontend micro-benchmark lives in [`tests/graphPerf.test.tsx`](../tests/graphPerf.test.tsx) and runs under Vitest + `jsdom`:

```bash
pnpm test tests/graphPerf.test.tsx
```

(`package.json` maps `"test"` to `"vitest run"`, which executes non-interactively and prints `[graphPerf]` timing lines to stdout.)

---

## 3. Measured Benchmark Results

### 3.1 Rust Core Multi-Scale Benchmark

Command executed:

```bash
cargo run --release -p repolens-core --example bench_repolens -- --verify --scales 100,500,2000,10000,50000
```

| Scale (Commits) | Fixture Gen | Cold Live History | Cold Cached Write | Warm Cached Hit | Paginated Cursor (`limit=2000`) | Graph Layout | Analytics Cold | Analytics Warm | SQLite DB Size | Process RSS / Peak |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `100` | `203.55 ms` | `8.64 ms` (`100`) | `56.18 ms` | `15.25 ms` (`hit=Some(true)`) | `6.98 ms` (`1p / 100`) | `0.26 ms` (`100n, 107e, 5L`) | `78.68 ms` | `13.30 ms` (`hit`) | `124.0 KiB` | `7.25 MiB` / `7.38 MiB` |
| `500` | `456.56 ms` | `26.23 ms` (`500`) | `59.51 ms` | `16.38 ms` (`hit=Some(true)`) | `19.00 ms` (`1p / 500`) | `1.09 ms` (`500n, 547e, 5L`) | `139.53 ms` | `12.17 ms` (`hit`) | `332.0 KiB` | `10.45 MiB` / `10.50 MiB` |
| `2,000` | `1364.17 ms` | `74.19 ms` (`2000`) | `111.45 ms` | `23.60 ms` (`hit=Some(true)`) | `66.46 ms` (`1p / 2000`) | `4.75 ms` (`2000n, 2198e, 7L`) | `196.53 ms` | `14.56 ms` (`hit`) | `1.09 MiB` | `18.99 MiB` / `20.50 MiB` |
| `10,000` | `5788.94 ms` | `390.22 ms` (`10000`) | `483.51 ms` | `71.46 ms` (`hit=Some(true)`) | `857.46 ms` (`5p / 10000`) | `31.50 ms` (`10000n, 11018e, 7L`) | `470.16 ms` | `13.38 ms` (`hit`) | `5.20 MiB` | `61.72 MiB` / `68.78 MiB` |
| `50,000` (Stress) | `27029.77 ms` | `2002.99 ms` (`50000`) | `1927.79 ms` | `1952.24 ms` (`hit=Some(false)`)<sup>[1]</sup> | `17520.24 ms` (`25p / 50000`) | `178.46 ms` (`50000n, 55120e, 5L`) | `2054.26 ms` | `14.28 ms` (`hit`) | `1.13 MiB`<sup>[2]</sup> | `266.59 MiB` / `298.80 MiB` |

<sup>[1]</sup> At `50,000` commits, the full monolithic `CommitHistory` JSON payload exceeds `MAX_CACHE_ENTRY_BYTES = 16 MiB`, so `SqliteCache` skips storing it (`PutEntryOutcome::SkippedBudget`) and warm monolithic lookups fall back to live traversal (`hit=Some(false)`). When measured at the paginated `DEFAULT_HISTORY_LIMIT = 2,000` window (`paged_2k_hit`), the warm SQLite cache hit completes in **`21.64 ms`**.  
<sup>[2]</sup> At `50,000` commits, only the bounded `ContributorAnalytics` snapshot and the `limit=2000` history page snapshot fit under `MAX_CACHE_ENTRY_BYTES = 16 MiB`, leaving total SQLite storage at `1.13 MiB`.

### 3.2 Frontend Graph Layout & Canvas Virtualization Micro-Benchmark

Command executed:

```bash
pnpm test tests/graphPerf.test.tsx
```

Environment: `Vitest 5.1.2` + `jsdom` (`31.3.0`).

| Benchmark Operation | Input / Workload | Measured Result | Virtualization Bounds Verified |
| --- | --- | ---: | --- |
| `computeGraphLayout(2,000 nodes)` | `2,000` synthetic `GraphNode`s + edges | **`10.62 ms`** | `edgeBuckets.length === Math.ceil(2000 / 32)` (`63` buckets) |
| `computeGraphLayout(10,000 nodes)` | `10,000` synthetic `GraphNode`s + `>10,000` edges | **`35.74 ms`** | `EDGE_BUCKET_SIZE = 32` interval pre-indexing included |
| `sliceVisibleGraph` (`10,000` nodes × `100` steps) | `100` pan/scroll positions across full `10,000`-row height (`420` px viewport, `8` overscan rows) | **`26.59 ms` total** (**`0.2659 ms/step` avg**) | `maxNodes = 28` (`<= 60`), `maxEdges = 34` (`<= 150`) |
| `CommitGraphCanvas` initial render (`10,000` nodes) | React `<Profiler>` mount in `jsdom` (`10,000`-node `CommitGraph`) | **`140.75 ms`** | Rendered DOM `<g role="option">` = **`19`** (`<= 60`); rendered DOM edge groups (`.graph-edge-path`) = **`21`** (`<= 150`) |

---

## 4. Methodology & Synthetic Topology

### 4.1 Backend Synthetic Repository Generator (`crates/repolens-core/tests/common/mod.rs`)

Core benchmarks operate against deterministic on-disk Git repositories produced by `generate_synthetic_repo(scale)` using `DEFAULT_SYNTHETIC_SEED` (`0x5245_504F_4C45_4E53`) and an embedded `SplitMix64` PRNG:

- **Fast in-memory object packing**: Commits, trees, and blobs are constructed directly via `git2::Repository::treebuilder` and an in-memory `mempack` ODB backend across `5` files (`README.md`, `config.json`, `Makefile`, `src/main.rs`, `src/app.ts`) drawing from a `64`-variant `blob_pool` (`BLOB_POOL_SIZE = 64`) and `8` distinct authors. Objects are flushed into a single `.pack` + `.idx` via `git2::Indexer` (`pack.window = 0`), with lightweight and annotated tags written after pack finalization.
- **Multi-topology commit graph**: Rather than testing an artificially flat linear log, every scale reserves deterministic commit budgets summing to `target` across realistic Git structures:
  - **Linear mainline sprints**: Initial bootstrap commits and interleaved sprints between branching episodes.
  - **Standard divergence & convergence**: `6`-commit 2-branch feature cycles (branch fork, concurrent mainline commits, feature commits, 2-parent merge).
  - **Nested merges**: `9`-commit 3-branch cycles (`main` forks `feat`, `feat` forks `sub`, `sub` merges into `feat`, `feat` merges into `main`).
  - **Active & long-lived unmerged branches**: `refs/heads/feat/core-indexing`, `refs/heads/feat/nested-integration`, and `refs/heads/topic/long-lived` spanning early-to-recent history.
  - **Disconnected / orphan root history**: An independent root commit lineage under `refs/heads/orphan-notes`.
  - **Multiple refs & tags**: Release branches (`refs/heads/release-0.1`, `refs/heads/release-0.2`), remote-tracking refs (`refs/remotes/origin/main`, `refs/remotes/origin/feat/remote-sync`, `refs/remotes/origin/release-0.2`), annotated tags (`v0.1.0`, `v0.3.0-dev`), and lightweight tags (`v0.2.0-rc1`, `v0.2.0-milestone`).

### 4.2 Rust Measurement Sequence (`run_scale_benchmark`)

For each requested `SyntheticScale` (`100`, `500`, `2,000`, `10,000`, `50,000`), `bench_repolens.rs` executes and times each phase sequentially in a single release process with an isolated temporary directory for both the synthetic Git repo and `SqliteCache`:

1. **Fixture Gen**: Times `generate_synthetic_repo(scale)` (with `--verify`, `verify_synthetic_repo_sanity` runs immediately afterward, outside the fixture-generation timer).
2. **Cold Live History**: Calls `read_commit_history(&opened.repo, &full_opts)` with `limit = target.clamp(1, MAX_HISTORY_LIMIT)` (no cache).
3. **Cold Cached Write**: Calls `read_commit_history_cached(&opened, &full_opts, &cache)` on a fresh SQLite DB (`cache_hit == Some(false)`), including SHA-256 `compute_repository_fingerprint` pre/post-traversal checks, JSON serialization, and transactional WAL persistence.
4. **Warm Cached Hit**: Re-runs `read_commit_history_cached(&opened, &full_opts, &cache)`. For scales `<= 10,000`, asserts `cache_hit == Some(true)`. When the `50,000`-commit payload exceeds `MAX_CACHE_ENTRY_BYTES` (`16 MiB`), `bench_repolens` additionally benchmarks a cold + warm `DEFAULT_HISTORY_LIMIT` (`2,000`-commit) paged SQLite hit (`21.64 ms`).
5. **Paginated Cursor (`limit=2000`)**: Iterates `read_commit_history` from start to finish in `DEFAULT_HISTORY_LIMIT = 2,000` chunks passing `HistoryOptions.cursor`, asserting `!page.cursor_stale`, zero duplicate OIDs across pages, `next_cursor.is_none()` on the terminal page, and total commits equal to `cold_live_commits`.
6. **Graph Layout**: Calls `build_commit_graph_from_history(&cold_live)` (topological normalization, Fenwick-tree lane assignment, and edge/boundary synthesis).
7. **Analytics Cold / Warm**: Calls `compute_contributor_analytics_cached(&opened, Some(&analytics_opts), &cache)` with `limit = Some(history_limit)` and default bounded diff depth (`DEFAULT_ANALYTICS_MAX_DIFF_COMMITS = 200`, `MAX_ANALYTICS_DIFF_COMMITS = 500`), measuring cold computation (`cache_hit == Some(false)`) followed by warm SQLite deserialization (`cache_hit == Some(true)`).
8. **Storage & Memory Telemetry**: Sums `bench-cache.sqlite3` plus `-wal` and `-shm` sidecars (`sqlite_total_bytes`) and samples OS process working set / peak working set via `K32GetProcessMemoryInfo` on Windows (`VmRSS` / `VmHWM` on Linux, `getrusage` on macOS).

### 4.3 Frontend Micro-Benchmark (`tests/graphPerf.test.tsx`)

`buildSyntheticGraph(nodeCount)` generates deterministic `CommitGraph` fixtures with `6` lanes, merge commits every `24` rows, branch tips every `12` rows, reference/tag decorations, and `3` long-lived spanning merge edges (`5 -> 45%`, `18 -> 85%`, `10% -> nodeCount - 15`). `tests/graphPerf.test.tsx` verifies:

- Exact equivalence between `EDGE_BUCKET_SIZE = 32` bucketed edge slicing and brute-force edge filtering across `40` pan positions (`2,000` nodes with boundary stub).
- `computeGraphLayout(2,000)`, `computeGraphLayout(10,000)`, and `100` calls to `sliceVisibleGraph` across the full `10,000`-row canvas height (`420` px container, `overscanRows = 8`).
- Full `CommitGraphCanvas` initial render in `jsdom` under `<React.Profiler>`, sub-row wheel panning preserving row DOM element identity, `pointerMove` drag updating `transformGroupRef` directly with `0` React re-renders until `pointerUp`, and `Home` / `End` keyboard jumps over `10,000` nodes.

---

## 5. Architectural Optimizations (`v0.2.0` vs `v0.3.0`)

| Area | `v0.2.0` Baseline | `v0.3.0` Implementation | Measured Impact / Behavior |
| --- | --- | --- | --- |
| **Visible Edge Slicing** ([`layout.ts`](../src/features/graph/layout.ts)) | `sliceVisibleGraph` scanned all `layout.edges` (`O(E)` `.filter(...)`) on every pan/zoom update | `computeGraphLayout` buckets each edge `[minRow, maxRow]` into fixed intervals (`EDGE_BUCKET_SIZE = 32`); `computeVisibleRowRange` + `sliceVisibleGraphRows` scan only overlapping buckets (with `Set` deduplication only when spanning multiple buckets) | `100` pan/scroll steps across `10,000` nodes (`>10k` edges) complete in **`26.59 ms`** total (**`0.2659 ms/step`** avg), peaking at `28` nodes / `34` edges |
| **Canvas Row/Edge Memoization & Drag Path** ([`CommitGraphCanvas.tsx`](../src/features/graph/CommitGraphCanvas.tsx)) | Inline `.map()` over `visibleSlice.nodes` and `visibleSlice.edges` inside `CommitGraphCanvas`; `handlePointerMove` called React `setViewport` on every pointer event | Extracted `React.memo` components (`GraphLaneGuides`, `GraphEdgeLayer`, `GraphEdgeItem`, `GraphNodeRow`); split row-range calculation from slicing so sub-row wheel pans keep DOM nodes stable; `handlePointerMove` mutates `transformGroupRef` directly and batches `setViewport` via `requestAnimationFrame` (`dragRafRef`) + `pointerUp` flush | Initial `10,000`-node `jsdom` render completes in **`140.75 ms`** with **`19`** `<g role="option">` nodes and **`21`** edge paths; pointer drag triggers `0` synchronous React re-renders mid-drag |
| **Text Metric Estimation** ([`layout.ts`](../src/features/graph/layout.ts)) | `estimateGraphTextWidth` / `truncateGraphText` allocated `Array.from()` and iterated character strings | `Uint8Array` ASCII width lookup (`ASCII_WIDTH_CLASS`) with `charCodeAt` surrogate-pair scanning and zero intermediate array allocations | `computeGraphLayout(2,000)` runs in **`10.62 ms`** and `computeGraphLayout(10,000)` in **`35.74 ms`** |
| **Stale-Safe Cursor Pagination** ([`history.rs`](../crates/repolens-core/src/git/history.rs), [`commit.rs`](../crates/repolens-core/src/models/commit.rs)) | Numeric `offset` pagination without repository-state validation between pages | `HistoryCursor` (`"rlc1:"` URL-safe base64 JSON encoding `version = 1`, `fingerprint`, `scopeHash`, `nextOffset`, `lastOid`, and `frontierOids` capped at `MAX_CURSOR_FRONTIER_OIDS = 128`) validates fingerprint, scope, and `lastOid` boundary; restarts cleanly at `offset = 0` with `cursorStale = true` if refs mutate; `compute_history_options_hash` keys normalized cursors into SQLite | Ensures zero duplicate/skipped commits on static repos and deterministic stale recovery on mutating repos; cached `limit=2000` cursor pages hit SQLite in **`21.64 ms`** even on 50k repos |
| **Fenwick-Tree Lane Allocation** ([`graph.rs`](../crates/repolens-core/src/git/graph.rs)) | Active-lane crossing queries backed by `ActiveLanes` + `FenwickTree` (`occupied_bit`) + `BTreeSet` free/target indices and linear topological fast path | Preserved and instrumented with cooperative `OperationMonitor` cancellation checks and throttled `OperationStage::BuildingGraph` progress reporting | Linear layout scaling across 500x growth: `0.26 ms` (100) → `1.09 ms` (500) → `4.75 ms` (2k) → `31.50 ms` (10k) → **`178.46 ms`** at **50,000 nodes / 55,120 edges / 5 lanes** |

---

## 6. Capacity & Limit Analysis (`10,000` vs `50,000` Commits)

RepoLens clamps history traversal at `MAX_HISTORY_LIMIT = 50,000` and defaults interactive workspace loading to `DEFAULT_HISTORY_LIMIT = 2,000` ([`crates/repolens-core/src/models/commit.rs`](../crates/repolens-core/src/models/commit.rs)). The measured data highlights a clear operational boundary between **10,000 commits** and **50,000 commits**:

### Why `10,000` Commits Is the Comfortable Interactive Sweet Spot

- **Sub-0.5s cold latency**: Cold live traversal (`390.22 ms`), graph layout (`31.50 ms`), and cold analytics (`470.16 ms`) all finish in under half a second on 8-core Xeon hardware.
- **Full SQLite cache fit**: The entire 10,000-commit `CommitHistory` JSON plus `ContributorAnalytics` fit comfortably under `MAX_CACHE_ENTRY_BYTES = 16 MiB` (`5.20 MiB` total SQLite DB size including WAL/SHM). Warm reopens drop to **`71.46 ms`** for full 10k history and **`13.38 ms`** for analytics.
- **Fast cursor pagination & low memory**: Walking all 10,000 commits in `5` sequential `limit=2000` cursor pages takes `857.46 ms` total, while process peak RSS stays at **`68.78 MiB`** (`61.72 MiB` steady RSS).

### What Happens at `50,000` Commits (Stress Ceiling)

1. **`MAX_CACHE_ENTRY_BYTES = 16 MiB` Monolithic Payload Cap**:
   A serialized 50,000-commit `CommitHistory` payload exceeds the `16 MiB` per-entry SQLite cap (`MAX_CACHE_ENTRY_BYTES`), so `SqliteCache::put_entry_with_cancel` skips writing it (`PutEntryOutcome::SkippedBudget`). Repeated monolithic `50,000`-commit requests therefore fall back to live `git2` traversal (`1952.24 ms`, `hit=Some(false)`). By contrast, `ContributorAnalytics` remains compact (aggregating contributors, UTC buckets, `TemporalCadence`, and bounded `RepositoryHotspots` with `DEFAULT_ANALYTICS_MAX_DIFF_COMMITS = 200`), caching cleanly in **`14.28 ms`** warm, and `limit=2000` paginated `CommitHistory` snapshots cache cleanly in **`21.64 ms`** warm (`1.13 MiB` total SQLite DB size).
2. **Cumulative `revwalk` Restart Cost Across Deep Cursor Pagination (`17.52 s` for 25 Pages)**:
   In `v0.3.0`, `traverse_history_window` ([`crates/repolens-core/src/git/history.rs`](../crates/repolens-core/src/git/history.rs)) runs a stateless `git2::Revwalk` (`Sort::TOPOLOGICAL | Sort::TIME`) from `tip_oids` on each uncached page request, skipping `offset` commits while verifying `expected_last_oid`. Fetching page `k` uncached has complexity `O(offset_k + limit)`, so walking all 50,000 commits sequentially across `25` uncached `limit=2000` pages accumulates `0 + 2,000 + 4,000 + ... + 48,000 = 600,000` skipped commits plus 25 topological walk setups—taking **`17520.24 ms` (~17.52 s)** total compared to **`2002.99 ms`** for a single `limit=50000` live walk. In normal desktop usage, two mechanisms mitigate this cost:
   - Users inspect recent pages first (`limit=2000`), and each `2,000`-commit cursor page caches independently in SQLite for **`21.64 ms`** warm reopens.
   - Cooperative `CancellationFlag` and `OperationMonitor` progress events (`OperationStage::TraversingHistory` / `BuildingGraph`) keep long walks responsive and user-cancellable without blocking UI threads.
3. **Memory Footprint**:
   Holding 50,000 live commits and a 50,000-node / 55,120-edge `CommitGraph` in memory raises working set RSS to **`266.59 MiB`** (**`298.80 MiB`** peak), roughly `4.3x` the 10k footprint (`68.78 MiB` peak). Enforcing `MAX_HISTORY_LIMIT = 50,000` and defaulting to incremental `2,000`-commit windows keeps desktop memory bounded and predictable.

---

## Related Documentation

- [Architecture Overview](ARCHITECTURE.md)
- [Technical Specification](TECHNICAL_SPEC.md)
- [Commit Graph Engine](GRAPH_ENGINE.md)
- [ADR-0004: Persistent Cross-Session SQLite Local Cache](adr/0004-sqlite-local-cache.md)
