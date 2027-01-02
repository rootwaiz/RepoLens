import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '../src/app/App';
import { APP_VERSION } from '../src/app/version';
import { ContributorAnalyticsView } from '../src/features/analytics/ContributorAnalyticsView';
import { RepositoryOverviewView } from '../src/features/overview/RepositoryOverviewView';
import { CommitWorkspaceView } from '../src/features/repository/CommitWorkspaceView';
import { WelcomeView } from '../src/features/repository/WelcomeView';
import { WorkspaceHeader } from '../src/features/repository/WorkspaceHeader';
import type { RepoLensApi } from '../src/services/tauriClient';
import type {
  CacheClearResult,
  CommitDetail,
  CommitDiff,
  CommitGraph,
  CommitHistory,
  CommitSummary,
  ContributorAnalytics,
  OpenedSessionDto,
  ReferenceComparison,
  ReferencesSnapshot,
  RepositoryCacheStatus,
  RepositoryHotspots,
  RepositorySummary,
  TemporalCadence,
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

function makeReferences(headOid: string, featureOid = headOid): ReferencesSnapshot {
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
      {
        fullName: 'refs/heads/feature/v02',
        name: 'feature/v02',
        kind: 'localBranch',
        targetOid: featureOid,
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
        targetOid: headOid,
        isHead: false,
        isAnnotatedTag: false,
        tagMessage: null,
      },
    ],
    tags: [
      {
        fullName: 'refs/tags/v0.2.0',
        name: 'v0.2.0',
        kind: 'tag',
        targetOid: headOid,
        isHead: false,
        isAnnotatedTag: true,
        tagMessage: 'v0.2.0 release',
      },
    ],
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
    localBranchCount: 2,
    remoteBranchCount: 1,
    tagCount: 1,
    visibleCommitCount: 3,
    historyTruncated: false,
    historyLimit: 2000,
    ...overrides,
  };
}

function makeCacheStatus(overrides: Partial<RepositoryCacheStatus> = {}): RepositoryCacheStatus {
  return {
    cacheAvailable: true,
    schemaVersion: 1,
    repositoryCached: true,
    historyEntryCount: 2,
    analyticsEntryCount: 1,
    repositoryCacheBytes: 1536,
    totalCacheEntries: 4,
    totalCacheBytes: 2_097_152,
    maxCacheBytes: 67_108_864,
    lastCachedAt: 1_700_000_000,
    lastHistorySource: 'sqliteCache',
    lastAnalyticsSource: 'sqliteCache',
    lastError: null,
    ...overrides,
  };
}

function makeCadence(overrides: Partial<TemporalCadence> = {}): TemporalCadence {
  const labels = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'] as const;
  const matrix: number[][] = Array.from({ length: 7 }, () =>
    Array.from({ length: 24 }, () => 0),
  );

  // Populate representative UTC cadence buckets
  matrix[0]![0] = 1; // Mon 00:00 UTC
  matrix[1]![12] = 3; // Tue 12:00 UTC
  matrix[2]![9] = 8; // Wed 09:00 UTC (peak)
  matrix[2]![10] = 2; // Wed 10:00 UTC
  matrix[4]![18] = 4; // Fri 18:00 UTC
  matrix[5]![21] = 2; // Sat 21:00 UTC

  const byWeekday = labels.map((label, weekday) => ({
    weekday,
    label,
    commitCount: matrix[weekday]!.reduce((sum, count) => sum + count, 0),
  }));

  const byHour = Array.from({ length: 24 }, (_, hour) => ({
    hour,
    commitCount: matrix.reduce((sum, row) => sum + (row[hour] ?? 0), 0),
  }));

  return {
    byWeekday,
    byHour,
    weekdayHourMatrix: matrix,
    peakWeekday: 'Wed',
    peakHourUtc: 9,
    ...overrides,
  };
}

function makeHotspots(overrides: Partial<RepositoryHotspots> = {}): RepositoryHotspots {
  return {
    available: true,
    commitsAnalyzed: 500,
    truncated: true,
    files: [
      {
        path: 'src/cache/sqlite.rs',
        touchCount: 14,
        additions: 420,
        deletions: 65,
        lastTouchedTimestamp: 1_700_050_000,
      },
      {
        path: 'Makefile',
        touchCount: 5,
        additions: 30,
        deletions: 10,
        lastTouchedTimestamp: 1_700_040_000,
      },
      {
        path: 'src/app/App.tsx',
        touchCount: 4,
        additions: 110,
        deletions: 25,
        lastTouchedTimestamp: 1_700_030_000,
      },
      {
        path: 'README.md',
        touchCount: 2,
        additions: 18,
        deletions: 4,
        lastTouchedTimestamp: 1_700_020_000,
      },
    ],
    extensions: [
      {
        extension: 'rs',
        touchCount: 18,
        distinctFileCount: 4,
        additions: 510,
        deletions: 80,
      },
      {
        extension: '(no ext)',
        touchCount: 6,
        distinctFileCount: 2,
        additions: 40,
        deletions: 12,
      },
      {
        extension: 'tsx',
        touchCount: 4,
        distinctFileCount: 2,
        additions: 110,
        deletions: 25,
      },
      {
        extension: 'md',
        touchCount: 2,
        distinctFileCount: 1,
        additions: 18,
        deletions: 4,
      },
    ],
    ...overrides,
  };
}

function makeAnalytics(overrides: Partial<ContributorAnalytics> = {}): ContributorAnalytics {
  const contributors = [
    {
      identityKey: 'waiz@example.com',
      displayName: 'Waiz',
      email: 'waiz@example.com',
      commitCount: 15,
      sharePercent: 75,
      additions: 500,
      deletions: 90,
      firstCommitTimestamp: 1_700_000_000,
      lastCommitTimestamp: 1_700_200_000,
    },
    {
      identityKey: 'alice@example.com',
      displayName: 'Alice',
      email: 'alice@example.com',
      commitCount: 5,
      sharePercent: 25,
      additions: 160,
      deletions: 31,
      firstCommitTimestamp: 1_700_050_000,
      lastCommitTimestamp: 1_700_180_000,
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
      localBranchCount: 2,
      remoteBranchCount: 1,
      tagCount: 1,
      visibleCommitCount: 20,
      contributorCount: 2,
      historyTruncated: false,
      isPartial: false,
      latestCommitTimestamp: 1_700_200_000,
      earliestVisibleTimestamp: 1_700_000_000,
      activeDaysCount: 5,
    },
    totalCommitsAnalyzed: 20,
    historyTruncated: false,
    isPartial: false,
    lineStatsAvailable: true,
    lineStatsCommitsAnalyzed: 20,
    lineStatsTruncated: false,
    totalAdditions: 660,
    totalDeletions: 121,
    contributorCount: 2,
    contributors,
    mostActiveContributors: contributors,
    activityByDay: [{ period: '2023-11-14', commitCount: 20, additions: 660, deletions: 121 }],
    activityByMonth: [{ period: '2023-11', commitCount: 20, additions: 660, deletions: 121 }],
    cadence: makeCadence(),
    hotspots: makeHotspots(),
    cacheHit: false,
    ...overrides,
  };
}

function createV02FixtureApi(overrides: Partial<RepoLensApi> = {}): RepoLensApi {
  const c1 = makeCommit(1, {
    summary: 'Head commit',
    parentOids: [makeOid(2)],
    decorations: [
      {
        fullName: 'refs/heads/main',
        name: 'main',
        kind: 'localBranch',
        isHead: true,
      },
    ],
  });
  const c2 = makeCommit(2, {
    summary: 'Middle commit',
    parentOids: [makeOid(3)],
  });
  const c3 = makeCommit(3, {
    summary: 'Root commit',
    parentOids: [],
    isRoot: true,
  });

  const commits = [c1, c2, c3];
  const references = makeReferences(c1.oid, c2.oid);
  const summary = makeSummary({
    head: references.head,
    visibleCommitCount: commits.length,
  });
  const history: CommitHistory = {
    commits,
    visibleCommitCount: commits.length,
    historyTruncated: false,
    historyLimit: 2000,
    offset: 0,
    hasMore: false,
    nextOffset: null,
    cacheHit: true,
    missingParentIds: [],
    isEmpty: false,
    references,
  };
  const graph = makeGraphFromCommits(commits, references, { cacheHit: true });
  const cacheStatus = makeCacheStatus();
  const analytics = makeAnalytics({ cacheHit: true });

  return {
    pickRepositoryDirectory: vi.fn(async () => 'C:\\projects\\RepoLens'),
    openRepository: vi.fn(
      async (): Promise<OpenedSessionDto> => ({
        sessionId: 'session-1',
        summary,
      }),
    ),
    closeRepository: vi.fn(async () => undefined),
    getRepositorySummary: vi.fn(async () => summary),
    getReferences: vi.fn(async () => references),
    getCommitHistory: vi.fn(async () => history),
    getCommitGraph: vi.fn(async () => graph),
    getCommitDetail: vi.fn(async (_sessionId: string, commitOid: string): Promise<CommitDetail> => {
      const found = commits.find((c) => c.oid === commitOid) ?? c1;
      return {
        ...found,
        comparisonMode: found.isRoot ? 'emptyTree' : 'parent',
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
      const found = commits.find((c) => c.oid === commitOid) ?? c1;
      return {
        oid: found.oid,
        shortOid: found.shortOid,
        comparisonMode: found.isRoot ? 'emptyTree' : 'parent',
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
            hunks: [],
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
        baseOid: c1.oid,
        targetOid: c2.oid,
        mergeBaseOid: c3.oid,
        aheadCount: 0,
        behindCount: 1,
        aheadCommits: [],
        behindCommits: [c1],
        aheadTruncated: false,
        behindTruncated: false,
        changedFileCount: 1,
        totalAdditions: 4,
        totalDeletions: 1,
        files: [],
        filesTruncated: false,
        truncationReason: null,
        isIdentical: false,
      }),
    ),
    getContributorAnalytics: vi.fn(async () => analytics),
    getCacheStatus: vi.fn(async () => cacheStatus),
    clearRepositoryCache: vi.fn(
      async (): Promise<CacheClearResult> => ({
        clearedHistoryEntries: 2,
        clearedAnalyticsEntries: 1,
        clearedRepositories: 1,
        status: makeCacheStatus({
          repositoryCached: false,
          historyEntryCount: 0,
          analyticsEntryCount: 0,
          repositoryCacheBytes: 0,
          totalCacheEntries: 0,
          totalCacheBytes: 0,
          lastCachedAt: null,
        }),
      }),
    ),
    ...overrides,
  };
}

function assertNoRawOsCachePaths(container: HTMLElement) {
  const text = `${container.textContent ?? ''} ${container.innerHTML}`;
  expect(text).not.toMatch(/C:\\Users\\/i);
  expect(text).not.toMatch(/\/Users\//);
  expect(text).not.toMatch(/\/home\//);
  expect(text).not.toMatch(/AppData/i);
  expect(text).not.toMatch(/\.sqlite3/i);
}

async function openRepositoryInApp(api: RepoLensApi, path = 'C:\\projects\\RepoLens') {
  render(<App api={api} />);
  fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
    target: { value: path },
  });
  fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));
  await screen.findByRole('button', { name: 'Refresh repository' });
  // Ensure post-commit useEffect hooks (sessionsRef sync, initial inspection) and cache status have flushed
  await waitFor(() => {
    expect(api.getCommitDetail).toHaveBeenCalled();
    expect(api.getCacheStatus).toHaveBeenCalled();
  });
}

