import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '../src/app/App';
import { ContributorAnalyticsView } from '../src/features/analytics/ContributorAnalyticsView';
import { RepositoryOverviewView } from '../src/features/overview/RepositoryOverviewView';
import { CommitWorkspaceView } from '../src/features/repository/CommitWorkspaceView';
import { WorkspaceHeader } from '../src/features/repository/WorkspaceHeader';
import type { RepoLensApi } from '../src/services/tauriClient';
import type {
  ActiveOperationState,
  CacheClearResult,
  CancelOperationResult,
  CommitDetail,
  CommitDiff,
  CommitGraph,
  CommitHistory,
  CommitSummary,
  ContributorAnalytics,
  HistoryOptions,
  OpenedSessionDto,
  OperationProgressEvent,
  ReferenceComparison,
  ReferencesSnapshot,
  RepositoryCacheStatus,
  RepositorySummary,
} from '../src/types/repository';

function createDeferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function makeOid(seed: number): string {
  return seed.toString(16).padStart(40, '0');
}

function makeCommit(seed: number, overrides: Partial<CommitSummary> = {}): CommitSummary {
  const oid = overrides.oid ?? makeOid(seed);
  return {
    oid,
    shortOid: oid.slice(0, 7),
    summary: `Commit #${seed}`,
    message: `Commit #${seed}`,
    authorName: seed % 2 === 0 ? 'Alice' : 'Waiz',
    authorEmail: seed % 2 === 0 ? 'alice@example.com' : 'waiz@example.com',
    authorTimestamp: 1_700_000_000 + seed * 3600,
    authorOffsetMinutes: 0,
    committerName: seed % 2 === 0 ? 'Alice' : 'Waiz',
    committerEmail: seed % 2 === 0 ? 'alice@example.com' : 'waiz@example.com',
    committerTimestamp: 1_700_000_000 + seed * 3600,
    committerOffsetMinutes: 0,
    parentOids: [],
    isRoot: false,
    isMerge: false,
    decorations: [],
    ...overrides,
  };
}

function makeReferences(headOid: string): ReferencesSnapshot {
  return {
    head: {
      kind: 'attached',
      fullName: 'refs/heads/main',
      shorthand: 'main',
      oid: headOid,
    },
    localBranches: [
      {
        fullName: 'refs/heads/main',
        name: 'main',
        kind: 'localBranch',
        targetOid: headOid,
        isHead: true,
        isAnnotatedTag: false,
        tagMessage: null,
      },
    ],
    remoteBranches: [],
    tags: [],
  };
}

function makeGraphFromCommits(
  commits: CommitSummary[],
  references: ReferencesSnapshot,
  overrides: Partial<CommitGraph> = {},
): CommitGraph {
  const rowByOid = new Map<string, number>();
  commits.forEach((c, idx) => rowByOid.set(c.oid, idx));

  const missingParentIds: string[] = [];
  const missingSet = new Set<string>();
  const edges: CommitGraph['edges'] = [];

  const nodes: CommitGraph['nodes'] = commits.map((commit, row) => {
    let hasMissingParents = false;
    commit.parentOids.forEach((parentOid, parentIndex) => {
      const toRow = rowByOid.get(parentOid) ?? null;
      const isBoundary = toRow === null;
      if (isBoundary) {
        hasMissingParents = true;
        if (!missingSet.has(parentOid)) {
          missingSet.add(parentOid);
          missingParentIds.push(parentOid);
        }
      }
      edges.push({
        fromOid: commit.oid,
        toOid: parentOid,
        fromRow: row,
        fromLane: 0,
        toRow,
        toLane: toRow === null ? null : 0,
        routeLane: parentIndex > 0 ? 1 : 0,
        parentIndex,
        isMergeEdge: parentIndex > 0,
        isBoundary,
      });
    });

    return {
      oid: commit.oid,
      shortOid: commit.shortOid,
      summary: commit.summary,
      authorName: commit.authorName,
      authorTimestamp: commit.authorTimestamp,
      parentOids: commit.parentOids,
      lane: 0,
      row,
      isRoot: commit.isRoot,
      isMerge: commit.isMerge,
      hasMissingParents,
      decorations: commit.decorations,
    };
  });

  return {
    nodes,
    edges,
    references,
    visibleCommitCount: commits.length,
    historyTruncated: false,
    historyLimit: 2000,
    hasMore: false,
    nextCursor: null,
    cursorStale: false,
    cacheHit: false,
    missingParentIds,
    isEmpty: commits.length === 0,
    laneCount: 1,
    ...overrides,
  };
}

function makeSummary(overrides: Partial<RepositorySummary> = {}): RepositorySummary {
  const headOid = makeOid(1);
  return {
    name: 'RepoLens',
    path: 'C:\\projects\\RepoLens',
    isBare: false,
    isEmpty: false,
    isShallow: false,
    head: {
      kind: 'attached',
      fullName: 'refs/heads/main',
      shorthand: 'main',
      oid: headOid,
    },
    localBranchCount: 1,
    remoteBranchCount: 0,
    tagCount: 0,
    visibleCommitCount: 2,
    historyTruncated: false,
    historyLimit: 2000,
    ...overrides,
  };
}

