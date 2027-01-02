import { memo, useId, useRef, type KeyboardEvent } from 'react';
import {
  AlertTriangle,
  BarChart3,
  Database,
  GitCompare,
  History,
  LayoutDashboard,
  RefreshCw,
  RotateCcw,
  Trash2,
} from 'lucide-react';
import { APP_VERSION } from '../../app/version';
import { HeadBadge } from '../../components/StatusBadge';
import type {
  ActiveOperationState,
  OperationStage,
  RepositoryCacheStatus,
  RepositorySummary,
} from '../../types/repository';

export type WorkspaceView = 'overview' | 'history' | 'compare' | 'analytics';

const WORKSPACE_VIEWS: ReadonlyArray<{ id: WorkspaceView; label: string }> = [
  { id: 'overview', label: 'Overview' },
  { id: 'history', label: 'History' },
  { id: 'compare', label: 'Compare' },
  { id: 'analytics', label: 'Analytics' },
];

export function formatOperationStage(stage: OperationStage | null): string {
  switch (stage) {
    case 'discoveringReferences':
      return 'Discovering references';
    case 'traversingHistory':
      return 'Traversing history';
    case 'buildingGraph':
      return 'Building graph';
    case 'computingAnalytics':
      return 'Computing analytics';
    case 'diffingCommits':
      return 'Diffing commits';
    case 'readingCache':
      return 'Reading cache';
    case 'writingCache':
      return 'Writing cache';
    default:
      return 'Processing';
  }
}

export function OperationProgressReadout({
  progress,
  compact = false,
}: {
  progress: ActiveOperationState;
  compact?: boolean;
}) {
  const stageLabel = formatOperationStage(progress.stage);
  const hasRealTotal =
    progress.total !== null && Number.isFinite(progress.total) && progress.total > 0;
  const processedText = progress.processed.toLocaleString();
  const hasEvents = progress.stage !== null || progress.processed > 0;

  if (!hasEvents) {
    return (
      <span className={compact ? 'op-progress is-compact' : 'op-progress'}>
        <span className="op-progress-text">Starting...</span>
      </span>
    );
  }

  return (
    <span className={compact ? 'op-progress is-compact' : 'op-progress'}>
      <span className="op-progress-text">
        {hasRealTotal
          ? `${stageLabel}: ${processedText} / ${progress.total!.toLocaleString()}`
          : `${stageLabel}: ${processedText} processed`}
      </span>
      {hasRealTotal ? (
        <progress
          className="op-progress-bar"
          value={Math.min(progress.processed, progress.total!)}
          max={progress.total!}
          aria-label={`${stageLabel} progress`}
        />
      ) : null}
    </span>
  );
}

export interface WorkspaceHeaderProps {
  summary: RepositorySummary;
  visibleCommitCount: number;
  historyTruncated: boolean;
  isFiltered: boolean;
  selectedReference: string | null;
  historyLimit: number;
  isRefreshing: boolean;
  activeOperation?: ActiveOperationState | null;
  cacheStatus?: RepositoryCacheStatus | null;
  isClearingCache?: boolean;
  activeView?: WorkspaceView;
  viewTabIdPrefix?: string;
  viewPanelId?: string;
  onSelectView?: (view: WorkspaceView) => void;
  onChangeHistoryLimit: (limit: number) => void;
  onRefresh: () => void;
  onCancelOperation?: () => void;
  onForceRefresh?: () => void;
  onClearCache?: (clearAll?: boolean) => void;
}

const LIMIT_OPTIONS = [200, 500, 2000, 5000];
const CACHE_STORAGE_TOOLTIP_NOTE =
  'SQLite snapshots are stored unencrypted in OS local app cache (never inside the Git repo); clearing triggers live Git recomputation on demand.';

function formatCacheBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return '0 B';
  }
  if (bytes < 1024) {
    return `${Math.round(bytes)} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function getCacheBadgeMeta(status: RepositoryCacheStatus): {
  label: 'SQLite Cache' | 'Live' | 'Cache Fallback';
  toneClass: string;
  tooltip: string;
} {
  const repoEntries = status.historyEntryCount + status.analyticsEntryCount;
  const repoSize = formatCacheBytes(status.repositoryCacheBytes);
  const totalSize = formatCacheBytes(status.totalCacheBytes);

  if (!status.cacheAvailable || status.lastHistorySource === 'unavailable') {
    return {
      label: 'Cache Fallback',
      toneClass: 'cache-status-pill is-fallback',
      tooltip: `SQLite cache unavailable (live fallback active) — ${repoEntries} repo entries (${repoSize}), ${status.totalCacheEntries} total (${totalSize}). ${CACHE_STORAGE_TOOLTIP_NOTE}`,
    };
  }

  if (status.lastHistorySource === 'sqliteCache') {
    return {
      label: 'SQLite Cache',
      toneClass: 'cache-status-pill is-cached',
      tooltip: `Served from local SQLite cache — ${repoEntries} repo entries (${repoSize}), ${status.totalCacheEntries} total (${totalSize}). ${CACHE_STORAGE_TOOLTIP_NOTE}`,
    };
  }

  return {
    label: 'Live',
    toneClass: 'cache-status-pill is-live',
    tooltip: `Live repository traversal — ${repoEntries} repo entries (${repoSize}), ${status.totalCacheEntries} total (${totalSize}). ${CACHE_STORAGE_TOOLTIP_NOTE}`,
  };
}

export const WorkspaceHeader = memo(function WorkspaceHeader({
  summary,
  visibleCommitCount,
  historyTruncated,
  isFiltered,
  selectedReference,
  historyLimit,
  isRefreshing,
  activeOperation,
  cacheStatus,
  isClearingCache = false,
  activeView = 'history',
  viewTabIdPrefix,
  viewPanelId,
  onSelectView,
  onChangeHistoryLimit,
  onRefresh,
  onCancelOperation,
  onForceRefresh,
  onClearCache,
}: WorkspaceHeaderProps) {
  const limitSelectId = useId();
  const fallbackTabPrefix = useId();
  const tabPrefix = viewTabIdPrefix ?? fallbackTabPrefix;
  const navTabRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const cacheBadge = cacheStatus ? getCacheBadgeMeta(cacheStatus) : null;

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
          <span
            className="badge"
            aria-label={`Version ${APP_VERSION}`}
            title={`RepoLens v${APP_VERSION}`}
          >
            v{APP_VERSION}
          </span>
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

        {isRefreshing && activeOperation ? (
          <div className="operation-status-inline" role="status" aria-live="polite">
            <OperationProgressReadout progress={activeOperation} compact />
          </div>
        ) : null}

        {isRefreshing && onCancelOperation ? (
          <button
            type="button"
            className="btn btn-compact btn-cancel"
            onClick={onCancelOperation}
            title="Cancel current repository operation"
          >
            Cancel
          </button>
        ) : null}

        {cacheBadge || onForceRefresh || onClearCache ? (
          <div className="cache-controls" role="group" aria-label="Local cache controls">
            {cacheBadge ? (
              <span className={`badge ${cacheBadge.toneClass}`} title={cacheBadge.tooltip}>
                <Database size={11} aria-hidden="true" />
                <span>{cacheBadge.label}</span>
              </span>
            ) : null}

            {onForceRefresh ? (
              <button
                type="button"
                className="btn btn-compact"
                onClick={onForceRefresh}
                disabled={isRefreshing || isClearingCache}
                aria-busy={isRefreshing || undefined}
                title="Force refresh bypassing local SQLite cache"
              >
                <RotateCcw size={13} aria-hidden="true" />
                <span>Bypass Cache</span>
              </button>
            ) : null}

            {onClearCache ? (
              <button
                type="button"
                className="btn btn-compact"
                onClick={() => onClearCache(false)}
                disabled={isClearingCache || isRefreshing}
                aria-busy={isClearingCache || undefined}
                title="Clear local SQLite cache for this repository (triggers live Git recomputation on demand)"
              >
                <Trash2 size={13} aria-hidden="true" />
                <span>{isClearingCache ? 'Clearing...' : 'Clear Cache'}</span>
              </button>
            ) : null}
          </div>
        ) : null}
      </div>
    </div>
  );
});
