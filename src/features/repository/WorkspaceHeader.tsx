import { memo, useId, useRef, type KeyboardEvent } from 'react';
import {
  AlertTriangle,
  BarChart3,
  GitCompare,
  History,
  LayoutDashboard,
  RefreshCw,
} from 'lucide-react';
import { HeadBadge } from '../../components/StatusBadge';
import type { RepositorySummary } from '../../types/repository';

export type WorkspaceView = 'overview' | 'history' | 'compare' | 'analytics';

const WORKSPACE_VIEWS: ReadonlyArray<{ id: WorkspaceView; label: string }> = [
  { id: 'overview', label: 'Overview' },
  { id: 'history', label: 'History' },
  { id: 'compare', label: 'Compare' },
  { id: 'analytics', label: 'Analytics' },
];

interface WorkspaceHeaderProps {
  summary: RepositorySummary;
  visibleCommitCount: number;
  historyTruncated: boolean;
  isFiltered: boolean;
  selectedReference: string | null;
  historyLimit: number;
  isRefreshing: boolean;
  activeView?: WorkspaceView;
  viewTabIdPrefix?: string;
  viewPanelId?: string;
  onSelectView?: (view: WorkspaceView) => void;
  onChangeHistoryLimit: (limit: number) => void;
  onRefresh: () => void;
}

const LIMIT_OPTIONS = [200, 500, 2000, 5000];

export const WorkspaceHeader = memo(function WorkspaceHeader({
  summary,
  visibleCommitCount,
  historyTruncated,
  isFiltered,
  selectedReference,
  historyLimit,
  isRefreshing,
  activeView = 'history',
  viewTabIdPrefix,
  viewPanelId,
  onSelectView,
  onChangeHistoryLimit,
  onRefresh,
}: WorkspaceHeaderProps) {
  const limitSelectId = useId();
  const fallbackTabPrefix = useId();
  const tabPrefix = viewTabIdPrefix ?? fallbackTabPrefix;
  const navTabRefs = useRef<Array<HTMLButtonElement | null>>([]);

  function handleViewKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (!onSelectView) {
      return;
    }
    const currentIndex = WORKSPACE_VIEWS.findIndex((item) => item.id === activeView);
    let nextIndex: number | null = null;

    if (event.key === 'ArrowRight') {
      nextIndex = (currentIndex + 1) % WORKSPACE_VIEWS.length;
    } else if (event.key === 'ArrowLeft') {
      nextIndex = (currentIndex - 1 + WORKSPACE_VIEWS.length) % WORKSPACE_VIEWS.length;
    } else if (event.key === 'Home') {
      nextIndex = 0;
    } else if (event.key === 'End') {
      nextIndex = WORKSPACE_VIEWS.length - 1;
    }

    if (nextIndex === null) {
      return;
    }

    event.preventDefault();
    const target = WORKSPACE_VIEWS[nextIndex];
    if (target) {
      onSelectView(target.id);
      navTabRefs.current[nextIndex]?.focus();
    }
  }

  return (
    <div className="workspace-header">
      <div className="repo-identity">
        <div className="repo-title-row">
          <h1 className="repo-name">{summary.name}</h1>
          <HeadBadge head={summary.head} />
          {summary.isBare ? <span className="badge">Bare</span> : null}
          {summary.isShallow ? <span className="badge badge-warn">Shallow</span> : null}
          {isFiltered ? (
            <span className="badge badge-local" title={selectedReference ?? 'Reference filter active'}>
              <span>{selectedReference ? `Ref: ${selectedReference}` : 'Filtered'}</span>
            </span>
          ) : null}
          {historyTruncated ? (
            <span className="badge badge-warn" title="History capped at configured limit">
              <AlertTriangle size={11} aria-hidden="true" />
              <span>History Truncated ({visibleCommitCount})</span>
            </span>
          ) : null}
        </div>
        <span className="repo-path" title={summary.path}>
          {summary.path}
        </span>
      </div>

      {onSelectView ? (
        <nav className="workspace-nav" aria-label="Workspace views">
          <div
            className="view-mode-tablist"
            role="tablist"
            aria-label="Repository views"
            onKeyDown={handleViewKeyDown}
          >
            {WORKSPACE_VIEWS.map((view, idx) => {
              const isSelected = activeView === view.id;
              return (
                <button
                  key={view.id}
                  ref={(el) => {
                    navTabRefs.current[idx] = el;
                  }}
                  id={`${tabPrefix}-${view.id}`}
                  type="button"
                  role="tab"
                  className="view-mode-tab"
                  aria-selected={isSelected}
                  aria-controls={viewPanelId}
                  tabIndex={isSelected ? 0 : -1}
                  onClick={() => onSelectView(view.id)}
                >
                  {view.id === 'overview' ? (
                    <LayoutDashboard size={13} aria-hidden="true" />
                  ) : view.id === 'history' ? (
                    <History size={13} aria-hidden="true" />
                  ) : view.id === 'compare' ? (
                    <GitCompare size={13} aria-hidden="true" />
                  ) : (
                    <BarChart3 size={13} aria-hidden="true" />
                  )}
                  <span>{view.label}</span>
                </button>
              );
            })}
          </div>
        </nav>
      ) : null}

      <div className="workspace-controls">
        <div className="metric-strip" aria-label="Repository metrics">
          <div className="metric-item">
            <span className="metric-value">{visibleCommitCount.toLocaleString()}</span>
            <span className="metric-label">
              {isFiltered
                ? historyTruncated
                  ? 'Filtered Commits (partial)'
                  : 'Filtered Commits'
                : historyTruncated
                  ? 'Visible Commits (partial)'
                  : 'Visible Commits'}
            </span>
          </div>
          <div className="metric-item">
            <span className="metric-value">{summary.localBranchCount}</span>
            <span className="metric-label">Local</span>
          </div>
          <div className="metric-item">
            <span className="metric-value">{summary.remoteBranchCount}</span>
            <span className="metric-label">Remote</span>
          </div>
          <div className="metric-item">
            <span className="metric-value">{summary.tagCount}</span>
            <span className="metric-label">Tags</span>
          </div>
        </div>

        <div className="control-group">
          <label htmlFor={limitSelectId}>History Limit</label>
          <select
            id={limitSelectId}
            className="select"
            value={historyLimit}
            onChange={(e) => onChangeHistoryLimit(Number(e.target.value))}
            disabled={isRefreshing}
          >
            {LIMIT_OPTIONS.map((opt) => (
              <option key={opt} value={opt}>
                {opt.toLocaleString()} commits
              </option>
            ))}
          </select>
        </div>

        <button
          type="button"
          className="btn"
          onClick={onRefresh}
          disabled={isRefreshing}
          aria-busy={isRefreshing || undefined}
          aria-label="Refresh repository"
        >
          <RefreshCw size={14} aria-hidden="true" />
          <span>{isRefreshing ? 'Refreshing...' : 'Refresh'}</span>
        </button>
      </div>
    </div>
  );
});
