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
  type AppError,
  type CommitDetail,
  type CommitDiff,
  type CommitGraph,
  type CommitHistory,
  type ContributorAnalytics,
  type HistoryOptions,
  type ReferenceComparison,
  type ReferencesSnapshot,
  type RepositorySummary,
} from '../types/repository';
import './App.css';

interface SessionTab {
  sessionId: string;
  summary: RepositorySummary;
  history: CommitHistory;
  graph: CommitGraph;
  historyLimit: number;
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
  analyticsError: AppError | null;
  cacheGeneration: number;
  compareBaseRef: string;
  compareTargetRef: string;
  comparison: ReferenceComparison | null;
  compareError: AppError | null;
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
      includeRemoteBranches: boolean;
      includeTags: boolean;
      selectedReference: string | null;
      invalidateCaches: boolean;
    }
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
      const sessions = mapSession(state.sessions, action.sessionId, (tab) => {
        const stillHasSelected =
          tab.selectedCommitOid !== null &&
          action.history.commits.some((c) => c.oid === tab.selectedCommitOid);

        const nextSummary = action.summary
          ? action.summary
          : mergeSummaryWithHistory(tab.summary, action.history, isUnfiltered);

        return {
          ...tab,
          summary: nextSummary,
          history: action.history,
          graph: action.graph,
          historyLimit: action.historyLimit,
          includeRemoteBranches: action.includeRemoteBranches,
          includeTags: action.includeTags,
          selectedReference: action.selectedReference,
          selectedCommitOid: stillHasSelected
            ? tab.selectedCommitOid
            : (action.history.commits[0]?.oid ?? null),
          commitDetailCache: action.invalidateCaches ? {} : tab.commitDetailCache,
          commitDiffCache: action.invalidateCaches ? {} : tab.commitDiffCache,
          inspectionError: action.invalidateCaches ? null : tab.inspectionError,
          analyticsStale: action.invalidateCaches ? true : tab.analyticsStale,
          analyticsError: action.invalidateCaches ? null : tab.analyticsError,
          cacheGeneration: action.invalidateCaches ? tab.cacheGeneration + 1 : tab.cacheGeneration,
          comparison: action.invalidateCaches ? null : tab.comparison,
        };
      });
      return { ...state, sessions };
    }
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
          analyticsError: action.error,
        })),
      };
    case 'CLEAR_ANALYTICS_ERROR':
      return {
        ...state,
        sessions: mapSession(state.sessions, action.sessionId, (tab) => ({
          ...tab,
          analyticsError: null,
          analyticsStale: true,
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
  const [comparingSessions, setComparingSessions] = useState<Set<string>>(() => new Set());
  const [error, setError] = useState<AppError | null>(null);

  const openSeqRef = useRef(0);
  const requestSeqRef = useRef(0);
  const reloadSeqMapRef = useRef<Map<string, number>>(new Map());
  const inspectSeqMapRef = useRef<Map<string, number>>(new Map());
  const inFlightInspectMapRef = useRef<Map<string, string>>(new Map());
  const analyticsSeqMapRef = useRef<Map<string, number>>(new Map());
  const inFlightAnalyticsMapRef = useRef<Map<string, string>>(new Map());
  const compareSeqMapRef = useRef<Map<string, number>>(new Map());
  const sessionsRef = useRef<SessionTab[]>(workspace.sessions);

  useEffect(() => {
    sessionsRef.current = workspace.sessions;
  }, [workspace.sessions]);

  const activeSession = useMemo(
    () => workspace.sessions.find((s) => s.sessionId === workspace.activeSessionId) ?? null,
    [workspace.sessions, workspace.activeSessionId],
  );

  const isActiveRefreshing = activeSession !== null && refreshingSessions.has(activeSession.sessionId);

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
    async (sessionId: string, historyLimit: number, cacheGeneration: number) => {
      const requestKey = `${historyLimit}:${cacheGeneration}`;
      if (inFlightAnalyticsMapRef.current.get(sessionId) === requestKey) {
        return;
      }
      const nextSeq = ++requestSeqRef.current;
      analyticsSeqMapRef.current.set(sessionId, nextSeq);
      inFlightAnalyticsMapRef.current.set(sessionId, requestKey);

      try {
        const analytics = await api.getContributorAnalytics(sessionId, {
          limit: historyLimit,
          includeRemoteBranches: true,
          includeTags: true,
          includeLineStats: true,
        });

        if (analyticsSeqMapRef.current.get(sessionId) !== nextSeq) {
          return;
        }

        dispatch({
          type: 'SET_ANALYTICS',
          sessionId,
          analytics,
          error: null,
        });
      } catch (err) {
        if (analyticsSeqMapRef.current.get(sessionId) === nextSeq) {
          dispatch({
            type: 'SET_ANALYTICS',
            sessionId,
            analytics: null,
            error: normalizeAppError(err),
          });
        }
      } finally {
        if (analyticsSeqMapRef.current.get(sessionId) === nextSeq) {
          inFlightAnalyticsMapRef.current.delete(sessionId);
        }
      }
    },
    [api],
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
    activeSession.analyticsError === null;
  const activeHistoryLimit = activeSession?.historyLimit ?? DEFAULT_LIMIT;
  const isActiveAnalyticsLoading = activeNeedsAnalytics;

  useEffect(() => {
    if (!activeSessionId || !activeNeedsAnalytics) {
      return;
    }
    void loadAnalytics(activeSessionId, activeHistoryLimit, activeCacheGeneration);
  }, [
    activeSessionId,
    activeNeedsAnalytics,
    activeHistoryLimit,
    activeCacheGeneration,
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

        const [history, graph] = await Promise.all([
          api.getCommitHistory(opened.sessionId, initialOptions),
          api.getCommitGraph(opened.sessionId, initialOptions),
        ]);

        if (seq !== openSeqRef.current) {
          if (!alreadyExisted) {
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
          analyticsError: null,
          cacheGeneration: 0,
          compareBaseRef: defaultRefs.baseRef,
          compareTargetRef: defaultRefs.targetRef,
          comparison: null,
          compareError: null,
        };

        dispatch({ type: 'UPSERT_AND_ACTIVATE', tab: nextTab });
        setRecentRepositories(
          saveRecentRepository({ path: opened.summary.path, name: opened.summary.name }),
        );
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
    [api],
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
    ) => {
      const nextSeq = ++requestSeqRef.current;
      reloadSeqMapRef.current.set(sessionId, nextSeq);

      setRefreshingSessions((prev) => addSessionToSet(prev, sessionId));
      setError(null);

      try {
        const options: HistoryOptions = {
          limit: nextLimit,
          includeRemoteBranches,
          includeTags,
          referenceFilter,
        };

        const [history, graph, summary] = await Promise.all([
          api.getCommitHistory(sessionId, options),
          api.getCommitGraph(sessionId, options),
          refreshSummary ? api.getRepositorySummary(sessionId, nextLimit) : Promise.resolve(null),
        ]);

        if (reloadSeqMapRef.current.get(sessionId) !== nextSeq) {
          return;
        }

        const existingTab = sessionsRef.current.find((s) => s.sessionId === sessionId);
        const limitChanged = existingTab ? existingTab.historyLimit !== nextLimit : false;
        const invalidateCaches = refreshSummary || limitChanged;

        if (invalidateCaches) {
          inspectSeqMapRef.current.set(sessionId, ++requestSeqRef.current);
          inFlightInspectMapRef.current.delete(sessionId);
          analyticsSeqMapRef.current.set(sessionId, ++requestSeqRef.current);
          inFlightAnalyticsMapRef.current.delete(sessionId);
        }

        dispatch({
          type: 'UPDATE_SESSION_DATA',
          sessionId,
          summary,
          history,
          graph,
          historyLimit: nextLimit,
          includeRemoteBranches,
          includeTags,
          selectedReference: referenceFilter,
          invalidateCaches,
        });
      } catch (err) {
        if (reloadSeqMapRef.current.get(sessionId) === nextSeq) {
          setError(normalizeAppError(err));
        }
      } finally {
        if (
          !reloadSeqMapRef.current.has(sessionId) ||
          reloadSeqMapRef.current.get(sessionId) === nextSeq
        ) {
          setRefreshingSessions((prev) => deleteSessionFromSet(prev, sessionId));
        }
      }
    },
    [api],
  );

  const handleCloseSession = useCallback(
    async (sessionId: string) => {
      reloadSeqMapRef.current.delete(sessionId);
      inspectSeqMapRef.current.delete(sessionId);
      inFlightInspectMapRef.current.delete(sessionId);
      analyticsSeqMapRef.current.delete(sessionId);
      inFlightAnalyticsMapRef.current.delete(sessionId);
      compareSeqMapRef.current.delete(sessionId);
      setRefreshingSessions((prev) => deleteSessionFromSet(prev, sessionId));
      setComparingSessions((prev) => deleteSessionFromSet(prev, sessionId));
      try {
        await api.closeRepository(sessionId);
      } catch {
        // Best-effort cleanup in registry; still remove tab from UI
      }
      dispatch({ type: 'CLOSE_SESSION', sessionId });
    },
    [api],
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
    if (!activeSessionId) {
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
    reloadSession,
  ]);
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
          {error ? (
            <div style={{ padding: '10px 14px 0' }}>
              <ErrorBanner error={error} onDismiss={handleDismissError} />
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
            activeView={activeSession.activeView}
            viewTabIdPrefix={viewTabIdPrefix}
            viewPanelId={viewPanelId}
            onSelectView={handleSelectView}
            onChangeHistoryLimit={handleChangeHistoryLimit}
            onRefresh={handleRefreshSession}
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
                onToggleRemoteBranches={handleToggleRemoteBranches}
                onToggleTags={handleToggleTags}
                onSelectCommit={handleSelectCommit}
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
                onRetry={handleRetryAnalytics}
                onNavigateView={handleSelectView}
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
                historyLimit={activeSession.historyLimit}
                onRetry={handleRetryAnalytics}
              />
            </div>
          )}
        </main>
      )}
    </div>
  );
}
