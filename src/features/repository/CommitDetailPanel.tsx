import { memo, useCallback, useId, useRef, useState, type KeyboardEvent } from 'react';
import {
  AlertTriangle,
  ArrowUpRight,
  CircleDot,
  GitCompare,
  GitMerge,
  Maximize2,
  Minimize2,
} from 'lucide-react';
import { ErrorBanner } from '../../components/ErrorBanner';
import { DecorationBadge } from '../../components/StatusBadge';
import type {
  AppError,
  ChangedFileSummary,
  CommitDetail,
  CommitDiff,
  CommitSummary,
  ParentComparisonMode,
} from '../../types/repository';
import {
  BinaryBadge,
  DiffViewer,
  FileStatusBadge,
  formatChangedFilePath,
} from '../inspection/DiffViewer';
import '../inspection/inspection.css';

export interface CommitDetailPanelProps {
  commit: CommitSummary | null;
  visibleCommitOids: Set<string>;
  missingParentIds: Set<string>;
  historyTruncated: boolean;
  onSelectCommit: (oid: string) => void;
  commitDetail?: CommitDetail | null;
  commitDiff?: CommitDiff | null;
  isLoadingInspection?: boolean;
  inspectionError?: AppError | null;
  isExpanded?: boolean;
  onToggleExpand?: () => void;
}

type InspectorTab = 'all' | 'metadata' | 'files' | 'diff';

const INSPECTOR_TABS: ReadonlyArray<{ id: InspectorTab; label: string }> = [
  { id: 'all', label: 'All' },
  { id: 'metadata', label: 'Metadata' },
  { id: 'files', label: 'Files' },
  { id: 'diff', label: 'Diff' },
];

function formatIsoWithOffset(seconds: number, offsetMinutes: number): string {
  const shifted = new Date((seconds + offsetMinutes * 60) * 1000);
  if (Number.isNaN(shifted.getTime())) {
    return 'Invalid timestamp';
  }
  const yyyy = shifted.getUTCFullYear();
  const mm = String(shifted.getUTCMonth() + 1).padStart(2, '0');
  const dd = String(shifted.getUTCDate()).padStart(2, '0');
  const hh = String(shifted.getUTCHours()).padStart(2, '0');
  const min = String(shifted.getUTCMinutes()).padStart(2, '0');
  const sec = String(shifted.getUTCSeconds()).padStart(2, '0');

  const sign = offsetMinutes >= 0 ? '+' : '-';
  const abs = Math.abs(offsetMinutes);
  const offH = String(Math.floor(abs / 60)).padStart(2, '0');
  const offM = String(abs % 60).padStart(2, '0');
  return `${yyyy}-${mm}-${dd} ${hh}:${min}:${sec} (UTC${sign}${offH}:${offM})`;
}

function formatComparisonNotice(
  mode: ParentComparisonMode,
  comparedParentOid: string | null,
): string {
  const shortParent = comparedParentOid ? comparedParentOid.slice(0, 7) : null;
  if (mode === 'firstParent') {
    return shortParent
      ? `Comparing merge commit against first parent (${shortParent})`
      : 'Comparing merge commit against first parent';
  }
  if (mode === 'emptyTree') {
    return 'Root commit — diffing against empty tree';
  }
  return shortParent
    ? `Comparing against parent ${shortParent}`
    : 'Comparing against parent';
}

interface ChangedFilesSummaryView {
  changedFileCount: number;
  totalAdditions: number;
  totalDeletions: number;
  files: ChangedFileSummary[];
  statsTruncated: boolean;
  truncationReason: string | null;
}

