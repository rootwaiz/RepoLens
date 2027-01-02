import { memo } from 'react';
import {
  Activity,
  AlertTriangle,
  ArrowRight,
  Calendar,
  Clock,
  Database,
  Flame,
  GitBranch,
  GitCompare,
  Globe,
  History,
  RefreshCw,
  Tag,
  Trash2,
  Users,
} from 'lucide-react';
import { APP_VERSION } from '../../app/version';
import { ErrorBanner } from '../../components/ErrorBanner';
import { HeadBadge } from '../../components/StatusBadge';
import { OperationProgressReadout } from '../repository/WorkspaceHeader';
import type {
  ActiveOperationState,
  AppError,
  CacheEntrySource,
  ContributorAnalytics,
  ContributorStat,
  ReferencesSnapshot,
  RepositoryCacheStatus,
  RepositorySummary,
} from '../../types/repository';
import '../analytics/workspaceViews.css';

export interface RepositoryOverviewViewProps {
  summary: RepositorySummary;
  references: ReferencesSnapshot;
  analytics: ContributorAnalytics | null;
  isLoading: boolean;
  error: AppError | null;
  isCancelled?: boolean;
  operationProgress?: ActiveOperationState | null;
  historyLimit?: number;
  onRetry: () => void;
  onCancel?: () => void;
  onNavigateView: (view: 'history' | 'compare' | 'analytics') => void;
  cacheStatus?: RepositoryCacheStatus | null;
  isClearingCache?: boolean;
  onForceRefresh?: () => void;
  onClearCache?: (clearAll?: boolean) => void;
}

const SNAPSHOT_TOP_ITEMS_LIMIT = 3;

function formatUtcTimestamp(seconds: number | null): string {
  if (seconds === null || !Number.isFinite(seconds)) {
    return 'No commits';
  }
  const date = new Date(seconds * 1000);
  if (Number.isNaN(date.getTime())) {
    return 'Invalid timestamp';
  }
  const yyyy = date.getUTCFullYear();
  const mm = String(date.getUTCMonth() + 1).padStart(2, '0');
  const dd = String(date.getUTCDate()).padStart(2, '0');
  const hh = String(date.getUTCHours()).padStart(2, '0');
  const min = String(date.getUTCMinutes()).padStart(2, '0');
  return `${yyyy}-${mm}-${dd} ${hh}:${min} UTC`;
}

function formatPeakHourUtc(hour: number | null): string {
  if (hour === null || !Number.isFinite(hour)) {
    return '—';
  }
  const clamped = Math.max(0, Math.min(23, Math.trunc(hour)));
  return `${String(clamped).padStart(2, '0')}:00 UTC`;
}

function formatExtensionLabel(extension: string): string {
  const trimmed = extension.trim();
  if (!trimmed || trimmed === '(no ext)' || trimmed.startsWith('.')) {
    return trimmed || '(no ext)';
  }
  return `.${trimmed}`;
}

function formatCacheSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return '0 KB';
  }
  if (bytes < 1024 * 1024) {
    const kb = bytes / 1024;
    return `${kb < 10 ? kb.toFixed(1) : Math.round(kb).toLocaleString()} KB`;
  }
  const mb = bytes / (1024 * 1024);
  return `${mb < 10 ? mb.toFixed(2) : mb.toFixed(1)} MB`;
}

function formatCacheSource(source: CacheEntrySource | null): string {
  if (source === 'sqliteCache') {
    return 'SQLite Cache';
  }
  if (source === 'live') {
    return 'Live';
  }
  if (source === 'unavailable') {
    return 'Unavailable';
  }
  return '—';
}

function TimestampDisplay({ seconds }: { seconds: number | null }) {
  if (seconds === null || !Number.isFinite(seconds)) {
    return <span>No commits</span>;
  }
  const date = new Date(seconds * 1000);
  if (Number.isNaN(date.getTime())) {
    return <span>Invalid timestamp</span>;
  }
  return <time dateTime={date.toISOString()}>{formatUtcTimestamp(seconds)}</time>;
}

