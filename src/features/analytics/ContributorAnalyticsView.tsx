import { memo, useId, useMemo } from 'react';
import {
  Activity,
  AlertTriangle,
  BarChart3,
  Calendar,
  Clock,
  Database,
  Flame,
  RefreshCw,
  RotateCcw,
  Users,
} from 'lucide-react';
import { ErrorBanner } from '../../components/ErrorBanner';
import { OperationProgressReadout } from '../repository/WorkspaceHeader';
import type {
  ActiveOperationState,
  ActivityBucket,
  AppError,
  ContributorAnalytics,
  RepositoryCacheStatus,
  RepositoryHotspots,
  TemporalCadence,
} from '../../types/repository';
import './workspaceViews.css';

export interface ContributorAnalyticsViewProps {
  analytics: ContributorAnalytics | null;
  isLoading: boolean;
  error: AppError | null;
  isCancelled?: boolean;
  operationProgress?: ActiveOperationState | null;
  historyLimit: number;
  onRetry: () => void;
  onCancel?: () => void;
  cacheStatus?: RepositoryCacheStatus | null;
  onForceRefresh?: () => void;
}

const MAX_MONTHLY_CHART_BARS = 24;
const MAX_DAILY_ACTIVE_ITEMS = 30;
const UTC_WEEKDAY_LABELS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'] as const;
const UTC_HOURS = Array.from({ length: 24 }, (_, idx) => idx);
const HEATMAP_HOUR_TICKS = [0, 3, 6, 9, 12, 15, 18, 21] as const;
const HEATMAP_LEVELS = [0, 1, 2, 3, 4] as const;

type IntensityLevel = (typeof HEATMAP_LEVELS)[number];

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

function getIntensityLevel(count: number, maxCount: number): IntensityLevel {
  if (count <= 0 || maxCount <= 0) {
    return 0;
  }
  const ratio = count / maxCount;
  if (ratio <= 0.25) {
    return 1;
  }
  if (ratio <= 0.5) {
    return 2;
  }
  if (ratio <= 0.75) {
    return 3;
  }
  return 4;
}

