import { memo, useId } from 'react';
import {
  AlertTriangle,
  ArrowLeftRight,
  CheckCircle2,
  FileDiff,
  GitCommitHorizontal,
  GitCompare,
  GitMerge,
} from 'lucide-react';
import { ErrorBanner } from '../../components/ErrorBanner';
import type {
  AppError,
  CommitSummary,
  FileChangeStatus,
  ReferenceComparison,
  ReferencesSnapshot,
} from '../../types/repository';
import '../analytics/workspaceViews.css';

export interface BranchComparisonViewProps {
  sessionId: string;
  references: ReferencesSnapshot;
  comparison: ReferenceComparison | null;
  baseRef: string;
  targetRef: string;
  isComparing: boolean;
  error: AppError | null;
  onChangeBaseRef: (refName: string) => void;
  onChangeTargetRef: (refName: string) => void;
  onCompare: (baseRef: string, targetRef: string) => void;
  onSwapRefs: () => void;
  onSelectCommit?: (oid: string) => void;
}

const FILE_STATUS_META: Record<FileChangeStatus, { label: string; className: string }> = {
  added: { label: 'Added', className: 'wv-badge wv-badge-local' },
  modified: { label: 'Modified', className: 'wv-badge wv-badge-remote' },
  deleted: { label: 'Deleted', className: 'wv-badge wv-badge-deleted' },
  renamed: { label: 'Renamed', className: 'wv-badge wv-badge-accent' },
  copied: { label: 'Copied', className: 'wv-badge wv-badge-accent' },
  typechange: { label: 'Typechange', className: 'wv-badge wv-badge-tag' },
};

function formatCommitTimestamp(seconds: number, offsetMinutes: number): string {
  const shifted = new Date((seconds + offsetMinutes * 60) * 1000);
  if (Number.isNaN(shifted.getTime())) {
    return 'Invalid date';
  }
  const yyyy = shifted.getUTCFullYear();
  const mm = String(shifted.getUTCMonth() + 1).padStart(2, '0');
  const dd = String(shifted.getUTCDate()).padStart(2, '0');
  const hh = String(shifted.getUTCHours()).padStart(2, '0');
  const min = String(shifted.getUTCMinutes()).padStart(2, '0');
  return `${yyyy}-${mm}-${dd} ${hh}:${min}`;
}

function ReferenceOptions({
  references,
  currentValue,
}: {
  references: ReferencesSnapshot;
  currentValue: string;
}) {
  const hasKnownRef =
    references.localBranches.some((r) => r.fullName === currentValue) ||
    references.remoteBranches.some((r) => r.fullName === currentValue) ||
    references.tags.some((r) => r.fullName === currentValue);
  const totalRefs =
    references.localBranches.length +
    references.remoteBranches.length +
    references.tags.length;

  return (
    <>
      {totalRefs === 0 ? (
        <option value="">No references available</option>
      ) : (
        <option value="">Select a reference...</option>
      )}
      {currentValue.trim().length > 0 && !hasKnownRef ? (
        <option value={currentValue}>{currentValue}</option>
      ) : null}
      {references.localBranches.length > 0 ? (
        <optgroup label="Local Branches">
          {references.localBranches.map((ref) => (
            <option key={ref.fullName} value={ref.fullName}>
              {ref.isHead ? `${ref.name} (HEAD)` : ref.name}
            </option>
          ))}
        </optgroup>
      ) : null}
      {references.remoteBranches.length > 0 ? (
        <optgroup label="Remote Branches">
          {references.remoteBranches.map((ref) => (
            <option key={ref.fullName} value={ref.fullName}>
              {ref.name}
            </option>
          ))}
        </optgroup>
      ) : null}
      {references.tags.length > 0 ? (
        <optgroup label="Tags">
          {references.tags.map((ref) => (
            <option key={ref.fullName} value={ref.fullName}>
              {ref.name}
            </option>
          ))}
        </optgroup>
      ) : null}
    </>
  );
}