function ContributorPreviewRow({
  contributor,
  rank,
  showLineStats,
}: {
  contributor: ContributorStat;
  rank: number;
  showLineStats: boolean;
}) {
  return (
    <li className="wv-preview-row">
      <div className="wv-preview-main">
        <span className="wv-preview-name">
          #{rank} {contributor.displayName}
        </span>
        <span className="wv-preview-sub">{contributor.email ?? '(no email)'}</span>
      </div>
      <div className="wv-preview-metrics">
        <span className="wv-badge wv-badge-accent">
          {contributor.commitCount.toLocaleString()} commit
          {contributor.commitCount === 1 ? '' : 's'} ({contributor.sharePercent.toFixed(1)}%)
        </span>
        {showLineStats ? (
          <span className="wv-stat-pair">
            <span className="wv-stat-add">+{contributor.additions.toLocaleString()}</span>
            <span className="wv-stat-del">-{contributor.deletions.toLocaleString()}</span>
          </span>
        ) : null}
      </div>
    </li>
  );
}

function InsightsSnapshotPanel({
  analytics,
  onNavigateAnalytics,
}: {
  analytics: ContributorAnalytics;
  onNavigateAnalytics: () => void;
}) {
  const cadence = analytics.cadence;
  const hotspots = analytics.hotspots;
  const isTruncatedWindow = Boolean(
    hotspots?.truncated || analytics.isPartial || analytics.historyTruncated,
  );
  const topFiles = hotspots?.available ? hotspots.files.slice(0, SNAPSHOT_TOP_ITEMS_LIMIT) : [];
  const topExtensions = hotspots?.available
    ? hotspots.extensions.slice(0, SNAPSHOT_TOP_ITEMS_LIMIT)
    : [];

  return (
    <section className="wv-panel wv-snapshot-panel" aria-label="Insights Snapshot">
      <div className="wv-panel-header">
        <h3 className="wv-panel-title">
          <Flame size={15} aria-hidden="true" />
          <span>Insights Snapshot</span>
        </h3>
        <div className="wv-actions">
          {isTruncatedWindow ? (
            <span className="wv-badge wv-badge-warn">
              <AlertTriangle size={12} aria-hidden="true" />
              <span>Partial Window</span>
            </span>
          ) : null}
          <button type="button" className="wv-btn" onClick={onNavigateAnalytics}>
            <span>Explore Full Insights</span>
            <ArrowRight size={13} aria-hidden="true" />
          </button>
        </div>
      </div>

      {cadence ? (
        <div className="wv-snapshot-cadence">
          <div className="wv-cache-item">
            <span className="wv-cache-label">Peak UTC Weekday</span>
            <span className="wv-cache-value">
              <Clock size={13} aria-hidden="true" />{' '}
              {cadence.peakWeekday ?? '—'}
            </span>
          </div>
          <div className="wv-cache-item">
            <span className="wv-cache-label">Peak UTC Hour</span>
            <span className="wv-cache-value wv-mono">
              {formatPeakHourUtc(cadence.peakHourUtc)}
            </span>
          </div>
        </div>
      ) : null}

      {hotspots ? (
        <>
          {hotspots.truncated ? (
            <p className="wv-panel-meta wv-snapshot-notice">
              Hotspots reflect {hotspots.commitsAnalyzed.toLocaleString()} of{' '}
              {analytics.totalCommitsAnalyzed.toLocaleString()} commits (bounded window).
            </p>
          ) : null}

          {!hotspots.available ? (
            <p className="wv-panel-meta wv-panel-empty">
              File and extension hotspots unavailable (diff inspection disabled or shallow
              boundary).
            </p>
          ) : (
            <div className="wv-snapshot-lists">
              <div className="wv-snapshot-group">
                <h4 className="wv-snapshot-heading">Top Modified Files</h4>
                {topFiles.length === 0 ? (
                  <p className="wv-panel-meta wv-panel-empty">No modified files recorded.</p>
                ) : (
                  <ul className="wv-snapshot-list">
                    {topFiles.map((file) => (
                      <li key={file.path} className="wv-snapshot-row">
                        <span className="wv-file-path" title={file.path}>
                          {file.path}
                        </span>
                        <span className="wv-snapshot-meta">
                          <span>
                            {file.touchCount.toLocaleString()}{' '}
                            {file.touchCount === 1 ? 'touch' : 'touches'}
                          </span>
                          <span className="wv-stat-pair">
                            <span className="wv-stat-add">+{file.additions.toLocaleString()}</span>
                            <span className="wv-stat-del">-{file.deletions.toLocaleString()}</span>
                          </span>
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>

              <div className="wv-snapshot-group">
                <h4 className="wv-snapshot-heading">Top Extensions</h4>
                {topExtensions.length === 0 ? (
                  <p className="wv-panel-meta wv-panel-empty">No file extensions recorded.</p>
                ) : (
                  <ul className="wv-snapshot-list">
                    {topExtensions.map((ext) => (
                      <li key={ext.extension} className="wv-snapshot-row">
                        <span className="wv-badge wv-hotspot-ext">
                          {formatExtensionLabel(ext.extension)}
                        </span>
                        <span className="wv-snapshot-meta">
                          <span>
                            {ext.distinctFileCount.toLocaleString()} file
                            {ext.distinctFileCount === 1 ? '' : 's'}
                          </span>
                          <span>
                            {ext.touchCount.toLocaleString()}{' '}
                            {ext.touchCount === 1 ? 'touch' : 'touches'}
                          </span>
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </div>
          )}
        </>
      ) : null}
    </section>
  );
}

function LocalCachePanel({
  cacheStatus,
  isLoading,
  isClearingCache,
  onForceRefresh,
  onClearCache,
}: {
  cacheStatus: RepositoryCacheStatus;
  isLoading: boolean;
  isClearingCache: boolean;
  onForceRefresh?: () => void;
  onClearCache?: (clearAll?: boolean) => void;
}) {
  return (
    <section className="wv-panel wv-cache-panel" aria-label="Local SQLite Cache">
      <div className="wv-panel-header">
        <h3 className="wv-panel-title">
          <Database size={15} aria-hidden="true" />
          <span>Local SQLite Cache</span>
        </h3>
        <div className="wv-cache-badges">
          <span
            className={
              cacheStatus.cacheAvailable
                ? 'wv-badge wv-badge-local'
                : 'wv-badge wv-badge-warn'
            }
          >
            {cacheStatus.cacheAvailable ? 'Active' : 'Fallback'}
          </span>
          <span className="wv-badge wv-mono">v{cacheStatus.schemaVersion}</span>
        </div>
      </div>

      <div className="wv-cache-grid">
        <div className="wv-cache-item">
          <span className="wv-cache-label">Repo Entries</span>
          <span className="wv-cache-value">
            {cacheStatus.historyEntryCount.toLocaleString()} history /{' '}
            {cacheStatus.analyticsEntryCount.toLocaleString()} analytics
          </span>
          <span className="wv-cache-meta">
            Total across cache: {cacheStatus.totalCacheEntries.toLocaleString()}{' '}
            {cacheStatus.totalCacheEntries === 1 ? 'entry' : 'entries'}
          </span>
        </div>

        <div className="wv-cache-item">
          <span className="wv-cache-label">Cache Size</span>
          <span className="wv-cache-value">
            {formatCacheSize(cacheStatus.repositoryCacheBytes)}
          </span>
          <span className="wv-cache-meta">
            Total: {formatCacheSize(cacheStatus.totalCacheBytes)} /{' '}
            {formatCacheSize(cacheStatus.maxCacheBytes)}
          </span>
        </div>

        <div className="wv-cache-item">
          <span className="wv-cache-label">Last Source</span>
          <span className="wv-cache-value">
            History: {formatCacheSource(cacheStatus.lastHistorySource)} · Analytics:{' '}
            {formatCacheSource(cacheStatus.lastAnalyticsSource)}
          </span>
          {cacheStatus.lastCachedAt !== null ? (
            <span className="wv-cache-meta">
              Cached: {formatUtcTimestamp(cacheStatus.lastCachedAt)}
            </span>
          ) : null}
        </div>
      </div>

      {cacheStatus.lastError ? (
        <p className="wv-cache-error">{cacheStatus.lastError}</p>
      ) : null}

      <p className="wv-panel-meta wv-panel-empty">
        Snapshots are stored <strong>unencrypted</strong> under the OS user&apos;s local
        application cache directory (never inside the Git repository). Clearing removes local
        snapshots only and <strong>triggers live recomputation from Git on demand</strong>.
      </p>

      {onForceRefresh || onClearCache ? (
        <div className="wv-cache-actions">
          {onForceRefresh ? (
            <button
              type="button"
              className="wv-btn"
              onClick={onForceRefresh}
              disabled={isLoading || isClearingCache}
            >
              <RefreshCw size={13} aria-hidden="true" />
              <span>Bypass Cache Refresh</span>
            </button>
          ) : null}
          {onClearCache ? (
            <>
              <button
                type="button"
                className="wv-btn"
                onClick={() => onClearCache(false)}
                disabled={isClearingCache || isLoading}
                aria-busy={isClearingCache || undefined}
              >
                <Trash2 size={13} aria-hidden="true" />
                <span>Clear Repo Cache</span>
              </button>
              <button
                type="button"
                className="wv-btn"
                onClick={() => onClearCache(true)}
                disabled={isClearingCache || isLoading}
                aria-busy={isClearingCache || undefined}
              >
                <Trash2 size={13} aria-hidden="true" />
                <span>Clear All Cache</span>
              </button>
            </>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}

export const RepositoryOverviewView = memo(function RepositoryOverviewView({
  summary,
  references,
  analytics,
  isLoading,
  error,
  isCancelled = false,
  operationProgress,
  historyLimit,
  onRetry,
  onCancel,
  onNavigateView,
  cacheStatus,
  isClearingCache = false,
  onForceRefresh,
  onClearCache,
}: RepositoryOverviewViewProps) {
  const effectiveHistoryLimit = historyLimit ?? summary.historyLimit;
  const isEmptyRepo = summary.isEmpty || summary.head.kind === 'unborn';
  const isPartial =
    summary.historyTruncated ||
    Boolean(analytics?.isPartial) ||
    Boolean(analytics?.historyTruncated);
  const visibleCommitCount = analytics?.overview.visibleCommitCount ?? summary.visibleCommitCount;

  const topContributors = analytics
    ? analytics.mostActiveContributors.length > 0
      ? analytics.mostActiveContributors.slice(0, 5)
      : analytics.contributors.slice(0, 5)
    : [];

  const hasInsightsSnapshot = Boolean(analytics && (analytics.cadence || analytics.hotspots));

  return (
    <section className="wv-root" aria-label="Repository overview">
      <header className="wv-header">
        <div className="wv-header-identity">
          <div className="wv-title-row">
            <h2 className="wv-title">{summary.name}</h2>
            <HeadBadge head={summary.head} />
            {summary.isBare ? <span className="wv-badge">Bare</span> : null}
            {summary.isShallow ? <span className="wv-badge wv-badge-warn">Shallow</span> : null}
            {isEmptyRepo ? <span className="wv-badge wv-badge-warn">Empty</span> : null}
            {isPartial ? (
              <span className="wv-badge wv-badge-warn">
                <AlertTriangle size={12} aria-hidden="true" />
                <span>Partial History</span>
              </span>
            ) : null}
            <span
              className="wv-badge"
              aria-label={`Version ${APP_VERSION}`}
              title={`RepoLens v${APP_VERSION}`}
            >
              v{APP_VERSION}
            </span>
          </div>
          <span className="wv-mono-path" title={summary.path}>
            {summary.path}
          </span>
        </div>

        <nav className="wv-actions" aria-label="Overview quick navigation">
          <button
            type="button"
            className="wv-btn wv-btn-primary"
            onClick={() => onNavigateView('history')}
          >
            <History size={14} aria-hidden="true" />
            <span>Commit History</span>
            <ArrowRight size={13} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="wv-btn"
            onClick={() => onNavigateView('compare')}
          >
            <GitCompare size={14} aria-hidden="true" />
            <span>Compare Branches</span>
          </button>
          <button
            type="button"
            className="wv-btn"
            onClick={() => onNavigateView('analytics')}
          >
            <Users size={14} aria-hidden="true" />
            <span>Contributor Analytics</span>
          </button>
        </nav>
      </header>

      {isPartial ? (
        <div className="wv-banner-warn" role="status">
          <div className="wv-banner-content">
            <AlertTriangle size={16} aria-hidden="true" className="wv-banner-icon" />
            <span>
              Partial repository overview: Commit and contributor metrics reflect the loaded{' '}
              {visibleCommitCount.toLocaleString()} visible commits (history limit:{' '}
              {effectiveHistoryLimit.toLocaleString()} commits).
            </span>
          </div>
        </div>
      ) : null}

      {isEmptyRepo ? (
        <div className="wv-empty-panel">
          <h3 className="wv-empty-title">Empty Unborn Repository</h3>
          <p className="wv-empty-body">
            This repository has no commits yet
            {summary.head.kind === 'unborn' && summary.head.branchName
              ? ` (unborn branch "${summary.head.branchName}")`
              : ''}
            . Create an initial commit to unlock commit history, branch comparison, and contributor
            analytics.
          </p>
        </div>
      ) : null}

      <div className="wv-kpi-grid" aria-label="Repository summary metrics">
        <div className="wv-kpi-card">
          <span className="wv-kpi-label">
            {isPartial ? 'Visible Commits (partial)' : 'Visible Commits'}
          </span>
          <span className="wv-kpi-value">{visibleCommitCount.toLocaleString()}</span>
          <span className="wv-kpi-meta">
            Limit: {effectiveHistoryLimit.toLocaleString()} commits
          </span>
        </div>

        <div className="wv-kpi-card">
          <span className="wv-kpi-label">Local Branches</span>
          <span className="wv-kpi-value">{summary.localBranchCount.toLocaleString()}</span>
          <span className="wv-kpi-meta">
            <GitBranch size={12} aria-hidden="true" /> refs/heads/*
          </span>
        </div>

        <div className="wv-kpi-card">
          <span className="wv-kpi-label">Remote Branches</span>
          <span className="wv-kpi-value">{summary.remoteBranchCount.toLocaleString()}</span>
          <span className="wv-kpi-meta">
            <Globe size={12} aria-hidden="true" /> refs/remotes/*
          </span>
        </div>

        <div className="wv-kpi-card">
          <span className="wv-kpi-label">Tags</span>
          <span className="wv-kpi-value">{summary.tagCount.toLocaleString()}</span>
          <span className="wv-kpi-meta">
            <Tag size={12} aria-hidden="true" /> refs/tags/*
          </span>
        </div>

        <div className="wv-kpi-card">
          <span className="wv-kpi-label">Contributors</span>
          <span className="wv-kpi-value">
            {analytics
              ? analytics.overview.contributorCount.toLocaleString()
              : isLoading
                ? '...'
                : '—'}
          </span>
          <span className="wv-kpi-meta">
            <Users size={12} aria-hidden="true" />{' '}
            {analytics
              ? isPartial
                ? 'Within loaded history'
                : 'Unique authors'
              : isLoading
                ? 'Loading analytics'
                : isCancelled
                  ? 'Analytics cancelled'
                  : 'Analytics unavailable'}
          </span>
        </div>

        <div className="wv-kpi-card">
          <span className="wv-kpi-label">Active Days</span>
          <span className="wv-kpi-value">
            {analytics
              ? analytics.overview.activeDaysCount.toLocaleString()
              : isLoading
                ? '...'
                : '—'}
          </span>
          <span className="wv-kpi-meta">
            <Activity size={12} aria-hidden="true" />{' '}
            {analytics
              ? 'Commit activity days'
              : isLoading
                ? 'Loading analytics'
                : isCancelled
                  ? 'Cancelled'
                  : 'Unavailable'}
          </span>
        </div>
      </div>

      {error ? (
        <div className="wv-error-stack">
          <ErrorBanner error={error} />
          <div className="wv-error-actions">
            <button type="button" className="wv-btn" onClick={onRetry}>
              Retry Overview Analytics
            </button>
          </div>
        </div>
      ) : null}

      {isLoading && !analytics ? (
        <div className="wv-status-panel wv-status-progress" role="status">
          <span>Loading repository overview analytics...</span>
          {operationProgress || onCancel ? (
            <div className="wv-actions">
              {operationProgress ? (
                <OperationProgressReadout progress={operationProgress} />
              ) : null}
              {onCancel ? (
                <button
                  type="button"
                  className="wv-btn wv-btn-cancel"
                  onClick={onCancel}
                  aria-label="Cancel overview analytics"
                  title="Cancel overview analytics"
                >
                  Cancel
                </button>
              ) : null}
            </div>
          ) : null}
        </div>
      ) : null}

      {isLoading && analytics ? (
        <div className="wv-status-panel wv-status-progress" aria-live="polite">
          <span>Refreshing repository overview analytics...</span>
          {operationProgress || onCancel ? (
            <div className="wv-actions">
              {operationProgress ? (
                <OperationProgressReadout progress={operationProgress} />
              ) : null}
              {onCancel ? (
                <button
                  type="button"
                  className="wv-btn wv-btn-cancel"
                  onClick={onCancel}
                  aria-label="Cancel overview analytics"
                  title="Cancel overview analytics"
                >
                  Cancel
                </button>
              ) : null}
            </div>
          ) : null}
        </div>
      ) : null}

      {!isLoading && !error && isCancelled && !analytics ? (
        <div className="wv-empty-panel wv-cancelled-panel" role="status">
          <h3 className="wv-empty-title">Analytics Computation Cancelled</h3>
          <p className="wv-empty-body">
            Overview analytics computation was cancelled before finishing.
          </p>
          <div>
            <button type="button" className="wv-btn" onClick={onRetry}>
              Retry
            </button>
          </div>
        </div>
      ) : null}

      {!isLoading && !error && isCancelled && analytics ? (
        <div className="wv-banner-warn" role="status">
          <div className="wv-banner-content">
            <AlertTriangle size={16} aria-hidden="true" className="wv-banner-icon" />
            <span>Analytics refresh was cancelled. Showing previously loaded analytics.</span>
          </div>
          <button type="button" className="wv-btn wv-btn-compact" onClick={onRetry}>
            Retry
          </button>
        </div>
      ) : null}

      <div className="wv-two-col">
        <section className="wv-panel" aria-label="Visible commit time range and references">
          <div className="wv-panel-header">
            <h3 className="wv-panel-title">
              <Calendar size={15} aria-hidden="true" />
              <span>Commit Window &amp; References</span>
            </h3>
          </div>

          <div className="wv-kpi-grid">
            <div className="wv-kpi-card">
              <span className="wv-kpi-label">Latest Visible Commit</span>
              <span className="wv-kpi-value-sm">
                {analytics ? (
                  <TimestampDisplay seconds={analytics.overview.latestCommitTimestamp} />
                ) : isLoading ? (
                  'Loading...'
                ) : (
                  'Unavailable'
                )}
              </span>
            </div>
            <div className="wv-kpi-card">
              <span className="wv-kpi-label">Earliest Visible Commit</span>
              <span className="wv-kpi-value-sm">
                {analytics ? (
                  <TimestampDisplay seconds={analytics.overview.earliestVisibleTimestamp} />
                ) : isLoading ? (
                  'Loading...'
                ) : (
                  'Unavailable'
                )}
              </span>
            </div>
          </div>

          <div className="wv-ref-preview-grid">
            <div className="wv-ref-preview-group">
              <h4 className="wv-ref-group-heading">
                Local ({references.localBranches.length.toLocaleString()})
              </h4>
              {references.localBranches.length === 0 ? (
                <span className="wv-panel-meta">No local branches</span>
              ) : (
                <ul className="wv-pill-list">
                  {references.localBranches.slice(0, 6).map((ref) => (
                    <li key={ref.fullName}>
                      <span
                        className={ref.isHead ? 'wv-badge wv-badge-accent' : 'wv-badge wv-badge-local'}
                      >
                        <GitBranch size={11} aria-hidden="true" />
                        <span>{ref.isHead ? `${ref.name} (HEAD)` : ref.name}</span>
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </div>

            <div className="wv-ref-preview-group">
              <h4 className="wv-ref-group-heading">
                Remote ({references.remoteBranches.length.toLocaleString()})
              </h4>
              {references.remoteBranches.length === 0 ? (
                <span className="wv-panel-meta">No remote branches</span>
              ) : (
                <ul className="wv-pill-list">
                  {references.remoteBranches.slice(0, 4).map((ref) => (
                    <li key={ref.fullName}>
                      <span className="wv-badge wv-badge-remote">
                        <Globe size={11} aria-hidden="true" />
                        <span>{ref.name}</span>
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </div>

            <div className="wv-ref-preview-group">
              <h4 className="wv-ref-group-heading">
                Tags ({references.tags.length.toLocaleString()})
              </h4>
              {references.tags.length === 0 ? (
                <span className="wv-panel-meta">No tags</span>
              ) : (
                <ul className="wv-pill-list">
                  {references.tags.slice(0, 4).map((ref) => (
                    <li key={ref.fullName}>
                      <span className="wv-badge wv-badge-tag">
                        <Tag size={11} aria-hidden="true" />
                        <span>{ref.name}</span>
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        </section>

        <section className="wv-panel" aria-label="Top active contributors">
          <div className="wv-panel-header">
            <h3 className="wv-panel-title">
              <Users size={15} aria-hidden="true" />
              <span>Top Active Contributors</span>
            </h3>
            <button
              type="button"
              className="wv-btn"
              onClick={() => onNavigateView('analytics')}
            >
              <span>View Full Analytics</span>
              <ArrowRight size={13} aria-hidden="true" />
            </button>
          </div>

          {!analytics ? (
            <p className="wv-panel-meta wv-panel-empty">
              {isLoading
                ? 'Calculating top contributors...'
                : isCancelled
                  ? 'Analytics computation was cancelled.'
                  : 'Contributor breakdown unavailable.'}
            </p>
          ) : topContributors.length === 0 ? (
            <p className="wv-panel-meta wv-panel-empty">
              No contributor commits recorded yet.
            </p>
          ) : (
            <ul className="wv-preview-list">
              {topContributors.map((contributor, idx) => (
                <ContributorPreviewRow
                  key={contributor.identityKey}
                  contributor={contributor}
                  rank={idx + 1}
                  showLineStats={analytics.lineStatsAvailable}
                />
              ))}
            </ul>
          )}
        </section>
      </div>

      {hasInsightsSnapshot || cacheStatus ? (
        <div className="wv-two-col">
          {hasInsightsSnapshot && analytics ? (
            <InsightsSnapshotPanel
              analytics={analytics}
              onNavigateAnalytics={() => onNavigateView('analytics')}
            />
          ) : null}

          {cacheStatus ? (
            <LocalCachePanel
              cacheStatus={cacheStatus}
              isLoading={isLoading}
              isClearingCache={isClearingCache}
              onForceRefresh={onForceRefresh}
              onClearCache={onClearCache}
            />
          ) : null}
        </div>
      ) : null}
    </section>
  );
});
