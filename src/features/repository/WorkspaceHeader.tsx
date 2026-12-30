import { useId } from 'react';
import { RefreshCw, AlertTriangle } from 'lucide-react';
import { HeadBadge } from '../../components/StatusBadge';
import type { RepositorySummary } from '../../types/repository';

interface WorkspaceHeaderProps {
  summary: RepositorySummary;
  visibleCommitCount: number;
  historyTruncated: boolean;
  isFiltered: boolean;
  selectedReference: string | null;
  historyLimit: number;
  isRefreshing: boolean;
  onChangeHistoryLimit: (limit: number) => void;
  onRefresh: () => void;
}

const LIMIT_OPTIONS = [200, 500, 2000, 5000];

export function WorkspaceHeader({
  summary,
  visibleCommitCount,
  historyTruncated,
  isFiltered,
  selectedReference,
  historyLimit,
  isRefreshing,
  onChangeHistoryLimit,
  onRefresh,
}: WorkspaceHeaderProps) {
  const limitSelectId = useId();

  return (
    <header className="workspace-header">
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
          aria-label="Refresh repository"
        >
          <RefreshCw size={14} aria-hidden="true" />
          <span>{isRefreshing ? 'Refreshing...' : 'Refresh'}</span>
        </button>
      </div>
    </header>
  );
}
