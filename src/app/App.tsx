import { useCallback, useEffect, useId, useMemo, useReducer, useRef, useState } from 'react';
import { FolderOpen, GitBranch, Plus, X } from 'lucide-react';
import { ErrorBanner } from '../components/ErrorBanner';
import { ContributorAnalyticsView } from '../features/analytics/ContributorAnalyticsView';
import { BranchComparisonView } from '../features/compare/BranchComparisonView';
import { RepositoryOverviewView } from '../features/overview/RepositoryOverviewView';
import { CommitDetailPanel } from '../features/repository/CommitDetailPanel';
import { CommitWorkspaceView } from '../features/repository/CommitWorkspaceView';
import { ReferencesSidebar } from '../features/repository/ReferencesSidebar';
import {
  loadRecentRepositories,
  removeRecentRepository,
  saveRecentRepository,
  type RecentRepositoryItem,
} from '../features/repository/recentRepositories';
import { WelcomeView } from '../features/repository/WelcomeView';
import { WorkspaceHeader, type WorkspaceView } from '../features/repository/WorkspaceHeader';
import { tauriRepoLensApi, type RepoLensApi } from '../services/tauriClient';
import {
  normalizeAppError,
  type ActiveOperationState,
  type AnalyticsOptions,
  type AppError,
  type CommitDetail,
  type CommitDiff,
  type CommitGraph,
  type CommitHistory,
  type CommitSummary,
  type ContributorAnalytics,
  type HistoryOptions,
  type OperationProgressEvent,
  type ReferenceComparison,
  type ReferencesSnapshot,
  type RepositoryCacheStatus,
  type RepositorySummary,
} from '../types/repository';
import './App.css';

type TrackedOperationSlot = 'refresh' | 'loadMore' | 'analytics';

interface SessionTab {
  sessionId: string;
  summary: RepositorySummary;
  history: CommitHistory;
  graph: CommitGraph;
  historyLimit: number;
  analyticsWindowLimit: number;
  includeRemoteBranches: boolean;
  includeTags: boolean;
  selectedReference: string | null;
  selectedCommitOid: string | null;
  activeView: WorkspaceView;
  inspectorExpanded: boolean;
  commitDetailCache: Record<string, CommitDetail>;
  commitDiffCache: Record<string, CommitDiff>;
  inspectionError: { oid: string; error: AppError } | null;
  analytics: ContributorAnalytics | null;
  analyticsStale: boolean;
  analyticsBypassCache: boolean;
  analyticsError: AppError | null;
  analyticsCancelled: boolean;
  activeOperation: ActiveOperationState | null;
  activeOperations: Partial<Record<TrackedOperationSlot, ActiveOperationState>>;
  cancelledNotice: string | null;
  cacheStatus: RepositoryCacheStatus | null;
  cacheGeneration: number;
  compareBaseRef: string;
  compareTargetRef: string;
  comparison: ReferenceComparison | null;
  compareError: AppError | null;
  error: AppError | null;
}

interface WorkspaceState {
  sessions: SessionTab[];
  activeSessionId: string | null;
  showWelcome: boolean;
}

type WorkspaceAction =
  | { type: 'UPSERT_AND_ACTIVATE'; tab: SessionTab }
  | {
      type: 'UPDATE_SESSION_DATA';
      sessionId: string;
      summary: RepositorySummary | null;
      history: CommitHistory;
      graph: CommitGraph;
      historyLimit: number;
      preserveWindowLimit?: number;
      includeRemoteBranches: boolean;
      includeTags: boolean;
      selectedReference: string | null;
      invalidateCaches: boolean;
      bypassCache?: boolean;
    }
  | {
      type: 'APPEND_COMMIT_PAGE';
      sessionId: string;
      history: CommitHistory;
      graph: CommitGraph;
    }
  | { type: 'SET_CACHE_STATUS'; sessionId: string; cacheStatus: RepositoryCacheStatus | null }
  | { type: 'SET_ALL_CACHE_STATUS'; cacheStatus: RepositoryCacheStatus | null }
  | { type: 'SET_SESSION_ERROR'; sessionId: string; error: AppError | null }
  | { type: 'SELECT_SESSION'; sessionId: string }
  | { type: 'SHOW_WELCOME' }
  | { type: 'SELECT_COMMIT'; sessionId: string; oid: string }
  | { type: 'SET_ACTIVE_VIEW'; sessionId: string; view: WorkspaceView }
  | { type: 'TOGGLE_INSPECTOR_EXPANDED'; sessionId: string }
  | {
      type: 'SET_COMMIT_INSPECTION';
      sessionId: string;
      oid: string;
      detail: CommitDetail | null;
      diff: CommitDiff | null;
      error: AppError | null;
    }
  | {
      type: 'SET_ANALYTICS';
      sessionId: string;
      analytics: ContributorAnalytics | null;
      error: AppError | null;
    }
  | { type: 'CLEAR_ANALYTICS_ERROR'; sessionId: string }
  | {
      type: 'START_OPERATION';
      sessionId: string;
      slot: TrackedOperationSlot;
      operation: ActiveOperationState;
    }
  | { type: 'UPDATE_OPERATION_PROGRESS'; event: OperationProgressEvent }
  | {
      type: 'FINISH_OPERATION';
      sessionId: string;
      slot: TrackedOperationSlot;
      operationId: string;
    }
  | { type: 'SET_CANCELLED_NOTICE'; sessionId: string; notice: string | null }
  | { type: 'SET_ANALYTICS_CANCELLED'; sessionId: string; cancelled: boolean }
  | { type: 'SET_COMPARE_BASE_REF'; sessionId: string; refName: string }
  | { type: 'SET_COMPARE_TARGET_REF'; sessionId: string; refName: string }
  | { type: 'SWAP_COMPARE_REFS'; sessionId: string }
  | {
      type: 'SET_COMPARISON';
      sessionId: string;
      comparison: ReferenceComparison | null;
      error: AppError | null;
    }
  | { type: 'CLOSE_SESSION'; sessionId: string };

const INITIAL_WORKSPACE_STATE: WorkspaceState = {
  sessions: [],
  activeSessionId: null,
  showWelcome: true,
};

export const MAX_INSPECTION_CACHE_ENTRIES = 30;

export function upsertBoundedCache<T>(
  cache: Record<string, T>,
  key: string,
  value: T,
  maxEntries = MAX_INSPECTION_CACHE_ENTRIES,
): Record<string, T> {
  const next: Record<string, T> = {};
  const existingKeys = Object.keys(cache).filter((k) => k !== key);
  const keepCount = Math.max(0, maxEntries - 1);
  const retainedKeys =
    existingKeys.length > keepCount ? existingKeys.slice(existingKeys.length - keepCount) : existingKeys;
  for (const k of retainedKeys) {
    const entry = cache[k];
    if (entry !== undefined) {
      next[k] = entry;
    }
  }
  next[key] = value;
  return next;
}

export function touchBoundedCache<T>(cache: Record<string, T>, key: string): Record<string, T> {
  const existing = cache[key];
  if (existing === undefined) {
    return cache;
  }
  const keys = Object.keys(cache);
  if (keys[keys.length - 1] === key) {
    return cache;
  }
  const next: Record<string, T> = {};
  for (const k of keys) {
    if (k !== key) {
      const entry = cache[k];
      if (entry !== undefined) {
        next[k] = entry;
      }
    }
  }
  next[key] = existing;
  return next;
}

function pickDefaultCompareRefs(references: ReferencesSnapshot): {
  baseRef: string;
  targetRef: string;
} {
  const allRefs = [
    ...references.localBranches,
    ...references.remoteBranches,
    ...references.tags,
  ];
  const baseRef =
    references.head.kind === 'attached'
      ? references.head.fullName
      : (allRefs[0]?.fullName ?? '');
  const targetRef =
    allRefs.find((item) => item.fullName !== baseRef)?.fullName ?? baseRef;
  return { baseRef, targetRef };
}

function mergeSummaryWithHistory(
  prev: RepositorySummary,
  history: CommitHistory,
  updateCommitCounts: boolean,
): RepositorySummary {
  return {
    ...prev,
    head: history.references.head,
    localBranchCount: history.references.localBranches.length,
    remoteBranchCount: history.references.remoteBranches.length,
    tagCount: history.references.tags.length,
    ...(updateCommitCounts
      ? {
          isEmpty: history.isEmpty,
          visibleCommitCount: history.visibleCommitCount,
          historyTruncated: history.historyTruncated,
          historyLimit: history.historyLimit,
        }
      : {}),
  };
}

const MAX_WORKSPACE_HISTORY_CAP = 50000;
const MAX_LOAD_MORE_PAGE_SIZE = 2000;