export const CommitDetailPanel = memo(function CommitDetailPanel({
  commit,
  visibleCommitOids,
  missingParentIds,
  historyTruncated,
  onSelectCommit,
  commitDetail,
  commitDiff,
  isLoadingInspection = false,
  inspectionError = null,
  isExpanded = false,
  onToggleExpand,
}: CommitDetailPanelProps) {
  const baseTabId = useId();
  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const [activeTab, setActiveTab] = useState<InspectorTab>('all');
  const [selection, setSelection] = useState<{ commitOid: string; filePath: string | null }>({
    commitOid: '',
    filePath: null,
  });
  const [focusRequestKey, setFocusRequestKey] = useState(0);

  const displayCommit = commit ?? commitDetail ?? null;
  const displayCommitOid = displayCommit?.oid ?? '';

  const handleDiffSelectFile = useCallback(
    (path: string) => {
      if (displayCommitOid) {
        setSelection({ commitOid: displayCommitOid, filePath: path });
      }
    },
    [displayCommitOid],
  );

  if (!displayCommit) {
    return (
      <aside
        className={isExpanded ? 'inspector-pane is-expanded scroller' : 'inspector-pane scroller'}
        aria-label="Commit details"
      >
        <div className="empty-state" style={{ margin: 0 }}>
          <h2>No Commit Selected</h2>
          <p>
            Select a commit from the history list to inspect its hash, author metadata, decorations,
            and parents.
          </p>
        </div>
      </aside>
    );
  }

  const authorDisplay = displayCommit.authorName.trim() || 'Unknown';
  const committerDisplay = displayCommit.committerName.trim() || 'Unknown';
  const selectedFilePath =
    selection.commitOid === displayCommit.oid ? selection.filePath : null;

  const hasInspection =
    commitDetail !== undefined ||
    commitDiff !== undefined ||
    isLoadingInspection ||
    inspectionError !== null;

  const comparisonSource = commitDetail ?? commitDiff ?? null;

  const fileSummary: ChangedFilesSummaryView | null = commitDetail
    ? {
        changedFileCount: commitDetail.changedFileCount,
        totalAdditions: commitDetail.totalAdditions,
        totalDeletions: commitDetail.totalDeletions,
        files: commitDetail.files,
        statsTruncated: commitDetail.statsTruncated,
        truncationReason: commitDetail.truncationReason,
      }
    : commitDiff
      ? {
          changedFileCount: commitDiff.totalChangedFiles,
          totalAdditions: commitDiff.totalAdditions,
          totalDeletions: commitDiff.totalDeletions,
          files: commitDiff.files,
          statsTruncated: false,
          truncationReason: null,
        }
      : null;

  function handleTabKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const currentIndex = INSPECTOR_TABS.findIndex((tab) => tab.id === activeTab);
    let nextIndex: number | null = null;

    if (event.key === 'ArrowRight') {
      nextIndex = (currentIndex + 1) % INSPECTOR_TABS.length;
    } else if (event.key === 'ArrowLeft') {
      nextIndex = (currentIndex - 1 + INSPECTOR_TABS.length) % INSPECTOR_TABS.length;
    } else if (event.key === 'Home') {
      nextIndex = 0;
    } else if (event.key === 'End') {
      nextIndex = INSPECTOR_TABS.length - 1;
    }

    if (nextIndex === null) {
      return;
    }

    event.preventDefault();
    const nextTab = INSPECTOR_TABS[nextIndex];
    if (nextTab) {
      setActiveTab(nextTab.id);
      tabRefs.current[nextIndex]?.focus();
    }
  }

  function handleSelectChangedFile(path: string) {
    if (!displayCommit) {
      return;
    }
    setSelection({ commitOid: displayCommit.oid, filePath: path });
    setFocusRequestKey((prev) => prev + 1);
    if (activeTab === 'files') {
      setActiveTab('diff');
    }
  }

  const showMetadataSection = !hasInspection || activeTab === 'all' || activeTab === 'metadata';
  const showFilesSection = hasInspection && (activeTab === 'all' || activeTab === 'files');
  const showDiffSection = hasInspection && (activeTab === 'all' || activeTab === 'diff');

  return (
    <aside
      className={isExpanded ? 'inspector-pane is-expanded scroller' : 'inspector-pane scroller'}
      aria-label="Commit details"
      data-expanded={isExpanded ? 'true' : 'false'}
    >
      <div className="inspector-header">
        <div className="inspector-header-top">
          <div className="inspector-badges">
            <span className="badge badge-head">{displayCommit.shortOid}</span>
            {displayCommit.isMerge ? (
              <span className="badge badge-head">
                <GitMerge size={11} aria-hidden="true" />
                <span>Merge ({displayCommit.parentOids.length} parents)</span>
              </span>
            ) : null}
            {displayCommit.isRoot ? (
              <span className="badge badge-local">
                <CircleDot size={11} aria-hidden="true" />
                <span>Root Commit</span>
              </span>
            ) : null}
          </div>

          {onToggleExpand ? (
            <button
              type="button"
              className="btn inspector-expand-btn"
              aria-pressed={isExpanded}
              onClick={onToggleExpand}
            >
              {isExpanded ? (
                <>
                  <Minimize2 size={13} aria-hidden="true" />
                  <span>Collapse Inspector</span>
                </>
              ) : (
                <>
                  <Maximize2 size={13} aria-hidden="true" />
                  <span>Expand Inspector</span>
                </>
              )}
            </button>
          ) : null}
        </div>

        <h2 className="inspector-title">
          {displayCommit.summary.trim() || '(no commit message)'}
        </h2>
      </div>

      {comparisonSource ? (
        <div className="inspection-notice" role="note" aria-label="Parent comparison mode">
          <GitCompare size={14} className="inspection-banner-icon" aria-hidden="true" />
          <span>
            {formatComparisonNotice(
              comparisonSource.comparisonMode,
              comparisonSource.comparedParentOid,
            )}
          </span>
        </div>
      ) : null}

      {hasInspection ? (
        <div
          className="inspection-tablist"
          role="tablist"
          aria-label="Commit inspection sections"
          onKeyDown={handleTabKeyDown}
        >
          {INSPECTOR_TABS.map((tab, idx) => {
            const isSelected = activeTab === tab.id;
            const label =
              tab.id === 'files' && fileSummary
                ? `Files (${fileSummary.changedFileCount})`
                : tab.label;
            return (
              <button
                key={tab.id}
                ref={(el) => {
                  tabRefs.current[idx] = el;
                }}
                id={`${baseTabId}-${tab.id}`}
                type="button"
                role="tab"
                className="inspection-tab"
                aria-selected={isSelected}
                aria-controls={`${baseTabId}-panel`}
                tabIndex={isSelected ? 0 : -1}
                onClick={() => setActiveTab(tab.id)}
              >
                {label}
              </button>
            );
          })}
        </div>
      ) : null}

      <div
        id={hasInspection ? `${baseTabId}-panel` : undefined}
        className="inspection-tabpanel"
        role={hasInspection ? 'tabpanel' : undefined}
        aria-labelledby={hasInspection ? `${baseTabId}-${activeTab}` : undefined}
      >
        {showMetadataSection ? (
          <>
            <div className="inspector-section">
              <span className="inspector-label">Full Commit Hash</span>
              <span className="inspector-mono">{displayCommit.oid}</span>
            </div>

            {displayCommit.decorations.length > 0 ? (
              <div className="inspector-section">
                <span className="inspector-label">References</span>
                <div className="inspector-refs-list">
                  {displayCommit.decorations.map((dec) => (
                    <DecorationBadge key={dec.fullName} decoration={dec} />
                  ))}
                </div>
              </div>
            ) : null}

            <div className="inspector-section">
              <span className="inspector-label">Identity &amp; Timestamps</span>
              <div className="kv-grid">
                <span className="kv-key">Author</span>
                <span className="kv-val">
                  {authorDisplay}
                  {displayCommit.authorEmail ? ` <${displayCommit.authorEmail}>` : ''}
                </span>
                <span className="kv-key">Authored</span>
                <span className="kv-val">
                  {formatIsoWithOffset(
                    displayCommit.authorTimestamp,
                    displayCommit.authorOffsetMinutes,
                  )}
                </span>
                <span className="kv-key">Committer</span>
                <span className="kv-val">
                  {committerDisplay}
                  {displayCommit.committerEmail ? ` <${displayCommit.committerEmail}>` : ''}
                </span>
                <span className="kv-key">Committed</span>
                <span className="kv-val">
                  {formatIsoWithOffset(
                    displayCommit.committerTimestamp,
                    displayCommit.committerOffsetMinutes,
                  )}
                </span>
              </div>
            </div>

            <div className="inspector-section">
              <span className="inspector-label">Commit Message</span>
              <pre className="inspector-message">
                {displayCommit.message.trimEnd() || '(empty message)'}
              </pre>
            </div>

            <div className="inspector-section">
              <span className="inspector-label">
                Parent Commits ({displayCommit.parentOids.length})
              </span>
              {displayCommit.parentOids.length === 0 ? (
                <span className="inspector-empty-note">None (root commit)</span>
              ) : (
                <ul className="parent-list">
                  {displayCommit.parentOids.map((parentOid, idx) => {
                    const isVisible = visibleCommitOids.has(parentOid);
                    const isMissing = missingParentIds.has(parentOid);
                    return (
                      <li key={parentOid}>
                        <button
                          type="button"
                          className="parent-jump-btn"
                          disabled={!isVisible}
                          onClick={() => onSelectCommit(parentOid)}
                          title={parentOid}
                        >
                          <span>
                            #{idx + 1} {parentOid.slice(0, 12)}
                            {isMissing
                              ? historyTruncated
                                ? ' (outside history limit)'
                                : ' (not in local history)'
                              : ''}
                          </span>
                          {isVisible ? <ArrowUpRight size={13} aria-hidden="true" /> : null}
                        </button>
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>
          </>
        ) : null}

        {showFilesSection ? (
          <section className="inspector-section" aria-label="Changed files summary">
            <div className="changed-files-header">
              <span className="inspector-label">
                Changed Files{fileSummary ? ` (${fileSummary.changedFileCount})` : ''}
              </span>
              {fileSummary ? (
                <div className="changed-files-summary">
                  <span className="changed-files-count">
                    {fileSummary.changedFileCount}{' '}
                    {fileSummary.changedFileCount === 1 ? 'file' : 'files'}
                  </span>
                  <span className="stat-add">+{fileSummary.totalAdditions}</span>
                  <span className="stat-del">-{fileSummary.totalDeletions}</span>
                </div>
              ) : null}
            </div>

            {fileSummary?.statsTruncated ? (
              <div className="banner banner-warn" role="status">
                <div className="banner-content">
                  <AlertTriangle
                    size={14}
                    className="inspection-banner-icon"
                    aria-hidden="true"
                  />
                  <span>
                    {fileSummary.truncationReason ??
                      'Changed file statistics were truncated due to size limits.'}
                  </span>
                </div>
              </div>
            ) : null}

            {isLoadingInspection && !fileSummary ? (
              <span className="inspector-empty-note">Loading changed files...</span>
            ) : !fileSummary ? (
              !showDiffSection && inspectionError ? (
                <ErrorBanner error={inspectionError} />
              ) : (
                <span className="inspector-empty-note">Changed file summary unavailable.</span>
              )
            ) : fileSummary.files.length === 0 ? (
              <span className="inspector-empty-note">No changed files in this commit.</span>
            ) : (
              <ul className="changed-files-list" aria-label="Changed files">
                {fileSummary.files.map((file, idx) => {
                  const isSelected = selectedFilePath === file.path;
                  const displayPath = formatChangedFilePath(file);
                  return (
                    <li key={`${file.status}:${file.oldPath ?? ''}:${file.path}:${idx}`}>
                      <button
                        type="button"
                        className={isSelected ? 'changed-file-btn is-selected' : 'changed-file-btn'}
                        aria-pressed={isSelected}
                        onClick={() => handleSelectChangedFile(file.path)}
                      >
                        <span className="changed-file-main">
                          <FileStatusBadge status={file.status} />
                          <span className="changed-file-path" title={displayPath}>
                            {displayPath}
                          </span>
                          {file.isBinary ? <BinaryBadge /> : null}
                        </span>
                        <span
                          className="changed-file-counts"
                          aria-label={`${file.additions} additions, ${file.deletions} deletions`}
                        >
                          <span className="stat-add">+{file.additions}</span>
                          <span className="stat-del">-{file.deletions}</span>
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            )}
          </section>
        ) : null}

        {showDiffSection ? (
          <div className="inspector-section">
            <span className="inspector-label">Unified Diff</span>
            <DiffViewer
              diff={commitDiff ?? null}
              selectedFilePath={selectedFilePath}
              onSelectFile={handleDiffSelectFile}
              isLoading={isLoadingInspection}
              error={inspectionError}
              focusRequestKey={focusRequestKey}
            />
          </div>
        ) : null}
      </div>
    </aside>
  );
});