function makeAnalytics(overrides: Partial<ContributorAnalytics> = {}): ContributorAnalytics {
  const contributors = [
    {
      identityKey: 'waiz@example.com',
      displayName: 'Waiz',
      email: 'waiz@example.com',
      commitCount: 5,
      sharePercent: 100,
      additions: 120,
      deletions: 25,
      firstCommitTimestamp: 1_700_000_000,
      lastCommitTimestamp: 1_700_200_000,
    },
  ];
  return {
    overview: {
      name: 'RepoLens',
      path: 'C:\\projects\\RepoLens',
      head: {
        kind: 'attached',
        fullName: 'refs/heads/main',
        shorthand: 'main',
        oid: makeOid(1),
      },
      isBare: false,
      isEmpty: false,
      isShallow: false,
      localBranchCount: 1,
      remoteBranchCount: 0,
      tagCount: 0,
      visibleCommitCount: 5,
      contributorCount: 1,
      historyTruncated: false,
      isPartial: false,
      latestCommitTimestamp: 1_700_200_000,
      earliestVisibleTimestamp: 1_700_000_000,
      activeDaysCount: 1,
    },
    totalCommitsAnalyzed: 5,
    historyTruncated: false,
    isPartial: false,
    lineStatsAvailable: true,
    lineStatsCommitsAnalyzed: 5,
    lineStatsTruncated: false,
    totalAdditions: 120,
    totalDeletions: 25,
    contributorCount: 1,
    contributors,
    mostActiveContributors: contributors,
    activityByDay: [{ period: '2023-11-14', commitCount: 5, additions: 120, deletions: 25 }],
    activityByMonth: [{ period: '2023-11', commitCount: 5, additions: 120, deletions: 25 }],
    cacheHit: false,
    ...overrides,
  };
}

function createV03Api(
  overrides: Partial<RepoLensApi> = {},
): {
  api: RepoLensApi;
  emitProgress: (event: OperationProgressEvent) => void;
} {
  const listeners = new Set<(event: OperationProgressEvent) => void>();
  const c1 = makeCommit(1, { summary: 'Commit #1', parentOids: [makeOid(2)] });
  const c2 = makeCommit(2, { summary: 'Commit #2', parentOids: [], isRoot: true });
  const commits = [c1, c2];
  const references = makeReferences(c1.oid);
  const summary = makeSummary({ head: references.head, visibleCommitCount: 2 });
  const history: CommitHistory = {
    commits,
    visibleCommitCount: 2,
    historyTruncated: false,
    historyLimit: 2000,
    offset: 0,
    hasMore: false,
    nextOffset: null,
    nextCursor: null,
    cursorStale: false,
    cacheHit: false,
    missingParentIds: [],
    isEmpty: false,
    references,
  };
  const graph = makeGraphFromCommits(commits, references);
  const cacheStatus: RepositoryCacheStatus = {
    cacheAvailable: true,
    schemaVersion: 1,
    repositoryCached: false,
    historyEntryCount: 0,
    analyticsEntryCount: 0,
    repositoryCacheBytes: 0,
    totalCacheEntries: 0,
    totalCacheBytes: 0,
    maxCacheBytes: 64 * 1024 * 1024,
    lastCachedAt: null,
    lastHistorySource: 'live',
    lastAnalyticsSource: 'live',
    lastError: null,
  };

  const api: RepoLensApi = {
    pickRepositoryDirectory: vi.fn(async () => 'C:\\projects\\RepoLens'),
    openRepository: vi.fn(
      async (path: string): Promise<OpenedSessionDto> => ({
        sessionId: 'session-1',
        summary: { ...summary, path },
      }),
    ),
    closeRepository: vi.fn(async () => undefined),
    getRepositorySummary: vi.fn(async () => summary),
    getReferences: vi.fn(async () => references),
    getCommitHistory: vi.fn(async () => history),
    getCommitGraph: vi.fn(async () => graph),
    getCommitDetail: vi.fn(async (_sessionId: string, oid: string): Promise<CommitDetail> => {
      const found = commits.find((c) => c.oid === oid) ?? c1;
      return {
        ...found,
        comparisonMode: found.isRoot ? 'emptyTree' : 'parent',
        comparedParentOid: found.parentOids[0] ?? null,
        changedFileCount: 0,
        totalAdditions: 0,
        totalDeletions: 0,
        files: [],
        statsTruncated: false,
        truncationReason: null,
      };
    }),
    getCommitDiff: vi.fn(async (_sessionId: string, oid: string): Promise<CommitDiff> => {
      const found = commits.find((c) => c.oid === oid) ?? c1;
      return {
        oid: found.oid,
        shortOid: found.shortOid,
        comparisonMode: found.isRoot ? 'emptyTree' : 'parent',
        comparedParentOid: found.parentOids[0] ?? null,
        totalChangedFiles: 0,
        totalAdditions: 0,
        totalDeletions: 0,
        files: [],
        isEmpty: true,
        truncated: false,
        truncationReason: null,
      };
    }),
    compareReferences: vi.fn(
      async (_sessionId: string, baseRef: string, targetRef: string): Promise<ReferenceComparison> => ({
        baseRef,
        targetRef,
        baseOid: c1.oid,
        targetOid: c2.oid,
        mergeBaseOid: c2.oid,
        aheadCount: 0,
        behindCount: 0,
        aheadCommits: [],
        behindCommits: [],
        aheadTruncated: false,
        behindTruncated: false,
        changedFileCount: 0,
        totalAdditions: 0,
        totalDeletions: 0,
        files: [],
        filesTruncated: false,
        truncationReason: null,
        isIdentical: true,
      }),
    ),
    getContributorAnalytics: vi.fn(async () => makeAnalytics()),
    getCacheStatus: vi.fn(async () => cacheStatus),
    clearRepositoryCache: vi.fn(
      async (): Promise<CacheClearResult> => ({
        clearedHistoryEntries: 0,
        clearedAnalyticsEntries: 0,
        clearedRepositories: 0,
        status: cacheStatus,
      }),
    ),
    cancelRepositoryOperation: vi.fn(
      async (): Promise<CancelOperationResult> => ({
        cancelled: true,
        cancelledCount: 1,
      }),
    ),
    onOperationProgress: vi.fn(async (handler: (event: OperationProgressEvent) => void) => {
      listeners.add(handler);
      return () => {
        listeners.delete(handler);
      };
    }),
    ...overrides,
  };

  return {
    api,
    emitProgress: (event: OperationProgressEvent) => {
      act(() => {
        for (const listener of listeners) {
          listener(event);
        }
      });
    },
  };
}

