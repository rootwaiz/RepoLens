import { useState } from 'react';
import { fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { DiffViewer } from '../src/features/inspection/DiffViewer';
import { CommitDetailPanel } from '../src/features/repository/CommitDetailPanel';
import type { CommitDetail, CommitDiff, CommitSummary } from '../src/types/repository';

const COMMIT_OID = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
const PARENT_OID = 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb';
const SECOND_PARENT_OID = 'cccccccccccccccccccccccccccccccccccccccc';

function makeCommitSummary(overrides: Partial<CommitSummary> = {}): CommitSummary {
  return {
    oid: COMMIT_OID,
    shortOid: 'aaaaaaa',
    summary: 'Implement unified diff viewer',
    message: 'Implement unified diff viewer\n\nIncludes line gutters and binary handling.',
    authorName: 'Waiz',
    authorEmail: 'waiz@example.com',
    authorTimestamp: 1_700_000_500,
    authorOffsetMinutes: 0,
    committerName: 'Waiz',
    committerEmail: 'waiz@example.com',
    committerTimestamp: 1_700_000_500,
    committerOffsetMinutes: 0,
    parentOids: [PARENT_OID],
    isRoot: false,
    isMerge: false,
    decorations: [
      {
        fullName: 'refs/heads/main',
        name: 'main',
        kind: 'localBranch',
        isHead: true,
      },
    ],
    ...overrides,
  };
}

function makeCommitDetail(overrides: Partial<CommitDetail> = {}): CommitDetail {
  const base = makeCommitSummary();
  return {
    ...base,
    comparisonMode: 'parent',
    comparedParentOid: PARENT_OID,
    changedFileCount: 4,
    totalAdditions: 5,
    totalDeletions: 3,
    files: [
      {
        path: 'src/newFile.ts',
        oldPath: null,
        status: 'added',
        isBinary: false,
        additions: 2,
        deletions: 0,
      },
      {
        path: 'src/app.ts',
        oldPath: null,
        status: 'modified',
        isBinary: false,
        additions: 2,
        deletions: 1,
      },
      {
        path: 'src/legacy.ts',
        oldPath: null,
        status: 'deleted',
        isBinary: false,
        additions: 0,
        deletions: 2,
      },
      {
        path: 'src/renamed.ts',
        oldPath: 'src/oldName.ts',
        status: 'renamed',
        isBinary: false,
        additions: 1,
        deletions: 0,
      },
    ],
    statsTruncated: false,
    truncationReason: null,
    ...overrides,
  };
}

function makeCommitDiff(overrides: Partial<CommitDiff> = {}): CommitDiff {
  return {
    oid: COMMIT_OID,
    shortOid: 'aaaaaaa',
    comparisonMode: 'parent',
    comparedParentOid: PARENT_OID,
    totalChangedFiles: 4,
    totalAdditions: 5,
    totalDeletions: 3,
    isEmpty: false,
    truncated: false,
    truncationReason: null,
    files: [
      {
        path: 'src/newFile.ts',
        oldPath: null,
        status: 'added',
        isBinary: false,
        additions: 2,
        deletions: 0,
        truncated: false,
        truncationReason: null,
        hunks: [
          {
            header: '@@ -0,0 +1,2 @@',
            oldStart: 0,
            oldLines: 0,
            newStart: 1,
            newLines: 2,
            lines: [
              { kind: 'added', oldLineNo: null, newLineNo: 1, content: 'export const ready = true;' },
              { kind: 'added', oldLineNo: null, newLineNo: 2, content: 'export const version = 3;' },
            ],
          },
        ],
      },
      {
        path: 'src/app.ts',
        oldPath: null,
        status: 'modified',
        isBinary: false,
        additions: 2,
        deletions: 1,
        truncated: false,
        truncationReason: null,
        hunks: [
          {
            header: '@@ -10,3 +10,4 @@ function boot() {',
            oldStart: 10,
            oldLines: 3,
            newStart: 10,
            newLines: 4,
            lines: [
              { kind: 'context', oldLineNo: 10, newLineNo: 10, content: 'const mode = "fast";' },
              { kind: 'deleted', oldLineNo: 11, newLineNo: null, content: 'const retries = 1;' },
              { kind: 'added', oldLineNo: null, newLineNo: 11, content: 'const retries = 3;' },
              { kind: 'added', oldLineNo: null, newLineNo: 12, content: 'const strict = true;' },
              { kind: 'context', oldLineNo: 12, newLineNo: 13, content: 'return { mode, retries };' },
            ],
          },
        ],
      },
      {
        path: 'src/legacy.ts',
        oldPath: null,
        status: 'deleted',
        isBinary: false,
        additions: 0,
        deletions: 2,
        truncated: false,
        truncationReason: null,
        hunks: [
          {
            header: '@@ -1,2 +0,0 @@',
            oldStart: 1,
            oldLines: 2,
            newStart: 0,
            newLines: 0,
            lines: [
              { kind: 'deleted', oldLineNo: 1, newLineNo: null, content: 'export const oldApi = 1;' },
              { kind: 'deleted', oldLineNo: 2, newLineNo: null, content: 'export const dead = true;' },
            ],
          },
        ],
      },
      {
        path: 'src/renamed.ts',
        oldPath: 'src/oldName.ts',
        status: 'renamed',
        isBinary: false,
        additions: 1,
        deletions: 0,
        truncated: false,
        truncationReason: null,
        hunks: [
          {
            header: '@@ -1,1 +1,2 @@',
            oldStart: 1,
            oldLines: 1,
            newStart: 1,
            newLines: 2,
            lines: [
              { kind: 'context', oldLineNo: 1, newLineNo: 1, content: 'export const name = "v2";' },
              { kind: 'added', oldLineNo: null, newLineNo: 2, content: 'export const active = true;' },
            ],
          },
        ],
      },
    ],
    ...overrides,
  };
}

describe('Phase 3 CommitDetailPanel & DiffViewer', () => {
  it('renders normal commit diff with Added, Modified, Deleted, Renamed statuses, hunk headers, and line numbers', () => {
    const commit = makeCommitSummary();
    const detail = makeCommitDetail();
    const diff = makeCommitDiff();
    const onSelectCommit = vi.fn();

    render(
      <CommitDetailPanel
        commit={commit}
        visibleCommitOids={new Set([COMMIT_OID, PARENT_OID])}
        missingParentIds={new Set()}
        historyTruncated={false}
        onSelectCommit={onSelectCommit}
        commitDetail={detail}
        commitDiff={diff}
      />,
    );

    // Preserves Phase 1/2 metadata
    expect(screen.getByText(COMMIT_OID)).toBeInTheDocument();
    expect(screen.getAllByText(/\(UTC\+00:00\)/)).toHaveLength(2);
    expect(screen.getByRole('note', { name: 'Parent comparison mode' })).toHaveTextContent(
      'Comparing against parent bbbbbbb',
    );

    // Changed files summary & statuses
    const filesList = screen.getByRole('list', { name: 'Changed files' });
    expect(within(filesList).getByText('Added')).toBeInTheDocument();
    expect(within(filesList).getByText('Modified')).toBeInTheDocument();
    expect(within(filesList).getByText('Deleted')).toBeInTheDocument();
    expect(within(filesList).getByText('Renamed')).toBeInTheDocument();
    expect(within(filesList).getByText('src/oldName.ts -> src/renamed.ts')).toBeInTheDocument();
    expect(screen.getByText('+5')).toBeInTheDocument();
    expect(screen.getByText('-3')).toBeInTheDocument();

    // Unified diff region: hunks, line numbers, +/- lines
    const diffRegion = screen.getByRole('region', { name: 'Unified diff' });
    expect(within(diffRegion).getByText('@@ -10,3 +10,4 @@ function boot() {')).toBeInTheDocument();
    expect(within(diffRegion).getByText('const retries = 1;')).toBeInTheDocument();
    expect(within(diffRegion).getByText('const retries = 3;')).toBeInTheDocument();

    const deletedRow = within(diffRegion).getByText('const retries = 1;').closest('tr');
    expect(deletedRow).toHaveAttribute('data-line-kind', 'deleted');
    expect(within(deletedRow!).getByText('11')).toBeInTheDocument();
    expect(within(deletedRow!).getByText('-')).toBeInTheDocument();

    const addedRow = within(diffRegion).getByText('const retries = 3;').closest('tr');
    expect(addedRow).toHaveAttribute('data-line-kind', 'added');
    expect(within(addedRow!).getByText('11')).toBeInTheDocument();
    expect(within(addedRow!).getByText('+')).toBeInTheDocument();

    const contextRow = within(diffRegion).getByText('const mode = "fast";').closest('tr');
    expect(contextRow).toHaveAttribute('data-line-kind', 'context');
    expect(within(contextRow!).getAllByText('10')).toHaveLength(2);
  });

  it('renders Copied, Typechange, and Binary file states accurately', () => {
    const commit = makeCommitSummary();
    const detail = makeCommitDetail({
      changedFileCount: 3,
      totalAdditions: 0,
      totalDeletions: 0,
      files: [
        {
          path: 'assets/logo.png',
          oldPath: null,
          status: 'added',
          isBinary: true,
          additions: 0,
          deletions: 0,
        },
        {
          path: 'docs/copy.md',
          oldPath: 'docs/orig.md',
          status: 'copied',
          isBinary: false,
          additions: 0,
          deletions: 0,
        },
        {
          path: 'scripts/run',
          oldPath: null,
          status: 'typechange',
          isBinary: false,
          additions: 0,
          deletions: 0,
        },
      ],
    });
    const diff = makeCommitDiff({
      totalChangedFiles: 3,
      totalAdditions: 0,
      totalDeletions: 0,
      files: [
        {
          path: 'assets/logo.png',
          oldPath: null,
          status: 'added',
          isBinary: true,
          additions: 0,
          deletions: 0,
          hunks: [],
          truncated: false,
          truncationReason: null,
        },
        {
          path: 'docs/copy.md',
          oldPath: 'docs/orig.md',
          status: 'copied',
          isBinary: false,
          additions: 0,
          deletions: 0,
          hunks: [],
          truncated: false,
          truncationReason: null,
        },
        {
          path: 'scripts/run',
          oldPath: null,
          status: 'typechange',
          isBinary: false,
          additions: 0,
          deletions: 0,
          hunks: [],
          truncated: false,
          truncationReason: null,
        },
      ],
    });

    render(
      <CommitDetailPanel
        commit={commit}
        visibleCommitOids={new Set([COMMIT_OID])}
        missingParentIds={new Set()}
        historyTruncated={false}
        onSelectCommit={vi.fn()}
        commitDetail={detail}
        commitDiff={diff}
      />,
    );

    const filesList = screen.getByRole('list', { name: 'Changed files' });
    expect(within(filesList).getByText('Binary')).toBeInTheDocument();
    expect(within(filesList).getByText('Copied')).toBeInTheDocument();
    expect(within(filesList).getByText('docs/orig.md -> docs/copy.md')).toBeInTheDocument();
    expect(within(filesList).getByText('Typechange')).toBeInTheDocument();

    expect(screen.getByText('Binary file — unified text diff omitted')).toBeInTheDocument();
  });

  it('renders empty diff state cleanly', () => {
    const diff = makeCommitDiff({
      totalChangedFiles: 0,
      totalAdditions: 0,
      totalDeletions: 0,
      files: [],
      isEmpty: true,
    });

    render(<DiffViewer diff={diff} selectedFilePath={null} />);

    expect(screen.getByText('No file changes in this commit')).toBeInTheDocument();
  });

  it('renders large diff safeguard banner, per-file truncation notice, and statsTruncated banner', () => {
    const commit = makeCommitSummary();
    const detail = makeCommitDetail({
      changedFileCount: 350,
      statsTruncated: true,
      truncationReason: 'File statistics capped at 200 files.',
    });
    const diff = makeCommitDiff({
      totalChangedFiles: 350,
      truncated: true,
      truncationReason: 'Diff exceeded 20,000 lines limit and was truncated.',
      files: [
        {
          path: 'src/huge.ts',
          oldPath: null,
          status: 'modified',
          isBinary: false,
          additions: 4000,
          deletions: 120,
          truncated: true,
          truncationReason: 'File diff capped at 4,000 lines.',
          hunks: [
            {
              header: '@@ -1,1 +1,1 @@',
              oldStart: 1,
              oldLines: 1,
              newStart: 1,
              newLines: 1,
              lines: [{ kind: 'added', oldLineNo: null, newLineNo: 1, content: '// trimmed' }],
            },
          ],
        },
      ],
    });

    render(
      <CommitDetailPanel
        commit={commit}
        visibleCommitOids={new Set([COMMIT_OID])}
        missingParentIds={new Set()}
        historyTruncated={false}
        onSelectCommit={vi.fn()}
        commitDetail={detail}
        commitDiff={diff}
      />,
    );

    expect(screen.getByText('File statistics capped at 200 files.')).toBeInTheDocument();
    expect(
      screen.getByText('Diff exceeded 20,000 lines limit and was truncated.'),
    ).toBeInTheDocument();
    expect(screen.getByText('File diff capped at 4,000 lines.')).toBeInTheDocument();
  });

  it('shows merge firstParent notice and root emptyTree notice explicitly', () => {
    const mergeCommit = makeCommitSummary({
      parentOids: [PARENT_OID, SECOND_PARENT_OID],
      isMerge: true,
    });
    const mergeDetail = makeCommitDetail({
      parentOids: [PARENT_OID, SECOND_PARENT_OID],
      isMerge: true,
      comparisonMode: 'firstParent',
      comparedParentOid: PARENT_OID,
    });

    const { rerender } = render(
      <CommitDetailPanel
        commit={mergeCommit}
        visibleCommitOids={new Set([COMMIT_OID, PARENT_OID, SECOND_PARENT_OID])}
        missingParentIds={new Set()}
        historyTruncated={false}
        onSelectCommit={vi.fn()}
        commitDetail={mergeDetail}
        commitDiff={makeCommitDiff({ comparisonMode: 'firstParent', comparedParentOid: PARENT_OID })}
      />,
    );

    expect(screen.getByText('Merge (2 parents)')).toBeInTheDocument();
    expect(
      screen.getByText('Comparing merge commit against first parent (bbbbbbb)'),
    ).toBeInTheDocument();

    const rootCommit = makeCommitSummary({
      parentOids: [],
      isRoot: true,
      isMerge: false,
    });
    const rootDetail = makeCommitDetail({
      parentOids: [],
      isRoot: true,
      isMerge: false,
      comparisonMode: 'emptyTree',
      comparedParentOid: null,
    });

    rerender(
      <CommitDetailPanel
        commit={rootCommit}
        visibleCommitOids={new Set([COMMIT_OID])}
        missingParentIds={new Set()}
        historyTruncated={false}
        onSelectCommit={vi.fn()}
        commitDetail={rootDetail}
        commitDiff={makeCommitDiff({ comparisonMode: 'emptyTree', comparedParentOid: null })}
      />,
    );

    expect(screen.getByText('Root Commit')).toBeInTheDocument();
    expect(screen.getByText('Root commit — diffing against empty tree')).toBeInTheDocument();
  });

  it('renders loading state and DiffUnavailable error banner cleanly', () => {
    const commit = makeCommitSummary();
    const { rerender } = render(
      <CommitDetailPanel
        commit={commit}
        visibleCommitOids={new Set([COMMIT_OID])}
        missingParentIds={new Set()}
        historyTruncated={false}
        onSelectCommit={vi.fn()}
        commitDetail={null}
        commitDiff={null}
        isLoadingInspection={true}
        inspectionError={null}
      />,
    );

    const diffRegion = screen.getByRole('region', { name: 'Unified diff' });
    expect(diffRegion).toHaveAttribute('aria-busy', 'true');
    expect(screen.getByText('Loading unified diff...')).toBeInTheDocument();

    rerender(
      <CommitDetailPanel
        commit={commit}
        visibleCommitOids={new Set([COMMIT_OID])}
        missingParentIds={new Set()}
        historyTruncated={false}
        onSelectCommit={vi.fn()}
        commitDetail={null}
        commitDiff={null}
        isLoadingInspection={false}
        inspectionError={{
          code: 'DiffUnavailable',
          message: 'Parent commit object is missing in shallow clone.',
        }}
      />,
    );

    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent('DiffUnavailable');
    expect(alert).toHaveTextContent('Parent commit object is missing in shallow clone.');
  });

  it('supports per-file collapse/expand, expand-all/collapse-all, and interactive file selection scrolling', () => {
    const scrollIntoViewMock = vi.fn();
    Element.prototype.scrollIntoView = scrollIntoViewMock;

    const commit = makeCommitSummary();
    const detail = makeCommitDetail();
    const diff = makeCommitDiff();
    const onToggleExpand = vi.fn();

    function Wrapper() {
      const [expanded, setExpanded] = useState(false);
      return (
        <CommitDetailPanel
          commit={commit}
          visibleCommitOids={new Set([COMMIT_OID, PARENT_OID])}
          missingParentIds={new Set()}
          historyTruncated={false}
          onSelectCommit={vi.fn()}
          commitDetail={detail}
          commitDiff={diff}
          isExpanded={expanded}
          onToggleExpand={() => {
            onToggleExpand();
            setExpanded((prev) => !prev);
          }}
        />
      );
    }

    render(<Wrapper />);

    // Toggle inspector expand button
    const expandBtn = screen.getByRole('button', { name: 'Expand Inspector' });
    expect(expandBtn).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(expandBtn);
    expect(onToggleExpand).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('button', { name: 'Collapse Inspector' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );

    // Collapse a file directly in DiffViewer -> stays collapsed
    const diffRegion = screen.getByRole('region', { name: 'Unified diff' });
    const appToggleBtn = within(diffRegion).getByRole('button', { name: /src\/app\.ts/i });
    expect(appToggleBtn).toHaveAttribute('aria-expanded', 'true');
    fireEvent.click(appToggleBtn);
    expect(appToggleBtn).toHaveAttribute('aria-expanded', 'false');
    expect(within(diffRegion).queryByText('const retries = 3;')).not.toBeInTheDocument();

    // Clicking the file in the Changed Files list selects it, re-expands it in DiffViewer, and scrolls to it
    const filesList = screen.getByRole('list', { name: 'Changed files' });
    const appFileBtn = within(filesList).getByRole('button', { name: /src\/app\.ts/i });
    fireEvent.click(appFileBtn);

    expect(appFileBtn).toHaveAttribute('aria-pressed', 'true');
    expect(appToggleBtn).toHaveAttribute('aria-expanded', 'true');
    expect(within(diffRegion).getByText('const retries = 3;')).toBeInTheDocument();
    expect(scrollIntoViewMock).toHaveBeenCalled();

    // Collapse all & Expand all controls in DiffViewer
    fireEvent.click(within(diffRegion).getByRole('button', { name: 'Collapse all files' }));
    expect(appToggleBtn).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(within(diffRegion).getByRole('button', { name: 'Expand all files' }));
    expect(appToggleBtn).toHaveAttribute('aria-expanded', 'true');

    // Keyboard tab navigation across inspection sections (All -> Metadata -> Files -> Diff)
    const tablist = screen.getByRole('tablist', { name: 'Commit inspection sections' });
    const filesTab = within(tablist).getByRole('tab', { name: 'Files (4)' });
    fireEvent.click(filesTab);
    expect(filesTab).toHaveAttribute('aria-selected', 'true');
    expect(screen.queryByRole('region', { name: 'Unified diff' })).not.toBeInTheDocument();

    // Clicking a file while on the Files tab switches to Diff tab and displays that file
    fireEvent.click(
      within(screen.getByRole('list', { name: 'Changed files' })).getByRole('button', {
        name: /src\/newFile\.ts/i,
      }),
    );
    expect(within(tablist).getByRole('tab', { name: 'Diff' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(screen.getByRole('region', { name: 'Unified diff' })).toBeInTheDocument();

    fireEvent.keyDown(tablist, { key: 'Home' });
    expect(within(tablist).getByRole('tab', { name: 'All' })).toHaveAttribute(
      'aria-selected',
      'true',
    );

    fireEvent.keyDown(tablist, { key: 'ArrowRight' });
    expect(within(tablist).getByRole('tab', { name: 'Metadata' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(screen.queryByRole('list', { name: 'Changed files' })).not.toBeInTheDocument();

    fireEvent.keyDown(tablist, { key: 'End' });
    expect(within(tablist).getByRole('tab', { name: 'Diff' })).toHaveAttribute(
      'aria-selected',
      'true',
    );

    fireEvent.keyDown(tablist, { key: 'ArrowLeft' });
    expect(within(tablist).getByRole('tab', { name: 'Files (4)' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
  });

  it('preserves Phase 1/2 behavior when inspection props are omitted and resets DiffViewer collapse state on commit change', () => {
    const commit = makeCommitSummary();
    const { rerender } = render(
      <CommitDetailPanel
        commit={commit}
        visibleCommitOids={new Set([COMMIT_OID])}
        missingParentIds={new Set([PARENT_OID])}
        historyTruncated={true}
        onSelectCommit={vi.fn()}
      />,
    );

    expect(screen.getByText(COMMIT_OID)).toBeInTheDocument();
    expect(screen.getByText(/\(outside history limit\)/i)).toBeInTheDocument();
    expect(screen.queryByRole('tablist', { name: 'Commit inspection sections' })).not.toBeInTheDocument();

    // Standalone DiffViewer resets collapsed state when switching diff commit OID
    const diff1 = makeCommitDiff({ oid: COMMIT_OID });
    const diff2 = makeCommitDiff({ oid: PARENT_OID, shortOid: 'bbbbbbb' });
    const { rerender: rerenderDiff } = render(
      <DiffViewer diff={diff1} selectedFilePath={null} />,
    );

    const toggle1 = screen.getByRole('button', { name: /src\/app\.ts/i });
    fireEvent.click(toggle1);
    expect(toggle1).toHaveAttribute('aria-expanded', 'false');

    rerenderDiff(<DiffViewer diff={diff2} selectedFilePath={null} />);
    expect(screen.getByRole('button', { name: /src\/app\.ts/i })).toHaveAttribute(
      'aria-expanded',
      'true',
    );

    // Avoid unused variable warning on rerender
    rerender(
      <CommitDetailPanel
        commit={null}
        visibleCommitOids={new Set()}
        missingParentIds={new Set()}
        historyTruncated={false}
        onSelectCommit={vi.fn()}
      />,
    );
    expect(screen.getByRole('heading', { name: 'No Commit Selected' })).toBeInTheDocument();
  });
});
