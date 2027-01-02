# RepoLens Technical Specification (`v0.2.0`)

This specification documents the IPC command surface (12 commands), Rust/TypeScript DTO contracts, `ErrorCode` catalog, bounded safeguard constants, SQLite schema v1 (`PRAGMA user_version = 1`), deterministic SHA-256 keying/fingerprinting, and session registry lifecycle implemented across `crates/repolens-core`, `src-tauri`, and `src/`.

---

## 1. IPC Serialization & Boundary Conventions

- **Serde casing**: All serializable Rust DTOs use `#[serde(rename_all = "camelCase")]`. Option structs (`HistoryOptions`, `DiffOptions`, `CompareOptions`, `AnalyticsOptions`) additionally apply `#[serde(default, rename_all = "camelCase")]`, allowing the frontend to pass partial option objects or `null`.
- **Command argument casing**: Tauri v2 automatically maps Rust snake_case parameter names (`session_id`, `commit_oid`, `base_ref`, `target_ref`) to JSON camelCase keys (`sessionId`, `commitOid`, `baseRef`, `targetRef`).
- **Frontend runtime guard**: Every method on `tauriRepoLensApi` (`src/services/tauriClient.ts`) calls `assertTauriRuntime()` (`isTauri()`). Outside the Tauri WebView, calls throw `{ code: "UnsupportedRepositoryState", message: "..." }` immediately.
- **File dialog helper**: `tauriRepoLensApi.pickRepositoryDirectory()` is a client-side plugin call (`@tauri-apps/plugin-dialog`'s `open({ directory: true, multiple: false, title: 'Open Local Git Repository' })`), not a Rust `#[tauri::command]`.

---

## 2. IPC Commands Reference (All 12 Commands)

Registered in `configure_builder` (`src-tauri/src/lib.rs`) from `src-tauri/src/commands/`.

| # | Command Name | Scope / Module | `tauriClient.ts` Method | Core Engine Function(s) |
| --- | --- | --- | --- | --- |
| 1 | `open_repository` | `commands::repository` | `openRepository(path)` | `open_repository_at`, `summarize_repository` / `summarize_repository_cached` |
| 2 | `close_repository` | `commands::repository` | `closeRepository(sessionId)` | `RepositorySessionRegistry::remove` |
| 3 | `get_repository_summary` | `commands::repository` | `getRepositorySummary(sessionId, limit?)` | `open_repository_at`, `summarize_repository` / `summarize_repository_cached` |
| 4 | `get_references` | `commands::repository` | `getReferences(sessionId)` | `open_repository_at`, `discover_references` |
| 5 | `get_commit_history` | `commands::repository` | `getCommitHistory(sessionId, options?)` | `open_repository_at`, `read_commit_history` / `read_commit_history_cached` |
| 6 | `get_commit_graph` | `commands::repository` | `getCommitGraph(sessionId, options?)` | `open_repository_at`, `build_commit_graph` / `build_commit_graph_cached` |
| 7 | `get_commit_detail` | `commands::inspection` | `getCommitDetail(sessionId, commitOid, options?)` | `open_repository_at`, `inspect_commit_detail` |
| 8 | `get_commit_diff` | `commands::inspection` | `getCommitDiff(sessionId, commitOid, options?)` | `open_repository_at`, `compute_commit_diff` |
| 9 | `compare_references` | `commands::inspection` | `compareReferences(sessionId, baseRef, targetRef, options?)` | `open_repository_at`, `compare_references` |
| 10 | `get_contributor_analytics` | `commands::inspection` | `getContributorAnalytics(sessionId, options?)` | `open_repository_at`, `compute_contributor_analytics` / `compute_contributor_analytics_cached` |
| 11 | `get_cache_status` | `commands::repository` | `getCacheStatus(sessionId)` | `SqliteCache::status_for_repository` |
| 12 | `clear_repository_cache` | `commands::repository` | `clearRepositoryCache(sessionId?, clearAll?)` | `SqliteCache::clear_repository`, `SqliteCache::clear_all` |

### 2.1 `open_repository`
- **Rust signature**: `pub async fn open_repository(path: String, state: State<'_, AppState>) -> Result<OpenedSessionDto, AppError>`
- **JSON payload**: `{ "path": string }`
- **Returns**: `OpenedSessionDto` (`{ sessionId, summary }`)
- **Behavior**: Trims `path`; rejects empty strings with `ErrorCode::InvalidRepository`. Inside `run_blocking`, discovers/opens the repository (`open_repository_at`) and builds `RepositorySummary` with `HistoryOptions::default()`. Registers `(canonical_path, summary.name)` in `AppState.sessions`, reusing any existing UUID for the same canonical path.

### 2.2 `close_repository`
- **Rust signature**: `pub async fn close_repository(session_id: String, state: State<'_, AppState>) -> Result<(), AppError>`
- **JSON payload**: `{ "sessionId": string }`
- **Returns**: `void` (`null` / unit)
- **Behavior**: Parses UUID (`ErrorCode::InvalidRepository` on malformed UUID) and removes it from `AppState.sessions` (idempotent if already removed).

### 2.3 `get_repository_summary`
- **Rust signature**: `pub async fn get_repository_summary(session_id: String, limit: Option<usize>, state: State<'_, AppState>) -> Result<RepositorySummary, AppError>`
- **JSON payload**: `{ "sessionId": string, "limit": number | null }`
- **Returns**: `RepositorySummary`
- **Behavior**: Resolves session path, re-opens repository in `run_blocking`, and runs `summarize_repository` with `HistoryOptions { limit, ..HistoryOptions::default() }`.

### 2.4 `get_references`
- **Rust signature**: `pub async fn get_references(session_id: String, state: State<'_, AppState>) -> Result<ReferencesSnapshot, AppError>`
- **JSON payload**: `{ "sessionId": string }`
- **Returns**: `ReferencesSnapshot`
- **Behavior**: Discovers `HEAD` state, local branches, non-symbolic remote branches, and lightweight/annotated tags sorted deterministically (`discover_references`).

### 2.5 `get_commit_history`
- **Rust signature**: `pub async fn get_commit_history(session_id: String, options: Option<HistoryOptions>, state: State<'_, AppState>) -> Result<CommitHistory, AppError>`
- **JSON payload**: `{ "sessionId": string, "options": HistoryOptions | null }`
- **Returns**: `CommitHistory`
- **Behavior**: Traverses reachable commits in `Sort::TOPOLOGICAL | Sort::TIME` order using `offset` (`0` default) and `limit` (`resolve_history_limit(options.limit)`, clamped to `MAX_HISTORY_LIMIT - offset`). Returns `ErrorCode::HistoryLimitReached` if `offset >= MAX_HISTORY_LIMIT` or `limit > MAX_HISTORY_LIMIT`. Uses `SqliteCache` (`read_commit_history_cached`) unless `bypassCache` is `true`, setting `cacheHit` (`Some(true)` on hit, `Some(false)` on live read). Tracks `hasMore`, `nextOffset`, and `missingParentIds` outside the page window; unborn symbolic targets yield an empty `CommitHistory` (`isEmpty: true`).

### 2.6 `get_commit_graph`
- **Rust signature**: `pub async fn get_commit_graph(session_id: String, options: Option<HistoryOptions>, state: State<'_, AppState>) -> Result<CommitGraph, AppError>`
- **JSON payload**: `{ "sessionId": string, "options": HistoryOptions | null }`
- **Returns**: `CommitGraph`
- **Behavior**: Invokes `build_commit_graph` / `build_commit_graph_cached` (reads history followed by `build_commit_graph_from_history`), producing deterministic row/lane nodes, routed DAG edges, and propagating `hasMore` and `cacheHit`.

### 2.7 `get_commit_detail`
- **Rust signature**: `pub async fn get_commit_detail(session_id: String, commit_oid: String, options: Option<DiffOptions>, state: State<'_, AppState>) -> Result<CommitDetail, AppError>`
- **JSON payload**: `{ "sessionId": string, "commitOid": string, "options": DiffOptions | null }`
- **Returns**: `CommitDetail`
- **Behavior**: Runs via `with_open_repository`. Resolves full 40-char hex OID or 4–39-char hex prefix (`ErrorCode::CommitNotFound` otherwise). Diffs against first parent (`Parent` or `FirstParent`) or `EmptyTree` for root commits (returning `ErrorCode::DiffUnavailable` at shallow boundaries where parent 0 is missing), and summarizes changed files up to `maxFiles`.

### 2.8 `get_commit_diff`
- **Rust signature**: `pub async fn get_commit_diff(session_id: String, commit_oid: String, options: Option<DiffOptions>, state: State<'_, AppState>) -> Result<CommitDiff, AppError>`
- **JSON payload**: `{ "sessionId": string, "commitOid": string, "options": DiffOptions | null }`
- **Returns**: `CommitDiff`
- **Behavior**: Resolves commit and baseline tree via the same rules as `get_commit_detail`, then emits unified hunks/lines bounded by global (`maxFiles`, `maxLines`, `maxBytes`) and per-file (`DEFAULT_MAX_FILE_DIFF_LINES`, `DEFAULT_MAX_FILE_DIFF_BYTES`, `MAX_INSPECTABLE_BLOB_BYTES`) limits.

### 2.9 `compare_references`
- **Rust signature**: `pub async fn compare_references(session_id: String, base_ref: String, target_ref: String, options: Option<CompareOptions>, state: State<'_, AppState>) -> Result<ReferenceComparison, AppError>`
- **JSON payload**: `{ "sessionId": string, "baseRef": string, "targetRef": string, "options": CompareOptions | null }`
- **Returns**: `ReferenceComparison`
- **Behavior**: Resolves `baseRef` and `targetRef` via exact ref name or short name (`ErrorCode::ReferenceNotFound` if missing, `ErrorCode::EmptyRepository` if repository or symbolic ref is unborn). Computes `merge_base_oid` (`None` for unrelated histories), exclusive ahead/behind revwalks (`target..base` / `base..target` counts + bounded commit slices), and tree-to-tree file change summaries.

### 2.10 `get_contributor_analytics`
- **Rust signature**: `pub async fn get_contributor_analytics(session_id: String, options: Option<AnalyticsOptions>, state: State<'_, AppState>) -> Result<ContributorAnalytics, AppError>`
- **JSON payload**: `{ "sessionId": string, "options": AnalyticsOptions | null }`
- **Returns**: `ContributorAnalytics`
- **Behavior**: Walks bounded history (`limit`, `includeRemoteBranches`, `includeTags`, `referenceFilter`), normalizes author identities (case-insensitive trimmed email, else `name:<lowercase>`, else `unknown`), buckets timestamps into UTC `YYYY-MM-DD` and `YYYY-MM` periods (Howard Hinnant `civil_from_days`), computes `TemporalCadence` (UTC weekday `Mon`..`Sun`, UTC hour `0..=23`, 7×24 `weekdayHourMatrix`, and peak weekday/hour), and optionally diffs up to `maxDiffCommits` commits against their first parent for bounded line stats and bounded `RepositoryHotspots` (top `15` files and top `12` extensions). Shallow/unreadable parent diffs are skipped gracefully with `lineStatsTruncated = true` and `hotspots.truncated = true`. Consults `SqliteCache` (`compute_contributor_analytics_cached`) unless `bypassCache` is `true`, setting `cacheHit`.

### 2.11 `get_cache_status`
- **IPC command**: `get_cache_status` (`tauriClient.ts`: `getCacheStatus(sessionId)`)
- **JSON payload**: `{ "sessionId": string }`
- **Returns**: `RepositoryCacheStatus`
- **Behavior**: Validates `sessionId`, resolves the session's canonical repository path, and queries `SqliteCache::status_for_repository(&canonical_path)` inside a blocking task to return repository-scoped and total SQLite cache counts, byte sizes, schema version, last source (`live` / `sqliteCache` / `unavailable`), and path-redacted diagnostic status (`lastError`).

### 2.12 `clear_repository_cache`
- **IPC command**: `clear_repository_cache` (`tauriClient.ts`: `clearRepositoryCache(sessionId?, clearAll?)`)
- **JSON payload**: `{ "sessionId": string | null, "clearAll": boolean | null }`
- **Returns**: `CacheClearResult`
- **Behavior**: When `clearAll` is `true`, invokes `SqliteCache::clear_all()` to remove all cached history, analytics, and repository metadata rows from the local SQLite database; otherwise validates `sessionId`, resolves the canonical repository path, and invokes `SqliteCache::clear_repository(&canonical_path)` to clear only that repository's cached rows, returning deleted counts and the updated `RepositoryCacheStatus`.

---

## 3. Rust & TypeScript DTO Mappings

### 3.1 Session & Error DTOs (`src-tauri/src/` & `crates/repolens-core/src/errors.rs`)

| Rust Type | TS Type (`src/types/repository.ts`) | Fields (Rust -> JSON / TS) |
| --- | --- | --- |
| `OpenedSessionDto` | `OpenedSessionDto` | `session_id: String` -> `sessionId: string`; `summary: RepositorySummary` -> `summary: RepositorySummary` |
| `AppError` | `AppError` | `code: ErrorCode` -> `code: ErrorCode`; `message: String` -> `message: string` |

### 3.2 `HeadState` Internally Tagged Enum (`models/repository.rs`)

Rust uses `#[serde(tag = "kind", rename_all = "camelCase")]`:

```rust
pub enum HeadState {
    Unborn {
        #[serde(rename = "branchName")]
        branch_name: Option<String>,
    },
    Attached {
        #[serde(rename = "fullName")]
        full_name: String,
        shorthand: String,
        oid: String,
    },
    Detached { oid: String },
}
```

Serialized JSON & TypeScript discriminated union (`HeadState`):

- `{ "kind": "unborn", "branchName": string | null }`
- `{ "kind": "attached", "fullName": string, "shorthand": string, "oid": string }`
- `{ "kind": "detached", "oid": string }`

### 3.3 Repository & Reference DTOs (`models/repository.rs`, `models/reference.rs`)

- **`RepositorySummary`**: `name` (`string`), `path` (`string`), `is_bare` -> `isBare` (`boolean`), `is_empty` -> `isEmpty` (`boolean`), `is_shallow` -> `isShallow` (`boolean`), `head` (`HeadState`), `local_branch_count` -> `localBranchCount` (`number`), `remote_branch_count` -> `remoteBranchCount` (`number`), `tag_count` -> `tagCount` (`number`), `visible_commit_count` -> `visibleCommitCount` (`number`), `history_truncated` -> `historyTruncated` (`boolean`), `history_limit` -> `historyLimit` (`number`).
- **`ReferenceKind`** (`#[serde(rename_all = "camelCase")]`): `LocalBranch` -> `'localBranch'`, `RemoteBranch` -> `'remoteBranch'`, `Tag` -> `'tag'`.
- **`ReferenceInfo`**: `full_name` -> `fullName`, `name`, `kind` (`ReferenceKind`), `target_oid` -> `targetOid`, `is_head` -> `isHead` (`boolean`), `is_annotated_tag` -> `isAnnotatedTag` (`boolean`), `tag_message` -> `tagMessage` (`string | null`).
- **`ReferenceDecoration`**: `full_name` -> `fullName`, `name`, `kind` (`ReferenceKind`), `is_head` -> `isHead` (`boolean`).
- **`ReferencesSnapshot`**: `head` (`HeadState`), `local_branches` -> `localBranches` (`ReferenceInfo[]`), `remote_branches` -> `remoteBranches` (`ReferenceInfo[]`), `tags` (`ReferenceInfo[]`).

### 3.4 History & Graph DTOs (`models/commit.rs`, `models/graph.rs`)

- **`HistoryOptions`** (`#[serde(default, rename_all = "camelCase")]`):
  - `limit: Option<usize>` -> `limit?: number` (default `Some(2000)`)
  - `offset: Option<usize>` -> `offset?: number` (default `None`)
  - `include_remote_branches: bool` -> `includeRemoteBranches: boolean` (default `true`)
  - `include_tags: bool` -> `includeTags: boolean` (default `true`)
  - `reference_filter: Option<String>` -> `referenceFilter?: string | null` (default `None`)
  - `bypass_cache: bool` -> `bypassCache?: boolean` (default `false`)
- **`CommitSummary`**: `oid`, `short_oid` -> `shortOid`, `summary`, `message`, `author_name` -> `authorName`, `author_email` -> `authorEmail`, `author_timestamp` -> `authorTimestamp` (`i64` / `number`), `author_offset_minutes` -> `authorOffsetMinutes` (`i32` / `number`), `committer_name` -> `committerName`, `committer_email` -> `committerEmail`, `committer_timestamp` -> `committerTimestamp`, `committer_offset_minutes` -> `committerOffsetMinutes`, `parent_oids` -> `parentOids` (`string[]`), `is_root` -> `isRoot`, `is_merge` -> `isMerge`, `decorations` (`ReferenceDecoration[]`).
- **`CommitHistory`**: `commits` (`CommitSummary[]`), `visible_commit_count` -> `visibleCommitCount`, `history_truncated` -> `historyTruncated`, `history_limit` -> `historyLimit`, `missing_parent_ids` -> `missingParentIds` (`string[]`), `is_empty` -> `isEmpty`, `references` (`ReferencesSnapshot`), `#[serde(default)] offset: usize` -> `offset?: number`, `#[serde(default)] has_more: bool` -> `hasMore?: boolean`, `#[serde(default)] next_offset: Option<usize>` -> `nextOffset?: number | null`, `#[serde(default)] cache_hit: Option<bool>` -> `cacheHit?: boolean | null`.
- **`GraphNode`**: `oid`, `short_oid` -> `shortOid`, `summary`, `author_name` -> `authorName`, `author_timestamp` -> `authorTimestamp`, `parent_oids` -> `parentOids`, `lane` (`usize` / `number`), `row` (`usize` / `number`), `is_root` -> `isRoot`, `is_merge` -> `isMerge`, `has_missing_parents` -> `hasMissingParents`, `decorations` (`ReferenceDecoration[]`).
- **`GraphEdge`**: `from_oid` -> `fromOid`, `to_oid` -> `toOid`, `from_row` -> `fromRow`, `from_lane` -> `fromLane`, `to_row` -> `toRow` (`number | null`), `to_lane` -> `toLane` (`number | null`), `route_lane` -> `routeLane`, `parent_index` -> `parentIndex`, `is_merge_edge` -> `isMergeEdge`, `is_boundary` -> `isBoundary`.
- **`CommitGraph`**: `nodes` (`GraphNode[]`), `edges` (`GraphEdge[]`), `references` (`ReferencesSnapshot`), `visible_commit_count` -> `visibleCommitCount`, `history_truncated` -> `historyTruncated`, `history_limit` -> `historyLimit`, `missing_parent_ids` -> `missingParentIds`, `is_empty` -> `isEmpty`, `lane_count` -> `laneCount`, `#[serde(default)] has_more: bool` -> `hasMore?: boolean`, `#[serde(default)] cache_hit: Option<bool>` -> `cacheHit?: boolean | null`.

### 3.5 Commit Inspection & Diff DTOs (`models/diff.rs`)

- **`ParentComparisonMode`**: `Parent` -> `'parent'`, `FirstParent` -> `'firstParent'`, `EmptyTree` -> `'emptyTree'`.
- **`FileChangeStatus`**: `Added` -> `'added'`, `Modified` -> `'modified'`, `Deleted` -> `'deleted'`, `Renamed` -> `'renamed'`, `Copied` -> `'copied'`, `Typechange` -> `'typechange'`.
- **`DiffLineKind`**: `Context` -> `'context'`, `Added` -> `'added'`, `Deleted` -> `'deleted'`.
- **`DiffOptions`** (`#[serde(default, rename_all = "camelCase")]`): `max_files` -> `maxFiles?: number` (default `200`), `max_lines` -> `maxLines?: number` (default `20_000`), `max_bytes` -> `maxBytes?: number` (default `2_097_152`).
- **`ChangedFileSummary`**: `path`, `old_path` -> `oldPath` (`string | null`), `status` (`FileChangeStatus`), `is_binary` -> `isBinary`, `additions`, `deletions`.
- **`CommitDetail`**: `oid`, `short_oid` -> `shortOid`, `summary`, `message`, `author_name` -> `authorName`, `author_email` -> `authorEmail`, `author_timestamp` -> `authorTimestamp`, `author_offset_minutes` -> `authorOffsetMinutes`, `committer_name` -> `committerName`, `committer_email` -> `committerEmail`, `committer_timestamp` -> `committerTimestamp`, `committer_offset_minutes` -> `committerOffsetMinutes`, `parent_oids` -> `parentOids`, `is_root` -> `isRoot`, `is_merge` -> `isMerge`, `decorations`, `comparison_mode` -> `comparisonMode`, `compared_parent_oid` -> `comparedParentOid`, `changed_file_count` -> `changedFileCount`, `total_additions` -> `totalAdditions`, `total_deletions` -> `totalDeletions`, `files` (`ChangedFileSummary[]`), `stats_truncated` -> `statsTruncated`, `truncation_reason` -> `truncationReason`.
- **`DiffLine`**: `kind` (`DiffLineKind`), `old_line_no` -> `oldLineNo` (`number | null`), `new_line_no` -> `newLineNo` (`number | null`), `content` (`string`).
- **`DiffHunk`**: `header`, `old_start` -> `oldStart`, `old_lines` -> `oldLines`, `new_start` -> `newStart`, `new_lines` -> `newLines`, `lines` (`DiffLine[]`).
- **`FileDiff`**: `path`, `old_path` -> `oldPath`, `status`, `is_binary` -> `isBinary`, `additions`, `deletions`, `hunks` (`DiffHunk[]`), `truncated`, `truncation_reason` -> `truncationReason`.
- **`CommitDiff`**: `oid`, `short_oid` -> `shortOid`, `comparison_mode` -> `comparisonMode`, `compared_parent_oid` -> `comparedParentOid`, `total_changed_files` -> `totalChangedFiles`, `total_additions` -> `totalAdditions`, `total_deletions` -> `totalDeletions`, `files` (`FileDiff[]`), `is_empty` -> `isEmpty`, `truncated`, `truncation_reason` -> `truncationReason`.

### 3.6 Comparison, Analytics & Insights DTOs (`models/comparison.rs`, `models/analytics.rs`)

- **`CompareOptions`** (`#[serde(default, rename_all = "camelCase")]`): `commit_limit` -> `commitLimit?: number` (default `200`), `max_diff_files` -> `maxDiffFiles?: number` (default `200`).
- **`ReferenceComparison`**: `base_ref` -> `baseRef`, `target_ref` -> `targetRef`, `base_oid` -> `baseOid`, `target_oid` -> `targetOid`, `merge_base_oid` -> `mergeBaseOid` (`string | null`), `ahead_count` -> `aheadCount`, `behind_count` -> `behindCount`, `ahead_commits` -> `aheadCommits` (`CommitSummary[]`), `behind_commits` -> `behindCommits` (`CommitSummary[]`), `ahead_truncated` -> `aheadTruncated`, `behind_truncated` -> `behindTruncated`, `changed_file_count` -> `changedFileCount`, `total_additions` -> `totalAdditions`, `total_deletions` -> `totalDeletions`, `files` (`ChangedFileSummary[]`), `files_truncated` -> `filesTruncated`, `truncation_reason` -> `truncationReason`, `is_identical` -> `isIdentical`.
- **`AnalyticsOptions`** (`#[serde(default, rename_all = "camelCase")]`): `limit?: number` (default `2000`), `includeRemoteBranches?: boolean` (default `true`), `includeTags?: boolean` (default `true`), `referenceFilter?: string | null` (default `null`), `includeLineStats?: boolean` (default `true`), `maxDiffCommits?: number` (default `200`), `bypassCache?: boolean` (default `false`).
- **`ActivityBucket`**: `period` (`YYYY-MM-DD` or `YYYY-MM` UTC), `commit_count` -> `commitCount`, `additions`, `deletions`.
- **`ContributorStat`**: `identity_key` -> `identityKey`, `display_name` -> `displayName`, `email` (`string | null`), `commit_count` -> `commitCount`, `share_percent` -> `sharePercent` (`f64` rounded to 1 decimal place), `additions`, `deletions`, `first_commit_timestamp` -> `firstCommitTimestamp`, `last_commit_timestamp` -> `lastCommitTimestamp`.
- **`RepositoryOverview`**: `name`, `path`, `head` (`HeadState`), `is_bare` -> `isBare`, `is_empty` -> `isEmpty`, `is_shallow` -> `isShallow`, `local_branch_count` -> `localBranchCount`, `remote_branch_count` -> `remoteBranchCount`, `tag_count` -> `tagCount`, `visible_commit_count` -> `visibleCommitCount`, `contributor_count` -> `contributorCount`, `history_truncated` -> `historyTruncated`, `is_partial` -> `isPartial`, `latest_commit_timestamp` -> `latestCommitTimestamp` (`number | null`), `earliest_visible_timestamp` -> `earliestVisibleTimestamp` (`number | null`), `active_days_count` -> `activeDaysCount`.
- **`WeekdayActivity`**: `weekday` (`u8` / `number`, `0..=6` Mon..Sun), `label` (`string`), `commit_count` -> `commitCount` (`usize` / `number`).
- **`HourActivity`**: `hour` (`u8` / `number`, `0..=23` UTC), `commit_count` -> `commitCount` (`usize` / `number`).
- **`TemporalCadence`**: `by_weekday` -> `byWeekday` (`WeekdayActivity[]`, 7 items), `by_hour` -> `byHour` (`HourActivity[]`, 24 items), `weekday_hour_matrix` -> `weekdayHourMatrix` (`Vec<Vec<usize>>` / `number[][]`, 7 rows × 24 cols), `peak_weekday` -> `peakWeekday` (`Option<String>` / `string | null`), `peak_hour_utc` -> `peakHourUtc` (`Option<u8>` / `number | null`).
- **`FileHotspot`**: `path` (`string`), `touch_count` -> `touchCount` (`usize` / `number`), `additions` (`usize` / `number`), `deletions` (`usize` / `number`), `last_touched_timestamp` -> `lastTouchedTimestamp` (`i64` / `number`).
- **`ExtensionHotspot`**: `extension` (`string`), `touch_count` -> `touchCount` (`usize` / `number`), `distinct_file_count` -> `distinctFileCount` (`usize` / `number`), `additions` (`usize` / `number`), `deletions` (`usize` / `number`).
- **`RepositoryHotspots`**: `available` (`bool` / `boolean`), `commits_analyzed` -> `commitsAnalyzed` (`usize` / `number`), `truncated` (`bool` / `boolean`), `files` (`Vec<FileHotspot>` / `FileHotspot[]`), `extensions` (`Vec<ExtensionHotspot>` / `ExtensionHotspot[]`).
- **`ContributorAnalytics`**: `overview` (`RepositoryOverview`), `total_commits_analyzed` -> `totalCommitsAnalyzed`, `history_truncated` -> `historyTruncated`, `is_partial` -> `isPartial`, `line_stats_available` -> `lineStatsAvailable`, `line_stats_commits_analyzed` -> `lineStatsCommitsAnalyzed`, `line_stats_truncated` -> `lineStatsTruncated`, `total_additions` -> `totalAdditions`, `total_deletions` -> `totalDeletions`, `contributor_count` -> `contributorCount`, `contributors` (`ContributorStat[]`), `most_active_contributors` -> `mostActiveContributors` (top 5), `activity_by_day` -> `activityByDay`, `activity_by_month` -> `activityByMonth`, `#[serde(default)] cadence` -> `cadence?: TemporalCadence`, `#[serde(default)] hotspots` -> `hotspots?: RepositoryHotspots`, `#[serde(default)] cache_hit` -> `cacheHit?: boolean | null`.

### 3.7 SQLite Cache DTOs (`models/cache.rs`)

- **`CacheEntrySource`** (`#[serde(rename_all = "camelCase")]`): `Live` -> `'live'`, `SqliteCache` -> `'sqliteCache'`, `Unavailable` -> `'unavailable'`.
- **`RepositoryCacheStatus`** (`#[serde(rename_all = "camelCase")]`):
  - `cache_available: bool` -> `cacheAvailable: boolean`
  - `schema_version: u32` -> `schemaVersion: number`
  - `repository_cached: bool` -> `repositoryCached: boolean`
  - `history_entry_count: usize` -> `historyEntryCount: number`
  - `analytics_entry_count: usize` -> `analyticsEntryCount: number`
  - `repository_cache_bytes: u64` -> `repositoryCacheBytes: number`
  - `total_cache_entries: usize` -> `totalCacheEntries: number`
  - `total_cache_bytes: u64` -> `totalCacheBytes: number`
  - `max_cache_bytes: u64` -> `maxCacheBytes: number`
  - `last_cached_at: Option<i64>` -> `lastCachedAt: number | null`
  - `last_history_source: Option<CacheEntrySource>` -> `lastHistorySource: CacheEntrySource | null`
  - `last_analytics_source: Option<CacheEntrySource>` -> `lastAnalyticsSource: CacheEntrySource | null`
  - `last_error: Option<String>` -> `lastError: string | null`
- **`CacheClearResult`** (`#[serde(rename_all = "camelCase")]`):
  - `cleared_history_entries: usize` -> `clearedHistoryEntries: number`
  - `cleared_analytics_entries: usize` -> `clearedAnalyticsEntries: number`
  - `cleared_repositories: usize` -> `clearedRepositories: number`
  - `status: RepositoryCacheStatus` -> `status: RepositoryCacheStatus`

---

## 4. `ErrorCode` Catalog (All 10 Variants)

Defined in `crates/repolens-core/src/errors.rs` (`ErrorCode`, serialized in PascalCase matching variant names) and mirrored in `src/types/repository.ts`:

| Variant | Core / IPC / Client Trigger Conditions |
| --- | --- |
| `RepositoryNotFound` | Filesystem path does not exist (`std::io::ErrorKind::NotFound` in `canonicalize_clean_path` / `open_repository_at`), or `RepositorySessionRegistry::resolve_path` finds an unknown or closed session UUID. |
| `InvalidRepository` | Empty `path` passed to `open_repository`, path is a file rather than a directory, `git2::Repository::discover` fails with `NotFound` or unrecognized open error, or malformed `sessionId` string fails `Uuid::parse_str`. |
| `RepositoryAccessDenied` | OS `PermissionDenied` reading path/canonicalizing, `git2::ErrorCode::Owner` ownership mismatch, or `"permission denied"` / `"access is denied"` in libgit2 open messages. |
| `EmptyRepository` | `git2::ErrorCode::UnbornBranch` during `from_git_open` / `from_git_operation`, or comparing references in an unborn repository with zero local/remote branches or tags (`compare_references`). |
| `CommitNotFound` | `commitOid` is shorter than 4 or longer than 40 hex chars, contains non-hex characters, or `find_commit` / `find_commit_by_prefix` fails (`inspect_commit_detail`, `compute_commit_diff`). |
| `ReferenceNotFound` | `referenceFilter` in `read_commit_history` or `baseRef`/`targetRef` in `compare_references` is empty or fails `find_reference` + `resolve_reference_from_short_name`. |
| `DiffUnavailable` | Missing target/parent tree or blob object, shallow clone boundary where root commit header lists an unavailable parent (`find_shallow_missing_parent`), `Patch` extraction failure, or zero-valued `DiffOptions` (`maxFiles == 0 \|\| maxLines == 0 \|\| maxBytes == 0`). |
| `HistoryLimitReached` | Requested history or analytics `limit` exceeds `MAX_HISTORY_LIMIT` (`50_000`). |
| `UnsupportedRepositoryState` | Missing non-empty `HEAD`, `HEAD` without target OID, `limit == 0` in `resolve_history_limit`, non-commit reference target, self-parent or cycle detected in `normalize_topological_order`, or `assertTauriRuntime()` invoked outside Tauri. |
| `InternalError` | Unexpected `git2` operation errors (`from_git_operation`), `RwLock` poisoning in `RepositorySessionRegistry`, `spawn_blocking` panic/cancellation (`JoinError`), or fallback non-`AppError` exceptions in `normalizeAppError`. |

---

## 5. Bounded Safeguard Constants

All limits are enforced in `crates/repolens-core` to keep latency and memory predictable on multi-year monorepos.

### 5.1 Exported Model Constants (`crates/repolens-core/src/models/`)

| Constant | Value | Module | Enforcement Behavior |
| --- | --- | --- | --- |
| `DEFAULT_HISTORY_LIMIT` | `2_000` | `models/commit.rs` | Default `HistoryOptions.limit` |
| `MAX_HISTORY_LIMIT` | `50_000` | `models/commit.rs` | Hard error (`ErrorCode::HistoryLimitReached`) if exceeded; `0` returns `UnsupportedRepositoryState` |
| `DEFAULT_MAX_DIFF_FILES` | `200` | `models/diff.rs` | Default `DiffOptions.maxFiles` |
| `MAX_DIFF_FILES` | `1_000` | `models/diff.rs` | Clamped via `.min(MAX_DIFF_FILES)`; truncates remaining files with `statsTruncated` / `truncated = true` |
| `DEFAULT_MAX_DIFF_LINES` | `20_000` | `models/diff.rs` | Default `DiffOptions.maxLines` |
| `MAX_DIFF_LINES` | `100_000` | `models/diff.rs` | Clamped via `.min(MAX_DIFF_LINES)`; halts hunk emission with `truncated = true` |
| `DEFAULT_MAX_DIFF_BYTES` | `2 * 1024 * 1024` (2 MiB) | `models/diff.rs` | Default `DiffOptions.maxBytes` |
| `MAX_DIFF_BYTES` | `8 * 1024 * 1024` (8 MiB) | `models/diff.rs` | Clamped via `.min(MAX_DIFF_BYTES)`; halts hunk emission with `truncated = true` |
| `DEFAULT_MAX_FILE_DIFF_BYTES` | `512 * 1024` (512 KiB) | `models/diff.rs` | Per-file cap `DEFAULT_MAX_FILE_DIFF_BYTES.min(max_bytes)` |
| `DEFAULT_MAX_FILE_DIFF_LINES` | `4_000` | `models/diff.rs` | Per-file cap `DEFAULT_MAX_FILE_DIFF_LINES.min(max_lines)` |
| `DEFAULT_COMPARE_COMMIT_LIMIT` | `200` | `models/comparison.rs` | Default `CompareOptions.commitLimit` |
| `MAX_COMPARE_COMMIT_LIMIT` | `2_000` | `models/comparison.rs` | Clamped via `.clamp(1, MAX_COMPARE_COMMIT_LIMIT)`; counts remain exact while lists truncate |
| `DEFAULT_COMPARE_DIFF_FILES` | `200` | `models/comparison.rs` | Default `CompareOptions.maxDiffFiles` |
| `MAX_COMPARE_DIFF_FILES` | `1_000` | `models/comparison.rs` | Clamped via `.clamp(1, MAX_COMPARE_DIFF_FILES)` |
| `DEFAULT_ANALYTICS_LIMIT` | `2_000` (`DEFAULT_HISTORY_LIMIT`) | `models/analytics.rs` | Default `AnalyticsOptions.limit` (validated by `resolve_history_limit`) |
| `DEFAULT_ANALYTICS_MAX_DIFF_COMMITS` | `200` | `models/analytics.rs` | Default `AnalyticsOptions.maxDiffCommits` |
| `MAX_ANALYTICS_DIFF_COMMITS` | `500` | `models/analytics.rs` | Clamped via `.min(MAX_ANALYTICS_DIFF_COMMITS)`; sets `lineStatsTruncated = true` if total commits exceed limit |
| `DEFAULT_FILE_HOTSPOTS_LIMIT` | `15` | `models/analytics.rs` | Maximum top modified file hotspots retained in `RepositoryHotspots.files` |
| `DEFAULT_EXTENSION_HOTSPOTS_LIMIT` | `12` | `models/analytics.rs` | Maximum top file extension hotspots retained in `RepositoryHotspots.extensions` |
| `CACHE_SCHEMA_VERSION` | `1` | `models/cache.rs` | Expected SQLite `PRAGMA user_version` for cache tables |
| `DEFAULT_MAX_CACHE_BYTES` | `64 * 1024 * 1024` (64 MiB) | `models/cache.rs` | Default total SQLite payload budget across `history_cache` and `analytics_cache` |
| `DEFAULT_MAX_CACHE_ENTRIES` | `128` | `models/cache.rs` | Default maximum cached entries retained across all repositories |
| `MAX_CACHE_ENTRY_BYTES` | `16 * 1024 * 1024` (16 MiB) | `models/cache.rs` | Single-entry serialized JSON payload ceiling (oversized entries skip cache write gracefully) |

### 5.2 Internal Core & Frontend Constants

- `RENAME_DETECTION_MAX_DELTAS = 500` (`git/diff.rs`): Skip `diff.find_similar(...)` when delta count exceeds 500 to avoid quadratic rename matching cost.
- `RENAME_DETECTION_LIMIT = 200` (`git/diff.rs`): Passed to `DiffFindOptions::rename_limit`.
- `MAX_INSPECTABLE_BLOB_BYTES = DEFAULT_MAX_FILE_DIFF_BYTES * 2` (`1 MiB`, `git/diff.rs`): Checked via ODB headers before loading blobs (`odb.read_header(oid)`); oversized blobs skip line stats / hunk rendering without loading into RAM.
- `MOST_ACTIVE_CONTRIBUTORS_LIMIT = 5` (`git/analytics.rs`): Caps `mostActiveContributors`.
- `MAX_ANALYTICS_DELTAS_PER_COMMIT = 500` (`git/analytics.rs`): Caps per-commit deltas inspected during analytics line stats and hotspot extraction.
- `MAX_HOTSPOT_TRACKED_FILES = 20_000` (`git/analytics.rs`): Caps distinct tracked file paths in `HotspotAccumulator`; exceeding this cap stops new key insertion and sets `hotspots.truncated = true`.
- `NO_EXTENSION_LABEL = "(no ext)"` (`git/analytics.rs`): Fallback extension label when a file path has no extension.
- `SQLITE_BUSY_TIMEOUT_MS = 2_000` (`cache/sqlite.rs`): Busy wait timeout configured via `conn.busy_timeout(...)`.
- `MAX_RECENT = 8` (`src/features/repository/recentRepositories.ts`): Caps persisted recent repositories under `localStorage` key `repolens.recentRepos.v1`.

---

## 6. `AppState` & `RepositorySessionRegistry` Lifecycle

Defined in `src-tauri/src/state/sessions.rs` (with `const CACHE_DB_FILENAME: &str = "repolens-cache.sqlite3";`):

```rust
pub struct RepositorySessionEntry {
    pub id: Uuid,
    pub canonical_path: PathBuf,
    pub name: String,
}

pub struct RepositorySessionRegistry {
    sessions: RwLock<HashMap<Uuid, RepositorySessionEntry>>,
}

pub struct AppState {
    pub sessions: RepositorySessionRegistry,
    cache: RwLock<Option<SqliteCache>>,
}
```

### Lifecycle Transitions

1. **Startup & Cache Wiring (`src-tauri/src/lib.rs`)**:
   - `configure_builder` calls `configure_common_builder(builder, AppState::new())` — attaching `tauri_plugin_dialog::init()`, `.manage(state)`, and all 12 IPC command handlers — and attaches `.setup(...)`, which resolves `let cache_dir = app.path().app_cache_dir().ok();` and calls `app.state::<AppState>().set_cache_dir(cache_dir)` (constructing `SqliteCache::new(dir.join("repolens-cache.sqlite3"))` via `build_sqlite_cache` when `cache_dir` is `Some(dir)` and non-empty; errors are logged to `stderr` without failing app startup).
   - `configure_builder_with_cache_dir(builder, cache_dir)` delegates to `configure_common_builder(builder, AppState::with_cache_dir(cache_dir))` for tests or explicit cache-directory injection.
2. **Cache Initialization & Access (`AppState::new()`, `AppState::with_cache_dir`, `AppState::set_cache_dir`, `AppState::cache`)**:
   - `AppState::new()` delegates to `AppState::with_cache_dir(None)`, starting with an empty `RepositorySessionRegistry` and `cache` initially disabled (`None`).
   - `AppState::with_cache_dir(cache_dir: Option<PathBuf>)` initializes `sessions` and populates the private `cache: RwLock<Option<SqliteCache>>` via `build_sqlite_cache(cache_dir)` (filtering out empty paths and mapping `dir` to `SqliteCache::new(dir.join("repolens-cache.sqlite3"))`).
   - `AppState::set_cache_dir(&self, cache_dir: Option<PathBuf>) -> Result<(), AppError>` acquires a write lock on `cache` (returning `AppError::internal(...)` if poisoned) and replaces or disables the active `SqliteCache` handle at runtime.
   - `AppState::cache(&self) -> Result<Option<SqliteCache>, AppError>` acquires a read lock on `cache` (returning `AppError::internal(...)` if poisoned), clones the `Option<SqliteCache>` handle, and immediately drops the guard before `spawn_blocking` begins repository or SQLite work.
3. **Registration (`RepositorySessionRegistry::register(canonical_path, name)`)**:
   - Acquires a write lock on `sessions`.
   - Scans existing values for `entry.canonical_path == canonical_path`. If found, **reuses and returns the existing `Uuid`**, preventing duplicate backend sessions when the same canonical directory (or nested subdirectory / symlink resolving to it) is opened twice.
   - Otherwise generates `Uuid::new_v4()`, inserts `RepositorySessionEntry`, and returns the new `Uuid`.
4. **Resolution (`RepositorySessionRegistry::resolve_path(session_id)`)**:
   - Acquires a read lock on `sessions`.
   - Clones the entry's `PathBuf` or returns `AppError::new(ErrorCode::RepositoryNotFound, ...)` if missing.
   - Lock guard is immediately dropped before `spawn_blocking` begins `open_repository_at(&canonical_path)`.
5. **Inspection helpers**: `len()` and `is_empty()` acquire read locks on `sessions` and return `Result<_, AppError>`.
6. **Removal (`RepositorySessionRegistry::remove(session_id)`)**:
   - Acquires a write lock on `sessions` and removes `session_id`, returning `Ok(true)` if present or `Ok(false)` if already removed.
   - Triggered when the user closes a repository tab (`App.tsx::handleCloseSession`) or when a superseded `openPath` call cleans up an unused newly created session.

---

## 7. Persistent SQLite Cache Specification (`crates/repolens-core/src/cache/`)

Implemented via `rusqlite` `0.44` (`default-features = false, features = ["bundled"]`) and isolated completely from opened Git repositories inside the OS application cache directory (`app.path().app_cache_dir()` in desktop runs).

### 7.1 Connection & Reliability Configuration

Every read-write SQLite connection configures:

- `OpenFlags::SQLITE_OPEN_READ_WRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_NO_MUTEX` (or `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX` probe for `status_for_repository` when probing an existing database)
- `busy_timeout = 2000ms` (`SQLITE_BUSY_TIMEOUT_MS = 2_000`)
- `PRAGMA journal_mode = WAL;` (best-effort; falls back cleanly on restricted filesystems unless corrupt)
- `PRAGMA synchronous = NORMAL;`
- `PRAGMA temp_store = MEMORY;`
- `PRAGMA foreign_keys = ON;`

### 7.2 SQLite Schema v1 (`PRAGMA user_version = 1`)

If `PRAGMA user_version` is `0`, does not equal `CACHE_SCHEMA_VERSION` (`1`), or schema validation via `has_valid_cache_schema` (checking `COUNT(*) == 5` in `sqlite_master` and `PRAGMA table_info(...)` column definitions across all 5 tables: `schema_migrations`, `cache_repositories`, `history_cache`, `analytics_cache`, and `indexing_runs`) fails, `ensure_schema` executes a clean drop-and-recreate migration inside `TransactionBehavior::Immediate` and records schema version `1` in `schema_migrations`:

```sql
CREATE TABLE schema_migrations (
    version INTEGER PRIMARY KEY,
    description TEXT NOT NULL,
    applied_at INTEGER NOT NULL
);

CREATE TABLE cache_repositories (
    repo_key TEXT PRIMARY KEY,
    canonical_path TEXT NOT NULL,
    repo_name TEXT NOT NULL,
    last_fingerprint TEXT NOT NULL,
    last_accessed_at INTEGER NOT NULL
);

CREATE TABLE history_cache (
    cache_key TEXT PRIMARY KEY,
    repo_key TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    options_hash TEXT NOT NULL,
    commit_count INTEGER NOT NULL,
    payload_json TEXT NOT NULL,
    payload_bytes INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    last_accessed_at INTEGER NOT NULL,
    FOREIGN KEY (repo_key) REFERENCES cache_repositories(repo_key) ON DELETE CASCADE
);

CREATE TABLE analytics_cache (
    cache_key TEXT PRIMARY KEY,
    repo_key TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    options_hash TEXT NOT NULL,
    commit_count INTEGER NOT NULL,
    payload_json TEXT NOT NULL,
    payload_bytes INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    last_accessed_at INTEGER NOT NULL,
    FOREIGN KEY (repo_key) REFERENCES cache_repositories(repo_key) ON DELETE CASCADE
);

CREATE TABLE indexing_runs (
    run_id TEXT PRIMARY KEY,
    repo_key TEXT NOT NULL,
    kind TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    status TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    commit_count INTEGER,
    error_summary TEXT,
    FOREIGN KEY (repo_key) REFERENCES cache_repositories(repo_key) ON DELETE CASCADE
);

CREATE INDEX idx_history_cache_repo_fp ON history_cache (repo_key, fingerprint);
CREATE INDEX idx_history_cache_lru ON history_cache (last_accessed_at ASC, created_at ASC);
CREATE INDEX idx_analytics_cache_repo_fp ON analytics_cache (repo_key, fingerprint);
CREATE INDEX idx_analytics_cache_lru ON analytics_cache (last_accessed_at ASC, created_at ASC);
CREATE INDEX idx_indexing_runs_identity ON indexing_runs (repo_key, kind, fingerprint, status);
CREATE INDEX idx_indexing_runs_started ON indexing_runs (started_at DESC);

PRAGMA user_version = 1;
```

- **`schema_migrations`**: Upserts `(1, 'Initial RepoLens v0.2.0 SQLite cache schema', <now_secs>)` inside `ensure_schema`.
- **`indexing_runs`**: Tracks cache write lifecycle (`status = 'in_progress'` when persisting begins, atomically updated to `status = 'completed'` with `finished_at` and `commit_count` inside the same `TransactionBehavior::Immediate` transaction as the `history_cache`/`analytics_cache` upsert, or best-effort marked `status = 'failed'` with sanitized `error_summary` on abort). Cache reads (`get_entry`) consult only `history_cache` and `analytics_cache`, so interrupted `in_progress` runs never yield false cache hits and recover cleanly on subsequent writes; `clear_repository` and `clear_all` cascade/clean `indexing_runs` rows alongside cached snapshots.

### 7.3 Deterministic Key & Fingerprint Composition

All hashes use a pure-Rust FIPS 180-4 SHA-256 implementation (`Sha256`) producing 64-character lowercase hexadecimal digests (zero external crypto dependencies, deterministic across processes/platforms):

| Digest | Input Composition |
| --- | --- |
| `repo_key` | `SHA-256("repolens:repo-key:v1" + canonical_repo_path_string)` |
| `fingerprint` (`compute_repository_fingerprint`) | `SHA-256("repolens:repo-fingerprint:v1" + raw HEAD ref state [symbolic target / direct OID / unborn / not found] + repo.is_shallow() + .git/shallow & commondir/shallow bytes + HeadState + sorted discover_references entries [full_name, kind, target_oid, is_annotated_tag, is_head] + sorted raw repo.references() entries [name_bytes, kind_code, direct_oid, symbolic_target])` |
| `options_hash` (History) | `SHA-256(CACHE_SCHEMA_VERSION, "history", resolved limit, offset, include_remote_branches, include_tags, trimmed non-empty reference_filter)` — `bypass_cache` is excluded |
| `options_hash` (Analytics) | `SHA-256(CACHE_SCHEMA_VERSION, "analytics", resolved limit, include_remote_branches, include_tags, trimmed non-empty reference_filter, include_line_stats, clamped max_diff_commits)` — `bypass_cache` is excluded |
| `cache_key` | `SHA-256(CACHE_SCHEMA_VERSION, kind ["history" \| "analytics"], repo_key, fingerprint, options_hash)` |

### 7.4 Invalidation, Eviction, Fallback & Path Redaction

- **Unencrypted user-scoped local cache**: `repolens-cache.sqlite3` is stored **unencrypted** inside OS user-scoped `app_cache_dir()` (protected by OS user directory permissions), uses parameterized SQL (`rusqlite::params!`), writes zero files inside `.git`, and never caches raw repository source trees or file blobs.
- **Automatic fingerprint invalidation & post-traversal TOCTOU check**: After live `git2` computation in `crates/repolens-core/src/cache/mod.rs`, `finish_cached_write` re-computes `compute_repository_fingerprint(&opened.repo)` and skips persisting to SQLite if the repository mutated mid-traversal or fingerprint verification fails. On successful write inside `execute_put_transaction`, prior `history_cache` and `analytics_cache` rows matching `repo_key = ?1 AND fingerprint != ?2` are deleted.
- **Bounded LRU eviction (`enforce_lru_budgets`)**: Entries larger than `MAX_CACHE_ENTRY_BYTES` (`16 MiB`) skip persistence without failing live responses. Otherwise, `enforce_lru_budgets` scans combined entries from `history_cache` and `analytics_cache` ordered by `(last_accessed_at ASC, created_at ASC, rowid ASC, tbl_id ASC, cache_key ASC)`, evicting oldest entries until `total_entries <= max_cache_entries` (`128` default) and `total_bytes <= max_cache_bytes` (`64 MiB` default), then deletes orphaned `cache_repositories` rows.
- **Corrupt / read-only / I/O graceful fallback**: On database corruption (`NotADatabase`, `DatabaseCorrupt`, schema column errors), `SqliteCache` attempts to quarantine the corrupt file (`<db>.corrupt-<nanos>` + `-wal`/`-shm`/`-journal` sidecars) and recreate schema v1. Read-only cache files (`is_file_marked_readonly()` / `conn.is_readonly(rusqlite::MAIN_DB)`) report `cacheAvailable: false` with a sanitized diagnostic. Any read, JSON deserialize, lock, permission, or write failure logs to `stderr`, records a sanitized `lastError`, updates `CacheEntrySource`, and falls back to live `git2` execution without failing user queries.
- **Zero raw home path exposure**: `sanitize_error_message` redacts `db_path`, its parent directory, environment directory paths (`USERPROFILE`, `HOME`, `LOCALAPPDATA`, `APPDATA`, `XDG_CACHE_HOME`, `TMP`, `TEMP`), and path-like tokens before storing `RepositoryCacheStatus.lastError`.
