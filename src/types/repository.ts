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
  | 'InternalError';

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
  includeRemoteBranches: boolean;
  includeTags: boolean;
  referenceFilter?: string | null;
}

export interface CommitHistory {
  commits: CommitSummary[];
  visibleCommitCount: number;
  historyTruncated: boolean;
  historyLimit: number;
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
