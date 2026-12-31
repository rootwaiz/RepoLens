import { memo, useId, useMemo } from 'react';
import { Activity, AlertTriangle, BarChart3, Calendar, RefreshCw, Users } from 'lucide-react';
import { ErrorBanner } from '../../components/ErrorBanner';
import type { ActivityBucket, AppError, ContributorAnalytics } from '../../types/repository';
import './workspaceViews.css';

export interface ContributorAnalyticsViewProps {
  analytics: ContributorAnalytics | null;
  isLoading: boolean;
  error: AppError | null;
  historyLimit: number;
  onRetry: () => void;
}

const MAX_MONTHLY_CHART_BARS = 24;
const MAX_DAILY_ACTIVE_ITEMS = 30;

function formatUtcDate(seconds: number): string {
  if (!Number.isFinite(seconds)) {
    return '—';
  }
  const date = new Date(seconds * 1000);
  if (Number.isNaN(date.getTime())) {
    return '—';
  }
  const yyyy = date.getUTCFullYear();
  const mm = String(date.getUTCMonth() + 1).padStart(2, '0');
  const dd = String(date.getUTCDate()).padStart(2, '0');
  return `${yyyy}-${mm}-${dd}`;
}

function UtcDateCell({ seconds }: { seconds: number }) {
  const date = new Date(seconds * 1000);
  if (!Number.isFinite(seconds) || Number.isNaN(date.getTime())) {
    return <span>—</span>;
  }
  return (
    <time dateTime={date.toISOString()} title={date.toISOString()}>
      {formatUtcDate(seconds)}
    </time>
  );
}

function sortBucketsAscending(buckets: ActivityBucket[]): ActivityBucket[] {
  return [...buckets].sort((a, b) => a.period.localeCompare(b.period));
}