function mergeCommitHistoryPage(
  existingHistory: CommitHistory,
  page: CommitHistory,
  pageWindowLimit: number,
): CommitHistory {
  const seenOids = new Set<string>();
  const mergedCommits: CommitSummary[] = [];

  for (const commit of existingHistory.commits) {
    if (!seenOids.has(commit.oid)) {
      seenOids.add(commit.oid);
      mergedCommits.push(commit);
    }
  }
  for (const commit of page.commits) {
    if (!seenOids.has(commit.oid)) {
      seenOids.add(commit.oid);
      mergedCommits.push(commit);
    }
  }

  const missingParentIds: string[] = [];
  const missingSeen = new Set<string>();
  for (const commit of mergedCommits) {
    for (const parentOid of commit.parentOids) {
      if (!seenOids.has(parentOid) && !missingSeen.has(parentOid)) {
        missingSeen.add(parentOid);
        missingParentIds.push(parentOid);
      }
    }
  }

  const historyTruncated = Boolean(page.historyTruncated);
  const hasMore = Boolean(
    (page.hasMore ?? page.historyTruncated) && mergedCommits.length < MAX_WORKSPACE_HISTORY_CAP,
  );

  return {
    ...existingHistory,
    commits: mergedCommits,
    visibleCommitCount: mergedCommits.length,
    historyTruncated,
    historyLimit: pageWindowLimit,
    hasMore,
    nextOffset: hasMore ? (page.nextOffset ?? null) : null,
    nextCursor: hasMore ? (page.nextCursor ?? null) : null,
    cursorStale: false,
    cacheHit: page.cacheHit ?? existingHistory.cacheHit,
    missingParentIds,
    references: page.references ?? existingHistory.references,
  };
}

function pickPrimaryOperation(
  operations: Partial<Record<TrackedOperationSlot, ActiveOperationState>>,
): ActiveOperationState | null {
  return operations.refresh ?? operations.loadMore ?? operations.analytics ?? null;
}

function mapSession(
  sessions: SessionTab[],
  sessionId: string,
  updater: (tab: SessionTab) => SessionTab,
): SessionTab[] {
  return sessions.map((tab) => (tab.sessionId === sessionId ? updater(tab) : tab));
}

function addSessionToSet(prev: Set<string>, sessionId: string): Set<string> {
  if (prev.has(sessionId)) {
    return prev;
  }
  const next = new Set(prev);
  next.add(sessionId);
  return next;
}

function deleteSessionFromSet(prev: Set<string>, sessionId: string): Set<string> {
  if (!prev.has(sessionId)) {
    return prev;
  }
  const next = new Set(prev);
  next.delete(sessionId);
  return next;
}

function workspaceReducer(state: WorkspaceState, action: WorkspaceAction): WorkspaceState {
  switch (action.type) {
    case 'UPSERT_AND_ACTIVATE': {
      const exists = state.sessions.some((s) => s.sessionId === action.tab.sessionId);
      const sessions = exists
        ? state.sessions.map((s) => (s.sessionId === action.tab.sessionId ? action.tab : s))
        : [...state.sessions, action.tab];
      return {
        sessions,
        activeSessionId: action.tab.sessionId,
        showWelcome: false,
      };
    }
    case 'UPDATE_SESSION_DATA': {
      const isUnfiltered =
        action.selectedReference === null && action.includeRemoteBranches && action.includeTags;
      const effectiveWindowLimit = action.preserveWindowLimit ?? action.historyLimit;
      const sessions = mapSession(state.sessions, action.sessionId, (tab) => {
        const stillHasSelected =
          tab.selectedCommitOid !== null &&
          action.history.commits.some((c) => c.oid === tab.selectedCommitOid);

        const nextSummary = action.summary
          ? action.preserveWindowLimit !== undefined
            ? isUnfiltered
              ? { ...action.summary, historyLimit: effectiveWindowLimit }
              : {
                  ...action.summary,
                  isEmpty: tab.summary.isEmpty,
                  visibleCommitCount: tab.summary.visibleCommitCount,
                  historyTruncated: tab.summary.historyTruncated,
                  historyLimit: tab.summary.historyLimit,
                }
            : action.summary
          : mergeSummaryWithHistory(tab.summary, action.history, isUnfiltered);

        const nextAnalyticsWindowLimit = isUnfiltered
          ? effectiveWindowLimit
          : tab.analyticsWindowLimit;
        const analyticsWindowChanged =
          isUnfiltered && nextAnalyticsWindowLimit !== tab.analyticsWindowLimit;

        return {
          ...tab,
          summary: nextSummary,
          history: action.history,
          graph: action.graph,
          historyLimit: effectiveWindowLimit,
          analyticsWindowLimit: nextAnalyticsWindowLimit,
          includeRemoteBranches: action.includeRemoteBranches,
          includeTags: action.includeTags,
          selectedReference: action.selectedReference,
          selectedCommitOid: stillHasSelected
            ? tab.selectedCommitOid
            : (action.history.commits[0]?.oid ?? null),
          commitDetailCache: action.invalidateCaches ? {} : tab.commitDetailCache,
          commitDiffCache: action.invalidateCaches ? {} : tab.commitDiffCache,
          inspectionError: action.invalidateCaches ? null : tab.inspectionError,
          analyticsStale:
            action.invalidateCaches || (analyticsWindowChanged && tab.analytics !== null)
              ? true
              : tab.analyticsStale,
          analyticsBypassCache: action.invalidateCaches
            ? Boolean(action.bypassCache)
            : tab.analyticsBypassCache,
          analyticsError: action.invalidateCaches ? null : tab.analyticsError,
          analyticsCancelled:
            action.invalidateCaches || (analyticsWindowChanged && tab.analytics !== null)
              ? false
              : tab.analyticsCancelled,
          cancelledNotice: null,
          cacheGeneration: action.invalidateCaches ? tab.cacheGeneration + 1 : tab.cacheGeneration,
          comparison: action.invalidateCaches ? null : tab.comparison,
          error: null,
        };
      });
      return { ...state, sessions };
    }
    case 'APPEND_COMMIT_PAGE': {
      const sessions = mapSession(state.sessions, action.sessionId, (tab) => {
        const isUnfiltered =
          tab.selectedReference === null && tab.includeRemoteBranches && tab.includeTags;
        const nextAnalyticsWindowLimit = isUnfiltered
          ? Math.max(tab.analyticsWindowLimit, action.history.commits.length)
          : tab.analyticsWindowLimit;
        return {
          ...tab,
          summary: mergeSummaryWithHistory(tab.summary, action.history, isUnfiltered),
          history: action.history,
          graph: action.graph,
          analyticsWindowLimit: nextAnalyticsWindowLimit,
          analyticsStale: isUnfiltered && tab.analytics !== null ? true : tab.analyticsStale,
          analyticsCancelled:
            isUnfiltered && tab.analytics !== null ? false : tab.analyticsCancelled,
          cancelledNotice: null,
          error: null,
        };
      });
      return { ...state, sessions };
    }
    case 'SET_CACHE_STATUS':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          cacheStatus: action.cacheStatus,
        })),
      };
    case 'SET_ALL_CACHE_STATUS':
      return {
        ...state,
        sessions: state.sessions.map((tab) => ({
          ...tab,
          cacheStatus: action.cacheStatus,
        })),
      };
    case 'SET_SESSION_ERROR':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          error: action.error,
        })),
      };
    case 'SELECT_SESSION':
      return {
        ...state,
        activeSessionId: action.sessionId,
        showWelcome: false,
      };
    case 'SHOW_WELCOME':
      return {
        ...state,
        showWelcome: true,
      };
    case 'SELECT_COMMIT':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          selectedCommitOid: action.oid,
          commitDetailCache: touchBoundedCache(tab.commitDetailCache, action.oid),
          commitDiffCache: touchBoundedCache(tab.commitDiffCache, action.oid),
        })),
      };
    case 'SET_ACTIVE_VIEW':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          activeView: action.view,
          inspectorExpanded: action.view === 'history' ? tab.inspectorExpanded : false,
        })),
      };
    case 'TOGGLE_INSPECTOR_EXPANDED':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          inspectorExpanded: !tab.inspectorExpanded,
        })),
      };
    case 'SET_COMMIT_INSPECTION':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          commitDetailCache: action.detail
            ? upsertBoundedCache(tab.commitDetailCache, action.oid, action.detail)
            : tab.commitDetailCache,
          commitDiffCache: action.diff
            ? upsertBoundedCache(tab.commitDiffCache, action.oid, action.diff)
            : tab.commitDiffCache,
          inspectionError: action.error ? { oid: action.oid, error: action.error } : null,
        })),
      };
    case 'SET_ANALYTICS':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          analytics: action.analytics ?? tab.analytics,
          analyticsStale: action.analytics ? false : tab.analyticsStale,
          analyticsBypassCache: action.analytics ? false : tab.analyticsBypassCache,
          analyticsError: action.error,
          analyticsCancelled: false,
        })),
      };
    case 'CLEAR_ANALYTICS_ERROR':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          analyticsError: null,
          analyticsCancelled: false,
          analyticsStale: true,
        })),
      };
    case 'START_OPERATION':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => {
          const activeOperations = {
            ...tab.activeOperations,
            [action.slot]: action.operation,
          };
          return {
            ...tab,
            activeOperations,
            activeOperation: action.operation,
            ...(action.slot === 'refresh' || action.slot === 'loadMore'
              ? { cancelledNotice: null }
              : {}),
            ...(action.slot === 'analytics' ? { analyticsCancelled: false } : {}),
          };
        }),
      };
    case 'UPDATE_OPERATION_PROGRESS': {
      const { event } = action;
      const target = state.sessions.find((tab) => tab.sessionId === event.sessionId);
      if (!target) {
        return state;
      }
      const slots: TrackedOperationSlot[] = ['refresh', 'loadMore', 'analytics'];
      const matchedSlot = slots.find(
        (slot) => target.activeOperations[slot]?.operationId === event.operationId,
      );
      if (!matchedSlot) {
        return state;
      }
      const currentOp = target.activeOperations[matchedSlot]!;
      if (
        currentOp.stage === event.stage &&
        currentOp.processed === event.processed &&
        currentOp.total === event.total &&
        currentOp.elapsedMs === event.elapsedMs &&
        currentOp.operation === event.operation
      ) {
        return state;
      }
      const updatedOp: ActiveOperationState = {
        operationId: currentOp.operationId,
        operation: event.operation || currentOp.operation,
        stage: event.stage,
        processed: event.processed,
        total: event.total,
        elapsedMs: event.elapsedMs,
      };
      return {
        ...state,
        sessions: mapSession(state.sessions, event.sessionId, (tab) => {
          const activeOperations = {
            ...tab.activeOperations,
            [matchedSlot]: updatedOp,
          };
          return {
            ...tab,
            activeOperations,
            activeOperation:
              tab.activeOperation?.operationId === event.operationId
                ? updatedOp
                : (tab.activeOperation ?? updatedOp),
          };
        }),
      };
    }
    case 'FINISH_OPERATION':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => {
          const existing = tab.activeOperations[action.slot];
          if (!existing || existing.operationId !== action.operationId) {
            return tab;
          }
          const activeOperations = { ...tab.activeOperations };
          delete activeOperations[action.slot];
          return {
            ...tab,
            activeOperations,
            activeOperation:
              tab.activeOperation?.operationId === action.operationId
                ? pickPrimaryOperation(activeOperations)
                : tab.activeOperation,
          };
        }),
      };
    case 'SET_CANCELLED_NOTICE':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          cancelledNotice: action.notice,
        })),
      };
    case 'SET_ANALYTICS_CANCELLED':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          analyticsCancelled: action.cancelled,
          analyticsError: null,
        })),
      };
    case 'SET_COMPARE_BASE_REF':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          compareBaseRef: action.refName,
          compareError: null,
        })),
      };
    case 'SET_COMPARE_TARGET_REF':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          compareTargetRef: action.refName,
          compareError: null,
        })),
      };
    case 'SWAP_COMPARE_REFS':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          compareBaseRef: tab.compareTargetRef,
          compareTargetRef: tab.compareBaseRef,
          compareError: null,
        })),
      };
    case 'SET_COMPARISON':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          comparison: action.comparison ?? (action.error ? null : tab.comparison),
          compareError: action.error,
        })),
      };
    case 'CLOSE_SESSION': {
      const remaining = state.sessions.filter((s) => s.sessionId !== action.sessionId);
      if (state.activeSessionId === action.sessionId) {
        const nextActive = remaining[remaining.length - 1]?.sessionId ?? null;
        return {
          sessions: remaining,
          activeSessionId: nextActive,
          showWelcome: nextActive === null,
        };
      }
      return {
        ...state,
        sessions: remaining,
      };
    }
  }
}

