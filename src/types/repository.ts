export type ErrorCode =
  | 'RepositoryNotFound'
  | 'InvalidRepository'
  | 'RepositoryAccessDenied'
  | 'EmptyRepository'
  | 'CommitNotFound'
  | 'ReferenceNotFound'
  | 'DiffUnavailable'
  | 'HistoryLimitReached'
  | 'UnsupportedRepositoryState'
  | 'OperationCancelled'
  | 'InternalError';

export type OperationStage =
  | 'discoveringReferences'
  | 'traversingHistory'
  | 'buildingGraph'
  | 'computingAnalytics'
  | 'diffingCommits'
  | 'readingCache'
  | 'writingCache';

export interface OperationProgressEvent {
  sessionId: string;
  operationId: string;
  operation: string;
  stage: OperationStage;
  processed: number;
  total: number | null;
  elapsedMs: number;
}

export interface ActiveOperationState {
  operationId: string;
  operation: string;
  stage: OperationStage | null;
  processed: number;
  total: number | null;
  elapsedMs: number;
}

export interface CancelOperationResult {
  cancelled: boolean;
  cancelledCount: number;
}

export interface AppError {
  code: ErrorCode;
  message: string;
}

export type HeadState =
  | {
      kind: 'unborn';
      branchName: string | null;
    }
  | {
      kind: 'attached';
      fullName: string;
      shorthand: string;
      oid: string;
    }
  | {
      kind: 'detached';
      oid: string;
    };

export type ReferenceKind = 'localBranch' | 'remoteBranch' | 'tag';

export interface ReferenceInfo {
  fullName: string;
  name: string;
  kind: ReferenceKind;
  targetOid: string;
  isHead: boolean;
  isAnnotatedTag: boolean;
  tagMessage: string | null;
}

export interface ReferenceDecoration {
  fullName: string;
  name: string;
  kind: ReferenceKind;
  isHead: boolean;
}

export interface ReferencesSnapshot {
  head: HeadState;
  localBranches: ReferenceInfo[];
  remoteBranches: ReferenceInfo[];
  tags: ReferenceInfo[];
}

export interface CommitSummary {
  oid: string;
  shortOid: string;
  summary: string;
  message: string;
  authorName: string;
  authorEmail: string;
  authorTimestamp: number;
  authorOffsetMinutes: number;
  committerName: string;
  committerEmail: string;
  committerTimestamp: number;
  committerOffsetMinutes: number;
  parentOids: string[];
  isRoot: boolean;
  isMerge: boolean;
  decorations: ReferenceDecoration[];
}

export interface HistoryOptions {
  limit?: number;
  offset?: number;
  cursor?: string | null;
  includeRemoteBranches: boolean;
  includeTags: boolean;
  referenceFilter?: string | null;
  bypassCache?: boolean;
}

export interface CommitHistory {
  commits: CommitSummary[];
  visibleCommitCount: number;
  historyTruncated: boolean;
  historyLimit: number;
  offset?: number;
  hasMore?: boolean;
  nextOffset?: number | null;
  nextCursor?: string | null;
  cursorStale?: boolean;
  cacheHit?: boolean | null;
  missingParentIds: string[];
  isEmpty: boolean;
  references: ReferencesSnapshot;
}

export interface GraphEdge {
  fromOid: string;
  toOid: string;
  fromRow: number;
  fromLane: number;
  toRow: number | null;
  toLane: number | null;
  routeLane: number;
  parentIndex: number;
  isMergeEdge: boolean;
  isBoundary: boolean;
}

export interface GraphNode {
  oid: string;
  shortOid: string;
  summary: string;
  authorName: string;
  authorTimestamp: number;
  parentOids: string[];
  lane: number;
  row: number;
  isRoot: boolean;
  isMerge: boolean;
  hasMissingParents: boolean;
  decorations: ReferenceDecoration[];
}

