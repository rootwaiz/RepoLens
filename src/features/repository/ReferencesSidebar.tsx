import { memo, useId, useMemo, useState } from 'react';
import { GitBranch, Globe, Layers, Tag } from 'lucide-react';
import type { ReferenceInfo, ReferencesSnapshot } from '../../types/repository';

interface ReferencesSidebarProps {
  references: ReferencesSnapshot;
  selectedReference: string | null;
  onSelectReference: (fullName: string | null) => void;
}

function filterRefs(items: ReferenceInfo[], needle: string): ReferenceInfo[] {
  if (!needle) {
    return items;
  }
  return items.filter(
    (item) =>
      item.name.toLowerCase().includes(needle) ||
      item.fullName.toLowerCase().includes(needle) ||
      item.targetOid.toLowerCase().startsWith(needle),
  );
}

export const ReferencesSidebar = memo(function ReferencesSidebar({
  references,
  selectedReference,
  onSelectReference,
}: ReferencesSidebarProps) {
  const [filterText, setFilterText] = useState('');
  const filterId = useId();
  const needle = filterText.trim().toLowerCase();

  const localBranches = useMemo(
    () => filterRefs(references.localBranches, needle),
    [references.localBranches, needle],
  );
  const remoteBranches = useMemo(
    () => filterRefs(references.remoteBranches, needle),
    [references.remoteBranches, needle],
  );
  const tags = useMemo(() => filterRefs(references.tags, needle), [references.tags, needle]);

  return (
    <aside className="sidebar-pane" aria-label="References explorer">
      <div className="sidebar-top">
        <label htmlFor={filterId} className="visually-hidden">
          Filter branches and tags
        </label>
        <input
          id={filterId}
          type="search"
          className="input"
          placeholder="Filter branches & tags..."
          value={filterText}
          onChange={(e) => setFilterText(e.target.value)}
        />
        <button
          type="button"
          className={selectedReference === null ? 'ref-btn is-selected' : 'ref-btn'}
          aria-pressed={selectedReference === null}
          onClick={() => onSelectReference(null)}
        >
          <span className="ref-btn-name">
            <Layers size={13} aria-hidden="true" />
            <span>All References</span>
          </span>
          <span className="ref-btn-oid">
            {references.localBranches.length + references.remoteBranches.length + references.tags.length}
          </span>
        </button>
      </div>

      <div className="sidebar-scroll scroller">
        <section aria-label="Local branches">
          <h2 className="ref-group-title">Local Branches ({localBranches.length})</h2>
          {localBranches.length === 0 ? (
            <p style={{ margin: '4px 8px', color: 'var(--text-muted)', fontSize: 12 }}>No matching local branches</p>
          ) : (
            <ul className="ref-list">
              {localBranches.map((branch) => {
                const isSelected = selectedReference === branch.fullName;
                return (
                  <li key={branch.fullName}>
                    <button
                      type="button"
                      className={isSelected ? 'ref-btn is-selected' : 'ref-btn'}
                      aria-pressed={isSelected}
                      onClick={() => onSelectReference(isSelected ? null : branch.fullName)}
                      title={branch.fullName}
                    >
                      <span className="ref-btn-name">
                        <GitBranch size={13} aria-hidden="true" />
                        <span>{branch.isHead ? `${branch.name} (HEAD)` : branch.name}</span>
                      </span>
                      <span className="ref-btn-oid">{branch.targetOid.slice(0, 7)}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </section>

        <section aria-label="Remote branches">
          <h2 className="ref-group-title">Remote Branches ({remoteBranches.length})</h2>
          {remoteBranches.length === 0 ? (
            <p style={{ margin: '4px 8px', color: 'var(--text-muted)', fontSize: 12 }}>No remote branches</p>
          ) : (
            <ul className="ref-list">
              {remoteBranches.map((branch) => {
                const isSelected = selectedReference === branch.fullName;
                return (
                  <li key={branch.fullName}>
                    <button
                      type="button"
                      className={isSelected ? 'ref-btn is-selected' : 'ref-btn'}
                      aria-pressed={isSelected}
                      onClick={() => onSelectReference(isSelected ? null : branch.fullName)}
                      title={branch.fullName}
                    >
                      <span className="ref-btn-name">
                        <Globe size={13} aria-hidden="true" />
                        <span>{branch.name}</span>
                      </span>
                      <span className="ref-btn-oid">{branch.targetOid.slice(0, 7)}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </section>

        <section aria-label="Tags">
          <h2 className="ref-group-title">Tags ({tags.length})</h2>
          {tags.length === 0 ? (
            <p style={{ margin: '4px 8px', color: 'var(--text-muted)', fontSize: 12 }}>No tags</p>
          ) : (
            <ul className="ref-list">
              {tags.map((tag) => {
                const isSelected = selectedReference === tag.fullName;
                return (
                  <li key={tag.fullName}>
                    <button
                      type="button"
                      className={isSelected ? 'ref-btn is-selected' : 'ref-btn'}
                      aria-pressed={isSelected}
                      onClick={() => onSelectReference(isSelected ? null : tag.fullName)}
                      title={tag.tagMessage ? `${tag.fullName}: ${tag.tagMessage}` : tag.fullName}
                    >
                      <span className="ref-btn-name">
                        <Tag size={13} aria-hidden="true" />
                        <span>{tag.name}</span>
                      </span>
                      <span className="ref-btn-oid">{tag.targetOid.slice(0, 7)}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </section>
      </div>
    </aside>
  );
});