async function openRepoInApp(api: RepoLensApi, path = 'C:\\projects\\RepoLens') {
  render(<App api={api} />);
  fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
    target: { value: path },
  });
  fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));
  await screen.findByRole('button', { name: 'Refresh repository' });
  await waitFor(() => {
    expect(api.getCommitDetail).toHaveBeenCalled();
  });
}

describe('RepoLens v0.3.0 Frontend Features', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  it('passes nextCursor across Load More pages, deduplicates commits, resolves missing parents, and clears button on completion', async () => {
    const c1 = makeCommit(1, { summary: 'Page 1 Commit 1', parentOids: [makeOid(2)] });
    const c2 = makeCommit(2, { summary: 'Page 1 Commit 2', parentOids: [makeOid(3)] });
    const c3 = makeCommit(3, { summary: 'Page 2 Commit 3', parentOids: [makeOid(4)] });
    const c4 = makeCommit(4, { summary: 'Page 3 Root 4', parentOids: [], isRoot: true });
    const refs = makeReferences(c1.oid);

    const page1: CommitHistory = {
      commits: [c1, c2],
      visibleCommitCount: 2,
      historyTruncated: true,
      historyLimit: 2000,
      offset: 0,
      hasMore: true,
      nextOffset: 2,
      nextCursor: 'rlc1:page-1',
      cursorStale: false,
      missingParentIds: [c3.oid],
      isEmpty: false,
      references: refs,
    };
    const page2: CommitHistory = {
      commits: [c3],
      visibleCommitCount: 1,
      historyTruncated: true,
      historyLimit: 2000,
      offset: 2,
      hasMore: true,
      nextOffset: 3,
      nextCursor: 'rlc1:page-2',
      cursorStale: false,
      missingParentIds: [c4.oid],
      isEmpty: false,
      references: refs,
    };
    const page3: CommitHistory = {
      commits: [c3, c4], // deliberate duplicate c3 to test deduplication
      visibleCommitCount: 2,
      historyTruncated: false,
      historyLimit: 2000,
      offset: 3,
      hasMore: false,
      nextOffset: null,
      nextCursor: null,
      cursorStale: false,
      missingParentIds: [],
      isEmpty: false,
      references: refs,
    };

    const getCommitHistory = vi.fn(async (_sessionId: string, options?: HistoryOptions) => {
      if (options?.cursor === 'rlc1:page-1') {
        return page2;
      }
      if (options?.cursor === 'rlc1:page-2') {
        return page3;
      }
      return page1;
    });

    const getCommitGraph = vi.fn(async (_sessionId: string, options?: HistoryOptions) => {
      if (options?.limit === 2002) {
        return makeGraphFromCommits([c1, c2, c3], refs, { historyTruncated: true, hasMore: true });
      }
      if (options?.limit === 2003) {
        return makeGraphFromCommits([c1, c2, c3, c4], refs, {
          historyTruncated: false,
          hasMore: false,
        });
      }
      return makeGraphFromCommits([c1, c2], refs, { historyTruncated: true, hasMore: true });
    });

    const { api } = createV03Api({
      getCommitHistory,
      getCommitGraph,
      getCommitDetail: vi.fn(async (_sessionId: string, oid: string): Promise<CommitDetail> => {
        const found = [c1, c2, c3, c4].find((c) => c.oid === oid) ?? c1;
        return {
          ...found,
          comparisonMode: found.isRoot ? 'emptyTree' : 'parent',
          comparedParentOid: found.parentOids[0] ?? null,
          changedFileCount: 0,
          totalAdditions: 0,
          totalDeletions: 0,
          files: [],
          statsTruncated: false,
          truncationReason: null,
        };
      }),
      getCommitDiff: vi.fn(async (_sessionId: string, oid: string): Promise<CommitDiff> => {
        const found = [c1, c2, c3, c4].find((c) => c.oid === oid) ?? c1;
        return {
          oid: found.oid,
          shortOid: found.shortOid,
          comparisonMode: found.isRoot ? 'emptyTree' : 'parent',
          comparedParentOid: found.parentOids[0] ?? null,
          totalChangedFiles: 0,
          totalAdditions: 0,
          totalDeletions: 0,
          files: [],
          isEmpty: true,
          truncated: false,
          truncationReason: null,
        };
      }),
    });

    await openRepoInApp(api);

    // Select c2 before loading pages to verify selection persists
    fireEvent.click(screen.getByRole('button', { name: /Page 1 Commit 2/i }));
    const inspector = screen.getByRole('complementary', { name: 'Commit details' });
    expect(within(inspector).getByText(c2.oid)).toBeInTheDocument();

    // Load page 2 via cursor 'rlc1:page-1'
    fireEvent.click(screen.getByRole('button', { name: 'Load More Commits' }));
    await waitFor(() => {
      expect(getCommitHistory).toHaveBeenLastCalledWith(
        'session-1',
        expect.objectContaining({
          offset: 2,
          cursor: 'rlc1:page-1',
        }),
        expect.any(String),
      );
      expect(screen.getByText('Showing 3 of 3 loaded commits (more available)')).toBeInTheDocument();
    });
    expect(within(inspector).getByText(c2.oid)).toBeInTheDocument();

    // Load page 3 via propagated cursor 'rlc1:page-2'
    fireEvent.click(screen.getByRole('button', { name: 'Load More Commits' }));
    await waitFor(() => {
      expect(getCommitHistory).toHaveBeenLastCalledWith(
        'session-1',
        expect.objectContaining({
          offset: 3,
          cursor: 'rlc1:page-2',
        }),
        expect.any(String),
      );
      expect(screen.getByText('Showing 4 of 4 commits')).toBeInTheDocument();
    });

    const commitList = screen.getByRole('list', { name: 'Commits' });
    expect(within(commitList).getAllByRole('listitem')).toHaveLength(4);
    expect(within(inspector).getByText(c2.oid)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Load More Commits' })).not.toBeInTheDocument();
  });

  it('recovers cleanly from stale cursor (cursorStale: true) by reloading from page 1 without merging stale commits and preserving selectedCommitOid', async () => {
    const c0 = makeCommit(10, { summary: 'New HEAD Commit 0', parentOids: [makeOid(1)] });
    const c1 = makeCommit(1, { summary: 'Existing Commit 1', parentOids: [makeOid(2)] });
    const c2 = makeCommit(2, { summary: 'Selected Commit 2', parentOids: [], isRoot: true });
    const staleBogusCommit = makeCommit(99, { summary: 'Stale Commit Should Not Merge' });
    const refs = makeReferences(c0.oid);

    let phase: 'initial' | 'reloaded' = 'initial';
    const getCommitHistory = vi.fn(async (_sessionId: string, options?: HistoryOptions) => {
      if (options?.cursor === 'rlc1:stale-token') {
        phase = 'reloaded';
        return {
          commits: [staleBogusCommit],
          visibleCommitCount: 1,
          historyTruncated: false,
          historyLimit: 2000,
          offset: 0,
          hasMore: false,
          nextOffset: null,
          nextCursor: null,
          cursorStale: true,
          missingParentIds: [],
          isEmpty: false,
          references: refs,
        };
      }
      if (phase === 'reloaded') {
        return {
          commits: [c0, c1, c2],
          visibleCommitCount: 3,
          historyTruncated: false,
          historyLimit: 2000,
          offset: 0,
          hasMore: false,
          nextOffset: null,
          nextCursor: null,
          cursorStale: false,
          missingParentIds: [],
          isEmpty: false,
          references: refs,
        };
      }
      return {
        commits: [c1, c2],
        visibleCommitCount: 2,
        historyTruncated: true,
        historyLimit: 2000,
        offset: 0,
        hasMore: true,
        nextOffset: 2,
        nextCursor: 'rlc1:stale-token',
        cursorStale: false,
        missingParentIds: [],
        isEmpty: false,
        references: makeReferences(c1.oid),
      };
    });

    const getCommitGraph = vi.fn(async () => {
      if (phase === 'reloaded') {
        return makeGraphFromCommits([c0, c1, c2], refs);
      }
      return makeGraphFromCommits([c1, c2], makeReferences(c1.oid), {
        historyTruncated: true,
        hasMore: true,
      });
    });

    const { api } = createV03Api({
      getCommitHistory,
      getCommitGraph,
      getRepositorySummary: vi.fn(async () =>
        makeSummary({ head: refs.head, visibleCommitCount: 3, historyTruncated: false }),
      ),
      getCommitDetail: vi.fn(async (_sessionId: string, oid: string): Promise<CommitDetail> => {
        const found = [c0, c1, c2].find((c) => c.oid === oid) ?? c0;
        return {
          ...found,
          comparisonMode: found.isRoot ? 'emptyTree' : 'parent',
          comparedParentOid: found.parentOids[0] ?? null,
          changedFileCount: 0,
          totalAdditions: 0,
          totalDeletions: 0,
          files: [],
          statsTruncated: false,
          truncationReason: null,
        };
      }),
      getCommitDiff: vi.fn(async (_sessionId: string, oid: string): Promise<CommitDiff> => {
        const found = [c0, c1, c2].find((c) => c.oid === oid) ?? c0;
        return {
          oid: found.oid,
          shortOid: found.shortOid,
          comparisonMode: found.isRoot ? 'emptyTree' : 'parent',
          comparedParentOid: found.parentOids[0] ?? null,
          totalChangedFiles: 0,
          totalAdditions: 0,
          totalDeletions: 0,
          files: [],
          isEmpty: true,
          truncated: false,
          truncationReason: null,
        };
      }),
    });

    await openRepoInApp(api);

    // Select c2 before triggering stale cursor pagination
    fireEvent.click(screen.getByRole('button', { name: /Selected Commit 2/i }));
    const inspector = screen.getByRole('complementary', { name: 'Commit details' });
    expect(within(inspector).getByText(c2.oid)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Load More Commits' }));

    await waitFor(() => {
      expect(screen.getByRole('button', { name: /New HEAD Commit 0/i })).toBeInTheDocument();
      expect(screen.getByText('Showing 3 of 3 commits')).toBeInTheDocument();
    });

    // Stale page commits must NOT have been merged, and c2 selection must be preserved
    expect(screen.queryByText('Stale Commit Should Not Merge')).not.toBeInTheDocument();
    expect(within(inspector).getByText(c2.oid)).toBeInTheDocument();

    // Reload from page 1 did not pass the stale cursor
    const lastHistoryCall = getCommitHistory.mock.calls[getCommitHistory.mock.calls.length - 1];
    expect(lastHistoryCall?.[1]?.cursor).toBeUndefined();
    expect(api.getRepositorySummary).toHaveBeenCalledWith('session-1', 2000, expect.any(String));
  });

  it('renders measurable progress without fake percentages when total is null and renders <progress> only when total > 0', () => {
    const unknownTotal: ActiveOperationState = {
      operationId: 'op-1',
      operation: 'refresh',
      stage: 'traversingHistory',
      processed: 1250,
      total: null,
      elapsedMs: 120,
    };
    const knownTotal: ActiveOperationState = {
      operationId: 'op-1',
      operation: 'refresh',
      stage: 'buildingGraph',
      processed: 500,
      total: 2000,
      elapsedMs: 240,
    };
    const zeroTotal: ActiveOperationState = {
      operationId: 'op-1',
      operation: 'refresh',
      stage: 'buildingGraph',
      processed: 0,
      total: 0,
      elapsedMs: 10,
    };

    const { rerender, container } = render(
      <WorkspaceHeader
        summary={makeSummary()}
        visibleCommitCount={2}
        historyTruncated={false}
        isFiltered={false}
        selectedReference={null}
        historyLimit={2000}
        isRefreshing={true}
        activeOperation={unknownTotal}
        onChangeHistoryLimit={vi.fn()}
        onRefresh={vi.fn()}
        onCancelOperation={vi.fn()}
      />,
    );

    expect(
      screen.getByText(`Traversing history: ${(1250).toLocaleString()} processed`),
    ).toBeInTheDocument();
    expect(screen.queryByRole('progressbar')).not.toBeInTheDocument();
    expect(container.textContent).not.toMatch(/%/);
    expect(screen.getByRole('button', { name: 'Cancel' })).toBeInTheDocument();

    rerender(
      <WorkspaceHeader
        summary={makeSummary()}
        visibleCommitCount={2}
        historyTruncated={false}
        isFiltered={false}
        selectedReference={null}
        historyLimit={2000}
        isRefreshing={true}
        activeOperation={knownTotal}
        onChangeHistoryLimit={vi.fn()}
        onRefresh={vi.fn()}
        onCancelOperation={vi.fn()}
      />,
    );

    expect(
      screen.getByText(
        `Building graph: ${(500).toLocaleString()} / ${(2000).toLocaleString()}`,
      ),
    ).toBeInTheDocument();
    const progressEl = screen.getByRole('progressbar', { name: 'Building graph progress' });
    expect(progressEl).toHaveAttribute('value', '500');
    expect(progressEl).toHaveAttribute('max', '2000');

    rerender(
      <WorkspaceHeader
        summary={makeSummary()}
        visibleCommitCount={2}
        historyTruncated={false}
        isFiltered={false}
        selectedReference={null}
        historyLimit={2000}
        isRefreshing={true}
        activeOperation={zeroTotal}
        onChangeHistoryLimit={vi.fn()}
        onRefresh={vi.fn()}
        onCancelOperation={vi.fn()}
      />,
    );

    expect(screen.getByText('Building graph: 0 processed')).toBeInTheDocument();
    expect(screen.queryByRole('progressbar')).not.toBeInTheDocument();
    expect(container.textContent).not.toMatch(/%/);
  });

  it('supports cooperative cancellation and live progress across Refresh, Load More, Analytics, and tab close', async () => {
    const c1 = makeCommit(1, { summary: 'Loaded Commit 1', parentOids: [makeOid(2)] });
    const c2 = makeCommit(2, { summary: 'Loaded Commit 2', parentOids: [makeOid(3)] });
    const refs = makeReferences(c1.oid);
    const page1History: CommitHistory = {
      commits: [c1, c2],
      visibleCommitCount: 2,
      historyTruncated: true,
      historyLimit: 2000,
      offset: 0,
      hasMore: true,
      nextOffset: 2,
      nextCursor: 'rlc1:page1',
      cursorStale: false,
      missingParentIds: [makeOid(3)],
      isEmpty: false,
      references: refs,
    };
    const page1Graph = makeGraphFromCommits([c1, c2], refs, {
      historyTruncated: true,
      hasMore: true,
    });

    const refreshDeferred = createDeferred<CommitHistory>();
    const loadMoreDeferred = createDeferred<CommitHistory>();
    const analyticsDeferred = createDeferred<ContributorAnalytics>();
    let historyCalls = 0;
    let analyticsCalls = 0;
    let lastRefreshOpId = '';
    let lastLoadMoreOpId = '';
    let lastAnalyticsOpId = '';

    const { api, emitProgress } = createV03Api({
      getCommitHistory: vi.fn(
        async (_sessionId: string, options?: HistoryOptions, operationId?: string) => {
          if (options?.cursor === 'rlc1:page1') {
            lastLoadMoreOpId = operationId ?? '';
            return loadMoreDeferred.promise;
          }
          historyCalls += 1;
          if (historyCalls === 1) {
            return page1History;
          }
          lastRefreshOpId = operationId ?? '';
          return refreshDeferred.promise;
        },
      ),
      getCommitGraph: vi.fn(async () => page1Graph),
      getContributorAnalytics: vi.fn(
        async (_sessionId: string, _options?: unknown, operationId?: string) => {
          analyticsCalls += 1;
          if (analyticsCalls === 1) {
            lastAnalyticsOpId = operationId ?? '';
            return analyticsDeferred.promise;
          }
          return makeAnalytics();
        },
      ),
    });

    await openRepoInApp(api);

    // 1. Cooperative Refresh cancel: preserves loaded history + shows dismissible role="status" notice
    fireEvent.click(screen.getByRole('button', { name: 'Refresh repository' }));
    expect(lastRefreshOpId).toBeTruthy();

    emitProgress({
      sessionId: 'session-1',
      operationId: lastRefreshOpId,
      operation: 'get_commit_history',
      stage: 'traversingHistory',
      processed: 420,
      total: null,
      elapsedMs: 55,
    });
    expect(screen.getByText('Traversing history: 420 processed')).toBeInTheDocument();
    expect(screen.queryByRole('progressbar')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(api.cancelRepositoryOperation).toHaveBeenCalledWith(lastRefreshOpId, 'session-1');

    await act(async () => {
      refreshDeferred.reject({
        code: 'OperationCancelled',
        message: 'The repository operation was cancelled.',
      });
      await Promise.resolve();
    });

    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    expect(screen.getByText(/Repository refresh was cancelled/i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Loaded Commit 1/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Loaded Commit 2/i })).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Dismiss cancelled notice' }));
    expect(screen.queryByText(/Repository refresh was cancelled/i)).not.toBeInTheDocument();

    // 2. Cooperative Load More cancel: shows progress in footer, cancels cleanly, keeps cursor & commits intact
    fireEvent.click(screen.getByRole('button', { name: 'Load More Commits' }));
    expect(lastLoadMoreOpId).toBeTruthy();

    emitProgress({
      sessionId: 'session-1',
      operationId: lastLoadMoreOpId,
      operation: 'get_commit_graph',
      stage: 'buildingGraph',
      processed: 30,
      total: 100,
      elapsedMs: 35,
    });
    expect(screen.getByText('Building graph: 30 / 100')).toBeInTheDocument();
    expect(screen.getByRole('progressbar', { name: 'Building graph progress' })).toHaveAttribute(
      'value',
      '30',
    );

    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(api.cancelRepositoryOperation).toHaveBeenCalledWith(lastLoadMoreOpId, 'session-1');

    await act(async () => {
      loadMoreDeferred.reject({
        code: 'OperationCancelled',
        message: 'The repository operation was cancelled.',
      });
      await Promise.resolve();
    });

    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    expect(screen.getByText(/Loading more commits was cancelled/i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Load More Commits' })).toBeEnabled();

    // 3. Cooperative Analytics cancel + Retry
    const viewTabs = screen.getByRole('tablist', { name: 'Repository views' });
    fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Analytics' }));
    await waitFor(() => {
      expect(lastAnalyticsOpId).toBeTruthy();
    });

    emitProgress({
      sessionId: 'session-1',
      operationId: lastAnalyticsOpId,
      operation: 'get_contributor_analytics',
      stage: 'computingAnalytics',
      processed: 75,
      total: 250,
      elapsedMs: 80,
    });
    expect(screen.getByText('Computing analytics: 75 / 250')).toBeInTheDocument();
    expect(
      screen.getByRole('progressbar', { name: 'Computing analytics progress' }),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(api.cancelRepositoryOperation).toHaveBeenCalledWith(lastAnalyticsOpId, 'session-1');

    await act(async () => {
      analyticsDeferred.reject({
        code: 'OperationCancelled',
        message: 'The repository operation was cancelled.',
      });
      await Promise.resolve();
    });

    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    expect(await screen.findByText('Analytics Computation Cancelled')).toBeInTheDocument();
    expect(analyticsCalls).toBe(1); // Did NOT auto-retry in a loop

    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    await waitFor(() => {
      expect(analyticsCalls).toBe(2);
      expect(screen.getByText('waiz@example.com')).toBeInTheDocument();
    });

    // 4. Closing session cancels any active backend operations for that session
    fireEvent.click(screen.getByRole('button', { name: 'Close RepoLens' }));
    await waitFor(() => {
      expect(api.cancelRepositoryOperation).toHaveBeenCalledWith(null, 'session-1');
      expect(api.closeRepository).toHaveBeenCalledWith('session-1');
    });
  });

  it('keeps prior analytics and renders Retry banner when refreshing analytics is cancelled', async () => {
    const onRetry = vi.fn();
    render(
      <ContributorAnalyticsView
        analytics={makeAnalytics()}
        isLoading={false}
        error={null}
        isCancelled={true}
        historyLimit={2000}
        onRetry={onRetry}
      />,
    );

    const statusBanner = screen.getByRole('status');
    expect(statusBanner).toHaveTextContent(
      'Analytics refresh was cancelled. Showing previously loaded analytics.',
    );
    expect(screen.getByText('waiz@example.com')).toBeInTheDocument();

    fireEvent.click(within(statusBanner).getByRole('button', { name: 'Retry' }));
    expect(onRetry).toHaveBeenCalledTimes(1);
  });

  it('isolates progress events and cancellations strictly per session tab', async () => {
    let openCount = 0;
    const repoARefreshDeferred = createDeferred<CommitHistory>();
    const repoAAnalyticsDeferred = createDeferred<ContributorAnalytics>();
    let repoAHistoryCalls = 0;
    let repoARefreshOpId = '';
    let repoAAnalyticsOpId = '';

    const cA = makeCommit(1, { summary: 'RepoA Commit' });
    const cB = makeCommit(2, { summary: 'RepoB Commit' });
    const refsA = makeReferences(cA.oid);
    const refsB = makeReferences(cB.oid);

    const { api, emitProgress } = createV03Api({
      openRepository: vi.fn(async (path: string): Promise<OpenedSessionDto> => {
        openCount += 1;
        const isB = openCount > 1;
        return {
          sessionId: isB ? 'session-2' : 'session-1',
          summary: makeSummary({
            name: isB ? 'RepoB' : 'RepoA',
            path,
            head: isB ? refsB.head : refsA.head,
            visibleCommitCount: 1,
          }),
        };
      }),
      getCommitHistory: vi.fn(
        async (sessionId: string, _options?: HistoryOptions, operationId?: string) => {
          if (sessionId === 'session-1') {
            repoAHistoryCalls += 1;
            if (repoAHistoryCalls > 1) {
              repoARefreshOpId = operationId ?? '';
              return repoARefreshDeferred.promise;
            }
            return {
              commits: [cA],
              visibleCommitCount: 1,
              historyTruncated: false,
              historyLimit: 2000,
              missingParentIds: [],
              isEmpty: false,
              references: refsA,
            };
          }
          return {
            commits: [cB],
            visibleCommitCount: 1,
            historyTruncated: false,
            historyLimit: 2000,
            missingParentIds: [],
            isEmpty: false,
            references: refsB,
          };
        },
      ),
      getCommitGraph: vi.fn(async (sessionId: string) =>
        sessionId === 'session-1'
          ? makeGraphFromCommits([cA], refsA)
          : makeGraphFromCommits([cB], refsB),
      ),
      getContributorAnalytics: vi.fn(
        async (sessionId: string, _options?: unknown, operationId?: string) => {
          if (sessionId === 'session-1') {
            repoAAnalyticsOpId = operationId ?? '';
            return repoAAnalyticsDeferred.promise;
          }
          return makeAnalytics({
            contributors: [
              {
                identityKey: 'bob@example.com',
                displayName: 'Bob RepoB',
                email: 'bob@example.com',
                commitCount: 3,
                sharePercent: 100,
                additions: 10,
                deletions: 2,
                firstCommitTimestamp: 1_700_000_000,
                lastCommitTimestamp: 1_700_000_000,
              },
            ],
            totalCommitsAnalyzed: 3,
          });
        },
      ),
    });

    render(<App api={api} />);

    // Open RepoA and RepoB
    fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
      target: { value: 'C:\\repos\\RepoA' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));
    await screen.findByRole('heading', { level: 1, name: 'RepoA' });

    fireEvent.click(screen.getByRole('button', { name: /Open Another/i }));
    fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
      target: { value: 'C:\\repos\\RepoB' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));
    await screen.findByRole('heading', { level: 1, name: 'RepoB' });

    // Start Refresh + Analytics on RepoA, then immediately switch to RepoB
    fireEvent.click(screen.getByRole('button', { name: 'RepoA' }));
    await screen.findByRole('heading', { level: 1, name: 'RepoA' });
    fireEvent.click(screen.getByRole('button', { name: 'Refresh repository' }));
    expect(repoARefreshOpId).toBeTruthy();

    const tabsA = screen.getByRole('tablist', { name: 'Repository views' });
    fireEvent.click(within(tabsA).getByRole('tab', { name: 'Analytics' }));
    await waitFor(() => {
      expect(repoAAnalyticsOpId).toBeTruthy();
    });

    fireEvent.click(screen.getByRole('button', { name: 'RepoB' }));
    await screen.findByRole('heading', { level: 1, name: 'RepoB' });

    // Emit progress for RepoA (session-1) and a bogus operationId for RepoB (session-2)
    emitProgress({
      sessionId: 'session-1',
      operationId: repoARefreshOpId,
      operation: 'get_commit_history',
      stage: 'traversingHistory',
      processed: 999,
      total: null,
      elapsedMs: 100,
    });
    emitProgress({
      sessionId: 'session-2',
      operationId: 'stale-unmatched-op',
      operation: 'get_commit_history',
      stage: 'traversingHistory',
      processed: 777,
      total: null,
      elapsedMs: 100,
    });

    // RepoB must NOT display RepoA's progress or unmatched operation progress
    expect(screen.queryByText(/999 processed/i)).not.toBeInTheDocument();
    expect(screen.queryByText(/777 processed/i)).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Cancel' })).not.toBeInTheDocument();

    // Cancel RepoA's background operations while RepoB is active
    await act(async () => {
      repoARefreshDeferred.reject({
        code: 'OperationCancelled',
        message: 'Cancelled',
      });
      repoAAnalyticsDeferred.reject({
        code: 'OperationCancelled',
        message: 'Cancelled',
      });
      await Promise.resolve();
    });

    // RepoB remains completely clean and loads its own Analytics independently
    expect(screen.queryByText(/Repository refresh was cancelled/i)).not.toBeInTheDocument();
    const tabsB = screen.getByRole('tablist', { name: 'Repository views' });
    fireEvent.click(within(tabsB).getByRole('tab', { name: 'Analytics' }));
    expect(await screen.findByText('bob@example.com')).toBeInTheDocument();
    expect(screen.queryByText('Analytics Computation Cancelled')).not.toBeInTheDocument();

    // Switch back to RepoA -> RepoA preserves BOTH its cancelled banner and its cancelled Analytics state!
    fireEvent.click(screen.getByRole('button', { name: 'RepoA' }));
    await screen.findByRole('heading', { level: 1, name: 'RepoA' });
    expect(screen.getByText(/Repository refresh was cancelled/i)).toBeInTheDocument();
    expect(screen.getByText('Analytics Computation Cancelled')).toBeInTheDocument();
  });

  it('keeps pagination footer Cancel button and progress readout working cleanly in CommitWorkspaceView', () => {
    const c1 = makeCommit(1, { summary: 'Commit 1', parentOids: [makeOid(2)] });
    const refs = makeReferences(c1.oid);
    const history: CommitHistory = {
      commits: [c1],
      visibleCommitCount: 1,
      historyTruncated: true,
      historyLimit: 2000,
      hasMore: true,
      nextCursor: 'rlc1:p1',
      missingParentIds: [makeOid(2)],
      isEmpty: false,
      references: refs,
    };
    const graph = makeGraphFromCommits([c1], refs, { historyTruncated: true, hasMore: true });
    const onCancelLoadMore = vi.fn();

    render(
      <CommitWorkspaceView
        sessionKey="session-1"
        history={history}
        graph={graph}
        selectedCommitOid={c1.oid}
        includeRemoteBranches={true}
        includeTags={true}
        isLoadingMore={true}
        loadMoreProgress={{
          operationId: 'op-lm',
          operation: 'loadMore',
          stage: 'traversingHistory',
          processed: 350,
          total: null,
          elapsedMs: 45,
        }}
        onToggleRemoteBranches={vi.fn()}
        onToggleTags={vi.fn()}
        onSelectCommit={vi.fn()}
        onLoadMore={vi.fn()}
        onCancelLoadMore={onCancelLoadMore}
      />,
    );

    expect(screen.getByText('Traversing history: 350 processed')).toBeInTheDocument();
    expect(screen.queryByRole('progressbar')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(onCancelLoadMore).toHaveBeenCalledTimes(1);
  });

  it('renders live progress and Cancel in RepositoryOverviewView, transitions to cancelled state, and re-triggers analytics on Retry inside App', async () => {
    const overviewDeferred = createDeferred<ContributorAnalytics>();
    let analyticsCalls = 0;
    let lastOverviewOpId = '';

    const { api, emitProgress } = createV03Api({
      getContributorAnalytics: vi.fn(
        async (_sessionId: string, _options?: unknown, operationId?: string) => {
          analyticsCalls += 1;
          if (analyticsCalls === 1) {
            lastOverviewOpId = operationId ?? '';
            return overviewDeferred.promise;
          }
          return makeAnalytics();
        },
      ),
    });

    await openRepoInApp(api);

    const viewTabs = screen.getByRole('tablist', { name: 'Repository views' });
    fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Overview' }));

    await waitFor(() => {
      expect(lastOverviewOpId).toBeTruthy();
    });

    const overviewPanel = screen.getByRole('tabpanel', { name: 'Overview' });
    expect(within(overviewPanel).getByText('Loading repository overview analytics...')).toBeInTheDocument();
    expect(within(overviewPanel).getByText('Starting...')).toBeInTheDocument();

    emitProgress({
      sessionId: 'session-1',
      operationId: lastOverviewOpId,
      operation: 'get_contributor_analytics',
      stage: 'computingAnalytics',
      processed: 42,
      total: null,
      elapsedMs: 40,
    });
    expect(within(overviewPanel).getByText('Computing analytics: 42 processed')).toBeInTheDocument();
    expect(within(overviewPanel).queryByRole('progressbar')).not.toBeInTheDocument();
    expect(within(overviewPanel).getByRole('status')).not.toHaveTextContent(/%/);

    emitProgress({
      sessionId: 'session-1',
      operationId: lastOverviewOpId,
      operation: 'get_contributor_analytics',
      stage: 'computingAnalytics',
      processed: 65,
      total: 100,
      elapsedMs: 75,
    });
    expect(within(overviewPanel).getByText('Computing analytics: 65 / 100')).toBeInTheDocument();
    const progressBar = within(overviewPanel).getByRole('progressbar', {
      name: 'Computing analytics progress',
    });
    expect(progressBar).toHaveAttribute('value', '65');
    expect(progressBar).toHaveAttribute('max', '100');

    fireEvent.click(within(overviewPanel).getByRole('button', { name: 'Cancel overview analytics' }));
    expect(api.cancelRepositoryOperation).toHaveBeenCalledWith(lastOverviewOpId, 'session-1');

    await act(async () => {
      overviewDeferred.reject({
        code: 'OperationCancelled',
        message: 'The repository operation was cancelled.',
      });
      await Promise.resolve();
    });

    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    expect(
      within(overviewPanel).getByText('Analytics Computation Cancelled'),
    ).toBeInTheDocument();
    expect(
      within(overviewPanel).getByText('Overview analytics computation was cancelled before finishing.'),
    ).toBeInTheDocument();
    expect(analyticsCalls).toBe(1);

    fireEvent.click(within(overviewPanel).getByRole('button', { name: 'Retry' }));

    await waitFor(() => {
      expect(analyticsCalls).toBe(2);
      expect(within(overviewPanel).getByText('#1 Waiz')).toBeInTheDocument();
      expect(within(overviewPanel).getByText('waiz@example.com')).toBeInTheDocument();
    });
    expect(
      within(overviewPanel).queryByText('Analytics Computation Cancelled'),
    ).not.toBeInTheDocument();
  });

  it('keeps existing overview cards and shows progress/Cancel or cancelled Retry banner when refreshing RepositoryOverviewView analytics', () => {
    const onCancel = vi.fn();
    const onRetry = vi.fn();
    const summary = makeSummary();
    const references = makeReferences(summary.head.kind === 'attached' ? summary.head.oid : makeOid(1));
    const analytics = makeAnalytics();

    const { rerender } = render(
      <RepositoryOverviewView
        summary={summary}
        references={references}
        analytics={analytics}
        isLoading={true}
        error={null}
        isCancelled={false}
        operationProgress={{
          operationId: 'op-ov',
          operation: 'analytics',
          stage: 'computingAnalytics',
          processed: 30,
          total: 120,
          elapsedMs: 25,
        }}
        onRetry={onRetry}
        onCancel={onCancel}
        onNavigateView={vi.fn()}
      />,
    );

    expect(screen.getByText('Refreshing repository overview analytics...')).toBeInTheDocument();
    expect(screen.getByText('Computing analytics: 30 / 120')).toBeInTheDocument();
    expect(screen.getByText('#1 Waiz')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel overview analytics' }));
    expect(onCancel).toHaveBeenCalledTimes(1);

    rerender(
      <RepositoryOverviewView
        summary={summary}
        references={references}
        analytics={analytics}
        isLoading={false}
        error={null}
        isCancelled={true}
        operationProgress={null}
        onRetry={onRetry}
        onCancel={onCancel}
        onNavigateView={vi.fn()}
      />,
    );

    const statusBanner = screen.getByRole('status');
    expect(statusBanner).toHaveTextContent(
      'Analytics refresh was cancelled. Showing previously loaded analytics.',
    );
    expect(screen.getByText('#1 Waiz')).toBeInTheDocument();
    fireEvent.click(within(statusBanner).getByRole('button', { name: 'Retry' }));
    expect(onRetry).toHaveBeenCalledTimes(1);
  });
});