export interface CommitGraph {
  nodes: GraphNode[];
  edges: GraphEdge[];
  references: ReferencesSnapshot;
  visibleCommitCount: number;
  historyTruncated: boolean;
  historyLimit: number;
  hasMore?: boolean;
  nextCursor?: string | null;
  cursorStale?: boolean;
  cacheHit?: boolean | null;
  missingParentIds: string[];
  isEmpty: boolean;
  laneCount: number;
}

export interface RepositorySummary {
  name: string;
  path: string;
  isBare: boolean;
  isEmpty: boolean;
  isShallow: boolean;
  head: HeadState;
  localBranchCount: number;
  remoteBranchCount: number;
  tagCount: number;
  visibleCommitCount: number;
  historyTruncated: boolean;
  historyLimit: number;
}

export interface OpenedSessionDto {
  sessionId: string;
  summary: RepositorySummary;
}

export type ParentComparisonMode = 'parent' | 'firstParent' | 'emptyTree';

export type FileChangeStatus =
  | 'added'
  | 'modified'
  | 'deleted'
  | 'renamed'
  | 'copied'
  | 'typechange';

export interface ChangedFileSummary {
  path: string;
  oldPath: string | null;
  status: FileChangeStatus;
  isBinary: boolean;
  additions: number;
  deletions: number;
}

export interface DiffOptions {
  maxFiles?: number;
  maxLines?: number;
  maxBytes?: number;
}

export interface CommitDetail {
  oid: string;
  shortOid: string;
  summary: string;
  message: string;
  authorName: string;
  authorEmail: string;
  authorTimestamp: number;
  authorOffsetMinutes: number;
  committerName: string;
  committerEmail: string;
  committerTimestamp: number;
  committerOffsetMinutes: number;
  parentOids: string[];
  isRoot: boolean;
  isMerge: boolean;
  decorations: ReferenceDecoration[];
  comparisonMode: ParentComparisonMode;
  comparedParentOid: string | null;
  changedFileCount: number;
  totalAdditions: number;
  totalDeletions: number;
  files: ChangedFileSummary[];
  statsTruncated: boolean;
  truncationReason: string | null;
}

export type DiffLineKind = 'context' | 'added' | 'deleted';

export interface DiffLine {
  kind: DiffLineKind;
  oldLineNo: number | null;
  newLineNo: number | null;
  content: string;
}

export interface DiffHunk {
  header: string;
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  lines: DiffLine[];
}

export interface FileDiff {
  path: string;
  oldPath: string | null;
  status: FileChangeStatus;
  isBinary: boolean;
  additions: number;
  deletions: number;
  hunks: DiffHunk[];
  truncated: boolean;
  truncationReason: string | null;
}

export interface CommitDiff {
  oid: string;
  shortOid: string;
  comparisonMode: ParentComparisonMode;
  comparedParentOid: string | null;
  totalChangedFiles: number;
  totalAdditions: number;
  totalDeletions: number;
  files: FileDiff[];
  isEmpty: boolean;
  truncated: boolean;
  truncationReason: string | null;
}

export interface CompareOptions {
  commitLimit?: number;
  maxDiffFiles?: number;
}

export interface ReferenceComparison {
  baseRef: string;
  targetRef: string;
  baseOid: string;
  targetOid: string;
  mergeBaseOid: string | null;
  aheadCount: number;
  behindCount: number;
  aheadCommits: CommitSummary[];
  behindCommits: CommitSummary[];
  aheadTruncated: boolean;
  behindTruncated: boolean;
  changedFileCount: number;
  totalAdditions: number;
  totalDeletions: number;
  files: ChangedFileSummary[];
  filesTruncated: boolean;
  truncationReason: string | null;
  isIdentical: boolean;
}

export interface AnalyticsOptions {
  limit?: number;
  includeRemoteBranches?: boolean;
  includeTags?: boolean;
  referenceFilter?: string | null;
  includeLineStats?: boolean;
  maxDiffCommits?: number;
  bypassCache?: boolean;
}

