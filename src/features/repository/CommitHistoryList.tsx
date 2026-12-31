import { memo, useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { CircleDot, GitMerge } from 'lucide-react';
import { DecorationBadge } from '../../components/StatusBadge';
import type { CommitHistory, CommitSummary } from '../../types/repository';

interface CommitHistoryListProps {
  history: CommitHistory;
  filteredCommits: CommitSummary[];
  selectedCommitOid: string | null;
  onSelectCommit: (oid: string) => void;
}

const VIRTUALIZE_THRESHOLD = 150;
const ROW_STRIDE_PX = 50;
const OVERSCAN_ROWS = 8;
const FALLBACK_VIEWPORT_HEIGHT = 480;

const COMMIT_TIMESTAMP_FORMATTER = new Intl.DateTimeFormat(undefined, {
  year: 'numeric',
  month: 'short',
  day: '2-digit',
  hour: '2-digit',
  minute: '2-digit',
});

function formatTimestamp(seconds: number): string {
  const date = new Date(seconds * 1000);
  if (Number.isNaN(date.getTime())) {
    return 'Unknown date';
  }
  return COMMIT_TIMESTAMP_FORMATTER.format(date);
}

interface CommitHistoryRowProps {
  commit: CommitSummary;
  isSelected: boolean;
  applyContentVisibility: boolean;
  onSelectCommit: (oid: string) => void;
  registerButtonRef: (oid: string, el: HTMLButtonElement | null) => void;
}

const CommitHistoryRow = memo(function CommitHistoryRow({
  commit,
  isSelected,
  applyContentVisibility,
  onSelectCommit,
  registerButtonRef,
}: CommitHistoryRowProps) {
  return (
    <li className={applyContentVisibility ? 'commit-row-item' : undefined}>
      <button
        ref={(el) => registerButtonRef(commit.oid, el)}
        type="button"
        className={isSelected ? 'commit-row-btn is-selected' : 'commit-row-btn'}
        aria-pressed={isSelected}
        onClick={() => onSelectCommit(commit.oid)}
      >
        <span className="commit-oid">{commit.shortOid}</span>
        {' '}
        <span className="commit-main">
          <span className="commit-summary-line">
            {commit.isMerge ? (
              <>
                <GitMerge
                  size={14}
                  role="img"
                  aria-label="Merge commit"
                  style={{ color: 'var(--accent-text)', flexShrink: 0 }}
                >
                  <title>Merge commit</title>
                </GitMerge>
                {' '}
              </>
            ) : null}
            {commit.isRoot ? (
              <>
                <CircleDot
                  size={14}
                  role="img"
                  aria-label="Root commit"
                  style={{ color: 'var(--branch-local-text)', flexShrink: 0 }}
                >
                  <title>Root commit</title>
                </CircleDot>
                {' '}
              </>
            ) : null}
            <span className="commit-summary-text">
              {commit.summary.trim() || '(no commit message)'}
            </span>
          </span>

          {commit.decorations.length > 0 ? (
            <>
              {' '}
              <span className="commit-decorations">
                {commit.decorations.map((dec) => (
                  <DecorationBadge key={dec.fullName} decoration={dec} />
                ))}
              </span>
            </>
          ) : null}
        </span>
        {' '}
        <span className="commit-author-meta">
          <span>{commit.authorName.trim() || 'Unknown Author'}</span>
          {' '}
          <span>{formatTimestamp(commit.authorTimestamp)}</span>
        </span>
      </button>
    </li>
  );
});

export const CommitHistoryList = memo(function CommitHistoryList({
  history,
  filteredCommits,
  selectedCommitOid,
  onSelectCommit,
}: CommitHistoryListProps) {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const rowButtonRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const pendingFocusOidRef = useRef<string | null>(null);
  const lastSyncedOidRef = useRef<string | null>(null);

  const registerButtonRef = useCallback((oid: string, el: HTMLButtonElement | null) => {
    if (el) {
      rowButtonRefs.current.set(oid, el);
    } else {
      rowButtonRefs.current.delete(oid);
    }
  }, []);

  const [scrollState, setScrollState] = useState({
    scrollTop: 0,
    clientHeight: FALLBACK_VIEWPORT_HEIGHT,
  });

  const shouldVirtualize = filteredCommits.length > VIRTUALIZE_THRESHOLD;

  useEffect(() => {
    const el = scrollRef.current;
    if (!el || !shouldVirtualize) {
      return;
    }

    const updateBounds = () => {
      setScrollState({
        scrollTop: el.scrollTop,
        clientHeight: el.clientHeight > 0 ? el.clientHeight : FALLBACK_VIEWPORT_HEIGHT,
      });
    };

    updateBounds();

    if (typeof ResizeObserver === 'undefined') {
      return;
    }
    const observer = new ResizeObserver(updateBounds);
    observer.observe(el);
    return () => observer.disconnect();
  }, [shouldVirtualize]);

  const maxScrollTop = shouldVirtualize
    ? Math.max(0, filteredCommits.length * ROW_STRIDE_PX - scrollState.clientHeight)
    : 0;
  const clampedScrollTop = shouldVirtualize
    ? Math.max(0, Math.min(scrollState.scrollTop, maxScrollTop))
    : 0;

  useEffect(() => {
    const el = scrollRef.current;
    if (!el || !shouldVirtualize) {
      return;
    }
    if (el.scrollTop > maxScrollTop) {
      el.scrollTop = maxScrollTop;
    }
    setScrollState((prev) =>
      prev.scrollTop > maxScrollTop ? { ...prev, scrollTop: maxScrollTop } : prev,
    );
  }, [shouldVirtualize, maxScrollTop]);

  useEffect(() => {
    if (!selectedCommitOid || lastSyncedOidRef.current === selectedCommitOid) {
      return;
    }
    lastSyncedOidRef.current = selectedCommitOid;

    const selectedIdx = filteredCommits.findIndex((c) => c.oid === selectedCommitOid);
    if (selectedIdx < 0) {
      return;
    }

    if (!shouldVirtualize) {
      const btn = rowButtonRefs.current.get(selectedCommitOid);
      if (btn && typeof btn.scrollIntoView === 'function') {
        btn.scrollIntoView({ block: 'nearest' });
      }
      return;
    }

    const el = scrollRef.current;
    if (!el) {
      return;
    }
    const effectiveHeight = el.clientHeight > 0 ? el.clientHeight : scrollState.clientHeight;
    const itemTop = selectedIdx * ROW_STRIDE_PX;
    const itemBottom = itemTop + ROW_STRIDE_PX;
    const viewTop = Math.min(el.scrollTop, maxScrollTop);
    const viewBottom = viewTop + effectiveHeight;

    if (itemTop < viewTop || itemBottom > viewBottom) {
      const nextTop = Math.min(
        maxScrollTop,
        Math.max(0, itemTop - Math.floor(effectiveHeight / 2)),
      );
      el.scrollTop = nextTop;
      setScrollState({
        scrollTop: nextTop,
        clientHeight: effectiveHeight,
      });
    }
  }, [selectedCommitOid, filteredCommits, shouldVirtualize, maxScrollTop, scrollState.clientHeight]);

  const startIdx = shouldVirtualize
    ? Math.min(
        Math.max(0, filteredCommits.length - 1),
        Math.max(0, Math.floor(clampedScrollTop / ROW_STRIDE_PX) - OVERSCAN_ROWS),
      )
    : 0;
  const endIdx = shouldVirtualize
    ? Math.min(
        filteredCommits.length - 1,
        Math.ceil((clampedScrollTop + scrollState.clientHeight) / ROW_STRIDE_PX) + OVERSCAN_ROWS,
      )
    : filteredCommits.length - 1;

  const visibleCommits = useMemo(
    () => (filteredCommits.length === 0 ? [] : filteredCommits.slice(startIdx, endIdx + 1)),
    [filteredCommits, startIdx, endIdx],
  );

  const topSpacerHeight = shouldVirtualize ? startIdx * ROW_STRIDE_PX : 0;
  const bottomSpacerHeight = shouldVirtualize
    ? Math.max(0, (filteredCommits.length - 1 - endIdx) * ROW_STRIDE_PX)
    : 0;

  useEffect(() => {
    if (!pendingFocusOidRef.current) {
      return;
    }
    const targetOid = pendingFocusOidRef.current;
    const btn = rowButtonRefs.current.get(targetOid);
    if (btn) {
      btn.focus();
      pendingFocusOidRef.current = null;
    }
  }, [visibleCommits]);

  function handleListKeyDown(event: KeyboardEvent<HTMLUListElement>) {
    if (filteredCommits.length === 0) {
      return;
    }
    const currentIndex = filteredCommits.findIndex((c) => c.oid === selectedCommitOid);
    let nextIndex: number;

    if (event.key === 'ArrowDown') {
      nextIndex = currentIndex < 0 ? 0 : Math.min(filteredCommits.length - 1, currentIndex + 1);
    } else if (event.key === 'ArrowUp') {
      nextIndex = currentIndex <= 0 ? 0 : currentIndex - 1;
    } else if (event.key === 'Home') {
      nextIndex = 0;
    } else if (event.key === 'End') {
      nextIndex = filteredCommits.length - 1;
    } else {
      return;
    }

    event.preventDefault();
    const nextCommit = filteredCommits[nextIndex];
    if (!nextCommit) {
      return;
    }

    onSelectCommit(nextCommit.oid);
    const immediateBtn = rowButtonRefs.current.get(nextCommit.oid);
    if (immediateBtn) {
      immediateBtn.focus();
    } else {
      pendingFocusOidRef.current = nextCommit.oid;
      const el = scrollRef.current;
      if (el) {
        const targetTop = nextIndex * ROW_STRIDE_PX;
        el.scrollTop = Math.max(0, targetTop - Math.floor(scrollState.clientHeight / 2));
        setScrollState((prev) => ({
          ...prev,
          scrollTop: el.scrollTop,
        }));
      }
    }
  }

  return (
    <div
      ref={scrollRef}
      className="history-scroll scroller"
      onScroll={(e) => {
        if (!shouldVirtualize) {
          return;
        }
        const target = e.currentTarget;
        setScrollState({
          scrollTop: target.scrollTop,
          clientHeight: target.clientHeight > 0 ? target.clientHeight : FALLBACK_VIEWPORT_HEIGHT,
        });
      }}
    >
      {history.isEmpty ? (
        <div className="empty-state">
          <h2>Empty Repository</h2>
          <p>
            This repository has no commits yet
            {history.references.head.kind === 'unborn' && history.references.head.branchName
              ? ` (unborn branch "${history.references.head.branchName}")`
              : ''}
            . Create an initial commit to begin exploring history.
          </p>
        </div>
      ) : filteredCommits.length === 0 ? (
        <div className="empty-state">
          <h2>No Matching Commits</h2>
          <p>Try clearing the search query or adjusting branch and merge filters.</p>
        </div>
      ) : (
        <ul
          className="commit-table"
          aria-label="Commits"
          style={
            shouldVirtualize
              ? {
                  paddingTop: topSpacerHeight + 6,
                  paddingBottom: bottomSpacerHeight + 6,
                }
              : undefined
          }
          onKeyDown={handleListKeyDown}
        >
          {visibleCommits.map((commit, offset) => {
            const actualIndex = startIdx + offset;
            return (
              <CommitHistoryRow
                key={commit.oid}
                commit={commit}
                isSelected={commit.oid === selectedCommitOid}
                applyContentVisibility={!shouldVirtualize && actualIndex >= 25}
                onSelectCommit={onSelectCommit}
                registerButtonRef={registerButtonRef}
              />
            );
          })}
        </ul>
      )}
    </div>
  );
});