interface AppProps {
  api?: RepoLensApi;
}

const DEFAULT_LIMIT = 2000;

export function App({ api = tauriRepoLensApi }: AppProps) {
  const [workspace, dispatch] = useReducer(workspaceReducer, INITIAL_WORKSPACE_STATE);
  const viewTabIdPrefix = useId();
  const viewPanelId = `${viewTabIdPrefix}-panel`;
  const [recentRepositories, setRecentRepositories] = useState<RecentRepositoryItem[]>(() =>
    loadRecentRepositories(),
  );
  const [isOpening, setIsOpening] = useState(false);
  const [refreshingSessions, setRefreshingSessions] = useState<Set<string>>(() => new Set());
  const [loadingMoreSessions, setLoadingMoreSessions] = useState<Set<string>>(() => new Set());
  const [clearingCacheSessions, setClearingCacheSessions] = useState<Set<string>>(() => new Set());
  const [comparingSessions, setComparingSessions] = useState<Set<string>>(() => new Set());
  const [error, setError] = useState<AppError | null>(null);

  const openSeqRef = useRef(0);
  const requestSeqRef = useRef(0);
  const operationSeqRef = useRef(0);
  const reloadSeqMapRef = useRef<Map<string, number>>(new Map());
  const loadMoreSeqMapRef = useRef<Map<string, number>>(new Map());
  const inspectSeqMapRef = useRef<Map<string, number>>(new Map());
  const inFlightInspectMapRef = useRef<Map<string, string>>(new Map());
  const analyticsSeqMapRef = useRef<Map<string, number>>(new Map());
  const inFlightAnalyticsMapRef = useRef<Map<string, string>>(new Map());
  const compareSeqMapRef = useRef<Map<string, number>>(new Map());
  const cacheStatusSeqMapRef = useRef<Map<string, number>>(new Map());
  const clearCacheSeqMapRef = useRef<Map<string, number>>(new Map());
  const activeOpIdsRef = useRef<Map<string, Partial<Record<TrackedOperationSlot, string>>>>(
    new Map(),
  );
  const inFlightReloadRef = useRef<Set<string>>(new Set());
  const inFlightLoadMoreRef = useRef<Set<string>>(new Set());
  const inFlightClearCacheRef = useRef<Set<string>>(new Set());
  const sessionsRef = useRef<SessionTab[]>(workspace.sessions);
  const supportsCancellation = typeof api.cancelRepositoryOperation === 'function';

  const nextOperationId = useCallback((sessionId: string, kind: string): string => {
    operationSeqRef.current += 1;
    return `op-${operationSeqRef.current}-${kind}-${sessionId}`;
  }, []);

  const setActiveSlotOpId = useCallback(
    (sessionId: string, slot: TrackedOperationSlot, operationId: string) => {
      const current = activeOpIdsRef.current.get(sessionId) ?? {};
      activeOpIdsRef.current.set(sessionId, { ...current, [slot]: operationId });
    },
    [],
  );

  const clearActiveSlotOpId = useCallback(
    (sessionId: string, slot: TrackedOperationSlot, operationId: string) => {
      const current = activeOpIdsRef.current.get(sessionId);
      if (!current || current[slot] !== operationId) {
        return;
      }
      const next = { ...current };
      delete next[slot];
      if (Object.keys(next).length === 0) {
        activeOpIdsRef.current.delete(sessionId);
      } else {
        activeOpIdsRef.current.set(sessionId, next);
      }
    },
    [],
  );

  useEffect(() => {
    sessionsRef.current = workspace.sessions;
  }, [workspace.sessions]);

  useEffect(() => {
    if (typeof api.onOperationProgress !== 'function') {
      return;
    }
    let cancelled = false;
    let unlisten: (() => void) | undefined;

    void Promise.resolve(
      api.onOperationProgress((event) => {
        if (cancelled) {
          return;
        }
        dispatch({ type: 'UPDATE_OPERATION_PROGRESS', event });
      }),
    )
      .then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {
        // Progress listener unavailable outside Tauri runtime; degrade cleanly.
      });

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [api]);

  const resetSessionAsyncState = useCallback((sessionId: string, mode: 'bump' | 'delete') => {
    const seqMaps = [
      reloadSeqMapRef.current,
      loadMoreSeqMapRef.current,
      inspectSeqMapRef.current,
      analyticsSeqMapRef.current,
      compareSeqMapRef.current,
      cacheStatusSeqMapRef.current,
      clearCacheSeqMapRef.current,
    ];
    for (const seqMap of seqMaps) {
      if (mode === 'bump') {
        seqMap.set(sessionId, ++requestSeqRef.current);
      } else {
        seqMap.delete(sessionId);
      }
    }
    activeOpIdsRef.current.delete(sessionId);
    inFlightInspectMapRef.current.delete(sessionId);
    inFlightAnalyticsMapRef.current.delete(sessionId);
    inFlightReloadRef.current.delete(sessionId);
    inFlightLoadMoreRef.current.delete(sessionId);
    inFlightClearCacheRef.current.delete(sessionId);
    setComparingSessions((prev) => deleteSessionFromSet(prev, sessionId));
    setRefreshingSessions((prev) => deleteSessionFromSet(prev, sessionId));
    setLoadingMoreSessions((prev) => deleteSessionFromSet(prev, sessionId));
    setClearingCacheSessions((prev) => deleteSessionFromSet(prev, sessionId));
  }, []);

  const activeSession = useMemo(
    () => workspace.sessions.find((s) => s.sessionId === workspace.activeSessionId) ?? null,
    [workspace.sessions, workspace.activeSessionId],
  );

  const isActiveRefreshing = activeSession !== null && refreshingSessions.has(activeSession.sessionId);
  const isActiveLoadingMore =
    activeSession !== null && loadingMoreSessions.has(activeSession.sessionId);
  const isActiveClearingCache =
    activeSession !== null && clearingCacheSessions.has(activeSession.sessionId);

  const refreshCacheStatus = useCallback(
    async (sessionId: string) => {
      if (typeof api.getCacheStatus !== 'function') {
        return;
      }
      const nextSeq = ++requestSeqRef.current;
      cacheStatusSeqMapRef.current.set(sessionId, nextSeq);

      try {
        const status = await api.getCacheStatus(sessionId).catch(() => null);
        if (cacheStatusSeqMapRef.current.get(sessionId) !== nextSeq) {
          return;
        }
        dispatch({
          type: 'SET_CACHE_STATUS',
          sessionId,
          cacheStatus: status ?? null,
        });
      } catch {
        // Degrade safely without surfacing cache diagnostic failures as workspace errors.
      }
    },
    [api],
  );

  const loadCommitInspection = useCallback(
    async (sessionId: string, oid: string, cacheGeneration: number) => {
      const requestKey = `${oid}:${cacheGeneration}`;
      if (inFlightInspectMapRef.current.get(sessionId) === requestKey) {
        return;
      }
      const nextSeq = ++requestSeqRef.current;
      inspectSeqMapRef.current.set(sessionId, nextSeq);
      inFlightInspectMapRef.current.set(sessionId, requestKey);

      try {
        const [detailRes, diffRes] = await Promise.allSettled([
          api.getCommitDetail(sessionId, oid),
          api.getCommitDiff(sessionId, oid),
        ]);

        if (inspectSeqMapRef.current.get(sessionId) !== nextSeq) {
          return;
        }

        const detail = detailRes.status === 'fulfilled' ? detailRes.value : null;
        const diff = diffRes.status === 'fulfilled' ? diffRes.value : null;
        const failure =
          diffRes.status === 'rejected'
            ? normalizeAppError(diffRes.reason)
            : detailRes.status === 'rejected'
              ? normalizeAppError(detailRes.reason)
              : null;

        dispatch({
          type: 'SET_COMMIT_INSPECTION',
          sessionId,
          oid,
          detail,
          diff,
          error: failure,
        });
      } finally {
        if (inspectSeqMapRef.current.get(sessionId) === nextSeq) {
          inFlightInspectMapRef.current.delete(sessionId);
        }
      }
    },
    [api],
  );

  const loadAnalytics = useCallback(
    async (
      sessionId: string,
      historyLimit: number,
      cacheGeneration: number,
      bypassCache: boolean,
    ) => {
      const requestKey = `${historyLimit}:${cacheGeneration}:${bypassCache ? '1' : '0'}`;
      if (inFlightAnalyticsMapRef.current.get(sessionId) === requestKey) {
        return;
      }
      const nextSeq = ++requestSeqRef.current;
      analyticsSeqMapRef.current.set(sessionId, nextSeq);
      inFlightAnalyticsMapRef.current.set(sessionId, requestKey);

      const previousOpId = activeOpIdsRef.current.get(sessionId)?.analytics;
      if (previousOpId && supportsCancellation) {
        void api.cancelRepositoryOperation?.(previousOpId, sessionId).catch(() => undefined);
      }
      const operationId = nextOperationId(sessionId, 'analytics');
      setActiveSlotOpId(sessionId, 'analytics', operationId);
      dispatch({
        type: 'START_OPERATION',
        sessionId,
        slot: 'analytics',
        operation: {
          operationId,
          operation: 'analytics',
          stage: null,
          processed: 0,
          total: null,
          elapsedMs: 0,
        },
      });

      try {
        const analyticsOptions: AnalyticsOptions = {
          limit: historyLimit,
          includeRemoteBranches: true,
          includeTags: true,
          includeLineStats: true,
          ...(bypassCache ? { bypassCache: true } : {}),
        };
        const analytics = supportsCancellation
          ? await api.getContributorAnalytics(sessionId, analyticsOptions, operationId)
          : await api.getContributorAnalytics(sessionId, analyticsOptions);

        if (analyticsSeqMapRef.current.get(sessionId) !== nextSeq) {
          return;
        }

        dispatch({
          type: 'SET_ANALYTICS',
          sessionId,
          analytics,
          error: null,
        });
        void refreshCacheStatus(sessionId);
      } catch (err) {
        if (analyticsSeqMapRef.current.get(sessionId) === nextSeq) {
          const appError = normalizeAppError(err);
          if (appError.code === 'OperationCancelled') {
            dispatch({
              type: 'SET_ANALYTICS_CANCELLED',
              sessionId,
              cancelled: true,
            });
          } else {
            dispatch({
              type: 'SET_ANALYTICS',
              sessionId,
              analytics: null,
              error: appError,
            });
          }
        }
      } finally {
        clearActiveSlotOpId(sessionId, 'analytics', operationId);
        dispatch({
          type: 'FINISH_OPERATION',
          sessionId,
          slot: 'analytics',
          operationId,
        });
        if (analyticsSeqMapRef.current.get(sessionId) === nextSeq) {
          inFlightAnalyticsMapRef.current.delete(sessionId);
        }
      }
    },
    [api, clearActiveSlotOpId, nextOperationId, refreshCacheStatus, setActiveSlotOpId, supportsCancellation],
  );

  const handleCompareReferences = useCallback(
    async (sessionId: string, baseRef: string, targetRef: string) => {
      const trimmedBase = baseRef.trim();
      const trimmedTarget = targetRef.trim();
      if (!trimmedBase || !trimmedTarget) {
        return;
      }

      const nextSeq = ++requestSeqRef.current;
      compareSeqMapRef.current.set(sessionId, nextSeq);

      setComparingSessions((prev) => addSessionToSet(prev, sessionId));

      try {
        const comparison = await api.compareReferences(sessionId, trimmedBase, trimmedTarget);
        if (compareSeqMapRef.current.get(sessionId) !== nextSeq) {
          return;
        }
        dispatch({
          type: 'SET_COMPARISON',
          sessionId,
          comparison,
          error: null,
        });
      } catch (err) {
        if (compareSeqMapRef.current.get(sessionId) === nextSeq) {
          dispatch({
            type: 'SET_COMPARISON',
            sessionId,
            comparison: null,
            error: normalizeAppError(err),
          });
        }
      } finally {
        if (
          !compareSeqMapRef.current.has(sessionId) ||
          compareSeqMapRef.current.get(sessionId) === nextSeq
        ) {
          setComparingSessions((prev) => deleteSessionFromSet(prev, sessionId));
        }
      }
    },
    [api],
  );

  const activeSessionId = activeSession?.sessionId ?? null;
  const activeSessionView = activeSession?.activeView ?? null;
  const activeSelectedOid = activeSession?.selectedCommitOid ?? null;
  const activeCacheGeneration = activeSession?.cacheGeneration ?? 0;
  const activeHasDetail =
    activeSession !== null &&
    activeSelectedOid !== null &&
    Boolean(activeSession.commitDetailCache[activeSelectedOid]);
  const activeHasDiff =
    activeSession !== null &&
    activeSelectedOid !== null &&
    Boolean(activeSession.commitDiffCache[activeSelectedOid]);
  const activeHasInspectionError =
    activeSession !== null &&
    activeSelectedOid !== null &&
    activeSession.inspectionError?.oid === activeSelectedOid;

  useEffect(() => {
    if (
      !activeSessionId ||
      activeSessionView !== 'history' ||
      !activeSelectedOid ||
      (activeHasDetail && activeHasDiff) ||
      activeHasInspectionError
    ) {
      return;
    }
    void loadCommitInspection(activeSessionId, activeSelectedOid, activeCacheGeneration);
  }, [
    activeSessionId,
    activeSessionView,
    activeSelectedOid,
    activeHasDetail,
    activeHasDiff,
    activeHasInspectionError,
    activeCacheGeneration,
    loadCommitInspection,
  ]);

  const activeNeedsAnalytics =
    activeSession !== null &&
    (activeSession.activeView === 'overview' || activeSession.activeView === 'analytics') &&
    (activeSession.analytics === null || activeSession.analyticsStale) &&
    activeSession.analyticsError === null &&
    !activeSession.analyticsCancelled;
  const activeHistoryLimit = activeSession?.historyLimit ?? DEFAULT_LIMIT;
  const activeAnalyticsWindowLimit = activeSession?.analyticsWindowLimit ?? DEFAULT_LIMIT;
  const activeAnalyticsBypassCache = activeSession?.analyticsBypassCache ?? false;
  const isActiveAnalyticsLoading = activeNeedsAnalytics;

  useEffect(() => {
    if (!activeSessionId || !activeNeedsAnalytics) {
      return;
    }
    void loadAnalytics(
      activeSessionId,
      activeAnalyticsWindowLimit,
      activeCacheGeneration,
      activeAnalyticsBypassCache,
    );
  }, [
    activeSessionId,
    activeNeedsAnalytics,
    activeAnalyticsWindowLimit,
    activeCacheGeneration,
    activeAnalyticsBypassCache,
    loadAnalytics,
  ]);

  const openPath = useCallback(
    async (rawPath: string) => {
      const path = rawPath.trim();
      if (!path) {
        return;
      }

      const seq = ++openSeqRef.current;
      setIsOpening(true);
      setError(null);

      let openedSessionId: string | null = null;
      let alreadyExisted = false;

      try {
        const opened = await api.openRepository(path);
        openedSessionId = opened.sessionId;
        alreadyExisted = sessionsRef.current.some((s) => s.sessionId === opened.sessionId);

        if (seq !== openSeqRef.current) {
          if (!alreadyExisted) {
            void api.closeRepository(opened.sessionId).catch(() => undefined);
          }
          return;
        }

        const initialOptions: HistoryOptions = {
          limit: DEFAULT_LIMIT,
          includeRemoteBranches: true,
          includeTags: true,
          referenceFilter: null,
        };

        const openOpId = supportsCancellation
          ? nextOperationId(opened.sessionId, 'open')
          : undefined;
        const [history, graph] = await Promise.all([
          openOpId !== undefined
            ? api.getCommitHistory(opened.sessionId, initialOptions, openOpId)
            : api.getCommitHistory(opened.sessionId, initialOptions),
          openOpId !== undefined
            ? api.getCommitGraph(opened.sessionId, initialOptions, openOpId)
            : api.getCommitGraph(opened.sessionId, initialOptions),
        ]);

        if (seq !== openSeqRef.current) {
          if (!alreadyExisted) {
            if (supportsCancellation) {
              void api.cancelRepositoryOperation?.(null, opened.sessionId).catch(() => undefined);
            }
            void api.closeRepository(opened.sessionId).catch(() => undefined);
          }
          return;
        }

        const firstCommitOid = history.commits[0]?.oid ?? null;
        const defaultRefs = pickDefaultCompareRefs(history.references);
        const nextTab: SessionTab = {
          sessionId: opened.sessionId,
          summary: opened.summary,
          history,
          graph,
          historyLimit: DEFAULT_LIMIT,
          analyticsWindowLimit: DEFAULT_LIMIT,
          includeRemoteBranches: true,
          includeTags: true,
          selectedReference: null,
          selectedCommitOid: firstCommitOid,
          activeView: 'history',
          inspectorExpanded: false,
          commitDetailCache: {},
          commitDiffCache: {},
          inspectionError: null,
          analytics: null,
          analyticsStale: true,
          analyticsBypassCache: false,
          analyticsError: null,
          analyticsCancelled: false,
          activeOperation: null,
          activeOperations: {},
          cancelledNotice: null,
          cacheStatus: null,
          cacheGeneration: 0,
          compareBaseRef: defaultRefs.baseRef,
          compareTargetRef: defaultRefs.targetRef,
          comparison: null,
          compareError: null,
          error: null,
        };

        resetSessionAsyncState(opened.sessionId, 'bump');
        dispatch({ type: 'UPSERT_AND_ACTIVATE', tab: nextTab });
        setRecentRepositories(
          saveRecentRepository({ path: opened.summary.path, name: opened.summary.name }),
        );
        void refreshCacheStatus(opened.sessionId);
      } catch (err) {
        if (openedSessionId && !alreadyExisted) {
          void api.closeRepository(openedSessionId).catch(() => undefined);
        }
        if (seq === openSeqRef.current) {
          setError(normalizeAppError(err));
        }
      } finally {
        if (seq === openSeqRef.current) {
          setIsOpening(false);
        }
      }
    },
    [api, nextOperationId, refreshCacheStatus, resetSessionAsyncState, supportsCancellation],
  );

  const handleBrowseDirectory = useCallback(async () => {
    setError(null);
    try {
      const picked = await api.pickRepositoryDirectory();
      if (picked) {
        await openPath(picked);
      }
    } catch (err) {
      setError(normalizeAppError(err));
    }
  }, [api, openPath]);

  const reloadSession = useCallback(
    async (
      sessionId: string,
      nextLimit: number,
      includeRemoteBranches: boolean,
      includeTags: boolean,
      referenceFilter: string | null,
      refreshSummary: boolean,
      reloadOptions?: {
        bypassCache?: boolean;
        preserveWindowLimit?: number;
      },
    ) => {
      const bypassCache = Boolean(reloadOptions?.bypassCache);
      const preserveWindowLimit = reloadOptions?.preserveWindowLimit;
      const effectiveWindowLimit = preserveWindowLimit ?? nextLimit;
      const isUnfiltered =
        referenceFilter === null && includeRemoteBranches && includeTags;
      const previousOpId = activeOpIdsRef.current.get(sessionId)?.refresh;
      if (previousOpId && supportsCancellation) {
        void api.cancelRepositoryOperation?.(previousOpId, sessionId).catch(() => undefined);
      }
      const nextSeq = ++requestSeqRef.current;
      reloadSeqMapRef.current.set(sessionId, nextSeq);
      loadMoreSeqMapRef.current.set(sessionId, ++requestSeqRef.current);
      inFlightReloadRef.current.add(sessionId);
      inFlightLoadMoreRef.current.delete(sessionId);
      setLoadingMoreSessions((prev) => deleteSessionFromSet(prev, sessionId));

      const operationId = nextOperationId(sessionId, 'refresh');
      setActiveSlotOpId(sessionId, 'refresh', operationId);
      dispatch({
        type: 'START_OPERATION',
        sessionId,
        slot: 'refresh',
        operation: {
          operationId,
          operation: 'refresh',
          stage: null,
          processed: 0,
          total: null,
          elapsedMs: 0,
        },
      });
      setRefreshingSessions((prev) => addSessionToSet(prev, sessionId));
      dispatch({ type: 'SET_SESSION_ERROR', sessionId, error: null });

      try {
        const options: HistoryOptions = {
          limit: nextLimit,
          includeRemoteBranches,
          includeTags,
          referenceFilter,
          ...(bypassCache ? { bypassCache: true } : {}),
        };

        const [history, graph, summary] = await Promise.all([
          supportsCancellation
            ? api.getCommitHistory(sessionId, options, operationId)
            : api.getCommitHistory(sessionId, options),
          supportsCancellation
            ? api.getCommitGraph(sessionId, options, operationId)
            : api.getCommitGraph(sessionId, options),
          refreshSummary
            ? supportsCancellation
              ? api.getRepositorySummary(sessionId, nextLimit, operationId)
              : api.getRepositorySummary(sessionId, nextLimit)
            : Promise.resolve(null),
        ]);

        if (reloadSeqMapRef.current.get(sessionId) !== nextSeq) {
          return;
        }

        const existingTab = sessionsRef.current.find((s) => s.sessionId === sessionId);
        const limitChanged = existingTab
          ? existingTab.historyLimit !== effectiveWindowLimit ||
            (isUnfiltered && existingTab.analyticsWindowLimit !== effectiveWindowLimit)
          : false;
        const invalidateCaches = refreshSummary || limitChanged;

        if (invalidateCaches) {
          inspectSeqMapRef.current.set(sessionId, ++requestSeqRef.current);
          inFlightInspectMapRef.current.delete(sessionId);
          analyticsSeqMapRef.current.set(sessionId, ++requestSeqRef.current);
          inFlightAnalyticsMapRef.current.delete(sessionId);
        }

        // Bump loadMoreSeqMapRef again right before UPDATE_SESSION_DATA so a pre-commit
        // handleLoadMoreCommits cannot merge old-filter results after reloadSession completes.
        loadMoreSeqMapRef.current.set(sessionId, ++requestSeqRef.current);
        inFlightLoadMoreRef.current.delete(sessionId);
        setLoadingMoreSessions((prev) => deleteSessionFromSet(prev, sessionId));

        dispatch({
          type: 'UPDATE_SESSION_DATA',
          sessionId,
          summary,
          history,
          graph,
          historyLimit: effectiveWindowLimit,
          preserveWindowLimit,
          includeRemoteBranches,
          includeTags,
          selectedReference: referenceFilter,
          invalidateCaches,
          bypassCache,
        });
        void refreshCacheStatus(sessionId);
      } catch (err) {
        if (reloadSeqMapRef.current.get(sessionId) === nextSeq) {
          const appError = normalizeAppError(err);
          if (appError.code === 'OperationCancelled') {
            dispatch({
              type: 'SET_CANCELLED_NOTICE',
              sessionId,
              notice: 'Repository refresh was cancelled. Loaded history remains intact.',
            });
          } else {
            dispatch({
              type: 'SET_SESSION_ERROR',
              sessionId,
              error: appError,
            });
          }
        }
      } finally {
        clearActiveSlotOpId(sessionId, 'refresh', operationId);
        dispatch({
          type: 'FINISH_OPERATION',
          sessionId,
          slot: 'refresh',
          operationId,
        });
        if (
          !reloadSeqMapRef.current.has(sessionId) ||
          reloadSeqMapRef.current.get(sessionId) === nextSeq
        ) {
          inFlightReloadRef.current.delete(sessionId);
          setRefreshingSessions((prev) => deleteSessionFromSet(prev, sessionId));
        }
      }
    },
    [api, clearActiveSlotOpId, nextOperationId, refreshCacheStatus, setActiveSlotOpId, supportsCancellation],
  );

  const handleLoadMoreCommits = useCallback(async () => {
    const sessionId = activeSessionId;
    if (!sessionId) {
      return;
    }
    if (
      inFlightLoadMoreRef.current.has(sessionId) ||
      inFlightReloadRef.current.has(sessionId) ||
      loadingMoreSessions.has(sessionId) ||
      refreshingSessions.has(sessionId)
    ) {
      return;
    }
    const tab = sessionsRef.current.find((s) => s.sessionId === sessionId);
    if (!tab) {
      return;
    }

    const currentCount = tab.history.commits.length;
    const pageSize = Math.min(
      tab.historyLimit,
      MAX_LOAD_MORE_PAGE_SIZE,
      MAX_WORKSPACE_HISTORY_CAP - currentCount,
    );
    if (pageSize <= 0) {
      return;
    }

    const expectedReloadSeq = reloadSeqMapRef.current.get(sessionId) ?? 0;
    const nextLoadMoreSeq = ++requestSeqRef.current;
    loadMoreSeqMapRef.current.set(sessionId, nextLoadMoreSeq);
    inFlightLoadMoreRef.current.add(sessionId);
    setLoadingMoreSessions((prev) => addSessionToSet(prev, sessionId));
    dispatch({ type: 'SET_SESSION_ERROR', sessionId, error: null });

    const operationId = nextOperationId(sessionId, 'loadMore');
    setActiveSlotOpId(sessionId, 'loadMore', operationId);
    dispatch({
      type: 'START_OPERATION',
      sessionId,
      slot: 'loadMore',
      operation: {
        operationId,
        operation: 'loadMore',
        stage: null,
        processed: 0,
        total: null,
        elapsedMs: 0,
      },
    });

    const cursor =
      typeof tab.history.nextCursor === 'string' && tab.history.nextCursor.trim().length > 0
        ? tab.history.nextCursor
        : null;
    const requestOffset =
      typeof tab.history.nextOffset === 'number' ? tab.history.nextOffset : currentCount;
    const historyPageOptions: HistoryOptions = {
      limit: pageSize,
      offset: requestOffset,
      includeRemoteBranches: tab.includeRemoteBranches,
      includeTags: tab.includeTags,
      referenceFilter: tab.selectedReference,
      ...(cursor ? { cursor } : {}),
    };
    const graphOptions: HistoryOptions = {
      limit: currentCount + pageSize,
      offset: 0,
      includeRemoteBranches: tab.includeRemoteBranches,
      includeTags: tab.includeTags,
      referenceFilter: tab.selectedReference,
    };

    try {
      const [page, graph] = await Promise.all([
        supportsCancellation
          ? api.getCommitHistory(sessionId, historyPageOptions, operationId)
          : api.getCommitHistory(sessionId, historyPageOptions),
        supportsCancellation
          ? api.getCommitGraph(sessionId, graphOptions, operationId)
          : api.getCommitGraph(sessionId, graphOptions),
      ]);

      if (
        loadMoreSeqMapRef.current.get(sessionId) !== nextLoadMoreSeq ||
        (reloadSeqMapRef.current.get(sessionId) ?? 0) !== expectedReloadSeq
      ) {
        return;
      }

      const latestTab = sessionsRef.current.find((s) => s.sessionId === sessionId);
      if (!latestTab) {
        return;
      }

      if (page.cursorStale === true) {
        clearActiveSlotOpId(sessionId, 'loadMore', operationId);
        dispatch({
          type: 'FINISH_OPERATION',
          sessionId,
          slot: 'loadMore',
          operationId,
        });
        inFlightLoadMoreRef.current.delete(sessionId);
        setLoadingMoreSessions((prev) => deleteSessionFromSet(prev, sessionId));
        await reloadSession(
          sessionId,
          latestTab.historyLimit,
          latestTab.includeRemoteBranches,
          latestTab.includeTags,
          latestTab.selectedReference,
          true,
        );
        return;
      }

      const mergedHistory = mergeCommitHistoryPage(
        latestTab.history,
        page,
        latestTab.historyLimit,
      );
      const mergedCommits = mergedHistory.commits;
      const drifted =
        graph.nodes.length !== mergedCommits.length ||
        mergedCommits.some((commit, idx) => graph.nodes[idx]?.oid !== commit.oid);

      if (drifted) {
        const recoveryLimit = Math.min(currentCount + pageSize, MAX_WORKSPACE_HISTORY_CAP);
        await reloadSession(
          sessionId,
          recoveryLimit,
          latestTab.includeRemoteBranches,
          latestTab.includeTags,
          latestTab.selectedReference,
          true,
          { preserveWindowLimit: latestTab.historyLimit },
        );
        return;
      }

      dispatch({
        type: 'APPEND_COMMIT_PAGE',
        sessionId,
        history: mergedHistory,
        graph,
      });
      void refreshCacheStatus(sessionId);
    } catch (err) {
      if (
        loadMoreSeqMapRef.current.get(sessionId) === nextLoadMoreSeq &&
        (reloadSeqMapRef.current.get(sessionId) ?? 0) === expectedReloadSeq
      ) {
        const appError = normalizeAppError(err);
        if (appError.code === 'OperationCancelled') {
          dispatch({
            type: 'SET_CANCELLED_NOTICE',
            sessionId,
            notice: 'Loading more commits was cancelled. Loaded history remains intact.',
          });
        } else {
          dispatch({
            type: 'SET_SESSION_ERROR',
            sessionId,
            error: appError,
          });
        }
      }
    } finally {
      clearActiveSlotOpId(sessionId, 'loadMore', operationId);
      dispatch({
        type: 'FINISH_OPERATION',
        sessionId,
        slot: 'loadMore',
        operationId,
      });
      if (
        !loadMoreSeqMapRef.current.has(sessionId) ||
        loadMoreSeqMapRef.current.get(sessionId) === nextLoadMoreSeq
      ) {
        inFlightLoadMoreRef.current.delete(sessionId);
        setLoadingMoreSessions((prev) => deleteSessionFromSet(prev, sessionId));
      }
    }
  }, [
    activeSessionId,
    api,
    clearActiveSlotOpId,
    loadingMoreSessions,
    nextOperationId,
    refreshCacheStatus,
    refreshingSessions,
    reloadSession,
    setActiveSlotOpId,
    supportsCancellation,
  ]);

  const handleCloseSession = useCallback(
    async (sessionId: string) => {
      resetSessionAsyncState(sessionId, 'delete');
      dispatch({ type: 'CLOSE_SESSION', sessionId });
      if (typeof api.cancelRepositoryOperation === 'function') {
        void api.cancelRepositoryOperation(null, sessionId).catch(() => undefined);
      }
      try {
        await api.closeRepository(sessionId);
      } catch {
        // Best-effort cleanup in registry; still remove tab from UI
      }
    },
    [api, resetSessionAsyncState],
  );

  const handleRemoveRecent = useCallback((path: string) => {
    setRecentRepositories(removeRecentRepository(path));
  }, []);

  const activeCommits = activeSession?.history.commits ?? null;
  const visibleCommitOids = useMemo(() => {
    if (!activeCommits) {
      return new Set<string>();
    }
    return new Set(activeCommits.map((c) => c.oid));
  }, [activeCommits]);

  const activeMissingParents = activeSession?.history.missingParentIds ?? null;
  const missingParentIds = useMemo(() => {
    if (!activeMissingParents) {
      return new Set<string>();
    }
    return new Set(activeMissingParents);
  }, [activeMissingParents]);

  const selectedCommit = useMemo(() => {
    if (!activeSession || !activeSession.selectedCommitOid) {
      return null;
    }
    return (
      activeSession.history.commits.find((c) => c.oid === activeSession.selectedCommitOid) ?? null
    );
  }, [activeSession]);

  const activeIncludeRemoteBranches = activeSession?.includeRemoteBranches ?? true;
  const activeIncludeTags = activeSession?.includeTags ?? true;
  const activeSelectedReference = activeSession?.selectedReference ?? null;

  const handleDismissError = useCallback(() => setError(null), []);
  const handleDismissSessionError = useCallback(() => {
    if (!activeSessionId) {
      return;
    }
    dispatch({ type: 'SET_SESSION_ERROR', sessionId: activeSessionId, error: null });
  }, [activeSessionId]);
  const handleDismissCancelledNotice = useCallback(() => {
    if (!activeSessionId) {
      return;
    }
    dispatch({ type: 'SET_CANCELLED_NOTICE', sessionId: activeSessionId, notice: null });
  }, [activeSessionId]);
  const cancelSessionOperationSlot = useCallback(
    (slot: TrackedOperationSlot) => {
      if (!activeSessionId || typeof api.cancelRepositoryOperation !== 'function') {
        return;
      }
      const opId = activeOpIdsRef.current.get(activeSessionId)?.[slot] ?? null;
      if (!opId) {
        return;
      }
      void api.cancelRepositoryOperation(opId, activeSessionId).catch(() => undefined);
    },
    [activeSessionId, api],
  );
  const handleCancelRefresh = useCallback(() => {
    cancelSessionOperationSlot('refresh');
  }, [cancelSessionOperationSlot]);
  const handleCancelLoadMore = useCallback(() => {
    cancelSessionOperationSlot('loadMore');
  }, [cancelSessionOperationSlot]);
  const handleCancelAnalytics = useCallback(() => {
    cancelSessionOperationSlot('analytics');
  }, [cancelSessionOperationSlot]);
  const handleBrowseClick = useCallback(() => {
    void handleBrowseDirectory();
  }, [handleBrowseDirectory]);
  const handleOpenPath = useCallback(
    (p: string) => {
      void openPath(p);
    },
    [openPath],
  );
  const handleSelectView = useCallback(
    (view: WorkspaceView) => {
      if (!activeSessionId) {
        return;
      }
      dispatch({
        type: 'SET_ACTIVE_VIEW',
        sessionId: activeSessionId,
        view,
      });
    },
    [activeSessionId],
  );
  const handleChangeHistoryLimit = useCallback(
    (nextLimit: number) => {
      if (!activeSessionId) {
        return;
      }
      void reloadSession(
        activeSessionId,
        nextLimit,
        activeIncludeRemoteBranches,
        activeIncludeTags,
        activeSelectedReference,
        false,
      );
    },
    [
      activeSessionId,
      activeIncludeRemoteBranches,
      activeIncludeTags,
      activeSelectedReference,
      reloadSession,
    ],
  );
  const handleRefreshSession = useCallback(() => {
    if (
      !activeSessionId ||
      inFlightReloadRef.current.has(activeSessionId) ||
      refreshingSessions.has(activeSessionId)
    ) {
      return;
    }
    void reloadSession(
      activeSessionId,
      activeHistoryLimit,
      activeIncludeRemoteBranches,
      activeIncludeTags,
      activeSelectedReference,
      true,
    );
  }, [
    activeSessionId,
    activeHistoryLimit,
    activeIncludeRemoteBranches,
    activeIncludeTags,
    activeSelectedReference,
    refreshingSessions,
    reloadSession,
  ]);
  const handleForceRefreshSession = useCallback(() => {
    if (
      !activeSessionId ||
      inFlightReloadRef.current.has(activeSessionId) ||
      refreshingSessions.has(activeSessionId)
    ) {
      return;
    }
    void reloadSession(
      activeSessionId,
      activeHistoryLimit,
      activeIncludeRemoteBranches,
      activeIncludeTags,
      activeSelectedReference,
      true,
      { bypassCache: true },
    );
  }, [
    activeSessionId,
    activeHistoryLimit,
    activeIncludeRemoteBranches,
    activeIncludeTags,
    activeSelectedReference,
    refreshingSessions,
    reloadSession,
  ]);
  const handleClearRepositoryCache = useCallback(
    async (clearAll = false) => {
      const sessionId = activeSessionId;
      if (!sessionId) {
        return;
      }
      if (
        inFlightClearCacheRef.current.has(sessionId) ||
        clearingCacheSessions.has(sessionId)
      ) {
        return;
      }
      if (clearAll) {
        for (const tab of sessionsRef.current) {
          clearCacheSeqMapRef.current.set(tab.sessionId, ++requestSeqRef.current);
          cacheStatusSeqMapRef.current.set(tab.sessionId, ++requestSeqRef.current);
          if (tab.sessionId !== sessionId) {
            inFlightClearCacheRef.current.delete(tab.sessionId);
            setClearingCacheSessions((prev) => deleteSessionFromSet(prev, tab.sessionId));
          }
        }
      }
      const nextSeq = ++requestSeqRef.current;
      clearCacheSeqMapRef.current.set(sessionId, nextSeq);
      cacheStatusSeqMapRef.current.set(sessionId, ++requestSeqRef.current);
      inFlightClearCacheRef.current.add(sessionId);
      setClearingCacheSessions((prev) => addSessionToSet(prev, sessionId));
      dispatch({ type: 'SET_SESSION_ERROR', sessionId, error: null });

      try {
        if (typeof api.clearRepositoryCache !== 'function') {
          return;
        }
        const result = await api.clearRepositoryCache(sessionId, clearAll);
        if (clearCacheSeqMapRef.current.get(sessionId) !== nextSeq) {
          return;
        }
        if (clearAll) {
          dispatch({ type: 'SET_ALL_CACHE_STATUS', cacheStatus: result.status });
        } else {
          dispatch({
            type: 'SET_CACHE_STATUS',
            sessionId,
            cacheStatus: result.status,
          });
        }
      } catch (err) {
        if (clearCacheSeqMapRef.current.get(sessionId) === nextSeq) {
          dispatch({
            type: 'SET_SESSION_ERROR',
            sessionId,
            error: normalizeAppError(err),
          });
        }
      } finally {
        if (
          !clearCacheSeqMapRef.current.has(sessionId) ||
          clearCacheSeqMapRef.current.get(sessionId) === nextSeq
        ) {
          inFlightClearCacheRef.current.delete(sessionId);
          setClearingCacheSessions((prev) => deleteSessionFromSet(prev, sessionId));
        }
      }
    },
    [activeSessionId, api, clearingCacheSessions],
  );
  const handleLoadMoreClick = useCallback(() => {
    void handleLoadMoreCommits();
  }, [handleLoadMoreCommits]);
  const handleSelectReference = useCallback(
    (refName: string | null) => {
      if (!activeSessionId) {
        return;
      }
      void reloadSession(
        activeSessionId,
        activeHistoryLimit,
        activeIncludeRemoteBranches,
        activeIncludeTags,
        refName,
        false,
      );
    },
    [
      activeSessionId,
      activeHistoryLimit,
      activeIncludeRemoteBranches,
      activeIncludeTags,
      reloadSession,
    ],
  );
  const handleToggleRemoteBranches = useCallback(
    (next: boolean) => {
      if (!activeSessionId) {
        return;
      }
      void reloadSession(
        activeSessionId,
        activeHistoryLimit,
        next,
        activeIncludeTags,
        activeSelectedReference,
        false,
      );
    },
    [
      activeSessionId,
      activeHistoryLimit,
      activeIncludeTags,
      activeSelectedReference,
      reloadSession,
    ],
  );
  const handleToggleTags = useCallback(
    (next: boolean) => {
      if (!activeSessionId) {
        return;
      }
      void reloadSession(
        activeSessionId,
        activeHistoryLimit,
        activeIncludeRemoteBranches,
        next,
        activeSelectedReference,
        false,
      );
    },
    [
      activeSessionId,
      activeHistoryLimit,
      activeIncludeRemoteBranches,
      activeSelectedReference,
      reloadSession,
    ],
  );
  const handleSelectCommit = useCallback(
    (oid: string) => {
      if (!activeSessionId) {
        return;
      }
      dispatch({ type: 'SELECT_COMMIT', sessionId: activeSessionId, oid });
    },
    [activeSessionId],
  );
  const handleToggleInspectorExpanded = useCallback(() => {
    if (!activeSessionId) {
      return;
    }
    dispatch({
      type: 'TOGGLE_INSPECTOR_EXPANDED',
      sessionId: activeSessionId,
    });
  }, [activeSessionId]);
  const handleRetryAnalytics = useCallback(() => {
    if (!activeSessionId) {
      return;
    }
    dispatch({
      type: 'CLEAR_ANALYTICS_ERROR',
      sessionId: activeSessionId,
    });
  }, [activeSessionId]);
  const handleChangeBaseRef = useCallback(
    (refName: string) => {
      if (!activeSessionId) {
        return;
      }
      dispatch({
        type: 'SET_COMPARE_BASE_REF',
        sessionId: activeSessionId,
        refName,
      });
    },
    [activeSessionId],
  );
  const handleChangeTargetRef = useCallback(
    (refName: string) => {
      if (!activeSessionId) {
        return;
      }
      dispatch({
        type: 'SET_COMPARE_TARGET_REF',
        sessionId: activeSessionId,
        refName,
      });
    },
    [activeSessionId],
  );
  const handleCompare = useCallback(
    (baseRef: string, targetRef: string) => {
      if (!activeSessionId) {
        return;
      }
      void handleCompareReferences(activeSessionId, baseRef, targetRef);
    },
    [activeSessionId, handleCompareReferences],
  );
  const handleSwapRefs = useCallback(() => {
    if (!activeSessionId) {
      return;
    }
    dispatch({
      type: 'SWAP_COMPARE_REFS',
      sessionId: activeSessionId,
    });
  }, [activeSessionId]);
  const handleSelectCompareCommit = useCallback(
    (oid: string) => {
      if (!activeSessionId) {
        return;
      }
      dispatch({
        type: 'SELECT_COMMIT',
        sessionId: activeSessionId,
        oid,
      });
      dispatch({
        type: 'SET_ACTIVE_VIEW',
        sessionId: activeSessionId,
        view: 'history',
      });
    },
    [activeSessionId],
  );

  const selectedCommitDetail =
    activeSession && activeSession.selectedCommitOid
      ? (activeSession.commitDetailCache[activeSession.selectedCommitOid] ?? null)
      : null;

  const selectedCommitDiff =
    activeSession && activeSession.selectedCommitOid
      ? (activeSession.commitDiffCache[activeSession.selectedCommitOid] ?? null)
      : null;

  const activeInspectionError =
    activeSession &&
    activeSession.selectedCommitOid &&
    activeSession.inspectionError?.oid === activeSession.selectedCommitOid
      ? activeSession.inspectionError.error
      : null;

  const isActiveInspecting =
    activeSession !== null &&
    activeSession.activeView === 'history' &&
    activeSelectedOid !== null &&
    !(activeHasDetail && activeHasDiff) &&
    !activeHasInspectionError;

  const isFiltered =
    activeSession !== null &&
    (activeSession.selectedReference !== null ||
      !activeSession.includeRemoteBranches ||
      !activeSession.includeTags);

  const showingWelcome = workspace.showWelcome || activeSession === null;

  return (
    <div className="app-shell">
      <a href="#main-content" className="visually-hidden skip-link">
        Skip to main content
      </a>

      <header className="session-bar">
        <div className="session-brand">
          <span className="brand-mark" aria-hidden="true">
            <GitBranch size={14} />
          </span>
          <span>RepoLens</span>
        </div>

        <nav className="session-tabs" aria-label="Open repositories">
          {workspace.sessions.map((tab) => {
            const isActive = !showingWelcome && tab.sessionId === workspace.activeSessionId;
            return (
              <div
                key={tab.sessionId}
                className={isActive ? 'session-tab-group is-active' : 'session-tab-group'}
              >
                <button
                  type="button"
                  className="session-tab-btn"
                  aria-current={isActive ? 'page' : undefined}
                  onClick={() => {
                    dispatch({ type: 'SELECT_SESSION', sessionId: tab.sessionId });
                    setError(null);
                  }}
                  title={tab.summary.path}
                >
                  <span>{tab.summary.name}</span>
                </button>
                <button
                  type="button"
                  className="session-close-btn"
                  aria-label={`Close ${tab.summary.name}`}
                  onClick={() => void handleCloseSession(tab.sessionId)}
                >
                  <X size={13} aria-hidden="true" />
                </button>
              </div>
            );
          })}
        </nav>

        <div className="session-actions">
          {!showingWelcome ? (
            <button
              type="button"
              className="btn"
              onClick={() => {
                dispatch({ type: 'SHOW_WELCOME' });
                setError(null);
              }}
            >
              <Plus size={14} aria-hidden="true" />
              <span>Open Another</span>
            </button>
          ) : (
            <button
              type="button"
              className="btn"
              onClick={handleBrowseClick}
              disabled={isOpening}
            >
              <FolderOpen size={14} aria-hidden="true" />
              <span>Browse Folder</span>
            </button>
          )}
        </div>
      </header>

      {showingWelcome ? (
        <WelcomeView
          recentRepositories={recentRepositories}
          isOpening={isOpening}
          error={error}
          onDismissError={handleDismissError}
          onBrowseDirectory={handleBrowseClick}
          onOpenPath={handleOpenPath}
          onRemoveRecent={handleRemoveRecent}
        />
      ) : (
        <main className="workspace-root" id="main-content" tabIndex={-1}>
          {activeSession.error ? (
            <div style={{ padding: '10px 14px 0' }}>
              <ErrorBanner error={activeSession.error} onDismiss={handleDismissSessionError} />
            </div>
          ) : null}

          {activeSession.cancelledNotice ? (
            <div style={{ padding: '10px 14px 0' }}>
              <div className="banner banner-notice" role="status">
                <div className="banner-content">
                  <span>{activeSession.cancelledNotice}</span>
                </div>
                <button
                  type="button"
                  className="btn btn-ghost"
                  aria-label="Dismiss cancelled notice"
                  onClick={handleDismissCancelledNotice}
                  style={{ minHeight: 24, padding: '2px 6px' }}
                >
                  <X size={14} aria-hidden="true" />
                </button>
              </div>
            </div>
          ) : null}

          <WorkspaceHeader
            summary={activeSession.summary}
            visibleCommitCount={activeSession.history.visibleCommitCount}
            historyTruncated={activeSession.history.historyTruncated}
            isFiltered={isFiltered}
            selectedReference={activeSession.selectedReference}
            historyLimit={activeSession.historyLimit}
            isRefreshing={isActiveRefreshing}
            activeOperation={activeSession.activeOperations.refresh ?? null}
            cacheStatus={activeSession.cacheStatus}
            isClearingCache={isActiveClearingCache}
            activeView={activeSession.activeView}
            viewTabIdPrefix={viewTabIdPrefix}
            viewPanelId={viewPanelId}
            onSelectView={handleSelectView}
            onChangeHistoryLimit={handleChangeHistoryLimit}
            onRefresh={handleRefreshSession}
            onCancelOperation={supportsCancellation ? handleCancelRefresh : undefined}
            onForceRefresh={handleForceRefreshSession}
            onClearCache={handleClearRepositoryCache}
          />

          {activeSession.activeView === 'history' ? (
            <div
              id={viewPanelId}
              role="tabpanel"
              aria-labelledby={`${viewTabIdPrefix}-history`}
              className={
                activeSession.inspectorExpanded
                  ? 'workspace-body is-inspector-expanded'
                  : 'workspace-body'
              }
            >
              <ReferencesSidebar
                key={`refs-${activeSession.sessionId}`}
                references={activeSession.history.references}
                selectedReference={activeSession.selectedReference}
                onSelectReference={handleSelectReference}
              />

              <CommitWorkspaceView
                key={`workspace-${activeSession.sessionId}`}
                sessionKey={activeSession.sessionId}
                history={activeSession.history}
                graph={activeSession.graph}
                selectedCommitOid={activeSession.selectedCommitOid}
                includeRemoteBranches={activeSession.includeRemoteBranches}
                includeTags={activeSession.includeTags}
                isLoadingMore={isActiveLoadingMore}
                isRefreshing={isActiveRefreshing}
                loadMoreProgress={activeSession.activeOperations.loadMore ?? null}
                onToggleRemoteBranches={handleToggleRemoteBranches}
                onToggleTags={handleToggleTags}
                onSelectCommit={handleSelectCommit}
                onLoadMore={handleLoadMoreClick}
                onCancelLoadMore={supportsCancellation ? handleCancelLoadMore : undefined}
              />

              <CommitDetailPanel
                commit={selectedCommit}
                visibleCommitOids={visibleCommitOids}
                missingParentIds={missingParentIds}
                historyTruncated={activeSession.history.historyTruncated}
                onSelectCommit={handleSelectCommit}
                commitDetail={selectedCommitDetail}
                commitDiff={selectedCommitDiff}
                isLoadingInspection={isActiveInspecting}
                inspectionError={activeInspectionError}
                isExpanded={activeSession.inspectorExpanded}
                onToggleExpand={handleToggleInspectorExpanded}
              />
            </div>
          ) : activeSession.activeView === 'overview' ? (
            <div
              id={viewPanelId}
              role="tabpanel"
              aria-labelledby={`${viewTabIdPrefix}-overview`}
              className="workspace-view-scroll scroller"
            >
              <RepositoryOverviewView
                summary={activeSession.summary}
                references={activeSession.history.references}
                analytics={activeSession.analytics}
                isLoading={isActiveAnalyticsLoading}
                error={activeSession.analyticsError}
                isCancelled={activeSession.analyticsCancelled}
                operationProgress={activeSession.activeOperations.analytics ?? null}
                historyLimit={activeAnalyticsWindowLimit}
                cacheStatus={activeSession.cacheStatus}
                isClearingCache={isActiveClearingCache}
                onRetry={handleRetryAnalytics}
                onCancel={supportsCancellation ? handleCancelAnalytics : undefined}
                onNavigateView={handleSelectView}
                onForceRefresh={handleForceRefreshSession}
                onClearCache={handleClearRepositoryCache}
              />
            </div>
          ) : activeSession.activeView === 'compare' ? (
            <div
              id={viewPanelId}
              role="tabpanel"
              aria-labelledby={`${viewTabIdPrefix}-compare`}
              className="workspace-view-scroll scroller"
            >
              <BranchComparisonView
                sessionId={activeSession.sessionId}
                references={activeSession.history.references}
                comparison={activeSession.comparison}
                baseRef={activeSession.compareBaseRef}
                targetRef={activeSession.compareTargetRef}
                isComparing={comparingSessions.has(activeSession.sessionId)}
                error={activeSession.compareError}
                onChangeBaseRef={handleChangeBaseRef}
                onChangeTargetRef={handleChangeTargetRef}
                onCompare={handleCompare}
                onSwapRefs={handleSwapRefs}
                onSelectCommit={handleSelectCompareCommit}
              />
            </div>
          ) : (
            <div
              id={viewPanelId}
              role="tabpanel"
              aria-labelledby={`${viewTabIdPrefix}-analytics`}
              className="workspace-view-scroll scroller"
            >
              <ContributorAnalyticsView
                analytics={activeSession.analytics}
                isLoading={isActiveAnalyticsLoading}
                error={activeSession.analyticsError}
                isCancelled={activeSession.analyticsCancelled}
                operationProgress={activeSession.activeOperations.analytics ?? null}
                historyLimit={activeAnalyticsWindowLimit}
                cacheStatus={activeSession.cacheStatus}
                onRetry={handleRetryAnalytics}
                onCancel={supportsCancellation ? handleCancelAnalytics : undefined}
                onForceRefresh={handleForceRefreshSession}
              />
            </div>
          )}
        </main>
      )}
    </div>
  );
}