export interface ActivityBucket {
  period: string;
  commitCount: number;
  additions: number;
  deletions: number;
}

export interface ContributorStat {
  identityKey: string;
  displayName: string;
  email: string | null;
  commitCount: number;
  sharePercent: number;
  additions: number;
  deletions: number;
  firstCommitTimestamp: number;
  lastCommitTimestamp: number;
}

export interface RepositoryOverview {
  name: string;
  path: string;
  head: HeadState;
  isBare: boolean;
  isEmpty: boolean;
  isShallow: boolean;
  localBranchCount: number;
  remoteBranchCount: number;
  tagCount: number;
  visibleCommitCount: number;
  contributorCount: number;
  historyTruncated: boolean;
  isPartial: boolean;
  latestCommitTimestamp: number | null;
  earliestVisibleTimestamp: number | null;
  activeDaysCount: number;
}

export interface WeekdayActivity {
  weekday: number;
  label: string;
  commitCount: number;
}

export interface HourActivity {
  hour: number;
  commitCount: number;
}

export interface TemporalCadence {
  byWeekday: WeekdayActivity[];
  byHour: HourActivity[];
  weekdayHourMatrix: number[][];
  peakWeekday: string | null;
  peakHourUtc: number | null;
}

export interface FileHotspot {
  path: string;
  touchCount: number;
  additions: number;
  deletions: number;
  lastTouchedTimestamp: number;
}

export interface ExtensionHotspot {
  extension: string;
  touchCount: number;
  distinctFileCount: number;
  additions: number;
  deletions: number;
}

export interface RepositoryHotspots {
  available: boolean;
  commitsAnalyzed: number;
  truncated: boolean;
  files: FileHotspot[];
  extensions: ExtensionHotspot[];
}

export interface ContributorAnalytics {
  overview: RepositoryOverview;
  totalCommitsAnalyzed: number;
  historyTruncated: boolean;
  isPartial: boolean;
  lineStatsAvailable: boolean;
  lineStatsCommitsAnalyzed: number;
  lineStatsTruncated: boolean;
  totalAdditions: number;
  totalDeletions: number;
  contributorCount: number;
  contributors: ContributorStat[];
  mostActiveContributors: ContributorStat[];
  activityByDay: ActivityBucket[];
  activityByMonth: ActivityBucket[];
  cadence?: TemporalCadence;
  hotspots?: RepositoryHotspots;
  cacheHit?: boolean | null;
}

export type CacheEntrySource = 'live' | 'sqliteCache' | 'unavailable';

export interface RepositoryCacheStatus {
  cacheAvailable: boolean;
  schemaVersion: number;
  repositoryCached: boolean;
  historyEntryCount: number;
  analyticsEntryCount: number;
  repositoryCacheBytes: number;
  totalCacheEntries: number;
  totalCacheBytes: number;
  maxCacheBytes: number;
  lastCachedAt: number | null;
  lastHistorySource: CacheEntrySource | null;
  lastAnalyticsSource: CacheEntrySource | null;
  lastError: string | null;
}

export interface CacheClearResult {
  clearedHistoryEntries: number;
  clearedAnalyticsEntries: number;
  clearedRepositories: number;
  status: RepositoryCacheStatus;
}

export function isAppError(value: unknown): value is AppError {
  if (typeof value !== 'object' || value === null) {
    return false;
  }
  const candidate = value as Record<string, unknown>;
  return typeof candidate.code === 'string' && typeof candidate.message === 'string';
}

export function normalizeAppError(err: unknown): AppError {
  if (isAppError(err)) {
    return err;
  }
  if (err instanceof Error) {
    return {
      code: 'InternalError',
      message: err.message,
    };
  }
  if (typeof err === 'string' && err.trim().length > 0) {
    return {
      code: 'InternalError',
      message: err,
    };
  }
  return {
    code: 'InternalError',
    message: 'An unexpected error occurred while accessing the repository.',
  };
}
