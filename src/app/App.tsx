import { useCallback, useEffect, useMemo, useReducer, useRef, useState } from 'react';
import { FolderOpen, GitBranch, Plus, X } from 'lucide-react';
import { ErrorBanner } from '../components/ErrorBanner';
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
import { WorkspaceHeader } from '../features/repository/WorkspaceHeader';
import { tauriRepoLensApi, type RepoLensApi } from '../services/tauriClient';
import {
  normalizeAppError,
  type AppError,
  type CommitGraph,
  type CommitHistory,
  type HistoryOptions,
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
    }
  | { type: 'SELECT_SESSION'; sessionId: string }
  | { type: 'SHOW_WELCOME' }
  | { type: 'SELECT_COMMIT'; sessionId: string; oid: string }
  | { type: 'CLOSE_SESSION'; sessionId: string };

const INITIAL_WORKSPACE_STATE: WorkspaceState = {
  sessions: [],
  activeSessionId: null,
  showWelcome: true,
};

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
      const sessions = state.sessions.map((tab) => {
        if (tab.sessionId !== action.sessionId) {
          return tab;
        }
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
        sessions: state.sessions.map((tab) =>
          tab.sessionId === action.sessionId ? { ...tab, selectedCommitOid: action.oid } : tab,
        ),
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
  const [recentRepositories, setRecentRepositories] = useState<RecentRepositoryItem[]>(() =>
    loadRecentRepositories(),
  );
  const [isOpening, setIsOpening] = useState(false);
  const [refreshingSessions, setRefreshingSessions] = useState<Set<string>>(() => new Set());
  const [error, setError] = useState<AppError | null>(null);

  const openSeqRef = useRef(0);
  const reloadSeqMapRef = useRef<Map<string, number>>(new Map());
  const sessionsRef = useRef<SessionTab[]>(workspace.sessions);

  useEffect(() => {
    sessionsRef.current = workspace.sessions;
  }, [workspace.sessions]);

  const activeSession = useMemo(
    () => workspace.sessions.find((s) => s.sessionId === workspace.activeSessionId) ?? null,
    [workspace.sessions, workspace.activeSessionId],
  );

  const isActiveRefreshing = activeSession !== null && refreshingSessions.has(activeSession.sessionId);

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
      const nextSeq = (reloadSeqMapRef.current.get(sessionId) ?? 0) + 1;
      reloadSeqMapRef.current.set(sessionId, nextSeq);

      setRefreshingSessions((prev) => {
        const next = new Set(prev);
        next.add(sessionId);
        return next;
      });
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
        });
      } catch (err) {
        if (reloadSeqMapRef.current.get(sessionId) === nextSeq) {
          setError(normalizeAppError(err));
        }
      } finally {
        if (reloadSeqMapRef.current.get(sessionId) === nextSeq) {
          setRefreshingSessions((prev) => {
            if (!prev.has(sessionId)) {
              return prev;
            }
            const next = new Set(prev);
            next.delete(sessionId);
            return next;
          });
        }
      }
    },
    [api],
  );

  const handleCloseSession = useCallback(
    async (sessionId: string) => {
      reloadSeqMapRef.current.delete(sessionId);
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

  const visibleCommitOids = useMemo(() => {
    if (!activeSession) {
      return new Set<string>();
    }
    return new Set(activeSession.history.commits.map((c) => c.oid));
  }, [activeSession]);

  const missingParentIds = useMemo(() => {
    if (!activeSession) {
      return new Set<string>();
    }
    return new Set(activeSession.history.missingParentIds);
  }, [activeSession]);

  const selectedCommit = useMemo(() => {
    if (!activeSession || !activeSession.selectedCommitOid) {
      return null;
    }
    return (
      activeSession.history.commits.find((c) => c.oid === activeSession.selectedCommitOid) ?? null
    );
  }, [activeSession]);

  const isFiltered =
    activeSession !== null &&
    (activeSession.selectedReference !== null ||
      !activeSession.includeRemoteBranches ||
      !activeSession.includeTags);

  const showingWelcome = workspace.showWelcome || activeSession === null;

  return (
    <div className="app-shell">
      <a href="#main-content" className="visually-hidden">
        Skip to main content
      </a>

      <div className="session-bar">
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
              onClick={() => void handleBrowseDirectory()}
              disabled={isOpening}
            >
              <FolderOpen size={14} aria-hidden="true" />
              <span>Browse Folder</span>
            </button>
          )}
        </div>
      </div>

      {showingWelcome ? (
        <WelcomeView
          recentRepositories={recentRepositories}
          isOpening={isOpening}
          error={error}
          onDismissError={() => setError(null)}
          onBrowseDirectory={() => void handleBrowseDirectory()}
          onOpenPath={(p) => void openPath(p)}
          onRemoveRecent={handleRemoveRecent}
        />
      ) : (
        <main className="workspace-root" id="main-content" tabIndex={-1}>
          {error ? (
            <div style={{ padding: '10px 14px 0' }}>
              <ErrorBanner error={error} onDismiss={() => setError(null)} />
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
            onChangeHistoryLimit={(nextLimit) =>
              void reloadSession(
                activeSession.sessionId,
                nextLimit,
                activeSession.includeRemoteBranches,
                activeSession.includeTags,
                activeSession.selectedReference,
                false,
              )
            }
            onRefresh={() =>
              void reloadSession(
                activeSession.sessionId,
                activeSession.historyLimit,
                activeSession.includeRemoteBranches,
                activeSession.includeTags,
                activeSession.selectedReference,
                true,
              )
            }
          />

          <div className="workspace-body">
            <ReferencesSidebar
              key={`refs-${activeSession.sessionId}`}
              references={activeSession.history.references}
              selectedReference={activeSession.selectedReference}
              onSelectReference={(refName) =>
                void reloadSession(
                  activeSession.sessionId,
                  activeSession.historyLimit,
                  activeSession.includeRemoteBranches,
                  activeSession.includeTags,
                  refName,
                  false,
                )
              }
            />

            <CommitWorkspaceView
              key={`workspace-${activeSession.sessionId}`}
              sessionKey={activeSession.sessionId}
              history={activeSession.history}
              graph={activeSession.graph}
              selectedCommitOid={activeSession.selectedCommitOid}
              includeRemoteBranches={activeSession.includeRemoteBranches}
              includeTags={activeSession.includeTags}
              onToggleRemoteBranches={(next) =>
                void reloadSession(
                  activeSession.sessionId,
                  activeSession.historyLimit,
                  next,
                  activeSession.includeTags,
                  activeSession.selectedReference,
                  false,
                )
              }
              onToggleTags={(next) =>
                void reloadSession(
                  activeSession.sessionId,
                  activeSession.historyLimit,
                  activeSession.includeRemoteBranches,
                  next,
                  activeSession.selectedReference,
                  false,
                )
              }
              onSelectCommit={(oid) =>
                dispatch({ type: 'SELECT_COMMIT', sessionId: activeSession.sessionId, oid })
              }
            />

            <CommitDetailPanel
              commit={selectedCommit}
              visibleCommitOids={visibleCommitOids}
              missingParentIds={missingParentIds}
              historyTruncated={activeSession.history.historyTruncated}
              onSelectCommit={(oid) =>
                dispatch({ type: 'SELECT_COMMIT', sessionId: activeSession.sessionId, oid })
              }
            />
          </div>
        </main>
      )}
    </div>
  );
}