function DivergingCommitsCard({
  title,
  count,
  commits,
  truncated,
  emptyText,
  onSelectCommit,
}: {
  title: string;
  count: number;
  commits: CommitSummary[];
  truncated: boolean;
  emptyText: string;
  onSelectCommit?: (oid: string) => void;
}) {
  return (
    <section className="wv-panel" aria-label={title}>
      <div className="wv-panel-header">
        <h3 className="wv-panel-title">
          <GitCommitHorizontal size={15} aria-hidden="true" />
          <span>
            {title} ({count.toLocaleString()})
          </span>
        </h3>
        {truncated ? (
          <span className="wv-badge wv-badge-warn">
            Showing {commits.length.toLocaleString()} of {count.toLocaleString()}
          </span>
        ) : null}
      </div>

      {truncated ? (
        <div className="wv-banner-warn">
          <div className="wv-banner-content">
            <AlertTriangle size={15} aria-hidden="true" className="wv-banner-icon" />
            <span>
              Commit list truncated: displaying {commits.length.toLocaleString()} of{' '}
              {count.toLocaleString()} commits.
            </span>
          </div>
        </div>
      ) : null}

      {commits.length === 0 ? (
        <p className="wv-panel-meta wv-panel-empty">
          {emptyText}
        </p>
      ) : (
        <ul className="wv-commit-list">
          {commits.map((commit) => {
            const content = (
              <>
                <span className="wv-commit-left">
                  <span className="wv-commit-oid">{commit.shortOid}</span>
                  <span className="wv-commit-summary">
                    {commit.summary.trim() || '(no commit message)'}
                  </span>
                </span>
                <span className="wv-commit-right">
                  <span>{commit.authorName.trim() || 'Unknown'}</span>
                  <span>
                    {formatCommitTimestamp(commit.authorTimestamp, commit.authorOffsetMinutes)}
                  </span>
                </span>
              </>
            );

            return (
              <li key={commit.oid}>
                {onSelectCommit ? (
                  <button
                    type="button"
                    className="wv-commit-btn"
                    onClick={() => onSelectCommit(commit.oid)}
                    title={`Select commit ${commit.oid}`}
                  >
                    {content}
                  </button>
                ) : (
                  <div className="wv-commit-row">{content}</div>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}

export const BranchComparisonView = memo(function BranchComparisonView({
  sessionId,
  references,
  comparison,
  baseRef,
  targetRef,
  isComparing,
  error,
  onChangeBaseRef,
  onChangeTargetRef,
  onCompare,
  onSwapRefs,
  onSelectCommit,
}: BranchComparisonViewProps) {
  const baseSelectId = useId();
  const targetSelectId = useId();

  const totalRefs =
    references.localBranches.length +
    references.remoteBranches.length +
    references.tags.length;
  const isUnbornEmpty = totalRefs === 0;
  const canCompare = !isComparing && baseRef.trim().length > 0 && targetRef.trim().length > 0;
  const canSwap = !isComparing && (baseRef.trim().length > 0 || targetRef.trim().length > 0);

  return (
    <section
      className="wv-root"
      aria-label="Branch comparison"
      data-session-id={sessionId}
    >
      <header className="wv-header">
        <div className="wv-header-identity">
          <div className="wv-title-row">
            <h2 className="wv-title">Branch &amp; Reference Comparison</h2>
            {comparison ? (
              <span className="wv-badge wv-badge-accent">
                <GitCompare size={12} aria-hidden="true" />
                <span>
                  {comparison.baseRef} … {comparison.targetRef}
                </span>
              </span>
            ) : null}
          </div>
          <p className="wv-subtitle">
            Inspect ahead/behind commit divergence, merge base, and file changes between any two
            references.
          </p>
        </div>
      </header>

      <div className="wv-compare-toolbar" role="region" aria-label="Comparison reference controls">
        <div className="wv-field">
          <label htmlFor={baseSelectId} className="wv-field-label">
            Base Reference
          </label>
          <select
            id={baseSelectId}
            className="wv-select"
            value={baseRef}
            onChange={(e) => onChangeBaseRef(e.target.value)}
            disabled={isComparing || (isUnbornEmpty && baseRef.trim().length === 0)}
          >
            <ReferenceOptions references={references} currentValue={baseRef} />
          </select>
        </div>

        <div className="wv-field">
          <label htmlFor={targetSelectId} className="wv-field-label">
            Target Reference
          </label>
          <select
            id={targetSelectId}
            className="wv-select"
            value={targetRef}
            onChange={(e) => onChangeTargetRef(e.target.value)}
            disabled={isComparing || (isUnbornEmpty && targetRef.trim().length === 0)}
          >
            <ReferenceOptions references={references} currentValue={targetRef} />
          </select>
        </div>

        <div className="wv-compare-buttons">
          <button
            type="button"
            className="wv-btn"
            onClick={onSwapRefs}
            disabled={!canSwap}
          >
            <ArrowLeftRight size={14} aria-hidden="true" />
            <span>Swap References</span>
          </button>
          <button
            type="button"
            className="wv-btn wv-btn-primary"
            onClick={() => onCompare(baseRef, targetRef)}
            disabled={!canCompare}
          >
            <GitCompare size={14} aria-hidden="true" />
            <span>{isComparing ? 'Comparing...' : 'Compare'}</span>
          </button>
        </div>
      </div>

      {error ? <ErrorBanner error={error} /> : null}

      {isUnbornEmpty ? (
        <div className="wv-empty-panel">
          <h3 className="wv-empty-title">No Comparable References</h3>
          <p className="wv-empty-body">
            {references.head.kind === 'unborn'
              ? `This repository is currently unborn (${references.head.branchName ?? 'HEAD'}) and has no branches or tags with commits to compare.`
              : 'This repository does not have any local branches, remote branches, or tags available to compare.'}
          </p>
        </div>
      ) : null}

      {isComparing ? (
        <div className="wv-status-panel" role="status">
          <span>
            Comparing {baseRef} against {targetRef}...
          </span>
        </div>
      ) : null}

      {!isComparing && comparison ? (
        <>
          {comparison.isIdentical ? (
            <div className="wv-banner-success" role="status">
              <CheckCircle2 size={16} aria-hidden="true" className="wv-banner-icon" />
              <span>
                References are identical: <strong>{comparison.baseRef}</strong> and{' '}
                <strong>{comparison.targetRef}</strong> resolve to matching state (
                <span className="wv-mono">{comparison.baseOid.slice(0, 7)}</span>).
              </span>
            </div>
          ) : null}

          <div className="wv-kpi-grid" aria-label="Comparison summary">
            <div className="wv-kpi-card">
              <span className="wv-kpi-label">Commits Ahead</span>
              <span className="wv-kpi-value">{comparison.aheadCount.toLocaleString()}</span>
              <span className="wv-kpi-meta">
                In {comparison.targetRef} not in {comparison.baseRef}
              </span>
            </div>

            <div className="wv-kpi-card">
              <span className="wv-kpi-label">Commits Behind</span>
              <span className="wv-kpi-value">{comparison.behindCount.toLocaleString()}</span>
              <span className="wv-kpi-meta">
                In {comparison.baseRef} not in {comparison.targetRef}
              </span>
            </div>

            <div className="wv-kpi-card">
              <span className="wv-kpi-label">Merge Base</span>
              {comparison.mergeBaseOid !== null ? (
                <>
                  <span className="wv-kpi-value-sm wv-mono">{comparison.mergeBaseOid}</span>
                  <div className="wv-kpi-meta">
                    {onSelectCommit ? (
                      <button
                        type="button"
                        className="wv-btn wv-btn-compact"
                        onClick={() => onSelectCommit(comparison.mergeBaseOid!)}
                      >
                        <GitMerge size={12} aria-hidden="true" />
                        <span>Inspect Merge Base</span>
                      </button>
                    ) : (
                      <span>Common ancestor commit</span>
                    )}
                  </div>
                </>
              ) : (
                <>
                  <span className="wv-kpi-value-sm">
                    No common ancestor (unrelated histories)
                  </span>
                  <span className="wv-kpi-meta">Independent commit graphs</span>
                </>
              )}
            </div>

            <div className="wv-kpi-card">
              <span className="wv-kpi-label">Changed Files</span>
              <span className="wv-kpi-value">{comparison.changedFileCount.toLocaleString()}</span>
              <span className="wv-stat-pair">
                <span className="wv-stat-add">+{comparison.totalAdditions.toLocaleString()}</span>
                <span className="wv-stat-del">-{comparison.totalDeletions.toLocaleString()}</span>
              </span>
            </div>
          </div>

          <div className="wv-two-col">
            <DivergingCommitsCard
              title="Ahead Commits"
              count={comparison.aheadCount}
              commits={comparison.aheadCommits}
              truncated={comparison.aheadTruncated}
              emptyText="No commits ahead of base reference."
              onSelectCommit={onSelectCommit}
            />

            <DivergingCommitsCard
              title="Behind Commits"
              count={comparison.behindCount}
              commits={comparison.behindCommits}
              truncated={comparison.behindTruncated}
              emptyText="No commits behind base reference."
              onSelectCommit={onSelectCommit}
            />
          </div>

          <section className="wv-panel" aria-label="Changed files summary">
            <div className="wv-panel-header">
              <h3 className="wv-panel-title">
                <FileDiff size={15} aria-hidden="true" />
                <span>
                  Changed Files ({comparison.changedFileCount.toLocaleString()})
                </span>
              </h3>
              <span className="wv-stat-pair">
                <span className="wv-stat-add">+{comparison.totalAdditions.toLocaleString()}</span>
                <span className="wv-stat-del">-{comparison.totalDeletions.toLocaleString()}</span>
              </span>
            </div>

            {comparison.filesTruncated ? (
              <div className="wv-banner-warn" role="status">
                <div className="wv-banner-content">
                  <AlertTriangle size={15} aria-hidden="true" className="wv-banner-icon" />
                  <span>
                    {comparison.truncationReason ??
                      'Changed files list was truncated due to diff size limits.'}{' '}
                    (Showing {comparison.files.length.toLocaleString()} of{' '}
                    {comparison.changedFileCount.toLocaleString()} files.)
                  </span>
                </div>
              </div>
            ) : null}

            {comparison.files.length === 0 ? (
              <p className="wv-panel-meta wv-panel-empty">
                No file differences between base and target references.
              </p>
            ) : (
              <div className="wv-table-wrap">
                <table className="wv-table" aria-label="Changed files">
                  <thead>
                    <tr>
                      <th scope="col">Status</th>
                      <th scope="col">Path</th>
                      <th scope="col" className="wv-num-col">
                        Changes
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {comparison.files.map((file) => {
                      const statusMeta = FILE_STATUS_META[file.status];
                      const pathDisplay =
                        file.oldPath && file.oldPath !== file.path
                          ? `${file.oldPath} → ${file.path}`
                          : file.path;

                      return (
                        <tr key={`${file.status}:${file.oldPath ?? ''}:${file.path}`}>
                          <td>
                            <span className={statusMeta.className}>{statusMeta.label}</span>
                          </td>
                          <td>
                            <span className="wv-file-path">{pathDisplay}</span>
                          </td>
                          <td className="wv-num-col">
                            {file.isBinary ? (
                              <span className="wv-badge">Binary</span>
                            ) : (
                              <span className="wv-stat-pair">
                                <span className="wv-stat-add">
                                  +{file.additions.toLocaleString()}
                                </span>
                                <span className="wv-stat-del">
                                  -{file.deletions.toLocaleString()}
                                </span>
                              </span>
                            )}
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}
          </section>
        </>
      ) : null}

      {!isComparing && !comparison && !isUnbornEmpty && !error ? (
        <div className="wv-empty-panel">
          <h3 className="wv-empty-title">Ready to Compare</h3>
          <p className="wv-empty-body">
            Choose a Base Reference and Target Reference above, then select Compare to inspect
            diverging commits and file changes.
          </p>
        </div>
      ) : null}
    </section>
  );
});
