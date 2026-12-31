import { memo } from 'react';
import {
  Activity,
  AlertTriangle,
  ArrowRight,
  Calendar,
  GitBranch,
  GitCompare,
  Globe,
  History,
  Tag,
  Users,
} from 'lucide-react';
import { ErrorBanner } from '../../components/ErrorBanner';
import { HeadBadge } from '../../components/StatusBadge';
import type {
  AppError,
  ContributorAnalytics,
  ContributorStat,
  ReferencesSnapshot,
  RepositorySummary,
} from '../../types/repository';
import '../analytics/workspaceViews.css';

export interface RepositoryOverviewViewProps {
  summary: RepositorySummary;
  references: ReferencesSnapshot;
  analytics: ContributorAnalytics | null;
  isLoading: boolean;
  error: AppError | null;
  onRetry: () => void;
  onNavigateView: (view: 'history' | 'compare' | 'analytics') => void;
}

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

export const RepositoryOverviewView = memo(function RepositoryOverviewView({
  summary,
  references,
  analytics,
  isLoading,
  error,
  onRetry,
  onNavigateView,
}: RepositoryOverviewViewProps) {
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
              {summary.historyLimit.toLocaleString()} commits).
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
            Limit: {summary.historyLimit.toLocaleString()} commits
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
            {analytics ? 'Commit activity days' : isLoading ? 'Loading analytics' : 'Unavailable'}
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
        <div className="wv-status-panel" role="status">
          <span>Loading repository overview analytics...</span>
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
    </section>
  );
});