function ActivityTimelineSection({
  title,
  buckets,
  maxItems,
  emptyText,
  lineStatsAvailable,
  unitLabel,
}: {
  title: string;
  buckets: ActivityBucket[];
  maxItems: number;
  emptyText: string;
  lineStatsAvailable: boolean;
  unitLabel: string;
}) {
  const chartTitleId = useId();
  const sorted = useMemo(() => sortBucketsAscending(buckets), [buckets]);
  const displayed = useMemo(
    () => (sorted.length > maxItems ? sorted.slice(-maxItems) : sorted),
    [sorted, maxItems],
  );
  const maxCommits = Math.max(1, ...displayed.map((b) => b.commitCount));

  const chartWidth = Math.max(280, displayed.length * 28 + 24);
  const chartHeight = 132;
  const plotTop = 12;
  const plotBottom = 104;
  const plotHeight = plotBottom - plotTop;
  const stepX = displayed.length > 0 ? (chartWidth - 24) / displayed.length : 28;
  const barWidth = Math.max(8, Math.min(24, stepX - 6));

  return (
    <section className="wv-panel" aria-label={title}>
      <div className="wv-panel-header">
        <h3 className="wv-panel-title">
          <BarChart3 size={15} aria-hidden="true" />
          <span>{title}</span>
        </h3>
        <span className="wv-panel-meta">
          {sorted.length > maxItems
            ? `Latest ${displayed.length.toLocaleString()} of ${sorted.length.toLocaleString()} ${unitLabel}`
            : `${sorted.length.toLocaleString()} ${unitLabel}`}
        </span>
      </div>

      {displayed.length === 0 ? (
        <p className="wv-panel-meta wv-panel-empty">
          {emptyText}
        </p>
      ) : (
        <>
          <div className="wv-chart-box">
            <svg
              className="wv-chart-svg"
              viewBox={`0 0 ${chartWidth} ${chartHeight}`}
              role="img"
              aria-labelledby={chartTitleId}
            >
              <title id={chartTitleId}>
                {title}: {displayed.length} periods, peak {maxCommits} commits
              </title>
              <line
                x1={12}
                y1={plotTop}
                x2={chartWidth - 12}
                y2={plotTop}
                className="wv-chart-gridline"
                strokeDasharray="3 3"
              />
              <line
                x1={12}
                y1={plotBottom}
                x2={chartWidth - 12}
                y2={plotBottom}
                className="wv-chart-gridline"
              />
              {displayed.map((bucket, idx) => {
                const barHeight =
                  bucket.commitCount > 0
                    ? Math.max(4, Math.round((bucket.commitCount / maxCommits) * plotHeight))
                    : 0;
                const x = Math.round(12 + idx * stepX + (stepX - barWidth) / 2);
                const y = plotBottom - barHeight;
                const showTick =
                  displayed.length <= 8 ||
                  idx === 0 ||
                  idx === displayed.length - 1 ||
                  idx % Math.ceil(displayed.length / 5) === 0;

                return (
                  <g key={bucket.period}>
                    <rect
                      x={x}
                      y={y}
                      width={barWidth}
                      height={barHeight}
                      rx={2}
                      className="wv-chart-bar"
                    >
                      <title>
                        {bucket.period}: {bucket.commitCount.toLocaleString()} commit
                        {bucket.commitCount === 1 ? '' : 's'}
                      </title>
                    </rect>
                    {showTick ? (
                      <text
                        x={x + barWidth / 2}
                        y={chartHeight - 8}
                        textAnchor="middle"
                        className="wv-chart-label"
                      >
                        {bucket.period}
                      </text>
                    ) : null}
                  </g>
                );
              })}
            </svg>
          </div>

          <div className="wv-table-wrap wv-timeline-scroll">
            <table className="wv-table" aria-label={`${title} table`}>
              <thead>
                <tr>
                  <th scope="col">Period</th>
                  <th scope="col" className="wv-num-col">
                    Commits
                  </th>
                  {lineStatsAvailable ? (
                    <th scope="col" className="wv-num-col">
                      Lines
                    </th>
                  ) : null}
                </tr>
              </thead>
              <tbody>
                {[...displayed].reverse().map((bucket) => (
                  <tr key={bucket.period}>
                    <td className="wv-mono">{bucket.period}</td>
                    <td className="wv-num-col">{bucket.commitCount.toLocaleString()}</td>
                    {lineStatsAvailable ? (
                      <td className="wv-num-col">
                        <span className="wv-stat-pair">
                          <span className="wv-stat-add">+{bucket.additions.toLocaleString()}</span>
                          <span className="wv-stat-del">-{bucket.deletions.toLocaleString()}</span>
                        </span>
                      </td>
                    ) : null}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </>
      )}
    </section>
  );
}

export const ContributorAnalyticsView = memo(function ContributorAnalyticsView({
  analytics,
  isLoading,
  error,
  historyLimit,
  onRetry,
}: ContributorAnalyticsViewProps) {
  const isPartial = Boolean(analytics && (analytics.isPartial || analytics.historyTruncated));

  return (
    <section className="wv-root" aria-label="Contributor analytics">
      <header className="wv-header">
        <div className="wv-header-identity">
          <div className="wv-title-row">
            <h2 className="wv-title">Contributor Analytics</h2>
            {isPartial ? (
              <span className="wv-badge wv-badge-warn">
                <AlertTriangle size={12} aria-hidden="true" />
                <span>Partial History</span>
              </span>
            ) : null}
          </div>
          <p className="wv-subtitle">
            Author-level commit breakdown, code line statistics, and activity timelines.
          </p>
        </div>

        <div className="wv-actions">
          <button
            type="button"
            className="wv-btn"
            onClick={onRetry}
            disabled={isLoading}
          >
            <RefreshCw size={14} aria-hidden="true" />
            <span>{isLoading ? 'Refreshing...' : 'Refresh Analytics'}</span>
          </button>
        </div>
      </header>

      {error ? (
        <div className="wv-error-stack">
          <ErrorBanner error={error} />
          <div className="wv-error-actions">
            <button type="button" className="wv-btn" onClick={onRetry}>
              Retry
            </button>
          </div>
        </div>
      ) : null}

      {isLoading && !analytics ? (
        <div className="wv-status-panel" role="status">
          <span>Analyzing contributor commits and activity timelines...</span>
        </div>
      ) : null}

      {!isLoading && !error && !analytics ? (
        <div className="wv-empty-panel">
          <h3 className="wv-empty-title">Contributor Analytics Unavailable</h3>
          <p className="wv-empty-body">
            Analytics data has not been loaded yet for this repository session.
          </p>
          <div>
            <button type="button" className="wv-btn" onClick={onRetry}>
              Load Analytics
            </button>
          </div>
        </div>
      ) : null}

      {analytics ? (
        <>
          {isPartial ? (
            <div className="wv-banner-warn" role="status">
              <div className="wv-banner-content">
                <AlertTriangle size={16} aria-hidden="true" className="wv-banner-icon" />
                <span>
                  Partial history: Analytics reflect the loaded{' '}
                  {analytics.totalCommitsAnalyzed.toLocaleString()} commits within the{' '}
                  {historyLimit.toLocaleString()}-commit history limit. Increase the history limit
                  to include older commits.
                </span>
              </div>
            </div>
          ) : null}

          {analytics.lineStatsTruncated ? (
            <div className="wv-banner-info" role="status">
              <Activity size={16} aria-hidden="true" className="wv-banner-icon" />
              <span>
                Bounded line statistics: Addition and deletion totals cover{' '}
                {analytics.lineStatsCommitsAnalyzed.toLocaleString()} of{' '}
                {analytics.totalCommitsAnalyzed.toLocaleString()} analyzed commits to keep
                inspection fast.
              </span>
            </div>
          ) : null}

          <div className="wv-kpi-grid" aria-label="Analytics summary metrics">
            <div className="wv-kpi-card">
              <span className="wv-kpi-label">Contributors</span>
              <span className="wv-kpi-value">{analytics.contributorCount.toLocaleString()}</span>
              <span className="wv-kpi-meta">
                <Users size={12} aria-hidden="true" /> Normalized authors
              </span>
            </div>

            <div className="wv-kpi-card">
              <span className="wv-kpi-label">
                {isPartial ? 'Commits Analyzed (partial)' : 'Commits Analyzed'}
              </span>
              <span className="wv-kpi-value">
                {analytics.totalCommitsAnalyzed.toLocaleString()}
              </span>
              <span className="wv-kpi-meta">
                Limit: {historyLimit.toLocaleString()} commits
              </span>
            </div>

            <div className="wv-kpi-card">
              <span className="wv-kpi-label">Active Days</span>
              <span className="wv-kpi-value">
                {analytics.overview.activeDaysCount.toLocaleString()}
              </span>
              <span className="wv-kpi-meta">
                <Calendar size={12} aria-hidden="true" /> Distinct commit dates
              </span>
            </div>

            <div className="wv-kpi-card">
              <span className="wv-kpi-label">Line Changes</span>
              {analytics.lineStatsAvailable ? (
                <>
                  <span className="wv-kpi-value-sm wv-stat-pair">
                    <span className="wv-stat-add">
                      +{analytics.totalAdditions.toLocaleString()}
                    </span>
                    <span className="wv-stat-del">
                      -{analytics.totalDeletions.toLocaleString()}
                    </span>
                  </span>
                  <span className="wv-kpi-meta">
                    {analytics.lineStatsCommitsAnalyzed.toLocaleString()} commits diffed
                  </span>
                </>
              ) : (
                <>
                  <span className="wv-kpi-value-sm">Unavailable</span>
                  <span className="wv-kpi-meta">Line diff stats disabled</span>
                </>
              )}
            </div>
          </div>

          {analytics.totalCommitsAnalyzed === 0 ? (
            <div className="wv-empty-panel">
              <h3 className="wv-empty-title">No Commits Analyzed</h3>
              <p className="wv-empty-body">
                This repository has 0 analyzed commits. Author rankings and activity timelines will
                appear once commits exist.
              </p>
            </div>
          ) : (
            <>
              <section className="wv-panel" aria-label="Contributor leaderboard">
                <div className="wv-panel-header">
                  <h3 className="wv-panel-title">
                    <Users size={15} aria-hidden="true" />
                    <span>Contributor Leaderboard</span>
                  </h3>
                  <span className="wv-panel-meta">
                    {analytics.contributors.length.toLocaleString()} contributor
                    {analytics.contributors.length === 1 ? '' : 's'}
                  </span>
                </div>

                <div className="wv-table-wrap">
                  <table className="wv-table" aria-label="Contributor leaderboard">
                    <thead>
                      <tr>
                        <th scope="col">Rank</th>
                        <th scope="col">Contributor</th>
                        <th scope="col" className="wv-num-col">
                          Commits
                        </th>
                        <th scope="col">Share</th>
                        <th scope="col" className="wv-num-col">
                          Changes
                        </th>
                        <th scope="col">First / Last Active</th>
                      </tr>
                    </thead>
                    <tbody>
                      {analytics.contributors.map((contributor, idx) => {
                        const clampedShare = Math.max(0, Math.min(100, contributor.sharePercent));
                        const roundedShare = Math.round(clampedShare * 10) / 10;

                        return (
                          <tr key={contributor.identityKey}>
                            <td className="wv-mono">#{idx + 1}</td>
                            <td>
                              <div className="wv-contributor-cell">
                                <span className="wv-contributor-name">
                                  {contributor.displayName}
                                </span>
                                <span className="wv-contributor-email">
                                  {contributor.email && contributor.email.trim().length > 0
                                    ? contributor.email
                                    : '(no email)'}
                                </span>
                              </div>
                            </td>
                            <td className="wv-num-col">
                              {contributor.commitCount.toLocaleString()}
                            </td>
                            <td>
                              <div className="wv-share-cell">
                                <div
                                  className="wv-progress-track"
                                  role="progressbar"
                                  aria-label={`${contributor.displayName} commit share`}
                                  aria-valuenow={roundedShare}
                                  aria-valuemin={0}
                                  aria-valuemax={100}
                                >
                                  <div
                                    className="wv-progress-fill"
                                    style={{ width: `${clampedShare}%` }}
                                  />
                                </div>
                                <span className="wv-share-label">
                                  {contributor.sharePercent.toFixed(1)}%
                                </span>
                              </div>
                            </td>
                            <td className="wv-num-col">
                              {analytics.lineStatsAvailable ? (
                                <span className="wv-stat-pair">
                                  <span className="wv-stat-add">
                                    +{contributor.additions.toLocaleString()}
                                  </span>
                                  <span className="wv-stat-del">
                                    -{contributor.deletions.toLocaleString()}
                                  </span>
                                </span>
                              ) : (
                                <span>—</span>
                              )}
                            </td>
                            <td>
                              <span className="wv-tabular">
                                <UtcDateCell seconds={contributor.firstCommitTimestamp} /> –{' '}
                                <UtcDateCell seconds={contributor.lastCommitTimestamp} />
                              </span>
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
              </section>

              <div className="wv-two-col">
                <ActivityTimelineSection
                  title="Monthly Activity"
                  buckets={analytics.activityByMonth}
                  maxItems={MAX_MONTHLY_CHART_BARS}
                  emptyText="No monthly activity recorded."
                  lineStatsAvailable={analytics.lineStatsAvailable}
                  unitLabel="months"
                />

                <ActivityTimelineSection
                  title="Daily Activity"
                  buckets={analytics.activityByDay}
                  maxItems={MAX_DAILY_ACTIVE_ITEMS}
                  emptyText="No daily activity recorded."
                  lineStatsAvailable={analytics.lineStatsAvailable}
                  unitLabel="active days"
                />
              </div>
            </>
          )}
        </>
      ) : null}
    </section>
  );
});