describe('RepoLens v0.2.0 Frontend Features', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  describe('1. Cache status & controls (WorkspaceHeader, RepositoryOverviewView, App)', () => {
    it('displays SQLite Cache, Live, and Cache Fallback badges with entry/byte metadata and zero raw OS paths in WorkspaceHeader', () => {
      const summary = makeSummary();
      const onForceRefresh = vi.fn();
      const onClearCache = vi.fn();

      const { rerender } = render(
        <WorkspaceHeader
          summary={summary}
          visibleCommitCount={3}
          historyTruncated={false}
          isFiltered={false}
          selectedReference={null}
          historyLimit={2000}
          isRefreshing={false}
          cacheStatus={makeCacheStatus({
            cacheAvailable: true,
            lastHistorySource: 'sqliteCache',
            historyEntryCount: 2,
            analyticsEntryCount: 1,
            repositoryCacheBytes: 1536,
            totalCacheEntries: 4,
            totalCacheBytes: 2_097_152,
          })}
          onChangeHistoryLimit={vi.fn()}
          onRefresh={vi.fn()}
          onForceRefresh={onForceRefresh}
          onClearCache={onClearCache}
        />,
      );

      const cacheGroup = screen.getByRole('group', { name: 'Local cache controls' });
      const headerVersionBadge = screen.getByLabelText(`Version ${APP_VERSION}`);
      expect(headerVersionBadge).toHaveTextContent(`v${APP_VERSION}`);
      expect(within(cacheGroup).getByText('SQLite Cache')).toBeInTheDocument();
      const cachedBadge = within(cacheGroup).getByText('SQLite Cache').closest('span.badge');
      expect(cachedBadge).toHaveAttribute(
        'title',
        expect.stringContaining('3 repo entries (1.5 KB), 4 total (2.0 MB)'),
      );
      expect(cachedBadge).toHaveAttribute(
        'title',
        expect.stringMatching(/unencrypted.*OS local app cache.*never inside the Git repo/i),
      );
      expect(cachedBadge).toHaveAttribute(
        'title',
        expect.stringMatching(/live Git recomputation on demand/i),
      );
      assertNoRawOsCachePaths(cacheGroup);

      rerender(
        <WorkspaceHeader
          summary={summary}
          visibleCommitCount={3}
          historyTruncated={false}
          isFiltered={false}
          selectedReference={null}
          historyLimit={2000}
          isRefreshing={false}
          cacheStatus={makeCacheStatus({
            cacheAvailable: true,
            lastHistorySource: 'live',
            historyEntryCount: 1,
            analyticsEntryCount: 0,
            repositoryCacheBytes: 512,
            totalCacheEntries: 1,
            totalCacheBytes: 512,
          })}
          onChangeHistoryLimit={vi.fn()}
          onRefresh={vi.fn()}
          onForceRefresh={onForceRefresh}
          onClearCache={onClearCache}
        />,
      );

      expect(within(cacheGroup).getByText('Live')).toBeInTheDocument();
      const liveBadge = within(cacheGroup).getByText('Live').closest('span.badge');
      expect(liveBadge).toHaveAttribute(
        'title',
        expect.stringContaining('1 repo entries (512 B), 1 total (512 B)'),
      );
      expect(liveBadge).toHaveAttribute(
        'title',
        expect.stringMatching(/unencrypted.*live Git recomputation on demand/i),
      );
      assertNoRawOsCachePaths(cacheGroup);

      rerender(
        <WorkspaceHeader
          summary={summary}
          visibleCommitCount={3}
          historyTruncated={false}
          isFiltered={false}
          selectedReference={null}
          historyLimit={2000}
          isRefreshing={false}
          cacheStatus={makeCacheStatus({
            cacheAvailable: false,
            lastHistorySource: 'unavailable',
          })}
          onChangeHistoryLimit={vi.fn()}
          onRefresh={vi.fn()}
          onForceRefresh={onForceRefresh}
          onClearCache={onClearCache}
        />,
      );

      expect(within(cacheGroup).getByText('Cache Fallback')).toBeInTheDocument();
      const fallbackBadge = within(cacheGroup).getByText('Cache Fallback').closest('span.badge');
      expect(fallbackBadge).toHaveAttribute(
        'title',
        expect.stringMatching(/unencrypted.*live Git recomputation on demand/i),
      );
      assertNoRawOsCachePaths(cacheGroup);

      fireEvent.click(within(cacheGroup).getByRole('button', { name: 'Bypass Cache' }));
      expect(onForceRefresh).toHaveBeenCalledTimes(1);

      fireEvent.click(within(cacheGroup).getByRole('button', { name: 'Clear Cache' }));
      expect(onClearCache).toHaveBeenCalledWith(false);
    });

    it('renders Local SQLite Cache panel in RepositoryOverviewView without raw OS paths and dispatches cache actions', () => {
      const onForceRefresh = vi.fn();
      const onClearCache = vi.fn();
      const headOid = makeOid(1);
      const references = makeReferences(headOid);

      const { rerender } = render(
        <RepositoryOverviewView
          summary={makeSummary()}
          references={references}
          analytics={makeAnalytics()}
          isLoading={false}
          error={null}
          onRetry={vi.fn()}
          onNavigateView={vi.fn()}
          cacheStatus={makeCacheStatus({
            cacheAvailable: true,
            schemaVersion: 1,
            historyEntryCount: 3,
            analyticsEntryCount: 2,
            repositoryCacheBytes: 2048,
            totalCacheEntries: 5,
            totalCacheBytes: 2_621_440,
            maxCacheBytes: 67_108_864,
            lastHistorySource: 'sqliteCache',
            lastAnalyticsSource: 'live',
            lastCachedAt: 1_700_000_000,
          })}
          onForceRefresh={onForceRefresh}
          onClearCache={onClearCache}
        />,
      );

      const overviewVersionBadge = screen.getByLabelText(`Version ${APP_VERSION}`);
      expect(overviewVersionBadge).toHaveTextContent(`v${APP_VERSION}`);

      const cachePanel = screen.getByRole('region', { name: 'Local SQLite Cache' });
      expect(within(cachePanel).getByText('Active')).toBeInTheDocument();
      expect(within(cachePanel).getByText('v1')).toBeInTheDocument();
      expect(within(cachePanel).getByText('3 history / 2 analytics')).toBeInTheDocument();
      expect(within(cachePanel).getByText('Total across cache: 5 entries')).toBeInTheDocument();
      expect(within(cachePanel).getByText('2.0 KB')).toBeInTheDocument();
      expect(within(cachePanel).getByText('Total: 2.50 MB / 64.0 MB')).toBeInTheDocument();
      expect(
        within(cachePanel).getByText('History: SQLite Cache · Analytics: Live'),
      ).toBeInTheDocument();
      expect(within(cachePanel).getByText('Cached: 2023-11-14 22:13 UTC')).toBeInTheDocument();
      expect(within(cachePanel).getByText(/unencrypted/i)).toBeInTheDocument();
      expect(
        within(cachePanel).getByText(
          /OS user's local application cache directory \(never inside the Git repository\)/i,
        ),
      ).toBeInTheDocument();
      expect(
        within(cachePanel).getByText(/triggers live recomputation from Git on demand/i),
      ).toBeInTheDocument();
      assertNoRawOsCachePaths(cachePanel);

      fireEvent.click(within(cachePanel).getByRole('button', { name: 'Bypass Cache Refresh' }));
      expect(onForceRefresh).toHaveBeenCalledTimes(1);

      fireEvent.click(within(cachePanel).getByRole('button', { name: 'Clear Repo Cache' }));
      expect(onClearCache).toHaveBeenNthCalledWith(1, false);

      fireEvent.click(within(cachePanel).getByRole('button', { name: 'Clear All Cache' }));
      expect(onClearCache).toHaveBeenNthCalledWith(2, true);

      rerender(
        <RepositoryOverviewView
          summary={makeSummary()}
          references={references}
          analytics={makeAnalytics()}
          isLoading={false}
          error={null}
          onRetry={vi.fn()}
          onNavigateView={vi.fn()}
          cacheStatus={makeCacheStatus({
            cacheAvailable: false,
            lastHistorySource: 'unavailable',
            lastAnalyticsSource: 'unavailable',
            historyEntryCount: 0,
            analyticsEntryCount: 0,
            repositoryCacheBytes: 0,
            totalCacheEntries: 0,
            totalCacheBytes: 0,
          })}
          onForceRefresh={onForceRefresh}
          onClearCache={onClearCache}
        />,
      );

      expect(within(cachePanel).getByText('Fallback')).toBeInTheDocument();
      expect(
        within(cachePanel).getByText('History: Unavailable · Analytics: Unavailable'),
      ).toBeInTheDocument();
      assertNoRawOsCachePaths(cachePanel);
    });

    it('clicking Bypass Cache passes bypassCache: true to getCommitHistory, getCommitGraph, and getContributorAnalytics', async () => {
      let cacheStatusCall = 0;
      const api = createV02FixtureApi({
        getCacheStatus: vi.fn(async () => {
          cacheStatusCall += 1;
          // Initial load -> sqliteCache; after Bypass Cache -> live
          return cacheStatusCall <= 1
            ? makeCacheStatus({ lastHistorySource: 'sqliteCache', lastAnalyticsSource: 'sqliteCache' })
            : makeCacheStatus({ lastHistorySource: 'live', lastAnalyticsSource: 'live' });
        }),
      });

      await openRepositoryInApp(api);

      const cacheGroup = screen.getByRole('group', { name: 'Local cache controls' });
      await waitFor(() => {
        expect(within(cacheGroup).getByText('SQLite Cache')).toBeInTheDocument();
      });

      // Click Bypass Cache in WorkspaceHeader while on History view
      fireEvent.click(within(cacheGroup).getByRole('button', { name: 'Bypass Cache' }));

      await waitFor(() => {
        expect(api.getCommitHistory).toHaveBeenLastCalledWith('session-1', {
          limit: 2000,
          includeRemoteBranches: true,
          includeTags: true,
          referenceFilter: null,
          bypassCache: true,
        });
        expect(api.getCommitGraph).toHaveBeenLastCalledWith('session-1', {
          limit: 2000,
          includeRemoteBranches: true,
          includeTags: true,
          referenceFilter: null,
          bypassCache: true,
        });
        expect(within(cacheGroup).getByText('Live')).toBeInTheDocument();
      });

      // Navigating to Overview after Bypass Cache must forward bypassCache: true to analytics
      const viewTabs = screen.getByRole('tablist', { name: 'Repository views' });
      fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Overview' }));

      await waitFor(() => {
        expect(api.getContributorAnalytics).toHaveBeenCalledWith('session-1', {
          limit: 2000,
          includeRemoteBranches: true,
          includeTags: true,
          includeLineStats: true,
          bypassCache: true,
        });
      });

      // Clicking Bypass Cache Refresh directly in Overview triggers history, graph, and analytics with bypassCache: true
      fireEvent.click(screen.getByRole('button', { name: 'Bypass Cache Refresh' }));

      await waitFor(() => {
        expect(api.getCommitHistory).toHaveBeenCalledTimes(3);
        expect(api.getCommitGraph).toHaveBeenCalledTimes(3);
        expect(api.getContributorAnalytics).toHaveBeenCalledTimes(2);
      });
      expect(api.getContributorAnalytics).toHaveBeenLastCalledWith('session-1', {
        limit: 2000,
        includeRemoteBranches: true,
        includeTags: true,
        includeLineStats: true,
        bypassCache: true,
      });

      // Switch to Analytics and click Force Refresh (Bypass Cache)
      fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Analytics' }));
      expect(await screen.findByRole('region', { name: 'Contributor analytics' })).toBeInTheDocument();

      fireEvent.click(screen.getByRole('button', { name: 'Force Refresh (Bypass Cache)' }));
      await waitFor(() => {
        expect(api.getCommitHistory).toHaveBeenCalledTimes(4);
        expect(api.getCommitGraph).toHaveBeenCalledTimes(4);
        expect(api.getContributorAnalytics).toHaveBeenCalledTimes(3);
      });
      expect(api.getContributorAnalytics).toHaveBeenLastCalledWith('session-1', {
        limit: 2000,
        includeRemoteBranches: true,
        includeTags: true,
        includeLineStats: true,
        bypassCache: true,
      });
    });

    it('invokes clearRepositoryCache(sessionId, false) and clearRepositoryCache(sessionId, true) and updates counts across tabs', async () => {
      let openCount = 0;
      const baseApi = createV02FixtureApi();
      const cacheBySession = new Map<string, RepositoryCacheStatus>([
        [
          'session-1',
          makeCacheStatus({
            historyEntryCount: 2,
            analyticsEntryCount: 1,
            repositoryCacheBytes: 4096,
            totalCacheEntries: 6,
            totalCacheBytes: 8192,
          }),
        ],
        [
          'session-2',
          makeCacheStatus({
            historyEntryCount: 2,
            analyticsEntryCount: 1,
            repositoryCacheBytes: 4096,
            totalCacheEntries: 6,
            totalCacheBytes: 8192,
          }),
        ],
      ]);

      const clearRepositoryCache = vi.fn(
        async (sessionId?: string | null, clearAll?: boolean): Promise<CacheClearResult> => {
          if (clearAll) {
            const clearedStatus = makeCacheStatus({
              repositoryCached: false,
              historyEntryCount: 0,
              analyticsEntryCount: 0,
              repositoryCacheBytes: 0,
              totalCacheEntries: 0,
              totalCacheBytes: 0,
              lastCachedAt: null,
            });
            cacheBySession.set('session-1', clearedStatus);
            cacheBySession.set('session-2', clearedStatus);
            return {
              clearedHistoryEntries: 4,
              clearedAnalyticsEntries: 2,
              clearedRepositories: 2,
              status: clearedStatus,
            };
          }

          const clearedRepoStatus = makeCacheStatus({
            repositoryCached: false,
            historyEntryCount: 0,
            analyticsEntryCount: 0,
            repositoryCacheBytes: 0,
            totalCacheEntries: 3,
            totalCacheBytes: 4096,
            lastCachedAt: null,
          });
          if (sessionId) {
            cacheBySession.set(sessionId, clearedRepoStatus);
          }
          return {
            clearedHistoryEntries: 2,
            clearedAnalyticsEntries: 1,
            clearedRepositories: 1,
            status: clearedRepoStatus,
          };
        },
      );

      const api = createV02FixtureApi({
        openRepository: vi.fn(async (path: string): Promise<OpenedSessionDto> => {
          openCount += 1;
          const isSecond = openCount > 1;
          return {
            sessionId: isSecond ? 'session-2' : 'session-1',
            summary: makeSummary({
              name: isSecond ? 'RepoB' : 'RepoA',
              path,
            }),
          };
        }),
        getCacheStatus: vi.fn(
          async (sessionId: string) => cacheBySession.get(sessionId) ?? makeCacheStatus(),
        ),
        clearRepositoryCache,
        getContributorAnalytics: baseApi.getContributorAnalytics,
      });

      render(<App api={api} />);

      // Open RepoA and visit Overview so analytics are loaded for RepoA
      fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
        target: { value: 'C:\\repos\\RepoA' },
      });
      fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));
      await screen.findByRole('heading', { name: 'RepoA' });
      const repoAInitialTabs = screen.getByRole('tablist', { name: 'Repository views' });
      fireEvent.click(within(repoAInitialTabs).getByRole('tab', { name: 'Overview' }));
      await screen.findByRole('region', { name: 'Local SQLite Cache' });

      // Open RepoB
      fireEvent.click(screen.getByRole('button', { name: /Open Another/i }));
      fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
        target: { value: 'C:\\repos\\RepoB' },
      });
      fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));
      await screen.findByRole('heading', { name: 'RepoB' });

      // Clear Cache from WorkspaceHeader on RepoB -> calls clearRepositoryCache('session-2', false)
      const cacheGroup = screen.getByRole('group', { name: 'Local cache controls' });
      await waitFor(() => {
        expect(within(cacheGroup).getByText('SQLite Cache')).toBeInTheDocument();
      });
      fireEvent.click(within(cacheGroup).getByRole('button', { name: 'Clear Cache' }));

      await waitFor(() => {
        expect(clearRepositoryCache).toHaveBeenCalledWith('session-2', false);
      });
      expect(within(cacheGroup).getByText('SQLite Cache').closest('span.badge')).toHaveAttribute(
        'title',
        expect.stringContaining('0 repo entries (0 B), 3 total (4.0 KB)'),
      );

      // Switch to Overview on RepoB to verify updated repo & total cache counts
      const viewTabs = screen.getByRole('tablist', { name: 'Repository views' });
      fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Overview' }));
      const overviewCachePanel = await screen.findByRole('region', {
        name: 'Local SQLite Cache',
      });
      expect(within(overviewCachePanel).getByText('0 history / 0 analytics')).toBeInTheDocument();
      expect(within(overviewCachePanel).getByText('Total across cache: 3 entries')).toBeInTheDocument();
      expect(within(overviewCachePanel).getByText('0 KB')).toBeInTheDocument();

      // Clear Repo Cache from Overview -> calls clearRepositoryCache('session-2', false)
      fireEvent.click(within(overviewCachePanel).getByRole('button', { name: 'Clear Repo Cache' }));
      await waitFor(() => {
        expect(clearRepositoryCache).toHaveBeenCalledTimes(2);
        expect(clearRepositoryCache).toHaveBeenLastCalledWith('session-2', false);
      });

      // Clear All Cache from Overview -> calls clearRepositoryCache('session-2', true) and updates all tabs
      fireEvent.click(within(overviewCachePanel).getByRole('button', { name: 'Clear All Cache' }));
      await waitFor(() => {
        expect(clearRepositoryCache).toHaveBeenLastCalledWith('session-2', true);
        expect(within(overviewCachePanel).getByText('Total across cache: 0 entries')).toBeInTheDocument();
      });

      // Switch to RepoA tab -> Overview cache counts must immediately reflect 0 entries via SET_ALL_CACHE_STATUS
      fireEvent.click(screen.getByRole('button', { name: 'RepoA' }));
      await screen.findByRole('heading', { level: 1, name: 'RepoA' });

      const repoACachePanel = await screen.findByRole('region', { name: 'Local SQLite Cache' });
      expect(within(repoACachePanel).getByText('0 history / 0 analytics')).toBeInTheDocument();
      expect(within(repoACachePanel).getByText('Total across cache: 0 entries')).toBeInTheDocument();
    });
  });

  describe('2. Paginated / incremental history loading (CommitWorkspaceView, App)', () => {
    it('renders Load More Commits and truthful (more available) status, and shows 50,000-commit cap notice when capped', () => {
      const c1 = makeCommit(1, { summary: 'Commit 1', parentOids: [makeOid(2)] });
      const c2 = makeCommit(2, { summary: 'Commit 2', parentOids: [makeOid(3)] });
      const refs = makeReferences(c1.oid);
      const commits = [c1, c2];
      const graph = makeGraphFromCommits(commits, refs, {
        historyTruncated: true,
        hasMore: true,
        historyLimit: 2,
      });

      const onLoadMore = vi.fn();
      const { rerender } = render(
        <CommitWorkspaceView
          sessionKey="session-1"
          history={{
            commits,
            visibleCommitCount: 2,
            historyTruncated: true,
            historyLimit: 2,
            hasMore: true,
            nextOffset: 2,
            missingParentIds: [makeOid(3)],
            isEmpty: false,
            references: refs,
          }}
          graph={graph}
          selectedCommitOid={c1.oid}
          includeRemoteBranches={true}
          includeTags={true}
          onToggleRemoteBranches={vi.fn()}
          onToggleTags={vi.fn()}
          onSelectCommit={vi.fn()}
          onLoadMore={onLoadMore}
        />,
      );

      expect(screen.getByText('Showing 2 of 2 loaded commits (more available)')).toBeInTheDocument();
      expect(screen.getByText('Loaded 2 commits — older commits available')).toBeInTheDocument();
      const loadMoreBtn = screen.getByRole('button', { name: 'Load More Commits' });
      expect(loadMoreBtn).toBeEnabled();
      fireEvent.click(loadMoreBtn);
      expect(onLoadMore).toHaveBeenCalledTimes(1);

      // Loading-more busy state
      rerender(
        <CommitWorkspaceView
          sessionKey="session-1"
          history={{
            commits,
            visibleCommitCount: 2,
            historyTruncated: true,
            historyLimit: 2,
            hasMore: true,
            nextOffset: 2,
            missingParentIds: [makeOid(3)],
            isEmpty: false,
            references: refs,
          }}
          graph={graph}
          selectedCommitOid={c1.oid}
          includeRemoteBranches={true}
          includeTags={true}
          isLoadingMore={true}
          onToggleRemoteBranches={vi.fn()}
          onToggleTags={vi.fn()}
          onSelectCommit={vi.fn()}
          onLoadMore={onLoadMore}
        />,
      );

      const busyBtn = screen.getByRole('button', { name: 'Loading More Commits...' });
      expect(busyBtn).toBeDisabled();
      expect(busyBtn).toHaveAttribute('aria-busy', 'true');

      // 50,000-commit cap reached: historyTruncated: true and hasMore: false
      rerender(
        <CommitWorkspaceView
          sessionKey="session-1"
          history={{
            commits,
            visibleCommitCount: 50000,
            historyTruncated: true,
            historyLimit: 2000,
            hasMore: false,
            nextOffset: null,
            missingParentIds: [makeOid(3)],
            isEmpty: false,
            references: refs,
          }}
          graph={graph}
          selectedCommitOid={c1.oid}
          includeRemoteBranches={true}
          includeTags={true}
          onToggleRemoteBranches={vi.fn()}
          onToggleTags={vi.fn()}
          onSelectCommit={vi.fn()}
          onLoadMore={onLoadMore}
        />,
      );

      expect(screen.getByText(/50,000-commit cap reached/i)).toBeInTheDocument();
      expect(
        screen.getByText(/The 50,000-commit workspace cap has been reached\./i),
      ).toBeInTheDocument();
      expect(
        screen.getByText(
          `Loaded ${(50000).toLocaleString()} commits — reached the 50,000-commit workspace cap.`,
        ),
      ).toBeInTheDocument();
      expect(screen.queryByRole('button', { name: /Load More Commits/i })).not.toBeInTheDocument();
    });

    it('loads next page with offset, deduplicates OIDs, resolves boundary parent links, updates visibleCommitCount, and hides button when complete', async () => {
      const c1 = makeCommit(1, {
        summary: 'First page tip',
        parentOids: [makeOid(2)],
        decorations: [
          { fullName: 'refs/heads/main', name: 'main', kind: 'localBranch', isHead: true },
        ],
      });
      const c2 = makeCommit(2, {
        summary: 'Boundary commit on page 1',
        parentOids: [makeOid(3)],
      });
      const c3 = makeCommit(3, {
        summary: 'Resolved parent on page 2',
        parentOids: [makeOid(4)],
      });
      const c4 = makeCommit(4, {
        summary: 'True root commit on page 2',
        parentOids: [],
        isRoot: true,
      });

      const refs = makeReferences(c1.oid, c2.oid);
      const page1Commits = [c1, c2];
      // Deliberately include duplicate c2 at start of page 2 to verify deduplication
      const page2Commits = [c2, c3, c4];
      const allCommits = [c1, c2, c3, c4];

      const page1History: CommitHistory = {
        commits: page1Commits,
        visibleCommitCount: 2,
        historyTruncated: true,
        historyLimit: 2000,
        offset: 0,
        hasMore: true,
        nextOffset: 2,
        cacheHit: false,
        missingParentIds: [c3.oid],
        isEmpty: false,
        references: refs,
      };
      const page2History: CommitHistory = {
        commits: page2Commits,
        visibleCommitCount: 3,
        historyTruncated: false,
        historyLimit: 2000,
        offset: 2,
        hasMore: false,
        nextOffset: null,
        cacheHit: false,
        missingParentIds: [],
        isEmpty: false,
        references: refs,
      };

      const page1Graph = makeGraphFromCommits(page1Commits, refs, {
        historyTruncated: true,
        hasMore: true,
      });
      const extendedGraph = makeGraphFromCommits(allCommits, refs, {
        historyTruncated: false,
        hasMore: false,
      });

      const getCommitHistory = vi.fn(async (_sessionId: string, options?: { offset?: number }) => {
        if (options?.offset === 2) {
          return page2History;
        }
        return page1History;
      });
      const getCommitGraph = vi.fn(async (_sessionId: string, options?: { limit?: number }) => {
        if ((options?.limit ?? 0) > 2000) {
          return extendedGraph;
        }
        return page1Graph;
      });

      const api = createV02FixtureApi({
        openRepository: vi.fn(
          async (): Promise<OpenedSessionDto> => ({
            sessionId: 'session-1',
            summary: makeSummary({
              head: refs.head,
              visibleCommitCount: 2,
              historyTruncated: true,
            }),
          }),
        ),
        getCommitHistory,
        getCommitGraph,
        getCommitDetail: vi.fn(async (_sessionId: string, oid: string): Promise<CommitDetail> => {
          const found = allCommits.find((c) => c.oid === oid) ?? c1;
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
          const found = allCommits.find((c) => c.oid === oid) ?? c1;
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

      await openRepositoryInApp(api);

      expect(screen.getByText('Showing 2 of 2 loaded commits (more available)')).toBeInTheDocument();
      expect(screen.getByText('Visible Commits (partial)')).toBeInTheDocument();
      expect(screen.getByRole('button', { name: 'Load More Commits' })).toBeInTheDocument();

      // Select boundary commit c2 -> parent c3 is initially missing & disabled
      fireEvent.click(screen.getByRole('button', { name: /Boundary commit on page 1/i }));
      const inspector = screen.getByRole('complementary', { name: 'Commit details' });
      const missingParentBtn = within(inspector).getByRole('button', {
        name: new RegExp(`#1 ${c3.oid.slice(0, 12)} \\(outside history limit\\)`),
      });
      expect(missingParentBtn).toBeDisabled();

      // Click Load More Commits
      fireEvent.click(screen.getByRole('button', { name: 'Load More Commits' }));

      await waitFor(() => {
        expect(getCommitHistory).toHaveBeenLastCalledWith('session-1', {
          limit: 2000,
          offset: 2,
          includeRemoteBranches: true,
          includeTags: true,
          referenceFilter: null,
        });
        expect(getCommitGraph).toHaveBeenLastCalledWith('session-1', {
          limit: 2002,
          offset: 0,
          includeRemoteBranches: true,
          includeTags: true,
          referenceFilter: null,
        });
      });

      // Merged without duplicate OIDs -> exactly 4 commits in list
      const commitList = screen.getByRole('list', { name: 'Commits' });
      expect(within(commitList).getAllByRole('listitem')).toHaveLength(4);
      expect(within(commitList).getAllByText('Boundary commit on page 1')).toHaveLength(1);

      // visibleCommitCount updated & Load More button hidden
      expect(screen.getByText('Showing 4 of 4 commits')).toBeInTheDocument();
      expect(screen.getByText('Visible Commits')).toBeInTheDocument();
      expect(screen.queryByText('Visible Commits (partial)')).not.toBeInTheDocument();
      expect(screen.queryByRole('button', { name: 'Load More Commits' })).not.toBeInTheDocument();

      // Formerly missing boundary parent link in CommitDetailPanel is now resolved & clickable!
      const resolvedParentBtn = within(inspector).getByRole('button', {
        name: new RegExp(`#1 ${c3.oid.slice(0, 12)}$`),
      });
      expect(resolvedParentBtn).toBeEnabled();
      fireEvent.click(resolvedParentBtn);
      await waitFor(() => {
        expect(within(inspector).getByText(c3.oid)).toBeInTheDocument();
        expect(within(inspector).getByRole('heading', { name: 'Resolved parent on page 2' })).toBeInTheDocument();
      });
    });

    it('ignores stale Load More response when a branch filter or reload occurs while Load More is pending', async () => {
      const c1 = makeCommit(1, {
        summary: 'Main commit 1',
        parentOids: [makeOid(2)],
        decorations: [
          { fullName: 'refs/heads/main', name: 'main', kind: 'localBranch', isHead: true },
        ],
      });
      const c2 = makeCommit(2, {
        summary: 'Main commit 2',
        parentOids: [makeOid(3)],
      });
      const stalePage2Commit = makeCommit(99, {
        summary: 'Stale Page 2 Commit',
        parentOids: [],
        isRoot: true,
      });
      const filteredBranchCommit = makeCommit(50, {
        summary: 'Filtered Feature Commit',
        parentOids: [],
        isRoot: true,
      });

      const refs = makeReferences(c1.oid, filteredBranchCommit.oid);
      const page1Commits = [c1, c2];
      const page1History: CommitHistory = {
        commits: page1Commits,
        visibleCommitCount: 2,
        historyTruncated: true,
        historyLimit: 2000,
        offset: 0,
        hasMore: true,
        nextOffset: 2,
        missingParentIds: [makeOid(3)],
        isEmpty: false,
        references: refs,
      };
      const page1Graph = makeGraphFromCommits(page1Commits, refs, {
        historyTruncated: true,
        hasMore: true,
      });

      const filteredHistory: CommitHistory = {
        commits: [filteredBranchCommit],
        visibleCommitCount: 1,
        historyTruncated: false,
        historyLimit: 2000,
        offset: 0,
        hasMore: false,
        nextOffset: null,
        missingParentIds: [],
        isEmpty: false,
        references: refs,
      };
      const filteredGraph = makeGraphFromCommits([filteredBranchCommit], refs);

      const loadMoreHistoryDeferred = createDeferred<CommitHistory>();
      const loadMoreGraphDeferred = createDeferred<CommitGraph>();

      const getCommitHistory = vi.fn(
        async (_sessionId: string, options?: { offset?: number; referenceFilter?: string | null }) => {
          if (options?.offset === 2) {
            return loadMoreHistoryDeferred.promise;
          }
          if (options?.referenceFilter === 'refs/heads/feature/v02') {
            return filteredHistory;
          }
          return page1History;
        },
      );
      const getCommitGraph = vi.fn(
        async (_sessionId: string, options?: { limit?: number; referenceFilter?: string | null }) => {
          if ((options?.limit ?? 0) > 2000) {
            return loadMoreGraphDeferred.promise;
          }
          if (options?.referenceFilter === 'refs/heads/feature/v02') {
            return filteredGraph;
          }
          return page1Graph;
        },
      );

      const api = createV02FixtureApi({
        openRepository: vi.fn(
          async (): Promise<OpenedSessionDto> => ({
            sessionId: 'session-1',
            summary: makeSummary({
              head: refs.head,
              visibleCommitCount: 2,
              historyTruncated: true,
            }),
          }),
        ),
        getCommitHistory,
        getCommitGraph,
      });

      await openRepositoryInApp(api);

      // Start Load More request (kept pending via deferred promises)
      fireEvent.click(screen.getByRole('button', { name: 'Load More Commits' }));
      expect(screen.getByRole('button', { name: 'Loading More Commits...' })).toBeDisabled();

      // Trigger branch filter reload while Load More is still in flight
      const sidebar = screen.getByRole('complementary', { name: 'References explorer' });
      fireEvent.click(within(sidebar).getByRole('button', { name: /feature\/v02/i }));

      await waitFor(() => {
        expect(screen.getByText('Showing 1 of 1 commits')).toBeInTheDocument();
        expect(screen.getByText('Filtered Commits')).toBeInTheDocument();
      });

      // Now resolve the stale Load More promises -> must be ignored cleanly
      await act(async () => {
        loadMoreHistoryDeferred.resolve({
          commits: [stalePage2Commit],
          visibleCommitCount: 1,
          historyTruncated: false,
          historyLimit: 2000,
          offset: 2,
          hasMore: false,
          nextOffset: null,
          missingParentIds: [],
          isEmpty: false,
          references: refs,
        });
        loadMoreGraphDeferred.resolve(
          makeGraphFromCommits([c1, c2, stalePage2Commit], refs),
        );
        await Promise.resolve();
      });

      expect(screen.queryByText('Stale Page 2 Commit')).not.toBeInTheDocument();
      expect(screen.getByText('Showing 1 of 1 commits')).toBeInTheDocument();
      const commitList = screen.getByRole('list', { name: 'Commits' });
      expect(within(commitList).getAllByRole('listitem')).toHaveLength(1);
    });

    it('ignores stale Load More response when Refresh reload occurs while Load More is pending', async () => {
      const c1 = makeCommit(1, {
        summary: 'Initial tip commit',
        parentOids: [makeOid(2)],
      });
      const c2 = makeCommit(2, {
        summary: 'Initial second commit',
        parentOids: [makeOid(3)],
      });
      const reloadedTip = makeCommit(10, {
        summary: 'Reloaded Fresh Tip',
        parentOids: [],
        isRoot: true,
      });
      const stalePage2 = makeCommit(99, {
        summary: 'Stale Page 2 After Reload',
        parentOids: [],
        isRoot: true,
      });

      const refs = makeReferences(c1.oid);
      const page1Commits = [c1, c2];
      const page1History: CommitHistory = {
        commits: page1Commits,
        visibleCommitCount: 2,
        historyTruncated: true,
        historyLimit: 2000,
        offset: 0,
        hasMore: true,
        nextOffset: 2,
        missingParentIds: [makeOid(3)],
        isEmpty: false,
        references: refs,
      };
      const page1Graph = makeGraphFromCommits(page1Commits, refs, {
        historyTruncated: true,
        hasMore: true,
      });

      const reloadedHistory: CommitHistory = {
        commits: [reloadedTip],
        visibleCommitCount: 1,
        historyTruncated: false,
        historyLimit: 2000,
        offset: 0,
        hasMore: false,
        nextOffset: null,
        missingParentIds: [],
        isEmpty: false,
        references: refs,
      };
      const reloadedGraph = makeGraphFromCommits([reloadedTip], refs);

      const loadMoreHistoryDeferred = createDeferred<CommitHistory>();
      const loadMoreGraphDeferred = createDeferred<CommitGraph>();
      let historyCalls = 0;
      let graphCalls = 0;

      const api = createV02FixtureApi({
        openRepository: vi.fn(
          async (): Promise<OpenedSessionDto> => ({
            sessionId: 'session-1',
            summary: makeSummary({
              head: refs.head,
              visibleCommitCount: 2,
              historyTruncated: true,
            }),
          }),
        ),
        getRepositorySummary: vi.fn(async () =>
          makeSummary({
            head: refs.head,
            visibleCommitCount: 1,
            historyTruncated: false,
          }),
        ),
        getCommitHistory: vi.fn(async (_sessionId: string, options?: { offset?: number }) => {
          if (options?.offset === 2) {
            return loadMoreHistoryDeferred.promise;
          }
          historyCalls += 1;
          return historyCalls === 1 ? page1History : reloadedHistory;
        }),
        getCommitGraph: vi.fn(async (_sessionId: string, options?: { limit?: number }) => {
          if ((options?.limit ?? 0) > 2000) {
            return loadMoreGraphDeferred.promise;
          }
          graphCalls += 1;
          return graphCalls === 1 ? page1Graph : reloadedGraph;
        }),
      });

      await openRepositoryInApp(api);

      fireEvent.click(screen.getByRole('button', { name: 'Load More Commits' }));
      expect(screen.getByRole('button', { name: 'Loading More Commits...' })).toBeDisabled();

      // Trigger full Refresh reload while Load More is pending
      fireEvent.click(screen.getByRole('button', { name: 'Refresh repository' }));

      await waitFor(() => {
        expect(screen.getByText('Showing 1 of 1 commits')).toBeInTheDocument();
        expect(screen.getByRole('button', { name: /Reloaded Fresh Tip/i })).toBeInTheDocument();
      });

      // Resolving the stale Load More request must not overwrite or append to the refreshed state
      await act(async () => {
        loadMoreHistoryDeferred.resolve({
          commits: [stalePage2],
          visibleCommitCount: 1,
          historyTruncated: false,
          historyLimit: 2000,
          offset: 2,
          hasMore: false,
          nextOffset: null,
          missingParentIds: [],
          isEmpty: false,
          references: refs,
        });
        loadMoreGraphDeferred.resolve(makeGraphFromCommits([c1, c2, stalePage2], refs));
        await Promise.resolve();
      });

      expect(screen.queryByText('Stale Page 2 After Reload')).not.toBeInTheDocument();
      expect(screen.getByText('Showing 1 of 1 commits')).toBeInTheDocument();
      const commitList = screen.getByRole('list', { name: 'Commits' });
      expect(within(commitList).getAllByRole('listitem')).toHaveLength(1);
    });
  });

  describe('3. Extended Repository Insights (ContributorAnalyticsView, RepositoryOverviewView)', () => {
    it('renders Temporal Commit Cadence (UTC) with Peak Day, Peak Hour, 7x24 SVG heatmap tooltips, and weekday bars', () => {
      render(
        <ContributorAnalyticsView
          analytics={makeAnalytics()}
          isLoading={false}
          error={null}
          historyLimit={2000}
          onRetry={vi.fn()}
        />,
      );

      const cadenceSection = screen.getByRole('region', {
        name: 'Temporal Commit Cadence (UTC)',
      });
      expect(within(cadenceSection).getByText('Peak Day:')).toBeInTheDocument();
      expect(within(cadenceSection).getByText('Peak Hour:')).toBeInTheDocument();
      expect(within(cadenceSection).getByText('09:00 UTC')).toBeInTheDocument();

      // Accessible 7x24 heatmap SVG
      const heatmapSvg = within(cadenceSection).getByRole('img', {
        name: /7-day by 24-hour UTC commit cadence heatmap across 20 commits\. Peak day: Wed\. Peak hour: 09:00 UTC\./i,
      });
      const heatmapCells = heatmapSvg.querySelectorAll('rect.wv-heatmap-cell');
      expect(heatmapCells).toHaveLength(7 * 24);
      expect(within(cadenceSection).getByText('Wed 09:00 UTC: 8 commits')).toBeInTheDocument();
      expect(within(cadenceSection).getByText('Mon 00:00 UTC: 1 commit')).toBeInTheDocument();
      expect(within(cadenceSection).getByText('Sun 23:00 UTC: 0 commits')).toBeInTheDocument();

      // Weekday distribution bars Mon..Sun
      const weekdayList = within(cadenceSection).getByRole('list', {
        name: 'Weekday commit distribution',
      });
      const weekdayRows = within(weekdayList).getAllByRole('listitem');
      expect(weekdayRows).toHaveLength(7);

      const expectedWeekdayCounts: Array<[string, string]> = [
        ['Mon', '1'],
        ['Tue', '3'],
        ['Wed', '10'],
        ['Thu', '0'],
        ['Fri', '4'],
        ['Sat', '2'],
        ['Sun', '0'],
      ];
      expectedWeekdayCounts.forEach(([day, count], index) => {
        const row = weekdayRows[index]!;
        expect(within(row).getByText(day)).toBeInTheDocument();
        expect(within(row).getByText(count)).toBeInTheDocument();
      });
      expect(weekdayRows[2]).toHaveClass('wv-cadence-row-peak');
    });

    it('renders Bounded File & Extension Hotspots tables, (no ext), +add/-del, Bounded Window notice, and unavailable state', () => {
      const { rerender } = render(
        <ContributorAnalyticsView
          analytics={makeAnalytics({
            totalCommitsAnalyzed: 1200,
            hotspots: makeHotspots({
              available: true,
              commitsAnalyzed: 500,
              truncated: true,
            }),
          })}
          isLoading={false}
          error={null}
          historyLimit={2000}
          onRetry={vi.fn()}
        />,
      );

      const hotspotsRegion = screen.getByRole('region', {
        name: 'Bounded File and Extension Hotspots',
      });
      expect(within(hotspotsRegion).getByText('Bounded Window')).toBeInTheDocument();
      expect(
        within(hotspotsRegion).getByText(
          `Hotspots reflect ${(500).toLocaleString()} of ${(1200).toLocaleString()} commits (bounded inspection window).`,
        ),
      ).toBeInTheDocument();

      const filesTable = within(hotspotsRegion).getByRole('table', {
        name: 'Top Modified Files',
      });
      expect(within(filesTable).getByText('src/cache/sqlite.rs')).toBeInTheDocument();
      expect(within(filesTable).getByText('14')).toBeInTheDocument();
      expect(within(filesTable).getByText('+420')).toBeInTheDocument();
      expect(within(filesTable).getByText('-65')).toBeInTheDocument();
      expect(within(filesTable).getByText('Makefile')).toBeInTheDocument();

      const extensionsTable = within(hotspotsRegion).getByRole('table', {
        name: 'Top File Extensions',
      });
      expect(within(extensionsTable).getByText('.rs')).toBeInTheDocument();
      expect(within(extensionsTable).getByText('(no ext)')).toBeInTheDocument();
      expect(within(extensionsTable).getByText('18')).toBeInTheDocument();
      expect(within(extensionsTable).getByText('+510')).toBeInTheDocument();
      expect(within(extensionsTable).getByText('-80')).toBeInTheDocument();
      expect(within(extensionsTable).getByText('+40')).toBeInTheDocument();
      expect(within(extensionsTable).getByText('-12')).toBeInTheDocument();

      // When hotspots.available === false
      rerender(
        <ContributorAnalyticsView
          analytics={makeAnalytics({
            hotspots: {
              available: false,
              commitsAnalyzed: 0,
              truncated: false,
              files: [],
              extensions: [],
            },
          })}
          isLoading={false}
          error={null}
          historyLimit={2000}
          onRetry={vi.fn()}
        />,
      );

      expect(
        screen.getByText(
          /File and extension hotspots are unavailable because line\/diff inspection is disabled or commits reached a shallow clone boundary\./i,
        ),
      ).toBeInTheDocument();
      expect(screen.queryByRole('table', { name: 'Top Modified Files' })).not.toBeInTheDocument();
      expect(screen.queryByRole('table', { name: 'Top File Extensions' })).not.toBeInTheDocument();
      expect(screen.queryByText('Bounded Window')).not.toBeInTheDocument();
    });

    it('renders Insights Snapshot in RepositoryOverviewView including truncated and unavailable hotspot states', () => {
      const onNavigateView = vi.fn();
      const headOid = makeOid(1);
      const references = makeReferences(headOid);

      const { rerender } = render(
        <RepositoryOverviewView
          summary={makeSummary()}
          references={references}
          analytics={makeAnalytics({
            totalCommitsAnalyzed: 1200,
            cadence: makeCadence({ peakWeekday: 'Thu', peakHourUtc: 14 }),
            hotspots: makeHotspots({ available: true, commitsAnalyzed: 500, truncated: true }),
          })}
          isLoading={false}
          error={null}
          onRetry={vi.fn()}
          onNavigateView={onNavigateView}
        />,
      );

      const snapshotPanel = screen.getByRole('region', { name: 'Insights Snapshot' });
      expect(within(snapshotPanel).getByText('Partial Window')).toBeInTheDocument();
      expect(within(snapshotPanel).getByText('Thu')).toBeInTheDocument();
      expect(within(snapshotPanel).getByText('14:00 UTC')).toBeInTheDocument();
      expect(
        within(snapshotPanel).getByText(
          `Hotspots reflect ${(500).toLocaleString()} of ${(1200).toLocaleString()} commits (bounded window).`,
        ),
      ).toBeInTheDocument();

      // Snapshot caps preview lists to top 3 files and top 3 extensions
      expect(within(snapshotPanel).getByText('src/cache/sqlite.rs')).toBeInTheDocument();
      expect(within(snapshotPanel).getByText('Makefile')).toBeInTheDocument();
      expect(within(snapshotPanel).getByText('src/app/App.tsx')).toBeInTheDocument();
      expect(within(snapshotPanel).queryByText('README.md')).not.toBeInTheDocument();
      expect(within(snapshotPanel).getByText('.rs')).toBeInTheDocument();
      expect(within(snapshotPanel).getByText('(no ext)')).toBeInTheDocument();
      expect(within(snapshotPanel).getByText('.tsx')).toBeInTheDocument();
      expect(within(snapshotPanel).queryByText('.md')).not.toBeInTheDocument();

      fireEvent.click(within(snapshotPanel).getByRole('button', { name: 'Explore Full Insights' }));
      expect(onNavigateView).toHaveBeenCalledWith('analytics');

      // Snapshot handles hotspots.available === false cleanly
      rerender(
        <RepositoryOverviewView
          summary={makeSummary()}
          references={references}
          analytics={makeAnalytics({
            cadence: makeCadence({ peakWeekday: 'Mon', peakHourUtc: 8 }),
            hotspots: {
              available: false,
              commitsAnalyzed: 0,
              truncated: false,
              files: [],
              extensions: [],
            },
          })}
          isLoading={false}
          error={null}
          onRetry={vi.fn()}
          onNavigateView={onNavigateView}
        />,
      );

      expect(
        within(snapshotPanel).getByText(
          'File and extension hotspots unavailable (diff inspection disabled or shallow boundary).',
        ),
      ).toBeInTheDocument();
    });

    it('navigates from Overview Insights Snapshot Explore Full Insights to the Analytics view in App', async () => {
      const api = createV02FixtureApi();
      await openRepositoryInApp(api);

      const viewTabs = screen.getByRole('tablist', { name: 'Repository views' });
      fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Overview' }));

      const appSnapshot = await screen.findByRole('region', { name: 'Insights Snapshot' });
      fireEvent.click(within(appSnapshot).getByRole('button', { name: 'Explore Full Insights' }));

      expect(await screen.findByRole('region', { name: 'Contributor analytics' })).toBeInTheDocument();
      expect(within(viewTabs).getByRole('tab', { name: 'Analytics' })).toHaveAttribute(
        'aria-selected',
        'true',
      );
      expect(
        screen.getByRole('region', { name: 'Temporal Commit Cadence (UTC)' }),
      ).toBeInTheDocument();
      expect(
        screen.getByRole('region', { name: 'Bounded File and Extension Hotspots' }),
      ).toBeInTheDocument();
    });
  });

  describe('4. Race guards, error isolation, drift recovery, and window consistency', () => {
    it('disables Load More Commits when isRefreshing is true and prevents pre-commit double-submit / reload vs Load More races', async () => {
      const c1 = makeCommit(1, { summary: 'Commit 1', parentOids: [makeOid(2)] });
      const c2 = makeCommit(2, { summary: 'Commit 2', parentOids: [makeOid(3)] });
      const c3 = makeCommit(3, { summary: 'Commit 3', parentOids: [], isRoot: true });
      const refs = makeReferences(c1.oid);
      const page1Commits = [c1, c2];
      const page1History: CommitHistory = {
        commits: page1Commits,
        visibleCommitCount: 2,
        historyTruncated: true,
        historyLimit: 2000,
        offset: 0,
        hasMore: true,
        nextOffset: 2,
        missingParentIds: [c3.oid],
        isEmpty: false,
        references: refs,
      };
      const page1Graph = makeGraphFromCommits(page1Commits, refs, {
        historyTruncated: true,
        hasMore: true,
      });

      // Unit check: CommitWorkspaceView disables Load More Commits during isRefreshing
      const { unmount } = render(
        <CommitWorkspaceView
          sessionKey="session-refresh"
          history={page1History}
          graph={page1Graph}
          selectedCommitOid={c1.oid}
          includeRemoteBranches={true}
          includeTags={true}
          isRefreshing={true}
          onToggleRemoteBranches={vi.fn()}
          onToggleTags={vi.fn()}
          onSelectCommit={vi.fn()}
          onLoadMore={vi.fn()}
        />,
      );
      expect(screen.getByRole('button', { name: 'Load More Commits' })).toBeDisabled();
      unmount();

      // App integration: pre-commit double-click & reloadSession vs Load More synchronous ref guards
      const loadMoreHistoryDeferred = createDeferred<CommitHistory>();
      const clearCacheDeferred = createDeferred<CacheClearResult>();
      const reloadHistoryDeferred = createDeferred<CommitHistory>();

      let historyCallIndex = 0;
      const getCommitHistory = vi.fn(
        async (_sessionId: string, options?: { offset?: number }) => {
          if (options?.offset === 2) {
            return loadMoreHistoryDeferred.promise;
          }
          historyCallIndex += 1;
          if (historyCallIndex === 1) {
            return page1History;
          }
          return reloadHistoryDeferred.promise;
        },
      );
      const clearRepositoryCache = vi.fn(() => clearCacheDeferred.promise);

      const api = createV02FixtureApi({
        openRepository: vi.fn(
          async (): Promise<OpenedSessionDto> => ({
            sessionId: 'session-1',
            summary: makeSummary({
              head: refs.head,
              visibleCommitCount: 2,
              historyTruncated: true,
            }),
          }),
        ),
        getCommitHistory,
        getCommitGraph: vi.fn(async (_sessionId: string, options?: { limit?: number }) => {
          if ((options?.limit ?? 0) > 2000) {
            return makeGraphFromCommits([c1, c2, c3], refs);
          }
          return page1Graph;
        }),
        clearRepositoryCache,
      });

      await openRepositoryInApp(api);

      // 1) Pre-commit rapid double-click on Load More Commits fires only 1 offset=2 request
      const loadMoreBtn = screen.getByRole('button', { name: 'Load More Commits' });
      act(() => {
        loadMoreBtn.click();
        loadMoreBtn.click();
      });
      expect(
        getCommitHistory.mock.calls.filter((call) => call[1]?.offset === 2),
      ).toHaveLength(1);

      await act(async () => {
        loadMoreHistoryDeferred.resolve({
          commits: [c3],
          visibleCommitCount: 1,
          historyTruncated: false,
          historyLimit: 2000,
          offset: 2,
          hasMore: false,
          nextOffset: null,
          missingParentIds: [],
          isEmpty: false,
          references: refs,
        });
        await Promise.resolve();
      });

      await waitFor(() => {
        expect(screen.getByText('Showing 3 of 3 commits')).toBeInTheDocument();
      });

      // 2) Pre-commit rapid double-click on Clear Cache fires only 1 clearRepositoryCache call
      const clearBtn = screen.getByRole('button', { name: 'Clear Cache' });
      act(() => {
        clearBtn.click();
        clearBtn.click();
      });
      expect(clearRepositoryCache).toHaveBeenCalledTimes(1);

      await act(async () => {
        clearCacheDeferred.resolve({
          clearedHistoryEntries: 2,
          clearedAnalyticsEntries: 1,
          clearedRepositories: 1,
          status: makeCacheStatus({
            repositoryCached: false,
            historyEntryCount: 0,
            analyticsEntryCount: 0,
          }),
        });
        await Promise.resolve();
      });
      await waitFor(() => {
        expect(screen.getByRole('button', { name: 'Clear Cache' })).toBeEnabled();
      });

      // 3) Pre-commit Refresh followed synchronously by Load More (if still paginated) blocks Load More via inFlightReloadRef
      const refreshBtn = screen.getByRole('button', { name: 'Refresh repository' });
      // Trigger reload back to a truncated page 1 first
      fireEvent.click(refreshBtn);
      await act(async () => {
        reloadHistoryDeferred.resolve(page1History);
        await Promise.resolve();
      });
      await waitFor(() => {
        expect(screen.getByRole('button', { name: 'Load More Commits' })).toBeEnabled();
      });

      const nextReloadDeferred = createDeferred<CommitHistory>();
      getCommitHistory.mockImplementation(
        async (_sessionId: string, options?: { offset?: number }) => {
          if (options?.offset === 2) {
            return {
              commits: [c3],
              visibleCommitCount: 1,
              historyTruncated: false,
              historyLimit: 2000,
              offset: 2,
              hasMore: false,
              nextOffset: null,
              missingParentIds: [],
              isEmpty: false,
              references: refs,
            };
          }
          return nextReloadDeferred.promise;
        },
      );

      const loadMoreBeforeRefresh = screen.getByRole('button', { name: 'Load More Commits' });
      const refreshBeforeLoadMore = screen.getByRole('button', { name: 'Refresh repository' });
      act(() => {
        refreshBeforeLoadMore.click();
        loadMoreBeforeRefresh.click();
      });

      // Load More Commits button is disabled while refreshing, and zero new offset=2 calls fired
      expect(screen.getByRole('button', { name: 'Load More Commits' })).toBeDisabled();
      expect(
        getCommitHistory.mock.calls.filter((call) => call[1]?.offset === 2),
      ).toHaveLength(1);

      await act(async () => {
        nextReloadDeferred.resolve(page1History);
        await Promise.resolve();
      });
      await waitFor(() => {
        expect(screen.getByRole('button', { name: 'Load More Commits' })).toBeEnabled();
      });
    });

    it('prevents an in-flight single-tab clear from overwriting a subsequent Clear All Cache across tabs', async () => {
      let openCount = 0;
      const clearRepoADeferred = createDeferred<CacheClearResult>();
      const clearAllDeferred = createDeferred<CacheClearResult>();
      const initialStatus = makeCacheStatus({
        historyEntryCount: 2,
        analyticsEntryCount: 1,
        repositoryCacheBytes: 4096,
        totalCacheEntries: 6,
        totalCacheBytes: 8192,
      });

      const clearRepositoryCache = vi.fn(
        (sessionId?: string | null, clearAll?: boolean): Promise<CacheClearResult> => {
          if (clearAll) {
            return clearAllDeferred.promise;
          }
          if (sessionId === 'session-1') {
            return clearRepoADeferred.promise;
          }
          return Promise.resolve({
            clearedHistoryEntries: 0,
            clearedAnalyticsEntries: 0,
            clearedRepositories: 0,
            status: initialStatus,
          });
        },
      );

      const api = createV02FixtureApi({
        openRepository: vi.fn(async (path: string): Promise<OpenedSessionDto> => {
          openCount += 1;
          const isSecond = openCount > 1;
          return {
            sessionId: isSecond ? 'session-2' : 'session-1',
            summary: makeSummary({
              name: isSecond ? 'RepoB' : 'RepoA',
              path,
            }),
          };
        }),
        getCacheStatus: vi.fn(async () => initialStatus),
        clearRepositoryCache,
      });

      render(<App api={api} />);

      // Open RepoA and visit Overview
      fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
        target: { value: 'C:\\repos\\RepoA' },
      });
      fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));
      await screen.findByRole('heading', { name: 'RepoA' });

      // Open RepoB
      fireEvent.click(screen.getByRole('button', { name: /Open Another/i }));
      fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
        target: { value: 'C:\\repos\\RepoB' },
      });
      fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));
      await screen.findByRole('heading', { name: 'RepoB' });

      // Switch to RepoA and start a slow single-tab Clear Cache
      fireEvent.click(screen.getByRole('button', { name: 'RepoA' }));
      await screen.findByRole('heading', { level: 1, name: 'RepoA' });
      const cacheGroupA = screen.getByRole('group', { name: 'Local cache controls' });
      fireEvent.click(within(cacheGroupA).getByRole('button', { name: 'Clear Cache' }));
      expect(clearRepositoryCache).toHaveBeenCalledWith('session-1', false);

      // Switch to RepoB Overview and trigger Clear All Cache
      fireEvent.click(screen.getByRole('button', { name: 'RepoB' }));
      await screen.findByRole('heading', { level: 1, name: 'RepoB' });
      const viewTabsB = screen.getByRole('tablist', { name: 'Repository views' });
      fireEvent.click(within(viewTabsB).getByRole('tab', { name: 'Overview' }));
      const overviewCacheB = await screen.findByRole('region', { name: 'Local SQLite Cache' });
      fireEvent.click(within(overviewCacheB).getByRole('button', { name: 'Clear All Cache' }));
      expect(clearRepositoryCache).toHaveBeenLastCalledWith('session-2', true);

      // Resolve Clear All first with 0 entries everywhere
      await act(async () => {
        clearAllDeferred.resolve({
          clearedHistoryEntries: 4,
          clearedAnalyticsEntries: 2,
          clearedRepositories: 2,
          status: makeCacheStatus({
            repositoryCached: false,
            historyEntryCount: 0,
            analyticsEntryCount: 0,
            repositoryCacheBytes: 0,
            totalCacheEntries: 0,
            totalCacheBytes: 0,
            lastCachedAt: null,
          }),
        });
        await Promise.resolve();
      });

      await waitFor(() => {
        expect(within(overviewCacheB).getByText('Total across cache: 0 entries')).toBeInTheDocument();
      });

      // Resolve stale single-tab clear on RepoA second with outdated non-zero total entries -> must be ignored
      await act(async () => {
        clearRepoADeferred.resolve({
          clearedHistoryEntries: 2,
          clearedAnalyticsEntries: 1,
          clearedRepositories: 1,
          status: makeCacheStatus({
            repositoryCached: false,
            historyEntryCount: 0,
            analyticsEntryCount: 0,
            repositoryCacheBytes: 0,
            totalCacheEntries: 3,
            totalCacheBytes: 4096,
            lastCachedAt: null,
          }),
        });
        await Promise.resolve();
      });

      // Switch back to RepoA -> must reflect Clear All (0 total entries), not the stale single-tab status
      fireEvent.click(screen.getByRole('button', { name: 'RepoA' }));
      await screen.findByRole('heading', { level: 1, name: 'RepoA' });
      const badgeA = within(screen.getByRole('group', { name: 'Local cache controls' }))
        .getByText('SQLite Cache')
        .closest('span.badge');
      expect(badgeA).toHaveAttribute(
        'title',
        expect.stringContaining('0 repo entries (0 B), 0 total (0 B)'),
      );
      expect(screen.getByRole('button', { name: 'Clear Cache' })).toBeEnabled();
    });

    it('isolates background tab operational errors so Tab A failures never appear on Tab B and stay on Tab A', async () => {
      let openCount = 0;
      const repoARefreshDeferred = createDeferred<CommitHistory>();
      const baseApi = createV02FixtureApi();
      const baseHistory = await baseApi.getCommitHistory('session-1');

      let repoAHistoryCalls = 0;
      const api = createV02FixtureApi({
        openRepository: vi.fn(async (path: string): Promise<OpenedSessionDto> => {
          openCount += 1;
          const isSecond = openCount > 1;
          return {
            sessionId: isSecond ? 'session-2' : 'session-1',
            summary: makeSummary({
              name: isSecond ? 'RepoB' : 'RepoA',
              path,
            }),
          };
        }),
        getCommitHistory: vi.fn(async (sessionId: string) => {
          if (sessionId === 'session-1') {
            repoAHistoryCalls += 1;
            if (repoAHistoryCalls > 1) {
              return repoARefreshDeferred.promise;
            }
          }
          return baseHistory;
        }),
      });

      render(<App api={api} />);

      // Open RepoA and RepoB
      fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
        target: { value: 'C:\\repos\\RepoA' },
      });
      fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));
      await screen.findByRole('heading', { name: 'RepoA' });

      fireEvent.click(screen.getByRole('button', { name: /Open Another/i }));
      fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
        target: { value: 'C:\\repos\\RepoB' },
      });
      fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));
      await screen.findByRole('heading', { name: 'RepoB' });

      // Switch to RepoA, start Refresh, then immediately switch to RepoB
      fireEvent.click(screen.getByRole('button', { name: 'RepoA' }));
      await screen.findByRole('heading', { level: 1, name: 'RepoA' });
      fireEvent.click(screen.getByRole('button', { name: 'Refresh repository' }));

      fireEvent.click(screen.getByRole('button', { name: 'RepoB' }));
      await screen.findByRole('heading', { level: 1, name: 'RepoB' });

      // Reject RepoA's background refresh -> RepoB must remain completely error-free
      await act(async () => {
        repoARefreshDeferred.reject({
          code: 'InternalError',
          message: 'RepoA background refresh failed',
        });
        await Promise.resolve();
      });

      expect(screen.queryByRole('alert')).not.toBeInTheDocument();
      expect(screen.queryByText('RepoA background refresh failed')).not.toBeInTheDocument();

      // Switch back to RepoA -> RepoA's error is preserved on RepoA and can be dismissed
      fireEvent.click(screen.getByRole('button', { name: 'RepoA' }));
      await screen.findByRole('heading', { level: 1, name: 'RepoA' });

      const alert = await screen.findByRole('alert');
      expect(alert).toHaveTextContent('InternalError');
      expect(alert).toHaveTextContent('RepoA background refresh failed');

      fireEvent.click(screen.getByRole('button', { name: 'Dismiss error' }));
      expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    });

    it('detects mid-history OID drift and preserves configured window limit and filtered summary counts on drift recovery', async () => {
      const c1 = makeCommit(1, { summary: 'Tip commit', parentOids: [makeOid(2)] });
      const c2 = makeCommit(2, { summary: 'Original mid commit', parentOids: [makeOid(3)] });
      const c2Amended = makeCommit(22, {
        summary: 'Amended mid commit',
        parentOids: [makeOid(3)],
      });
      const c3 = makeCommit(3, { summary: 'Third commit', parentOids: [makeOid(4)] });
      const c4 = makeCommit(4, { summary: 'Fourth commit', parentOids: [], isRoot: true });

      const f1 = makeCommit(101, { summary: 'Feature tip', parentOids: [makeOid(102)] });
      const f2 = makeCommit(102, { summary: 'Feature mid original', parentOids: [makeOid(103)] });
      const f2Amended = makeCommit(122, {
        summary: 'Feature mid amended',
        parentOids: [makeOid(103)],
      });
      const f3 = makeCommit(103, { summary: 'Feature third', parentOids: [makeOid(104)] });
      const f4 = makeCommit(104, { summary: 'Feature fourth', parentOids: [], isRoot: true });

      const refs = makeReferences(c1.oid, f1.oid);
      const pendingAnalytics = createDeferred<ContributorAnalytics>();

      const unfilteredPage1: CommitHistory = {
        commits: [c1, c2, c3],
        visibleCommitCount: 3,
        historyTruncated: true,
        historyLimit: 500,
        offset: 0,
        hasMore: true,
        nextOffset: 3,
        missingParentIds: [c4.oid],
        isEmpty: false,
        references: refs,
      };
      const filteredPage1: CommitHistory = {
        commits: [f1, f2, f3],
        visibleCommitCount: 3,
        historyTruncated: true,
        historyLimit: 500,
        offset: 0,
        hasMore: true,
        nextOffset: 3,
        missingParentIds: [f4.oid],
        isEmpty: false,
        references: refs,
      };

      const api = createV02FixtureApi({
        openRepository: vi.fn(
          async (): Promise<OpenedSessionDto> => ({
            sessionId: 'session-1',
            summary: makeSummary({
              head: refs.head,
              visibleCommitCount: 250,
              historyTruncated: true,
              historyLimit: 2000,
            }),
          }),
        ),
        getRepositorySummary: vi.fn(
          async (_sessionId: string, limit?: number): Promise<RepositorySummary> =>
            makeSummary({
              head: refs.head,
              visibleCommitCount: 9999,
              historyTruncated: false,
              historyLimit: limit ?? 2000,
            }),
        ),
        getCommitHistory: vi.fn(
          async (
            _sessionId: string,
            options?: { limit?: number; offset?: number; referenceFilter?: string | null },
          ): Promise<CommitHistory> => {
            if (options?.referenceFilter === 'refs/heads/feature/v02') {
              if (options.offset === 3) {
                return {
                  commits: [f4],
                  visibleCommitCount: 1,
                  historyTruncated: false,
                  historyLimit: 500,
                  offset: 3,
                  hasMore: false,
                  nextOffset: null,
                  missingParentIds: [],
                  isEmpty: false,
                  references: refs,
                };
              }
              if ((options.limit ?? 0) > 500) {
                return {
                  commits: [f1, f2Amended, f3, f4],
                  visibleCommitCount: 4,
                  historyTruncated: false,
                  historyLimit: options.limit ?? 503,
                  offset: 0,
                  hasMore: false,
                  nextOffset: null,
                  missingParentIds: [],
                  isEmpty: false,
                  references: refs,
                };
              }
              return filteredPage1;
            }

            if (options?.offset === 3) {
              return {
                commits: [c4],
                visibleCommitCount: 1,
                historyTruncated: false,
                historyLimit: 500,
                offset: 3,
                hasMore: false,
                nextOffset: null,
                missingParentIds: [],
                isEmpty: false,
                references: refs,
              };
            }
            if ((options?.limit ?? 0) > 500 && (options?.limit ?? 0) < 2000) {
              return {
                commits: [c1, c2Amended, c3, c4],
                visibleCommitCount: 4,
                historyTruncated: false,
                historyLimit: options?.limit ?? 503,
                offset: 0,
                hasMore: false,
                nextOffset: null,
                missingParentIds: [],
                isEmpty: false,
                references: refs,
              };
            }
            return { ...unfilteredPage1, historyLimit: options?.limit ?? 2000 };
          },
        ),
        getCommitGraph: vi.fn(
          async (
            _sessionId: string,
            options?: { limit?: number; referenceFilter?: string | null },
          ): Promise<CommitGraph> => {
            if (options?.referenceFilter === 'refs/heads/feature/v02') {
              if ((options.limit ?? 0) > 500) {
                // Same length (4) and same row 0 OID (f1.oid), differing at mid-history row 1
                return makeGraphFromCommits([f1, f2Amended, f3, f4], refs);
              }
              return makeGraphFromCommits(filteredPage1.commits, refs, {
                historyTruncated: true,
                hasMore: true,
              });
            }

            if ((options?.limit ?? 0) > 500 && (options?.limit ?? 0) < 2000) {
              // Same length (4) and same row 0 OID (c1.oid), differing at mid-history row 1
              return makeGraphFromCommits([c1, c2Amended, c3, c4], refs);
            }
            return makeGraphFromCommits(unfilteredPage1.commits, refs, {
              historyTruncated: true,
              hasMore: true,
            });
          },
        ),
        getContributorAnalytics: vi.fn(() => pendingAnalytics.promise),
      });

      await openRepositoryInApp(api);

      // Set History Limit to 500 so recoveryLimit (503) differs from configured window limit (500)
      fireEvent.change(screen.getByLabelText('History Limit'), { target: { value: '500' } });
      await waitFor(() => {
        expect(screen.getByLabelText('History Limit')).toHaveValue('500');
        expect(screen.getByText('Showing 3 of 3 loaded commits (more available)')).toBeInTheDocument();
      });

      // Unfiltered Load More hits mid-history OID mismatch at index 1 -> triggers drift recovery
      fireEvent.click(screen.getByRole('button', { name: 'Load More Commits' }));
      await waitFor(() => {
        expect(screen.getByRole('button', { name: /Amended mid commit/i })).toBeInTheDocument();
      });

      // Window limit remains 500 (not 503)
      expect(screen.getByLabelText('History Limit')).toHaveValue('500');
      expect(api.getRepositorySummary).toHaveBeenCalledWith('session-1', 503);

      // Check Overview preserves summary.historyLimit === 500 (not recoveryLimit 503)
      const viewTabs = screen.getByRole('tablist', { name: 'Repository views' });
      fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Overview' }));
      expect(await screen.findByText('Limit: 500 commits')).toBeInTheDocument();
      expect(screen.getByText((9999).toLocaleString())).toBeInTheDocument();

      // Switch back to History, filter by feature/v02, and trigger filtered mid-history drift
      fireEvent.click(within(viewTabs).getByRole('tab', { name: 'History' }));
      const sidebar = await screen.findByRole('complementary', { name: 'References explorer' });
      fireEvent.click(within(sidebar).getByRole('button', { name: /feature\/v02/i }));

      await waitFor(() => {
        expect(screen.getByRole('button', { name: /Feature mid original/i })).toBeInTheDocument();
      });

      // Mock unfiltered getRepositorySummary to return distinct values that must NOT clobber filtered tab.summary
      vi.mocked(api.getRepositorySummary).mockResolvedValueOnce(
        makeSummary({
          head: refs.head,
          visibleCommitCount: 12345,
          historyTruncated: true,
          historyLimit: 503,
        }),
      );

      fireEvent.click(screen.getByRole('button', { name: 'Load More Commits' }));
      await waitFor(() => {
        expect(screen.getByRole('button', { name: /Feature mid amended/i })).toBeInTheDocument();
      });

      // Overview must still show prior unfiltered summary counts (9,999 / non-partial / Limit: 500 commits),
      // NOT clobbered by the recovery getRepositorySummary response (12,345 / partial / 503)
      fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Overview' }));
      expect(await screen.findByText((9999).toLocaleString())).toBeInTheDocument();
      expect(screen.queryByText((12345).toLocaleString())).not.toBeInTheDocument();
      expect(screen.getByText('Limit: 500 commits')).toBeInTheDocument();
      expect(screen.queryByText('Visible Commits (partial)')).not.toBeInTheDocument();
    });

    it('keeps Overview commit window and partial status consistent after unfiltered Load More extends past 2,000 commits', async () => {
      const totalCommits = 3000;
      const allCommits = Array.from({ length: totalCommits }, (_, idx) => {
        const seed = idx + 1;
        return makeCommit(seed, {
          summary: `Commit #${seed}`,
          parentOids: seed < totalCommits ? [makeOid(seed + 1)] : [],
          isRoot: seed === totalCommits,
          decorations:
            seed === 1
              ? [
                  {
                    fullName: 'refs/heads/main',
                    name: 'main',
                    kind: 'localBranch',
                    isHead: true,
                  },
                ]
              : [],
        });
      });

      const page1Commits = allCommits.slice(0, 2000);
      const page2Commits = allCommits.slice(2000, 3000);
      const refs = makeReferences(allCommits[0]!.oid, allCommits[1]!.oid);

      const page1History: CommitHistory = {
        commits: page1Commits,
        visibleCommitCount: 2000,
        historyTruncated: true,
        historyLimit: 2000,
        offset: 0,
        hasMore: true,
        nextOffset: 2000,
        missingParentIds: [allCommits[2000]!.oid],
        isEmpty: false,
        references: refs,
      };
      const page2History: CommitHistory = {
        commits: page2Commits,
        visibleCommitCount: 1000,
        historyTruncated: false,
        historyLimit: 2000,
        offset: 2000,
        hasMore: false,
        nextOffset: null,
        missingParentIds: [],
        isEmpty: false,
        references: refs,
      };
      const page1Graph = makeGraphFromCommits(page1Commits, refs, {
        historyTruncated: true,
        hasMore: true,
        historyLimit: 2000,
      });
      const fullGraph = makeGraphFromCommits(allCommits, refs, {
        historyTruncated: false,
        hasMore: false,
        historyLimit: 4000,
      });

      const partialAnalytics = makeAnalytics({
        totalCommitsAnalyzed: 2000,
        historyTruncated: true,
        isPartial: true,
      });
      partialAnalytics.overview.visibleCommitCount = 2000;
      partialAnalytics.overview.historyTruncated = true;
      partialAnalytics.overview.isPartial = true;

      const fullAnalytics = makeAnalytics({
        totalCommitsAnalyzed: 3000,
        historyTruncated: false,
        isPartial: false,
      });
      fullAnalytics.overview.visibleCommitCount = 3000;
      fullAnalytics.overview.historyTruncated = false;
      fullAnalytics.overview.isPartial = false;

      const getContributorAnalytics = vi.fn(
        async (_sessionId: string, options?: { limit?: number }) =>
          (options?.limit ?? 2000) >= 3000 ? fullAnalytics : partialAnalytics,
      );

      const api = createV02FixtureApi({
        openRepository: vi.fn(
          async (): Promise<OpenedSessionDto> => ({
            sessionId: 'session-1',
            summary: makeSummary({
              head: refs.head,
              visibleCommitCount: 2000,
              historyTruncated: true,
              historyLimit: 2000,
            }),
          }),
        ),
        getCommitHistory: vi.fn(async (_sessionId: string, options?: { offset?: number }) =>
          options?.offset === 2000 ? page2History : page1History,
        ),
        getCommitGraph: vi.fn(async (_sessionId: string, options?: { limit?: number }) =>
          (options?.limit ?? 0) > 2000 ? fullGraph : page1Graph,
        ),
        getContributorAnalytics,
      });

      await openRepositoryInApp(api);

      // Visit Overview before Load More -> sees 2,000 partial window
      const viewTabs = screen.getByRole('tablist', { name: 'Repository views' });
      fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Overview' }));

      const overviewRegion = await screen.findByRole('region', { name: 'Repository overview' });
      await waitFor(() => {
        expect(getContributorAnalytics).toHaveBeenCalledWith('session-1', {
          limit: 2000,
          includeRemoteBranches: true,
          includeTags: true,
          includeLineStats: true,
        });
        expect(within(overviewRegion).getByText('Visible Commits (partial)')).toBeInTheDocument();
        expect(
          within(overviewRegion).getByText(`Limit: ${(2000).toLocaleString()} commits`),
        ).toBeInTheDocument();
      });

      // Return to History and Load More Commits to cover all 3,000 commits
      fireEvent.click(within(viewTabs).getByRole('tab', { name: 'History' }));
      fireEvent.click(await screen.findByRole('button', { name: 'Load More Commits' }));

      const headerMetrics = screen.getByLabelText('Repository metrics');
      await waitFor(() => {
        expect(within(headerMetrics).getByText((3000).toLocaleString())).toBeInTheDocument();
        expect(within(headerMetrics).getByText('Visible Commits')).toBeInTheDocument();
        expect(within(headerMetrics).queryByText('Visible Commits (partial)')).not.toBeInTheDocument();
      });

      // Switch back to Overview -> analytics must refresh with limit: 3000 and Overview must match 3,000 non-partial
      fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Overview' }));
      const updatedOverview = await screen.findByRole('region', { name: 'Repository overview' });

      await waitFor(() => {
        expect(getContributorAnalytics).toHaveBeenLastCalledWith('session-1', {
          limit: 3000,
          includeRemoteBranches: true,
          includeTags: true,
          includeLineStats: true,
        });
        expect(within(updatedOverview).getByText((3000).toLocaleString())).toBeInTheDocument();
        expect(within(updatedOverview).getByText('Visible Commits')).toBeInTheDocument();
        expect(
          within(updatedOverview).getByText(`Limit: ${(3000).toLocaleString()} commits`),
        ).toBeInTheDocument();
      });

      expect(within(updatedOverview).queryByText('Visible Commits (partial)')).not.toBeInTheDocument();
      expect(within(updatedOverview).queryByText('Partial History')).not.toBeInTheDocument();
    });
  });

  describe('5. Application version surface (WelcomeView, WorkspaceHeader, RepositoryOverviewView)', () => {
    it('surfaces v0.3.0 cleanly in WelcomeView and across opened workspace views', async () => {
      expect(APP_VERSION).toBe('0.3.0');

      const { unmount } = render(
        <WelcomeView
          recentRepositories={[]}
          isOpening={false}
          error={null}
          onDismissError={vi.fn()}
          onBrowseDirectory={vi.fn()}
          onOpenPath={vi.fn()}
          onRemoveRecent={vi.fn()}
        />,
      );

      const welcomeVersionBadge = screen.getByLabelText('Version 0.3.0');
      expect(welcomeVersionBadge).toHaveTextContent('v0.3.0');
      unmount();

      const api = createV02FixtureApi();
      await openRepositoryInApp(api);

      expect(screen.getByLabelText('Version 0.3.0')).toHaveTextContent('v0.3.0');

      const viewTabs = screen.getByRole('tablist', { name: 'Repository views' });
      fireEvent.click(within(viewTabs).getByRole('tab', { name: 'Overview' }));

      const overviewPanel = await screen.findByRole('region', { name: 'Repository overview' });
      expect(within(overviewPanel).getByLabelText('Version 0.3.0')).toHaveTextContent('v0.3.0');
    });
  });
});
