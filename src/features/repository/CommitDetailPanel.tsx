import { ArrowUpRight, CircleDot, GitMerge } from 'lucide-react';
import { DecorationBadge } from '../../components/StatusBadge';
import type { CommitSummary } from '../../types/repository';

interface CommitDetailPanelProps {
  commit: CommitSummary | null;
  visibleCommitOids: Set<string>;
  missingParentIds: Set<string>;
  historyTruncated: boolean;
  onSelectCommit: (oid: string) => void;
}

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

export function CommitDetailPanel({
  commit,
  visibleCommitOids,
  missingParentIds,
  historyTruncated,
  onSelectCommit,
}: CommitDetailPanelProps) {
  if (!commit) {
    return (
      <aside className="inspector-pane scroller" aria-label="Commit details">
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

  const authorDisplay = commit.authorName.trim() || 'Unknown';
  const committerDisplay = commit.committerName.trim() || 'Unknown';

  return (
    <aside className="inspector-pane scroller" aria-label="Commit details">
      <div className="inspector-header">
        <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
          <span className="badge badge-head">{commit.shortOid}</span>
          {commit.isMerge ? (
            <span className="badge badge-head">
              <GitMerge size={11} aria-hidden="true" />
              <span>Merge ({commit.parentOids.length} parents)</span>
            </span>
          ) : null}
          {commit.isRoot ? (
            <span className="badge badge-local">
              <CircleDot size={11} aria-hidden="true" />
              <span>Root Commit</span>
            </span>
          ) : null}
        </div>
        <h2 className="inspector-title">{commit.summary.trim() || '(no commit message)'}</h2>
      </div>

      <div className="inspector-section">
        <span className="inspector-label">Full Commit Hash</span>
        <span className="inspector-mono">{commit.oid}</span>
      </div>

      {commit.decorations.length > 0 ? (
        <div className="inspector-section">
          <span className="inspector-label">References</span>
          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
            {commit.decorations.map((dec) => (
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
            {commit.authorEmail ? ` <${commit.authorEmail}>` : ''}
          </span>
          <span className="kv-key">Authored</span>
          <span className="kv-val">
            {formatIsoWithOffset(commit.authorTimestamp, commit.authorOffsetMinutes)}
          </span>
          <span className="kv-key">Committer</span>
          <span className="kv-val">
            {committerDisplay}
            {commit.committerEmail ? ` <${commit.committerEmail}>` : ''}
          </span>
          <span className="kv-key">Committed</span>
          <span className="kv-val">
            {formatIsoWithOffset(commit.committerTimestamp, commit.committerOffsetMinutes)}
          </span>
        </div>
      </div>

      <div className="inspector-section">
        <span className="inspector-label">Commit Message</span>
        <pre className="inspector-message">{commit.message.trimEnd() || '(empty message)'}</pre>
      </div>

      <div className="inspector-section">
        <span className="inspector-label">Parent Commits ({commit.parentOids.length})</span>
        {commit.parentOids.length === 0 ? (
          <span style={{ color: 'var(--text-muted)', fontSize: 12 }}>None (root commit)</span>
        ) : (
          <ul className="parent-list">
            {commit.parentOids.map((parentOid, idx) => {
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
    </aside>
  );
}