function LineStatPair({
  additions,
  deletions,
}: {
  additions: number;
  deletions: number;
}) {
  return (
    <span className="wv-stat-pair">
      <span className="wv-stat-add">+{additions.toLocaleString()}</span>
      <span className="wv-stat-del">-{deletions.toLocaleString()}</span>
    </span>
  );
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
                        <LineStatPair
                          additions={bucket.additions}
                          deletions={bucket.deletions}
                        />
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

function TemporalCadenceSection({
  cadence,
  totalCommitsAnalyzed,
}: {
  cadence: TemporalCadence;
  totalCommitsAnalyzed: number;
}) {
  const { matrix, weekdayCounts, maxCellCount, maxWeekdayCount } = useMemo(() => {
    const normalizedMatrix = UTC_WEEKDAY_LABELS.map((_, dayIdx) =>
      UTC_HOURS.map((hourIdx) => {
        const raw = cadence.weekdayHourMatrix?.[dayIdx]?.[hourIdx];
        return typeof raw === 'number' && Number.isFinite(raw) && raw > 0 ? raw : 0;
      }),
    );

    const counts = UTC_WEEKDAY_LABELS.map((label, dayIdx) => {
      const fromEntry =
        cadence.byWeekday?.find((item) => item.weekday === dayIdx || item.label === label) ??
        cadence.byWeekday?.[dayIdx];
      if (fromEntry && Number.isFinite(fromEntry.commitCount) && fromEntry.commitCount >= 0) {
        return fromEntry.commitCount;
      }
      return normalizedMatrix[dayIdx]?.reduce((acc, cell) => acc + cell, 0) ?? 0;
    });

    let cellMax = 0;
    for (const row of normalizedMatrix) {
      for (const value of row) {
        if (value > cellMax) {
          cellMax = value;
        }
      }
    }

    const dayMax = Math.max(0, ...counts);

    return {
      matrix: normalizedMatrix,
      weekdayCounts: counts,
      maxCellCount: cellMax,
      maxWeekdayCount: dayMax,
    };
  }, [cadence]);

  const peakDayLabel = cadence.peakWeekday ?? '—';
  const peakHourLabel = formatPeakHourUtc(cadence.peakHourUtc);

  const labelColWidth = 38;
  const headerHeight = 18;
  const cellSize = 18;
  const cellGap = 3;
  const step = cellSize + cellGap;
  const svgWidth = labelColWidth + 24 * step - cellGap + 8;
  const svgHeight = headerHeight + 7 * step - cellGap + 8;

  const heatmapAriaLabel = `7-day by 24-hour UTC commit cadence heatmap across ${totalCommitsAnalyzed.toLocaleString()} commits. Peak day: ${peakDayLabel}. Peak hour: ${peakHourLabel}.`;

  return (
    <section className="wv-panel wv-cadence-panel" aria-label="Temporal Commit Cadence (UTC)">
      <div className="wv-panel-header">
        <h3 className="wv-panel-title">
          <Clock size={15} aria-hidden="true" />
          <span>Temporal Commit Cadence (UTC)</span>
        </h3>
        <div className="wv-cadence-peaks">
          <span className="wv-badge wv-badge-accent">
            <span>Peak Day:</span>
            <strong>{peakDayLabel}</strong>
          </span>
          <span className="wv-badge wv-badge-accent">
            <span>Peak Hour:</span>
            <strong>{peakHourLabel}</strong>
          </span>
        </div>
      </div>

      <div className="wv-cadence-layout">
        <div className="wv-heatmap-card">
          <div className="wv-heatmap-scroll">
            <svg
              className="wv-heatmap-svg"
              viewBox={`0 0 ${svgWidth} ${svgHeight}`}
              role="img"
              aria-label={heatmapAriaLabel}
            >
              {HEATMAP_HOUR_TICKS.map((hour) => {
                const x = labelColWidth + hour * step + cellSize / 2;
                return (
                  <text
                    key={hour}
                    x={x}
                    y={12}
                    textAnchor="middle"
                    className="wv-heatmap-axis-label"
                    aria-hidden="true"
                  >
                    {String(hour).padStart(2, '0')}
                  </text>
                );
              })}

              {UTC_WEEKDAY_LABELS.map((dayLabel, dayIdx) => {
                const y = headerHeight + dayIdx * step;
                const row = matrix[dayIdx] ?? [];
                return (
                  <g key={dayLabel}>
                    <text
                      x={labelColWidth - 6}
                      y={y + cellSize / 2 + 3.5}
                      textAnchor="end"
                      className="wv-heatmap-axis-label"
                      aria-hidden="true"
                    >
                      {dayLabel}
                    </text>
                    {UTC_HOURS.map((hour) => {
                      const count = row[hour] ?? 0;
                      const level = getIntensityLevel(count, maxCellCount);
                      const x = labelColWidth + hour * step;
                      const hourStr = String(hour).padStart(2, '0');
                      const tooltip = `${dayLabel} ${hourStr}:00 UTC: ${count.toLocaleString()} commit${count === 1 ? '' : 's'}`;

                      return (
                        <rect
                          key={`${dayLabel}-${hour}`}
                          x={x}
                          y={y}
                          width={cellSize}
                          height={cellSize}
                          rx={3}
                          className={`wv-heatmap-cell wv-heatmap-cell-${level}`}
                          data-level={level}
                        >
                          <title>{tooltip}</title>
                        </rect>
                      );
                    })}
                  </g>
                );
              })}
            </svg>
          </div>

          <div className="wv-heatmap-legend">
            <span className="wv-panel-meta">UTC Hours (00:00–23:59)</span>
            <span className="wv-heatmap-scale" aria-hidden="true">
              <span className="wv-panel-meta">Less</span>
              {HEATMAP_LEVELS.map((level) => (
                <span
                  key={level}
                  className={`wv-heatmap-swatch wv-heatmap-swatch-${level}`}
                />
              ))}
              <span className="wv-panel-meta">More</span>
            </span>
          </div>
        </div>

        <div className="wv-cadence-strip-card">
          <h4 className="wv-cadence-strip-title">Weekday Distribution (UTC)</h4>
          <ul className="wv-cadence-strip" aria-label="Weekday commit distribution">
            {UTC_WEEKDAY_LABELS.map((dayLabel, dayIdx) => {
              const count = weekdayCounts[dayIdx] ?? 0;
              const isPeak = cadence.peakWeekday === dayLabel && count > 0;
              const level = getIntensityLevel(count, maxWeekdayCount);
              const barPct =
                count > 0 && maxWeekdayCount > 0
                  ? Math.max(4, Math.round((count / maxWeekdayCount) * 100))
                  : 0;

              return (
                <li
                  key={dayLabel}
                  className={isPeak ? 'wv-cadence-row wv-cadence-row-peak' : 'wv-cadence-row'}
                  title={`${dayLabel}: ${count.toLocaleString()} commit${count === 1 ? '' : 's'}`}
                >
                  <span className="wv-cadence-day">{dayLabel}</span>
                  <div className="wv-cadence-bar-track" aria-hidden="true">
                    <div
                      className={`wv-cadence-bar-fill wv-cadence-level-${level}`}
                      style={{ width: `${barPct}%` }}
                    />
                  </div>
                  <span className="wv-cadence-count">{count.toLocaleString()}</span>
                </li>
              );
            })}
          </ul>
        </div>
      </div>
    </section>
  );
}

function RepositoryHotspotsSection({
  hotspots,
  totalCommitsAnalyzed,
}: {
  hotspots: RepositoryHotspots;
  totalCommitsAnalyzed: number;
}) {
  return (
    <section
      className="wv-hotspot-section"
      aria-label="Bounded File and Extension Hotspots"
    >
      <div className="wv-panel wv-hotspot-header-panel">
        <div className="wv-panel-header">
          <h3 className="wv-panel-title">
            <Flame size={15} aria-hidden="true" />
            <span>Bounded File &amp; Extension Hotspots</span>
          </h3>
          <div className="wv-actions">
            {hotspots.truncated ? (
              <span className="wv-badge wv-badge-warn">
                <AlertTriangle size={12} aria-hidden="true" />
                <span>Bounded Window</span>
              </span>
            ) : null}
            <span className="wv-panel-meta">
              {hotspots.commitsAnalyzed.toLocaleString()}{' '}
              {hotspots.commitsAnalyzed === 1 ? 'commit' : 'commits'} inspected
            </span>
          </div>
        </div>

        {hotspots.truncated ? (
          <div className="wv-banner-warn" role="status">
            <div className="wv-banner-content">
              <AlertTriangle size={15} aria-hidden="true" className="wv-banner-icon" />
              <span>
                Hotspots reflect {hotspots.commitsAnalyzed.toLocaleString()} of{' '}
                {totalCommitsAnalyzed.toLocaleString()} commits (bounded inspection window).
              </span>
            </div>
          </div>
        ) : null}

        {!hotspots.available ? (
          <div className="wv-empty-panel wv-hotspot-empty">
            <p className="wv-empty-body">
              File and extension hotspots are unavailable because line/diff inspection is disabled
              or commits reached a shallow clone boundary.
            </p>
          </div>
        ) : null}
      </div>

      {hotspots.available ? (
        <div className="wv-two-col">
          <section className="wv-panel" aria-label="Top Modified Files">
            <div className="wv-panel-header">
              <h4 className="wv-panel-title">Top Modified Files</h4>
              <span className="wv-panel-meta">
                {hotspots.files.length.toLocaleString()} file
                {hotspots.files.length === 1 ? '' : 's'}
              </span>
            </div>

            {hotspots.files.length === 0 ? (
              <p className="wv-panel-meta wv-panel-empty">
                No file modifications recorded in the inspected window.
              </p>
            ) : (
              <div className="wv-table-wrap">
                <table className="wv-table" aria-label="Top Modified Files">
                  <thead>
                    <tr>
                      <th scope="col">Path</th>
                      <th scope="col" className="wv-num-col">
                        Touches
                      </th>
                      <th scope="col" className="wv-num-col">
                        Changes
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {hotspots.files.map((file) => (
                      <tr key={file.path}>
                        <td>
                          <span className="wv-file-path" title={file.path}>
                            {file.path}
                          </span>
                        </td>
                        <td className="wv-num-col">{file.touchCount.toLocaleString()}</td>
                        <td className="wv-num-col">
                          <LineStatPair additions={file.additions} deletions={file.deletions} />
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </section>

          <section className="wv-panel" aria-label="Top File Extensions">
            <div className="wv-panel-header">
              <h4 className="wv-panel-title">Top File Extensions</h4>
              <span className="wv-panel-meta">
                {hotspots.extensions.length.toLocaleString()} extension
                {hotspots.extensions.length === 1 ? '' : 's'}
              </span>
            </div>

            {hotspots.extensions.length === 0 ? (
              <p className="wv-panel-meta wv-panel-empty">
                No file extensions recorded in the inspected window.
              </p>
            ) : (
              <div className="wv-table-wrap">
                <table className="wv-table" aria-label="Top File Extensions">
                  <thead>
                    <tr>
                      <th scope="col">Extension</th>
                      <th scope="col" className="wv-num-col">
                        Files
                      </th>
                      <th scope="col" className="wv-num-col">
                        Touches
                      </th>
                      <th scope="col" className="wv-num-col">
                        Changes
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {hotspots.extensions.map((ext) => (
                      <tr key={ext.extension}>
                        <td>
                          <span className="wv-badge wv-hotspot-ext">
                            {formatExtensionLabel(ext.extension)}
                          </span>
                        </td>
                        <td className="wv-num-col">{ext.distinctFileCount.toLocaleString()}</td>
                        <td className="wv-num-col">{ext.touchCount.toLocaleString()}</td>
                        <td className="wv-num-col">
                          <LineStatPair additions={ext.additions} deletions={ext.deletions} />
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </section>
        </div>
      ) : null}
    </section>
  );
}

export const ContributorAnalyticsView = memo(function ContributorAnalyticsView({
  analytics,
  isLoading,
  error,
  isCancelled = false,
  operationProgress,
  historyLimit,
  onRetry,
  onCancel,
  cacheStatus,
  onForceRefresh,
}: ContributorAnalyticsViewProps) {
  const isPartial = Boolean(analytics && (analytics.isPartial || analytics.historyTruncated));
  const showCacheBadge =
    (analytics !== null && typeof analytics.cacheHit === 'boolean') || Boolean(cacheStatus);
  const isCacheHit =
    analytics?.cacheHit === true ||
    (analytics?.cacheHit == null && cacheStatus?.lastAnalyticsSource === 'sqliteCache');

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
            {showCacheBadge ? (
              <span
                className={
                  isCacheHit
                    ? 'wv-badge wv-cache-badge wv-cache-badge-hit'
                    : 'wv-badge wv-cache-badge wv-cache-badge-live'
                }
                title={
                  isCacheHit
                    ? 'Served from persistent local SQLite cache'
                    : cacheStatus && !cacheStatus.cacheAvailable
                      ? 'SQLite cache unavailable; computed live from Git history'
                      : 'Computed live from Git history'
                }
              >
                <Database size={12} aria-hidden="true" />
                <span>{isCacheHit ? 'SQLite Cache' : 'Live'}</span>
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
          {onForceRefresh ? (
            <button
              type="button"
              className="wv-btn wv-cache-btn"
              onClick={onForceRefresh}
              disabled={isLoading}
            >
              <RotateCcw size={13} aria-hidden="true" />
              <span>Force Refresh (Bypass Cache)</span>
            </button>
          ) : null}
          {isLoading && onCancel ? (
            <button
              type="button"
              className="wv-btn wv-btn-cancel"
              onClick={onCancel}
              title="Cancel contributor analytics"
            >
              Cancel
            </button>
          ) : null}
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
        <div className="wv-status-panel wv-status-progress" role="status">
          <span>Analyzing contributor commits and activity timelines...</span>
          {operationProgress ? <OperationProgressReadout progress={operationProgress} /> : null}
        </div>
      ) : null}

      {isLoading && analytics ? (
        <div className="wv-status-panel wv-status-progress" aria-live="polite">
          <span>Refreshing contributor analytics...</span>
          {operationProgress ? <OperationProgressReadout progress={operationProgress} /> : null}
        </div>
      ) : null}

      {!isLoading && !error && isCancelled && !analytics ? (
        <div className="wv-empty-panel wv-cancelled-panel" role="status">
          <h3 className="wv-empty-title">Analytics Computation Cancelled</h3>
          <p className="wv-empty-body">
            Contributor analytics computation was cancelled before finishing.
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

      {!isLoading && !error && !analytics && !isCancelled ? (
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
                  <span className="wv-kpi-value-sm">
                    <LineStatPair
                      additions={analytics.totalAdditions}
                      deletions={analytics.totalDeletions}
                    />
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
                                <LineStatPair
                                  additions={contributor.additions}
                                  deletions={contributor.deletions}
                                />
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

              {analytics.cadence ? (
                <TemporalCadenceSection
                  cadence={analytics.cadence}
                  totalCommitsAnalyzed={analytics.totalCommitsAnalyzed}
                />
              ) : null}
            </>
          )}

          {analytics.hotspots ? (
            <RepositoryHotspotsSection
              hotspots={analytics.hotspots}
              totalCommitsAnalyzed={analytics.totalCommitsAnalyzed}
            />
          ) : null}
        </>
      ) : null}
    </section>
  );
});
