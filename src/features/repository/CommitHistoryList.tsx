import { useDeferredValue, useId, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { AlertTriangle, CircleDot, GitMerge } from 'lucide-react';
import { DecorationBadge } from '../../components/StatusBadge';
import type { CommitHistory, CommitSummary } from '../../types/repository';

interface CommitHistoryListProps {
  history: CommitHistory;
  selectedCommitOid: string | null;
  includeRemoteBranches: boolean;
  includeTags: boolean;
  onToggleRemoteBranches: (next: boolean) => void;
  onToggleTags: (next: boolean) => void;
  onSelectCommit: (oid: string) => void;
}

function formatTimestamp(seconds: number): string {
  const date = new Date(seconds * 1000);
  if (Number.isNaN(date.getTime())) {
    return 'Unknown date';
  }
  return date.toLocaleString(undefined, {
    year: 'numeric',
    month: 'short',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  });
}

function matchesSearch(commit: CommitSummary, needle: string): boolean {
  if (!needle) {
    return true;
  }
  return (
    commit.oid.toLowerCase().includes(needle) ||
    commit.shortOid.toLowerCase().includes(needle) ||
    commit.summary.toLowerCase().includes(needle) ||
    commit.authorName.toLowerCase().includes(needle) ||
    commit.authorEmail.toLowerCase().includes(needle)
  );
}

export function CommitHistoryList({
  history,
  selectedCommitOid,
  includeRemoteBranches,
  includeTags,
  onToggleRemoteBranches,
  onToggleTags,
  onSelectCommit,
}: CommitHistoryListProps) {
  const [searchQuery, setSearchQuery] = useState('');
  const [mergesOnly, setMergesOnly] = useState(false);
  const deferredQuery = useDeferredValue(searchQuery);
  const searchInputId = useId();
  const rowButtonRefs = useRef<Map<string, HTMLButtonElement>>(new Map());

  const filteredCommits = useMemo(() => {
    const needle = deferredQuery.trim().toLowerCase();
    return history.commits.filter((commit) => {
      if (mergesOnly && !commit.isMerge) {
        return false;
      }
      return matchesSearch(commit, needle);
    });
  }, [history.commits, deferredQuery, mergesOnly]);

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
    if (nextCommit) {
      onSelectCommit(nextCommit.oid);
      rowButtonRefs.current.get(nextCommit.oid)?.focus();
    }
  }

  return (
    <section className="history-pane" aria-label="Commit history">
      <div className="history-toolbar">
        <div className="search-box">
          <label htmlFor={searchInputId} className="visually-hidden">
            Search commits by message, author, or hash
          </label>
          <input
            id={searchInputId}
            type="search"
            className="input"
            placeholder="Search commits by message, author, email, or hash..."
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
          />
        </div>

        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={includeRemoteBranches}
            onChange={(e) => onToggleRemoteBranches(e.target.checked)}
          />
          <span>Remotes</span>
        </label>

        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={includeTags}
            onChange={(e) => onToggleTags(e.target.checked)}
          />
          <span>Tags</span>
        </label>

        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={mergesOnly}
            onChange={(e) => setMergesOnly(e.target.checked)}
          />
          <span>Merges only</span>
        </label>

        <div className="history-meta" aria-live="polite">
          <span>
            Showing {filteredCommits.length.toLocaleString()} of{' '}
            {history.visibleCommitCount.toLocaleString()} commits
          </span>
        </div>
      </div>

      {history.historyTruncated ? (
        <div className="banner banner-warn" style={{ margin: '10px 14px 0' }}>
          <div className="banner-content">
            <AlertTriangle size={15} aria-hidden="true" style={{ flexShrink: 0, marginTop: 2 }} />
            <span>
              History is truncated at {history.historyLimit.toLocaleString()} commits (
              {history.missingParentIds.length} boundary parent commit
              {history.missingParentIds.length === 1 ? '' : 's'} not loaded). Increase the limit to
              inspect older commits.
            </span>
          </div>
        </div>
      ) : history.missingParentIds.length > 0 ? (
        <div className="banner banner-warn" style={{ margin: '10px 14px 0' }}>
          <div className="banner-content">
            <AlertTriangle size={15} aria-hidden="true" style={{ flexShrink: 0, marginTop: 2 }} />
            <span>
              {history.missingParentIds.length} boundary parent commit
              {history.missingParentIds.length === 1 ? ' is' : 's are'} unavailable in local history.
            </span>
          </div>
        </div>
      ) : null}

      <div className="history-scroll scroller">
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
          <ul className="commit-table" aria-label="Commits" onKeyDown={handleListKeyDown}>
            {filteredCommits.map((commit, index) => {
              const isSelected = commit.oid === selectedCommitOid;
              return (
                <li key={commit.oid} className={index >= 25 ? 'commit-row-item' : undefined}>
                  <button
                    ref={(el) => {
                      if (el) {
                        rowButtonRefs.current.set(commit.oid, el);
                      } else {
                        rowButtonRefs.current.delete(commit.oid);
                      }
                    }}
                    type="button"
                    className={isSelected ? 'commit-row-btn is-selected' : 'commit-row-btn'}
                    aria-pressed={isSelected}
                    onClick={() => onSelectCommit(commit.oid)}
                  >
                    <span className="commit-oid">{commit.shortOid}</span>

                    <span className="commit-main">
                      <span className="commit-summary-line">
                        {commit.isMerge ? (
                          <GitMerge
                            size={14}
                            aria-label="Merge commit"
                            style={{ color: 'var(--accent-text)', flexShrink: 0 }}
                          />
                        ) : null}
                        {commit.isRoot ? (
                          <CircleDot
                            size={14}
                            aria-label="Root commit"
                            style={{ color: 'var(--branch-local-text)', flexShrink: 0 }}
                          />
                        ) : null}
                        <span className="commit-summary-text">
                          {commit.summary.trim() || '(no commit message)'}
                        </span>
                      </span>

                      {commit.decorations.length > 0 ? (
                        <span className="commit-decorations">
                          {commit.decorations.map((dec) => (
                            <DecorationBadge key={dec.fullName} decoration={dec} />
                          ))}
                        </span>
                      ) : null}
                    </span>

                    <span className="commit-author-meta">
                      <span>{commit.authorName.trim() || 'Unknown Author'}</span>
                      <span>{formatTimestamp(commit.authorTimestamp)}</span>
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </section>
  );
}
