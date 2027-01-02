import { memo, useDeferredValue, useId, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { AlertTriangle, GitCommitHorizontal, GitGraph, LayoutPanelTop } from 'lucide-react';
import type {
  ActiveOperationState,
  CommitGraph,
  CommitHistory,
  CommitSummary,
} from '../../types/repository';
import { CommitGraphCanvas } from '../graph/CommitGraphCanvas';
import { CommitHistoryList } from './CommitHistoryList';
import { OperationProgressReadout } from './WorkspaceHeader';

export type HistoryViewMode = 'split' | 'graph' | 'list';

export interface CommitWorkspaceViewProps {
  sessionKey: string;
  history: CommitHistory;
  graph: CommitGraph;
  selectedCommitOid: string | null;
  includeRemoteBranches: boolean;
  includeTags: boolean;
  isLoadingMore?: boolean;
  isRefreshing?: boolean;
  loadMoreProgress?: ActiveOperationState | null;
  onToggleRemoteBranches: (next: boolean) => void;
  onToggleTags: (next: boolean) => void;
  onSelectCommit: (oid: string) => void;
  onLoadMore?: () => void;
  onCancelLoadMore?: () => void;
}

const VIEW_MODES: ReadonlyArray<{ id: HistoryViewMode; label: string }> = [
  { id: 'split', label: 'Split' },
  { id: 'graph', label: 'Graph' },
  { id: 'list', label: 'List' },
];

function matchesSearch(commit: CommitSummary, needle: string): boolean {
  if (!needle) {
    return true;
  }
  return (
    commit.oid.toLowerCase().includes(needle) ||
    commit.shortOid.toLowerCase().includes(needle) ||
    commit.summary.toLowerCase().includes(needle) ||
    commit.authorName.toLowerCase().includes(needle) ||
    commit.authorEmail.toLowerCase().includes(needle)
  );
}

export const CommitWorkspaceView = memo(function CommitWorkspaceView({
  sessionKey,
  history,
  graph,
  selectedCommitOid,
  includeRemoteBranches,
  includeTags,
  isLoadingMore = false,
  isRefreshing = false,
  loadMoreProgress,
  onToggleRemoteBranches,
  onToggleTags,
  onSelectCommit,
  onLoadMore,
  onCancelLoadMore,
}: CommitWorkspaceViewProps) {
  const [searchQuery, setSearchQuery] = useState('');
  const [mergesOnly, setMergesOnly] = useState(false);
  const [viewMode, setViewMode] = useState<HistoryViewMode>('split');
  const deferredQuery = useDeferredValue(searchQuery);
  const searchInputId = useId();
  const baseTabId = useId();
  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);

  const isClientFilterActive = deferredQuery.trim().length > 0 || mergesOnly;

  const filteredCommits = useMemo(() => {
    const needle = deferredQuery.trim().toLowerCase();
    if (!needle && !mergesOnly) {
      return history.commits;
    }
    return history.commits.filter((commit) => {
      if (mergesOnly && !commit.isMerge) {
        return false;
      }
      return matchesSearch(commit, needle);
    });
  }, [history.commits, deferredQuery, mergesOnly]);

  const matchingCommitOids = useMemo(() => {
    if (!isClientFilterActive) {
      return null;
    }
    return new Set(filteredCommits.map((c) => c.oid));
  }, [isClientFilterActive, filteredCommits]);

  function handleTabKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const currentIndex = VIEW_MODES.findIndex((m) => m.id === viewMode);
    let nextIndex: number | null = null;

    if (event.key === 'ArrowRight') {
      nextIndex = (currentIndex + 1) % VIEW_MODES.length;
    } else if (event.key === 'ArrowLeft') {
      nextIndex = (currentIndex - 1 + VIEW_MODES.length) % VIEW_MODES.length;
    } else if (event.key === 'Home') {
      nextIndex = 0;
    } else if (event.key === 'End') {
      nextIndex = VIEW_MODES.length - 1;
    }

    if (nextIndex === null) {
      return;
    }

    event.preventDefault();
    const nextMode = VIEW_MODES[nextIndex];
    if (nextMode) {
      setViewMode(nextMode.id);
      tabRefs.current[nextIndex]?.focus();
    }
  }

  const showGraph = viewMode === 'split' || viewMode === 'graph';
  const showList = viewMode === 'split' || viewMode === 'list';
  const hasMoreCommits = Boolean(history.hasMore ?? history.historyTruncated);
  const reachedWorkspaceCap = history.historyTruncated && history.hasMore === false;
  const loadedCountText = history.visibleCommitCount.toLocaleString();
  const filteredCountText = filteredCommits.length.toLocaleString();

  return (
    <section className="history-pane" aria-label="Commit history and graph">
      <div className="history-toolbar">
        <div className="search-box">
          <label htmlFor={searchInputId} className="visually-hidden">
            Search commits by message, author, or hash
          </label>
          <input
            id={searchInputId}
            type="search"
            className="input"
            placeholder="Search commits by message, author, email, or hash..."
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
          />
        </div>

        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={includeRemoteBranches}
            onChange={(e) => onToggleRemoteBranches(e.target.checked)}
          />
          <span>Remotes</span>
        </label>

        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={includeTags}
            onChange={(e) => onToggleTags(e.target.checked)}
          />
          <span>Tags</span>
        </label>

        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={mergesOnly}
            onChange={(e) => setMergesOnly(e.target.checked)}
          />
          <span>Merges only</span>
        </label>

        <div
          className="view-mode-tablist"
          role="tablist"
          aria-label="History view mode"
          onKeyDown={handleTabKeyDown}
        >
          {VIEW_MODES.map((mode, idx) => {
            const isSelected = viewMode === mode.id;
            return (
              <button
                key={mode.id}
                ref={(el) => {
                  tabRefs.current[idx] = el;
                }}
                id={`${baseTabId}-${mode.id}`}
                type="button"
                role="tab"
                className="view-mode-tab"
                aria-selected={isSelected}
                aria-controls={`${baseTabId}-panel`}
                tabIndex={isSelected ? 0 : -1}
                onClick={() => setViewMode(mode.id)}
              >
                {mode.id === 'split' ? (
                  <LayoutPanelTop size={13} aria-hidden="true" />
                ) : mode.id === 'graph' ? (
                  <GitGraph size={13} aria-hidden="true" />
                ) : (
                  <GitCommitHorizontal size={13} aria-hidden="true" />
                )}
                <span>{mode.label}</span>
              </button>
            );
          })}
        </div>

        <div className="history-meta" aria-live="polite">
          <span>
            {history.historyTruncated
              ? reachedWorkspaceCap
                ? `Showing ${filteredCountText} of ${loadedCountText} loaded commits (50,000-commit cap reached)`
                : `Showing ${filteredCountText} of ${loadedCountText} loaded commits (more available)`
              : `Showing ${filteredCountText} of ${loadedCountText} commits`}
          </span>
        </div>
      </div>

      {history.historyTruncated ? (
        <div className="banner banner-warn" style={{ margin: '10px 14px 0' }}>
          <div className="banner-content">
            <AlertTriangle size={15} aria-hidden="true" style={{ flexShrink: 0, marginTop: 2 }} />
            <span>
              History is truncated at {loadedCountText} loaded commit
              {history.visibleCommitCount === 1 ? '' : 's'} (
              {history.missingParentIds.length} boundary parent commit
              {history.missingParentIds.length === 1 ? '' : 's'} not loaded).{' '}
              {reachedWorkspaceCap
                ? 'The 50,000-commit workspace cap has been reached.'
                : 'Load more commits below or increase the History Limit to inspect older commits.'}
            </span>
          </div>
        </div>
      ) : history.missingParentIds.length > 0 ? (
        <div className="banner banner-warn" style={{ margin: '10px 14px 0' }}>
          <div className="banner-content">
            <AlertTriangle size={15} aria-hidden="true" style={{ flexShrink: 0, marginTop: 2 }} />
            <span>
              {history.missingParentIds.length} boundary parent commit
              {history.missingParentIds.length === 1 ? ' is' : 's are'} unavailable in local history.
            </span>
          </div>
        </div>
      ) : null}

      <div
        id={`${baseTabId}-panel`}
        className={`workspace-center-content mode-${viewMode}`}
        role="tabpanel"
        aria-labelledby={`${baseTabId}-${viewMode}`}
      >
        {showGraph ? (
          <CommitGraphCanvas
            key={`graph-${sessionKey}`}
            graph={graph}
            selectedCommitOid={selectedCommitOid}
            matchingCommitOids={matchingCommitOids}
            isListVisible={showList}
            onSelectCommit={onSelectCommit}
          />
        ) : null}

        {showList ? (
          <CommitHistoryList
            history={history}
            filteredCommits={filteredCommits}
            selectedCommitOid={selectedCommitOid}
            onSelectCommit={onSelectCommit}
          />
        ) : null}
      </div>

      {hasMoreCommits && onLoadMore ? (
        <div className="history-pagination-footer">
          <span className="history-pagination-status" aria-live="polite">
            Loaded {loadedCountText} commit{history.visibleCommitCount === 1 ? '' : 's'} — older
            commits available
          </span>
          <div className="history-pagination-actions">
            {isLoadingMore && loadMoreProgress ? (
              <div className="operation-status-inline" role="status" aria-live="polite">
                <OperationProgressReadout progress={loadMoreProgress} compact />
              </div>
            ) : null}
            {isLoadingMore && onCancelLoadMore ? (
              <button
                type="button"
                className="btn btn-compact btn-cancel"
                onClick={onCancelLoadMore}
                title="Cancel loading more commits"
              >
                Cancel
              </button>
            ) : null}
            <button
              type="button"
              className="btn history-load-more-btn"
              onClick={onLoadMore}
              disabled={isLoadingMore || isRefreshing}
              aria-busy={isLoadingMore || undefined}
            >
              {isLoadingMore ? 'Loading More Commits...' : 'Load More Commits'}
            </button>
          </div>
        </div>
      ) : reachedWorkspaceCap ? (
        <div className="history-pagination-footer is-cap-reached">
          <span className="history-pagination-cap-notice" aria-live="polite">
            <AlertTriangle size={14} aria-hidden="true" />
            <span>
              Loaded {loadedCountText} commits — reached the 50,000-commit workspace cap.
            </span>
          </span>
        </div>
      ) : null}
    </section>
  );
});
