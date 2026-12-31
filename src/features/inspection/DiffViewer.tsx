import { memo, useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { AlertTriangle, ChevronDown, ChevronRight, Loader2 } from 'lucide-react';
import { ErrorBanner } from '../../components/ErrorBanner';
import type { AppError, CommitDiff, FileChangeStatus, FileDiff } from '../../types/repository';
import './inspection.css';

export interface DiffViewerProps {
  diff: CommitDiff | null;
  selectedFilePath: string | null;
  onSelectFile?: (path: string) => void;
  isLoading?: boolean;
  error?: AppError | null;
  focusRequestKey?: number;
}

const FILE_STATUS_LABELS: Record<FileChangeStatus, string> = {
  added: 'Added',
  modified: 'Modified',
  deleted: 'Deleted',
  renamed: 'Renamed',
  copied: 'Copied',
  typechange: 'Typechange',
};

const EMPTY_COLLAPSED_PATHS: ReadonlySet<string> = new Set();

export function formatChangedFilePath(file: {
  path: string;
  oldPath: string | null;
  status: FileChangeStatus;
}): string {
  if ((file.status === 'renamed' || file.status === 'copied') && file.oldPath) {
    return `${file.oldPath} -> ${file.path}`;
  }
  return file.path;
}

export function FileStatusBadge({ status }: { status: FileChangeStatus }) {
  return (
    <span className={`file-status-badge status-${status}`}>{FILE_STATUS_LABELS[status]}</span>
  );
}

export function BinaryBadge() {
  return <span className="file-binary-badge">Binary</span>;
}

function getDiffKey(diff: CommitDiff | null): string {
  if (!diff) {
    return '';
  }
  return `${diff.oid}:${diff.comparisonMode}:${diff.files.length}`;
}

interface CollapsedState {
  diffKey: string;
  paths: Set<string>;
}

interface DiffFileCardProps {
  file: FileDiff;
  bodyId: string;
  isSelected: boolean;
  isExpanded: boolean;
  onToggle: (path: string) => void;
  registerCardRef: (path: string, el: HTMLElement | null) => void;
}

const DiffFileCard = memo(function DiffFileCard({
  file,
  bodyId,
  isSelected,
  isExpanded,
  onToggle,
  registerCardRef,
}: DiffFileCardProps) {
  const displayPath = formatChangedFilePath(file);
  const cardClasses = [
    'diff-file-card',
    isSelected ? 'is-selected' : '',
    !isExpanded ? 'is-collapsed' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <article
      ref={(el) => registerCardRef(file.path, el)}
      data-file-path={file.path}
      className={cardClasses}
    >
      <div className="diff-file-header">
        <button
          type="button"
          className="diff-file-toggle"
          aria-expanded={isExpanded}
          aria-controls={isExpanded ? bodyId : undefined}
          onClick={() => onToggle(file.path)}
        >
          <span className="diff-file-toggle-left">
            {isExpanded ? (
              <ChevronDown size={14} className="diff-file-chevron" aria-hidden="true" />
            ) : (
              <ChevronRight size={14} className="diff-file-chevron" aria-hidden="true" />
            )}
            <FileStatusBadge status={file.status} />
            <span className="diff-file-path">{displayPath}</span>
            {file.isBinary ? <BinaryBadge /> : null}
          </span>
          <span
            className="diff-file-stats"
            aria-label={`${file.additions} additions, ${file.deletions} deletions`}
          >
            <span className="stat-add">+{file.additions}</span>
            <span className="stat-del">-{file.deletions}</span>
          </span>
        </button>
      </div>

      {isExpanded ? (
        <div id={bodyId} className="diff-file-body">
          {file.truncated ? (
            <div className="banner banner-warn diff-file-truncated-banner" role="status">
              <div className="banner-content">
                <AlertTriangle size={14} className="inspection-banner-icon" aria-hidden="true" />
                <span>
                  {file.truncationReason ??
                    'File diff output was truncated due to size safeguards.'}
                </span>
              </div>
            </div>
          ) : null}

          {file.isBinary ? (
            <div className="diff-binary-state">Binary file — unified text diff omitted</div>
          ) : file.hunks.length === 0 ? (
            <div className="diff-empty-file-state">
              No textual diff hunks available for this file.
            </div>
          ) : (
            <div className="diff-table-scroll scroller">
              <table className="diff-table">
                <caption className="visually-hidden">Unified diff for {file.path}</caption>
                <thead className="visually-hidden">
                  <tr>
                    <th scope="col">Old line</th>
                    <th scope="col">New line</th>
                    <th scope="col">Change</th>
                    <th scope="col">Content</th>
                  </tr>
                </thead>
                {file.hunks.map((hunk, hunkIdx) => (
                  <tbody key={`${hunkIdx}-${hunk.oldStart}-${hunk.newStart}`}>
                    <tr className="diff-hunk-row">
                      <td className="diff-hunk-gutter" colSpan={2} aria-hidden="true">
                        ...
                      </td>
                      <th className="diff-hunk-header" scope="colgroup" colSpan={2}>
                        <code>{hunk.header.trimEnd()}</code>
                      </th>
                    </tr>
                    {hunk.lines.map((line, lineIdx) => {
                      const marker =
                        line.kind === 'added' ? '+' : line.kind === 'deleted' ? '-' : ' ';
                      const lineLabel =
                        line.kind === 'added'
                          ? 'Added'
                          : line.kind === 'deleted'
                            ? 'Deleted'
                            : 'Context';
                      return (
                        <tr
                          key={lineIdx}
                          className={`diff-line diff-line-${line.kind}`}
                          data-line-kind={line.kind}
                        >
                          <td className="diff-line-no">
                            {line.oldLineNo !== null ? line.oldLineNo : ''}
                          </td>
                          <td className="diff-line-no">
                            {line.newLineNo !== null ? line.newLineNo : ''}
                          </td>
                          <td className="diff-line-marker" aria-label={lineLabel}>
                            {marker}
                          </td>
                          <td className="diff-line-code">
                            <pre className="diff-code-pre">{line.content}</pre>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                ))}
              </table>
            </div>
          )}
        </div>
      ) : null}
    </article>
  );
});

export const DiffViewer = memo(function DiffViewer({
  diff,
  selectedFilePath,
  onSelectFile,
  isLoading = false,
  error = null,
  focusRequestKey = 0,
}: DiffViewerProps) {
  const baseId = useId();
  const currentDiffKey = getDiffKey(diff);
  const [collapsedState, setCollapsedState] = useState<CollapsedState>({
    diffKey: currentDiffKey,
    paths: new Set(),
  });
  const fileCardRefs = useRef<Map<string, HTMLElement>>(new Map());
  const suppressedAutoExpandPathRef = useRef<string | null>(null);
  const lastFocusRequestKeyRef = useRef<number>(focusRequestKey);

  const effectiveCollapsedPaths = useMemo(
    () => (collapsedState.diffKey === currentDiffKey ? collapsedState.paths : EMPTY_COLLAPSED_PATHS),
    [collapsedState, currentDiffKey],
  );

  const registerCardRef = useCallback((path: string, el: HTMLElement | null) => {
    if (el) {
      fileCardRefs.current.set(path, el);
    } else {
      fileCardRefs.current.delete(path);
    }
  }, []);

  useEffect(() => {
    if (!selectedFilePath) {
      lastFocusRequestKeyRef.current = focusRequestKey;
      return;
    }

    const focusChanged = lastFocusRequestKeyRef.current !== focusRequestKey;
    lastFocusRequestKeyRef.current = focusRequestKey;

    if (!focusChanged && suppressedAutoExpandPathRef.current === selectedFilePath) {
      suppressedAutoExpandPathRef.current = null;
      return;
    }
    suppressedAutoExpandPathRef.current = null;

    setCollapsedState((prev) => {
      if (prev.diffKey !== currentDiffKey || !prev.paths.has(selectedFilePath)) {
        return prev;
      }
      const nextPaths = new Set(prev.paths);
      nextPaths.delete(selectedFilePath);
      return {
        diffKey: currentDiffKey,
        paths: nextPaths,
      };
    });

    const cardEl = fileCardRefs.current.get(selectedFilePath);
    if (cardEl && typeof cardEl.scrollIntoView === 'function') {
      cardEl.scrollIntoView({ block: 'nearest' });
    }
  }, [selectedFilePath, focusRequestKey, currentDiffKey]);

  const handleToggleFile = useCallback(
    (path: string) => {
      setCollapsedState((prev) => {
        const activePaths = prev.diffKey === currentDiffKey ? prev.paths : EMPTY_COLLAPSED_PATHS;
        const nextPaths = new Set(activePaths);
        if (nextPaths.has(path)) {
          nextPaths.delete(path);
          suppressedAutoExpandPathRef.current = null;
        } else {
          nextPaths.add(path);
          suppressedAutoExpandPathRef.current = path;
        }
        return {
          diffKey: currentDiffKey,
          paths: nextPaths,
        };
      });
      onSelectFile?.(path);
    },
    [currentDiffKey, onSelectFile],
  );

  const handleExpandAll = useCallback(() => {
    suppressedAutoExpandPathRef.current = null;
    setCollapsedState({
      diffKey: currentDiffKey,
      paths: new Set(),
    });
  }, [currentDiffKey]);

  const handleCollapseAll = useCallback(() => {
    if (!diff) {
      return;
    }
    suppressedAutoExpandPathRef.current = selectedFilePath;
    setCollapsedState({
      diffKey: currentDiffKey,
      paths: new Set(diff.files.map((file) => file.path)),
    });
  }, [diff, selectedFilePath, currentDiffKey]);

  return (
    <section
      className="diff-viewer"
      aria-label="Unified diff"
      aria-busy={isLoading ? 'true' : undefined}
    >
      {isLoading ? (
        <div className="diff-state-box" role="status" aria-live="polite">
          <div className="diff-state-box-row">
            <Loader2 size={15} className="inspection-spinner" aria-hidden="true" />
            <span>Loading unified diff...</span>
          </div>
        </div>
      ) : error ? (
        <ErrorBanner error={error} />
      ) : !diff ? (
        <div className="diff-state-box">
          <span>Diff details are not available for this commit.</span>
        </div>
      ) : (
        <>
          {diff.truncated ? (
            <div className="banner banner-warn diff-truncation-banner" role="status">
              <div className="banner-content">
                <AlertTriangle size={15} className="inspection-banner-icon" aria-hidden="true" />
                <div>
                  <strong>Diff truncated:</strong>{' '}
                  <span>
                    {diff.truncationReason ??
                      `Showing ${diff.files.length} of ${diff.totalChangedFiles} changed files due to size limits.`}
                  </span>
                </div>
              </div>
            </div>
          ) : null}

          {diff.isEmpty || diff.files.length === 0 ? (
            <div className="diff-empty-state">
              <p className="diff-empty-title">No file changes in this commit</p>
              <p className="diff-empty-subtitle">
                This commit has an empty diff (no added, modified, or removed files).
              </p>
            </div>
          ) : (
            <>
              {diff.files.length > 1 ? (
                <div className="diff-toolbar">
                  <span className="diff-toolbar-meta">
                    Showing {diff.files.length} of {diff.totalChangedFiles} files
                  </span>
                  <div className="diff-toolbar-actions">
                    <button
                      type="button"
                      className="btn diff-toolbar-btn"
                      onClick={handleExpandAll}
                      disabled={effectiveCollapsedPaths.size === 0}
                    >
                      Expand all files
                    </button>
                    <button
                      type="button"
                      className="btn diff-toolbar-btn"
                      onClick={handleCollapseAll}
                      disabled={effectiveCollapsedPaths.size === diff.files.length}
                    >
                      Collapse all files
                    </button>
                  </div>
                </div>
              ) : null}

              <div className="diff-file-list">
                {diff.files.map((file, idx) => (
                  <DiffFileCard
                    key={`${file.status}:${file.oldPath ?? ''}:${file.path}:${idx}`}
                    file={file}
                    bodyId={`${baseId}-file-${idx}`}
                    isSelected={selectedFilePath === file.path}
                    isExpanded={!effectiveCollapsedPaths.has(file.path)}
                    onToggle={handleToggleFile}
                    registerCardRef={registerCardRef}
                  />
                ))}
              </div>
            </>
          )}
        </>
      )}
    </section>
  );
});
