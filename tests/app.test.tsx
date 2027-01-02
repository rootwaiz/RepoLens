import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '../src/app/App';
import type { RepoLensApi } from '../src/services/tauriClient';
import type {
  CacheClearResult,
  CommitDetail,
  CommitDiff,
  CommitGraph,
  CommitHistory,
  ContributorAnalytics,
  OpenedSessionDto,
  ReferenceComparison,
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

function createFixtureApi(overrides: Partial<RepoLensApi> = {}): RepoLensApi {
  const summary: RepositorySummary = {
    name: 'RepoLens',
    path: 'C:\\projects\\RepoLens',
    isBare: false,
    isEmpty: false,
    isShallow: false,
    head: {
      kind: 'attached',
      fullName: 'refs/heads/main',
      shorthand: 'main',
      oid: '1111111111111111111111111111111111111111',
    },
    localBranchCount: 2,
    remoteBranchCount: 1,
    tagCount: 1,
    visibleCommitCount: 3,
    historyTruncated: false,
    historyLimit: 2000,
  };

  const history: CommitHistory = {
    commits: [
      {
        oid: '1111111111111111111111111111111111111111',
        shortOid: '1111111',
        summary: 'Merge feature/graph into main',
        message: 'Merge feature/graph into main\n\nIncludes lane layout.',
        authorName: 'Waiz',
        authorEmail: 'waiz@example.com',
        authorTimestamp: 1_700_000_200,
        authorOffsetMinutes: 0,
        committerName: 'Waiz',
        committerEmail: 'waiz@example.com',
        committerTimestamp: 1_700_000_200,
        committerOffsetMinutes: 0,
        parentOids: [
          '2222222222222222222222222222222222222222',
          '3333333333333333333333333333333333333333',
        ],
        isRoot: false,
        isMerge: true,
        decorations: [
          {
            fullName: 'refs/heads/main',
            name: 'main',
            kind: 'localBranch',
            isHead: true,
          },
          {
            fullName: 'refs/tags/v0.1.0',
            name: 'v0.1.0',
            kind: 'tag',
            isHead: false,
          },
        ],
      },
      {
        oid: '2222222222222222222222222222222222222222',
        shortOid: '2222222',
        summary: 'Add core commit traversal',
        message: 'Add core commit traversal',
        authorName: 'Alice',
        authorEmail: 'alice@example.com',
        authorTimestamp: 1_700_000_100,
        authorOffsetMinutes: 60,
        committerName: 'Alice',
        committerEmail: 'alice@example.com',
        committerTimestamp: 1_700_000_100,
        committerOffsetMinutes: 60,
        parentOids: ['3333333333333333333333333333333333333333'],
        isRoot: false,
        isMerge: false,
        decorations: [],
      },
      {
        oid: '3333333333333333333333333333333333333333',
        shortOid: '3333333',
        summary: 'Initial repository scaffold',
        message: 'Initial repository scaffold',
        authorName: 'Waiz',
        authorEmail: 'waiz@example.com',
        authorTimestamp: 1_700_000_000,
        authorOffsetMinutes: 0,
        committerName: 'Waiz',
        committerEmail: 'waiz@example.com',
        committerTimestamp: 1_700_000_000,
        committerOffsetMinutes: 0,
        parentOids: [],
        isRoot: true,
        isMerge: false,
        decorations: [
          {
            fullName: 'refs/heads/feature/graph',
            name: 'feature/graph',
            kind: 'localBranch',
            isHead: false,
          },
        ],
      },
    ],
    visibleCommitCount: 3,
    historyTruncated: false,
    historyLimit: 2000,
    missingParentIds: [],
    isEmpty: false,
    references: {
      head: summary.head,
      localBranches: [
        {
          fullName: 'refs/heads/main',
          name: 'main',
          kind: 'localBranch',
          targetOid: '1111111111111111111111111111111111111111',
          isHead: true,
          isAnnotatedTag: false,
          tagMessage: null,
        },
        {
          fullName: 'refs/heads/feature/graph',
          name: 'feature/graph',
          kind: 'localBranch',
          targetOid: '3333333333333333333333333333333333333333',
          isHead: false,
          isAnnotatedTag: false,
          tagMessage: null,
        },
      ],
      remoteBranches: [
        {
          fullName: 'refs/remotes/origin/main',
          name: 'origin/main',
          kind: 'remoteBranch',
          targetOid: '1111111111111111111111111111111111111111',
          isHead: false,
          isAnnotatedTag: false,
          tagMessage: null,
        },
      ],
      tags: [
        {
          fullName: 'refs/tags/v0.1.0',
          name: 'v0.1.0',
          kind: 'tag',
          targetOid: '1111111111111111111111111111111111111111',
          isHead: false,
          isAnnotatedTag: true,
          tagMessage: 'v0.1.0 release',
        },
      ],
    },
  };

  const graph: CommitGraph = {
    nodes: [
      {
        oid: '1111111111111111111111111111111111111111',
        shortOid: '1111111',
        summary: 'Merge feature/graph into main',
        authorName: 'Waiz',
        authorTimestamp: 1_700_000_200,
        parentOids: [
          '2222222222222222222222222222222222222222',
          '3333333333333333333333333333333333333333',
        ],
        lane: 0,
        row: 0,
        isRoot: false,
        isMerge: true,
        hasMissingParents: false,
        decorations: history.commits[0]!.decorations,
      },
      {
        oid: '2222222222222222222222222222222222222222',
        shortOid: '2222222',
        summary: 'Add core commit traversal',
        authorName: 'Alice',
        authorTimestamp: 1_700_000_100,
        parentOids: ['3333333333333333333333333333333333333333'],
        lane: 0,
        row: 1,
        isRoot: false,
        isMerge: false,
        hasMissingParents: false,
        decorations: [],
      },
      {
        oid: '3333333333333333333333333333333333333333',
        shortOid: '3333333',
        summary: 'Initial repository scaffold',
        authorName: 'Waiz',
        authorTimestamp: 1_700_000_000,
        parentOids: [],
        lane: 0,
        row: 2,
        isRoot: true,
        isMerge: false,
        hasMissingParents: false,
        decorations: history.commits[2]!.decorations,
      },
    ],
    edges: [
      {
        fromOid: '1111111111111111111111111111111111111111',
        toOid: '2222222222222222222222222222222222222222',
        fromRow: 0,
        fromLane: 0,
        toRow: 1,
        toLane: 0,
        routeLane: 0,
        parentIndex: 0,
        isMergeEdge: false,
        isBoundary: false,
      },
      {
        fromOid: '1111111111111111111111111111111111111111',
        toOid: '3333333333333333333333333333333333333333',
        fromRow: 0,
        fromLane: 0,
        toRow: 2,
        toLane: 0,
        routeLane: 1,
        parentIndex: 1,
        isMergeEdge: true,
        isBoundary: false,
      },
      {
        fromOid: '2222222222222222222222222222222222222222',
        toOid: '3333333333333333333333333333333333333333',
        fromRow: 1,
        fromLane: 0,
        toRow: 2,
        toLane: 0,
        routeLane: 0,
        parentIndex: 0,
        isMergeEdge: false,
        isBoundary: false,
      },
    ],
    references: history.references,
    visibleCommitCount: 3,
    historyTruncated: false,
    historyLimit: 2000,
    missingParentIds: [],
    isEmpty: false,
    laneCount: 2,
  };

  return {
    pickRepositoryDirectory: vi.fn(async () => 'C:\\projects\\RepoLens'),
    openRepository: vi.fn(async () => ({
      sessionId: 'session-1',
      summary,
    })),
    closeRepository: vi.fn(async () => undefined),
    getRepositorySummary: vi.fn(async () => summary),
    getReferences: vi.fn(async () => history.references),
    getCommitHistory: vi.fn(async () => history),
    getCommitGraph: vi.fn(async () => graph),
    getCommitDetail: vi.fn(async (_sessionId: string, commitOid: string): Promise<CommitDetail> => {
      const found = history.commits.find((c) => c.oid === commitOid) ?? history.commits[0]!;
      return {
        ...found,
        comparisonMode: found.isRoot ? 'emptyTree' : found.isMerge ? 'firstParent' : 'parent',
        comparedParentOid: found.parentOids[0] ?? null,
        changedFileCount: 1,
        totalAdditions: 4,
        totalDeletions: 1,
        files: [
          {
            path: 'src/lib.rs',
            oldPath: null,
            status: 'modified',
            isBinary: false,
            additions: 4,
            deletions: 1,
          },
        ],
        statsTruncated: false,
        truncationReason: null,
      };
    }),
    getCommitDiff: vi.fn(async (_sessionId: string, commitOid: string): Promise<CommitDiff> => {
      const found = history.commits.find((c) => c.oid === commitOid) ?? history.commits[0]!;
      return {
        oid: found.oid,
        shortOid: found.shortOid,
        comparisonMode: found.isRoot ? 'emptyTree' : found.isMerge ? 'firstParent' : 'parent',
        comparedParentOid: found.parentOids[0] ?? null,
        totalChangedFiles: 1,
        totalAdditions: 4,
        totalDeletions: 1,
        files: [
          {
            path: 'src/lib.rs',
            oldPath: null,
            status: 'modified',
            isBinary: false,
            additions: 4,
            deletions: 1,
            hunks: [
              {
                header: '@@ -1,2 +1,5 @@',
                oldStart: 1,
                oldLines: 2,
                newStart: 1,
                newLines: 5,
                lines: [
                  { kind: 'context', oldLineNo: 1, newLineNo: 1, content: 'pub fn init() {}' },
                  { kind: 'deleted', oldLineNo: 2, newLineNo: null, content: '// old' },
                  { kind: 'added', oldLineNo: null, newLineNo: 2, content: '// new' },
                ],
              },
            ],
            truncated: false,
            truncationReason: null,
          },
        ],
        isEmpty: false,
        truncated: false,
        truncationReason: null,
      };
    }),
    compareReferences: vi.fn(
      async (_sessionId: string, baseRef: string, targetRef: string): Promise<ReferenceComparison> => ({
        baseRef,
        targetRef,
        baseOid: history.commits[0]?.oid ?? '',
        targetOid: history.commits[2]?.oid ?? '',
        mergeBaseOid: history.commits[2]?.oid ?? null,
        aheadCount: 0,
        behindCount: 2,
        aheadCommits: [],
        behindCommits: history.commits.slice(0, 2),
        aheadTruncated: false,
        behindTruncated: false,
        changedFileCount: 1,
        totalAdditions: 10,
        totalDeletions: 2,
        files: [
          {
            path: 'README.md',
            oldPath: null,
            status: 'modified',
            isBinary: false,
            additions: 10,
            deletions: 2,
          },
        ],
        filesTruncated: false,
        truncationReason: null,
        isIdentical: false,
      }),
    ),
    getContributorAnalytics: vi.fn(
      async (): Promise<ContributorAnalytics> => ({
        overview: {
          name: summary.name,
          path: summary.path,
          head: summary.head,
          isBare: summary.isBare,
          isEmpty: summary.isEmpty,
          isShallow: summary.isShallow,
          localBranchCount: summary.localBranchCount,
          remoteBranchCount: summary.remoteBranchCount,
          tagCount: summary.tagCount,
          visibleCommitCount: summary.visibleCommitCount,
          contributorCount: 2,
          historyTruncated: summary.historyTruncated,
          isPartial: summary.historyTruncated,
          latestCommitTimestamp: 1_700_000_200,
          earliestVisibleTimestamp: 1_700_000_000,
          activeDaysCount: 1,
        },
        totalCommitsAnalyzed: summary.visibleCommitCount,
        historyTruncated: summary.historyTruncated,
        isPartial: summary.historyTruncated,
        lineStatsAvailable: true,
        lineStatsCommitsAnalyzed: summary.visibleCommitCount,
        lineStatsTruncated: false,
        totalAdditions: 12,
        totalDeletions: 3,
        contributorCount: 2,
        contributors: [
          {
            identityKey: 'waiz@example.com',
            displayName: 'Waiz',
            email: 'waiz@example.com',
            commitCount: 2,
            sharePercent: 66.7,
            additions: 8,
            deletions: 2,
            firstCommitTimestamp: 1_700_000_000,
            lastCommitTimestamp: 1_700_000_200,
          },
          {
            identityKey: 'alice@example.com',
            displayName: 'Alice',
            email: 'alice@example.com',
            commitCount: 1,
            sharePercent: 33.3,
            additions: 4,
            deletions: 1,
            firstCommitTimestamp: 1_700_000_100,
            lastCommitTimestamp: 1_700_000_100,
          },
        ],
        mostActiveContributors: [],
        activityByDay: [
          { period: '2023-11-14', commitCount: 3, additions: 12, deletions: 3 },
        ],
        activityByMonth: [
          { period: '2023-11', commitCount: 3, additions: 12, deletions: 3 },
        ],
      }),
    ),
    getCacheStatus: vi.fn(
      async (): Promise<RepositoryCacheStatus> => ({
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
        lastHistorySource: null,
        lastAnalyticsSource: null,
        lastError: null,
      }),
    ),
    clearRepositoryCache: vi.fn(
      async (): Promise<CacheClearResult> => ({
        clearedHistoryEntries: 0,
        clearedAnalyticsEntries: 0,
        clearedRepositories: 0,
        status: {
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
          lastHistorySource: null,
          lastAnalyticsSource: null,
          lastError: null,
        },
      }),
    ),
    ...overrides,
  };
}

describe('RepoLens Phase 1 UI', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  it('renders the welcome screen with empty recent repositories state', () => {
    const api = createFixtureApi();
    render(<App api={api} />);

    expect(screen.getByRole('heading', { name: 'RepoLens' })).toBeInTheDocument();
    expect(screen.getByText(/See the history behind your code\./i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Open Local Repository/i })).toBeInTheDocument();
    expect(screen.getByText(/No repositories opened yet/i)).toBeInTheDocument();
  });

  it('displays structured error banner when opening an invalid repository path', async () => {
    const api = createFixtureApi({
      openRepository: vi.fn(async () => {
        throw {
          code: 'InvalidRepository',
          message: 'No Git repository was found at or above the selected directory.',
        };
      }),
    });

    render(<App api={api} />);
    const input = screen.getByLabelText(/Or enter a repository path/i);
    fireEvent.change(input, { target: { value: 'C:\\not-a-repo' } });
    fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('InvalidRepository');
    expect(alert).toHaveTextContent('No Git repository was found');

    fireEvent.click(screen.getByRole('button', { name: 'Dismiss error' }));
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('closes newly registered session if initial getCommitHistory fails', async () => {
    const api = createFixtureApi({
      getCommitHistory: vi.fn(async () => {
        throw {
          code: 'InternalError',
          message: 'Simulated history failure',
        };
      }),
    });

    render(<App api={api} />);
    fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
      target: { value: 'C:\\projects\\RepoLens' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Simulated history failure');
    expect(api.closeRepository).toHaveBeenCalledWith('session-1');
  });

  it('opens a repository via directory picker, renders commits/refs, and supports search & selection', async () => {
    const api = createFixtureApi();
    render(<App api={api} />);

    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));

    await screen.findByRole('button', { name: 'Refresh repository' });

    expect(screen.getByText('HEAD: main')).toBeInTheDocument();
    expect(screen.getByText('Local Branches (2)')).toBeInTheDocument();
    expect(screen.getByText('Remote Branches (1)')).toBeInTheDocument();
    expect(screen.getByText('Tags (1)')).toBeInTheDocument();

    // First commit auto-selected in detail inspector with UTC offset timestamp
    expect(screen.getByText('1111111111111111111111111111111111111111')).toBeInTheDocument();
    expect(screen.getByText('Merge (2 parents)')).toBeInTheDocument();
    expect(screen.getAllByText(/\(UTC\+00:00\)/).length).toBeGreaterThan(0);

    // Click second commit in list (UTC+01:00 offset)
    fireEvent.click(screen.getByRole('button', { name: /Add core commit traversal/i }));
    expect(screen.getByText('2222222222222222222222222222222222222222')).toBeInTheDocument();
    expect(screen.getAllByText(/\(UTC\+01:00\)/).length).toBeGreaterThan(0);

    // Search filter narrows down commits
    const searchInput = screen.getByLabelText(/Search commits by message, author, or hash/i);
    fireEvent.change(searchInput, { target: { value: 'Initial repository' } });

    await waitFor(() => {
      expect(screen.getByText(/Showing 1 of 3 commits/i)).toBeInTheDocument();
    });

    // Merges only toggle removes non-merge initial commit -> empty filter state
    fireEvent.click(screen.getByLabelText('Merges only'));
    await waitFor(() => {
      expect(screen.getByText('No Matching Commits')).toBeInTheDocument();
    });
  });

  it('filters history by branch without redundant summary revwalk and supports Arrow/Home/End keyboard navigation', async () => {
    const api = createFixtureApi();
    render(<App api={api} />);

    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));
    const sidebar = await screen.findByRole('complementary', { name: 'References explorer' });

    const commitsList = screen.getByRole('list', { name: 'Commits' });
    fireEvent.keyDown(commitsList, { key: 'ArrowDown' });
    expect(screen.getByText('2222222222222222222222222222222222222222')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Add core commit traversal/i })).toHaveFocus();

    fireEvent.keyDown(commitsList, { key: 'End' });
    expect(screen.getByText('3333333333333333333333333333333333333333')).toBeInTheDocument();

    fireEvent.keyDown(commitsList, { key: 'Home' });
    expect(screen.getByText('1111111111111111111111111111111111111111')).toBeInTheDocument();

    fireEvent.click(within(sidebar).getByRole('button', { name: /feature\/graph/i }));

    await waitFor(() => {
      expect(api.getCommitHistory).toHaveBeenLastCalledWith('session-1', {
        limit: 2000,
        includeRemoteBranches: true,
        includeTags: true,
        referenceFilter: 'refs/heads/feature/graph',
      });
      expect(api.getCommitGraph).toHaveBeenLastCalledWith('session-1', {
        limit: 2000,
        includeRemoteBranches: true,
        includeTags: true,
        referenceFilter: 'refs/heads/feature/graph',
      });
    });

    // Filtering should not trigger a duplicate getRepositorySummary revwalk
    expect(api.getRepositorySummary).not.toHaveBeenCalled();
    expect(screen.getByText('Filtered Commits')).toBeInTheDocument();
    expect(screen.getByText('Ref: refs/heads/feature/graph')).toBeInTheDocument();
  });

  it('shows truncated history warning with boundary parent label accurately', async () => {
    const api = createFixtureApi({
      openRepository: vi.fn(
        async (): Promise<OpenedSessionDto> => ({
          sessionId: 'session-trunc',
          summary: {
            name: 'LargeRepo',
            path: 'C:\\projects\\LargeRepo',
            isBare: false,
            isEmpty: false,
            isShallow: false,
            head: {
              kind: 'detached',
              oid: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
            },
            localBranchCount: 1,
            remoteBranchCount: 0,
            tagCount: 0,
            visibleCommitCount: 1,
            historyTruncated: true,
            historyLimit: 1,
          },
        }),
      ),
      getCommitHistory: vi.fn(
        async (): Promise<CommitHistory> => ({
          commits: [
            {
              oid: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
              shortOid: 'aaaaaaa',
              summary: 'Tip commit at truncation boundary',
              message: 'Tip commit at truncation boundary',
              authorName: 'Waiz',
              authorEmail: 'waiz@example.com',
              authorTimestamp: 1_700_000_500,
              authorOffsetMinutes: 0,
              committerName: 'Waiz',
              committerEmail: 'waiz@example.com',
              committerTimestamp: 1_700_000_500,
              committerOffsetMinutes: 0,
              parentOids: ['bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb'],
              isRoot: false,
              isMerge: false,
              decorations: [],
            },
          ],
          visibleCommitCount: 1,
          historyTruncated: true,
          historyLimit: 1,
          missingParentIds: ['bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb'],
          isEmpty: false,
          references: {
            head: { kind: 'detached', oid: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' },
            localBranches: [],
            remoteBranches: [],
            tags: [],
          },
        }),
      ),
      getCommitGraph: vi.fn(
        async (): Promise<CommitGraph> => ({
          nodes: [
            {
              oid: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
              shortOid: 'aaaaaaa',
              summary: 'Tip commit at truncation boundary',
              authorName: 'Waiz',
              authorTimestamp: 1_700_000_500,
              parentOids: ['bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb'],
              lane: 0,
              row: 0,
              isRoot: false,
              isMerge: false,
              hasMissingParents: true,
              decorations: [],
            },
          ],
          edges: [
            {
              fromOid: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
              toOid: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
              fromRow: 0,
              fromLane: 0,
              toRow: null,
              toLane: null,
              routeLane: 0,
              parentIndex: 0,
              isMergeEdge: false,
              isBoundary: true,
            },
          ],
          references: {
            head: { kind: 'detached', oid: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' },
            localBranches: [],
            remoteBranches: [],
            tags: [],
          },
          visibleCommitCount: 1,
          historyTruncated: true,
          historyLimit: 1,
          missingParentIds: ['bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb'],
          isEmpty: false,
          laneCount: 1,
        }),
      ),
    });

    render(<App api={api} />);
    fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
      target: { value: 'C:\\projects\\LargeRepo' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));

    expect(await screen.findByText(/History Truncated \(1\)/i)).toBeInTheDocument();
    expect(screen.getByText(/Visible Commits \(partial\)/i)).toBeInTheDocument();
    expect(screen.getByText(/1 boundary parent commit not loaded/i)).toBeInTheDocument();
    expect(screen.getByText(/\(outside history limit\)/i)).toBeInTheDocument();
  });

  it('shows empty unborn repository state accurately', async () => {
    const api = createFixtureApi({
      openRepository: vi.fn(
        async (): Promise<OpenedSessionDto> => ({
          sessionId: 'session-empty',
          summary: {
            name: 'EmptyRepo',
            path: 'C:\\projects\\EmptyRepo',
            isBare: false,
            isEmpty: true,
            isShallow: false,
            head: { kind: 'unborn', branchName: 'main' },
            localBranchCount: 0,
            remoteBranchCount: 0,
            tagCount: 0,
            visibleCommitCount: 0,
            historyTruncated: false,
            historyLimit: 2000,
          },
        }),
      ),
      getCommitHistory: vi.fn(
        async (): Promise<CommitHistory> => ({
          commits: [],
          visibleCommitCount: 0,
          historyTruncated: false,
          historyLimit: 2000,
          missingParentIds: [],
          isEmpty: true,
          references: {
            head: { kind: 'unborn', branchName: 'main' },
            localBranches: [],
            remoteBranches: [],
            tags: [],
          },
        }),
      ),
      getCommitGraph: vi.fn(
        async (): Promise<CommitGraph> => ({
          nodes: [],
          edges: [],
          references: {
            head: { kind: 'unborn', branchName: 'main' },
            localBranches: [],
            remoteBranches: [],
            tags: [],
          },
          visibleCommitCount: 0,
          historyTruncated: false,
          historyLimit: 2000,
          missingParentIds: [],
          isEmpty: true,
          laneCount: 0,
        }),
      ),
    });

    render(<App api={api} />);
    fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
      target: { value: 'C:\\projects\\EmptyRepo' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));

    expect(await screen.findByText('Empty Repository')).toBeInTheDocument();
    expect(screen.getByText(/unborn branch "main"/i)).toBeInTheDocument();
  });

  it('supports multiple open repository sessions, isolates tab search state, and closes tabs cleanly', async () => {
    let callCount = 0;
    const openMock = vi.fn(async (path: string): Promise<OpenedSessionDto> => {
      callCount += 1;
      return {
        sessionId: `session-${callCount}`,
        summary: {
          name: path.endsWith('RepoA') ? 'RepoA' : 'RepoB',
          path,
          isBare: false,
          isEmpty: false,
          isShallow: false,
          head: {
            kind: 'attached',
            fullName: 'refs/heads/main',
            shorthand: 'main',
            oid: '1111111111111111111111111111111111111111',
          },
          localBranchCount: 1,
          remoteBranchCount: 0,
          tagCount: 0,
          visibleCommitCount: 3,
          historyTruncated: false,
          historyLimit: 2000,
        },
      };
    });

    const api = createFixtureApi({ openRepository: openMock });
    render(<App api={api} />);

    // Open RepoA and enter a search filter
    fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
      target: { value: 'C:\\repos\\RepoA' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));
    await screen.findByRole('heading', { name: 'RepoA' });

    const searchA = screen.getByLabelText(/Search commits by message, author, or hash/i);
    fireEvent.change(searchA, { target: { value: 'Initial' } });
    expect(searchA).toHaveValue('Initial');

    // Open RepoB -> search input must start clean (not bleed from RepoA)
    fireEvent.click(screen.getByRole('button', { name: /Open Another/i }));
    fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
      target: { value: 'C:\\repos\\RepoB' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));
    await screen.findByRole('heading', { name: 'RepoB' });

    expect(screen.getByLabelText(/Search commits by message, author, or hash/i)).toHaveValue('');

    // Switch back to RepoA tab
    fireEvent.click(screen.getByRole('button', { name: 'RepoA' }));
    expect(screen.getByRole('heading', { name: 'RepoA' })).toBeInTheDocument();

    // Close RepoA tab -> invokes closeRepository and switches to RepoB
    fireEvent.click(screen.getByRole('button', { name: 'Close RepoA' }));
    await waitFor(() => {
      expect(api.closeRepository).toHaveBeenCalledWith('session-1');
      expect(screen.getByRole('heading', { name: 'RepoB' })).toBeInTheDocument();
    });
  });

  it('navigates cleanly between History, Overview, Compare, and Analytics views and loads Phase 3 data', async () => {
    const api = createFixtureApi();
    render(<App api={api} />);

    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));
    await screen.findByRole('button', { name: 'Refresh repository' });

    // Commit detail & diff load for initially selected commit
    await waitFor(() => {
      expect(api.getCommitDetail).toHaveBeenCalledWith(
        'session-1',
        '1111111111111111111111111111111111111111',
      );
      expect(api.getCommitDiff).toHaveBeenCalledWith(
        'session-1',
        '1111111111111111111111111111111111111111',
      );
    });
    expect(screen.getByText(/Comparing merge commit against first parent/i)).toBeInTheDocument();

    const viewTabs = screen.getByRole('tablist', { name: 'Repository views' });

    // Switch to Overview -> fetches analytics once
    fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Overview' }));
    expect(await screen.findByRole('region', { name: 'Repository overview' })).toBeInTheDocument();
    await waitFor(() => {
      expect(api.getContributorAnalytics).toHaveBeenCalledTimes(1);
    });

    // Switch to Analytics -> reuses cached analytics
    fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Analytics' }));
    expect(await screen.findByRole('region', { name: 'Contributor analytics' })).toBeInTheDocument();
    expect(screen.getByText('waiz@example.com')).toBeInTheDocument();

    // Switch to Compare and run compare_references
    fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Compare' }));
    expect(await screen.findByRole('region', { name: 'Branch comparison' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /^Compare$/i }));

    await waitFor(() => {
      expect(api.compareReferences).toHaveBeenCalledWith(
        'session-1',
        'refs/heads/main',
        'refs/heads/feature/graph',
      );
    });
    expect(await screen.findByText('Behind Commits (2)')).toBeInTheDocument();
  });

  it('discards stale analytics response when History Limit changes while getContributorAnalytics is pending', async () => {
    const firstAnalytics = createDeferred<ContributorAnalytics>();
    const secondAnalytics = createDeferred<ContributorAnalytics>();
    const baseApi = createFixtureApi();
    const baseAnalyticsResult = await baseApi.getContributorAnalytics('session-1');

    const stale2000Analytics: ContributorAnalytics = {
      ...baseAnalyticsResult,
      contributors: [
        {
          identityKey: 'stale@example.com',
          displayName: 'Stale Limit 2000 Author',
          email: 'stale@example.com',
          commitCount: 99,
          sharePercent: 100,
          additions: 500,
          deletions: 100,
          firstCommitTimestamp: 1_700_000_000,
          lastCommitTimestamp: 1_700_000_200,
        },
      ],
      contributorCount: 1,
      totalCommitsAnalyzed: 99,
    };

    const fresh500Analytics: ContributorAnalytics = {
      ...baseAnalyticsResult,
      contributors: [
        {
          identityKey: 'fresh500@example.com',
          displayName: 'Fresh Limit 500 Author',
          email: 'fresh500@example.com',
          commitCount: 5,
          sharePercent: 100,
          additions: 20,
          deletions: 4,
          firstCommitTimestamp: 1_700_000_000,
          lastCommitTimestamp: 1_700_000_200,
        },
      ],
      contributorCount: 1,
      totalCommitsAnalyzed: 5,
    };

    let analyticsCallCount = 0;
    const api = createFixtureApi({
      getContributorAnalytics: vi.fn(async () => {
        analyticsCallCount += 1;
        return analyticsCallCount === 1 ? firstAnalytics.promise : secondAnalytics.promise;
      }),
    });

    render(<App api={api} />);

    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));
    await screen.findByRole('button', { name: 'Refresh repository' });

    const viewTabs = screen.getByRole('tablist', { name: 'Repository views' });
    fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Analytics' }));
    expect(await screen.findByRole('region', { name: 'Contributor analytics' })).toBeInTheDocument();

    await waitFor(() => {
      expect(api.getContributorAnalytics).toHaveBeenCalledTimes(1);
    });
    expect(api.getContributorAnalytics).toHaveBeenLastCalledWith('session-1', {
      limit: 2000,
      includeRemoteBranches: true,
      includeTags: true,
      includeLineStats: true,
    });
    expect(
      screen.getByText('Analyzing contributor commits and activity timelines...'),
    ).toBeInTheDocument();

    // Change History Limit while the initial 2000-limit analytics call is still pending
    fireEvent.change(screen.getByLabelText('History Limit'), { target: { value: '500' } });

    await waitFor(() => {
      expect(api.getContributorAnalytics).toHaveBeenCalledTimes(2);
    });
    expect(api.getContributorAnalytics).toHaveBeenLastCalledWith('session-1', {
      limit: 500,
      includeRemoteBranches: true,
      includeTags: true,
      includeLineStats: true,
    });

    // Resolve the stale 2000-limit response first -> must be discarded
    await act(async () => {
      firstAnalytics.resolve(stale2000Analytics);
      await Promise.resolve();
    });

    expect(screen.queryByText('stale@example.com')).not.toBeInTheDocument();
    expect(screen.queryByText('Stale Limit 2000 Author')).not.toBeInTheDocument();
    expect(
      screen.getByText('Analyzing contributor commits and activity timelines...'),
    ).toBeInTheDocument();

    // Resolve the new 500-limit response -> must be delivered cleanly
    await act(async () => {
      secondAnalytics.resolve(fresh500Analytics);
      await Promise.resolve();
    });

    expect(await screen.findByText('fresh500@example.com')).toBeInTheDocument();
    expect(screen.getByText('Fresh Limit 500 Author')).toBeInTheDocument();
    expect(screen.queryByText('stale@example.com')).not.toBeInTheDocument();
  });

  it('cleans up loading state without stale results when closing a tab during in-flight compareReferences', async () => {
    const compareDeferred = createDeferred<ReferenceComparison>();
    const baseApi = createFixtureApi();
    const baseComparison = await baseApi.compareReferences(
      'session-1',
      'refs/heads/main',
      'refs/heads/feature/graph',
    );

    const api = createFixtureApi({
      compareReferences: vi.fn(() => compareDeferred.promise),
    });

    render(<App api={api} />);

    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));
    await screen.findByRole('button', { name: 'Refresh repository' });

    const viewTabs = screen.getByRole('tablist', { name: 'Repository views' });
    fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Compare' }));
    expect(await screen.findByRole('region', { name: 'Branch comparison' })).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /^Compare$/i }));
    expect(screen.getByRole('button', { name: /Comparing\.\.\./i })).toBeDisabled();
    expect(
      screen.getByText('Comparing refs/heads/main against refs/heads/feature/graph...'),
    ).toBeInTheDocument();

    // Close the active tab while compareReferences is still pending
    fireEvent.click(screen.getByRole('button', { name: 'Close RepoLens' }));
    await screen.findByRole('button', { name: /Open Local Repository/i });
    expect(api.closeRepository).toHaveBeenCalledWith('session-1');

    // Re-open the repository (reusing session-1) while the old compare is still pending
    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));
    await screen.findByRole('button', { name: 'Refresh repository' });

    const reopenedTabs = screen.getByRole('tablist', { name: 'Repository views' });
    fireEvent.click(within(reopenedTabs).getByRole('tab', { name: 'Compare' }));
    expect(await screen.findByRole('region', { name: 'Branch comparison' })).toBeInTheDocument();

    // Must not carry over stale Comparing... loading state from the closed tab
    expect(screen.getByRole('button', { name: /^Compare$/i })).toBeEnabled();
    expect(screen.queryByRole('button', { name: /Comparing\.\.\./i })).not.toBeInTheDocument();

    // Resolving the stale pre-close compare promise must not populate the reopened session
    await act(async () => {
      compareDeferred.resolve(baseComparison);
      await Promise.resolve();
    });

    expect(screen.queryByText('Behind Commits (2)')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: /^Compare$/i })).toBeEnabled();
  });

  it('cleans up refreshing state without stale updates when closing a tab during in-flight reloadSession', async () => {
    const refreshHistoryDeferred = createDeferred<CommitHistory>();
    const baseApi = createFixtureApi();
    const baseHistory = await baseApi.getCommitHistory('session-1');
    const staleReloadHistory: CommitHistory = {
      ...baseHistory,
      commits: baseHistory.commits.map((commit, index) =>
        index === 0 ? { ...commit, summary: 'Stale Reloaded Commit' } : commit,
      ),
    };

    let historyCalls = 0;
    const api = createFixtureApi({
      getCommitHistory: vi.fn(async () => {
        historyCalls += 1;
        return historyCalls === 2 ? refreshHistoryDeferred.promise : baseHistory;
      }),
    });

    render(<App api={api} />);

    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));
    await screen.findByRole('button', { name: 'Refresh repository' });

    const refreshButton = screen.getByRole('button', { name: 'Refresh repository' });
    fireEvent.click(refreshButton);
    expect(refreshButton).toBeDisabled();
    expect(refreshButton).toHaveTextContent('Refreshing...');
    expect(screen.getByLabelText('History Limit')).toBeDisabled();

    // Close the active tab while reloadSession is still pending
    fireEvent.click(screen.getByRole('button', { name: 'Close RepoLens' }));
    await screen.findByRole('button', { name: /Open Local Repository/i });
    expect(api.closeRepository).toHaveBeenCalledWith('session-1');

    // Re-open the repository (reusing session-1) while the old reload is still pending
    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));
    await screen.findByRole('button', { name: 'Refresh repository' });

    const reopenedRefreshButton = screen.getByRole('button', { name: 'Refresh repository' });
    expect(reopenedRefreshButton).toBeEnabled();
    expect(reopenedRefreshButton).toHaveTextContent('Refresh');
    expect(screen.getByLabelText('History Limit')).toBeEnabled();

    // Resolving the stale pre-close reload promise must not overwrite history or alter loading state
    await act(async () => {
      refreshHistoryDeferred.resolve(staleReloadHistory);
      await Promise.resolve();
    });

    expect(screen.queryByText('Stale Reloaded Commit')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Refresh repository' })).toBeEnabled();
  });
});
