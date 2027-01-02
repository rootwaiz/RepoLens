import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  App,
  MAX_INSPECTION_CACHE_ENTRIES,
  touchBoundedCache,
  upsertBoundedCache,
} from '../src/app/App';
import type { RepoLensApi } from '../src/services/tauriClient';
import type {
  CacheClearResult,
  CommitDetail,
  CommitDiff,
  CommitGraph,
  CommitHistory,
  CommitSummary,
  ContributorAnalytics,
  GraphEdge,
  GraphNode,
  OpenedSessionDto,
  ReferenceComparison,
  RepositoryCacheStatus,
  RepositorySummary,
} from '../src/types/repository';

function buildCommitsFixture(count: number, repoPath = 'C:\\projects\\RepoLens'): {
  summary: RepositorySummary;
  history: CommitHistory;
  graph: CommitGraph;
} {
  const commits: CommitSummary[] = [];
  const nodes: GraphNode[] = [];
  const edges: GraphEdge[] = [];

  for (let i = 0; i < count; i += 1) {
    const oid = String(i + 1).padStart(40, '0');
    const parentOid = i + 1 < count ? String(i + 2).padStart(40, '0') : null;
    const isMerge = i === 0 && count >= 3;
    const parentOids = isMerge
      ? [String(2).padStart(40, '0'), String(3).padStart(40, '0')]
      : parentOid
        ? [parentOid]
        : [];
    const isRoot = parentOids.length === 0;
    const decorations =
      i === 0
        ? [
            {
              fullName: 'refs/heads/main',
              name: 'main',
              kind: 'localBranch' as const,
              isHead: true,
            },
          ]
        : [];

    commits.push({
      oid,
      shortOid: oid.slice(0, 7),
      summary: `Commit #${i + 1}`,
      message: `Commit #${i + 1}`,
      authorName: 'Waiz',
      authorEmail: 'waiz@example.com',
      authorTimestamp: 1_700_000_000 - i * 60,
      authorOffsetMinutes: 0,
      committerName: 'Waiz',
      committerEmail: 'waiz@example.com',
      committerTimestamp: 1_700_000_000 - i * 60,
      committerOffsetMinutes: 0,
      parentOids,
      isRoot,
      isMerge,
      decorations,
    });

    nodes.push({
      oid,
      shortOid: oid.slice(0, 7),
      summary: `Commit #${i + 1}`,
      authorName: 'Waiz',
      authorTimestamp: 1_700_000_000 - i * 60,
      parentOids,
      lane: 0,
      row: i,
      isRoot,
      isMerge,
      hasMissingParents: false,
      decorations,
    });

    if (parentOid) {
      edges.push({
        fromOid: oid,
        toOid: parentOid,
        fromRow: i,
        fromLane: 0,
        toRow: i + 1,
        toLane: 0,
        routeLane: 0,
        parentIndex: 0,
        isMergeEdge: false,
        isBoundary: false,
      });
    }
  }

  const headOid = commits[0]!.oid;
  const references = {
    head: {
      kind: 'attached' as const,
      fullName: 'refs/heads/main',
      shorthand: 'main',
      oid: headOid,
    },
    localBranches: [
      {
        fullName: 'refs/heads/main',
        name: 'main',
        kind: 'localBranch' as const,
        targetOid: headOid,
        isHead: true,
        isAnnotatedTag: false,
        tagMessage: null,
      },
      {
        fullName: 'refs/heads/feature/a11y',
        name: 'feature/a11y',
        kind: 'localBranch' as const,
        targetOid: commits[Math.min(1, commits.length - 1)]!.oid,
        isHead: false,
        isAnnotatedTag: false,
        tagMessage: null,
      },
    ],
    remoteBranches: [],
    tags: [],
  };

  const summary: RepositorySummary = {
    name: 'RepoLens',
    path: repoPath,
    isBare: false,
    isEmpty: false,
    isShallow: false,
    head: references.head,
    localBranchCount: 2,
    remoteBranchCount: 0,
    tagCount: 0,
    visibleCommitCount: count,
    historyTruncated: false,
    historyLimit: 2000,
  };

  const history: CommitHistory = {
    commits,
    visibleCommitCount: count,
    historyTruncated: false,
    historyLimit: 2000,
    missingParentIds: [],
    isEmpty: false,
    references,
  };

  const graph: CommitGraph = {
    nodes,
    edges,
    references,
    visibleCommitCount: count,
    historyTruncated: false,
    historyLimit: 2000,
    missingParentIds: [],
    isEmpty: false,
    laneCount: 1,
  };

  return { summary, history, graph };
}

function createPolishApi(commitCount = 4, repoPath = 'C:\\projects\\RepoLens'): RepoLensApi {
  const { summary, history, graph } = buildCommitsFixture(commitCount, repoPath);

  return {
    pickRepositoryDirectory: vi.fn(async () => repoPath),
    openRepository: vi.fn(
      async (requestedPath: string): Promise<OpenedSessionDto> => ({
        sessionId: 'session-a11y',
        summary: {
          ...summary,
          path: requestedPath,
        },
      }),
    ),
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
        totalAdditions: 2,
        totalDeletions: 1,
        files: [
          {
            path: 'src/app/App.tsx',
            oldPath: null,
            status: 'modified',
            isBinary: false,
            additions: 2,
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
        totalAdditions: 2,
        totalDeletions: 1,
        files: [
          {
            path: 'src/app/App.tsx',
            oldPath: null,
            status: 'modified',
            isBinary: false,
            additions: 2,
            deletions: 1,
            hunks: [
              {
                header: '@@ -1,1 +1,2 @@',
                oldStart: 1,
                oldLines: 1,
                newStart: 1,
                newLines: 2,
                lines: [
                  { kind: 'deleted', oldLineNo: 1, newLineNo: null, content: 'const oldVal = 1;' },
                  { kind: 'added', oldLineNo: null, newLineNo: 1, content: 'const newVal = 2;' },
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
        baseOid: history.commits[0]!.oid,
        targetOid: history.commits[1]?.oid ?? history.commits[0]!.oid,
        mergeBaseOid: history.commits[history.commits.length - 1]!.oid,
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
    getContributorAnalytics: vi.fn(
      async (): Promise<ContributorAnalytics> => ({
        overview: {
          name: summary.name,
          path: summary.path,
          head: summary.head,
          isBare: false,
          isEmpty: false,
          isShallow: false,
          localBranchCount: 2,
          remoteBranchCount: 0,
          tagCount: 0,
          visibleCommitCount: summary.visibleCommitCount,
          contributorCount: 1,
          historyTruncated: false,
          isPartial: false,
          latestCommitTimestamp: 1_700_000_000,
          earliestVisibleTimestamp: 1_700_000_000 - (commitCount - 1) * 60,
          activeDaysCount: 1,
        },
        totalCommitsAnalyzed: summary.visibleCommitCount,
        historyTruncated: false,
        isPartial: false,
        lineStatsAvailable: true,
        lineStatsCommitsAnalyzed: summary.visibleCommitCount,
        lineStatsTruncated: false,
        totalAdditions: 2,
        totalDeletions: 1,
        contributorCount: 1,
        contributors: [],
        mostActiveContributors: [],
        activityByDay: [{ period: '2023-11-14', commitCount, additions: 2, deletions: 1 }],
        activityByMonth: [{ period: '2023-11', commitCount, additions: 2, deletions: 1 }],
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
  };
}

describe('Phase 4 Accessibility, Polish, and Cache Bounds', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  it('exposes skip-link to #main-content and valid semantic landmarks in Welcome and Workspace views', async () => {
    const api = createPolishApi(4);
    render(<App api={api} />);

    // Welcome screen landmarks and skip link
    const skipLink = screen.getByRole('link', { name: 'Skip to main content' });
    expect(skipLink).toHaveAttribute('href', '#main-content');
    expect(screen.getByRole('banner')).toBeInTheDocument();
    expect(screen.getByRole('navigation', { name: 'Open repositories' })).toBeInTheDocument();

    const welcomeMain = screen.getByRole('main');
    expect(welcomeMain).toHaveAttribute('id', 'main-content');
    expect(welcomeMain).toHaveAttribute('tabindex', '-1');

    // Open POSIX path verbatim without path-separator alteration
    const pathInput = screen.getByLabelText(/Or enter a repository path/i);
    fireEvent.change(pathInput, { target: { value: '/Users/dev/repos/RepoLens' } });
    fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));

    await waitFor(() => {
      expect(api.openRepository).toHaveBeenCalledWith('/Users/dev/repos/RepoLens');
    });

    // Workspace landmarks, focusable main, and stateful aria-pressed controls
    expect(screen.getByRole('banner')).toBeInTheDocument();
    const workspaceMain = await screen.findByRole('main');
    expect(workspaceMain).toHaveAttribute('id', 'main-content');
    expect(workspaceMain).toHaveAttribute('tabindex', '-1');

    const sidebar = screen.getByRole('complementary', { name: 'References explorer' });
    const allRefsBtn = within(sidebar).getByRole('button', { name: /All References/i });
    expect(allRefsBtn).toHaveAttribute('aria-pressed', 'true');

    const featureBtn = within(sidebar).getByRole('button', { name: /feature\/a11y/i });
    expect(featureBtn).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(featureBtn);

    await waitFor(() => {
      expect(featureBtn).toHaveAttribute('aria-pressed', 'true');
      expect(allRefsBtn).toHaveAttribute('aria-pressed', 'false');
    });

    // Commit history semantic SVG icons expose role="img" with <title>
    const commitsList = screen.getByRole('list', { name: 'Commits' });
    const mergeIcon = within(commitsList).getByRole('img', { name: 'Merge commit' });
    const rootIcon = within(commitsList).getByRole('img', { name: 'Root commit' });
    expect(mergeIcon.querySelector('title')).toHaveTextContent('Merge commit');
    expect(rootIcon.querySelector('title')).toHaveTextContent('Root commit');
  });

  it('pairs aria-controls <-> id and aria-labelledby on all tablists and supports ArrowLeft/ArrowRight/Home/End navigation', async () => {
    const api = createPolishApi(4);
    render(<App api={api} />);

    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));
    await screen.findByRole('complementary', { name: 'References explorer' });

    // 1. Repository views tablist in WorkspaceHeader <-> active tabpanel in App
    const viewTablist = screen.getByRole('tablist', { name: 'Repository views' });
    const viewTabs = within(viewTablist).getAllByRole('tab');
    expect(viewTabs).toHaveLength(4);

    const activeViewPanel = screen.getByRole('tabpanel', { name: 'History' });
    expect(activeViewPanel.id).toBeTruthy();
    for (const tab of viewTabs) {
      expect(tab.id).toBeTruthy();
      expect(tab).toHaveAttribute('aria-controls', activeViewPanel.id);
    }
    const historyTab = within(viewTablist).getByRole('tab', { name: 'History' });
    expect(activeViewPanel).toHaveAttribute('aria-labelledby', historyTab.id);

    // Keyboard navigation: History -> Compare -> Analytics -> Overview -> End -> Home
    historyTab.focus();
    fireEvent.keyDown(viewTablist, { key: 'ArrowRight' });
    const compareTab = within(viewTablist).getByRole('tab', { name: 'Compare' });
    expect(compareTab).toHaveAttribute('aria-selected', 'true');
    expect(compareTab).toHaveFocus();
    const comparePanel = screen.getByRole('tabpanel', { name: 'Compare' });
    expect(comparePanel).toHaveAttribute('aria-labelledby', compareTab.id);
    expect(compareTab).toHaveAttribute('aria-controls', comparePanel.id);

    fireEvent.keyDown(viewTablist, { key: 'End' });
    const analyticsTab = within(viewTablist).getByRole('tab', { name: 'Analytics' });
    expect(analyticsTab).toHaveAttribute('aria-selected', 'true');
    expect(analyticsTab).toHaveFocus();
    expect(screen.getByRole('tabpanel', { name: 'Analytics' })).toHaveAttribute(
      'aria-labelledby',
      analyticsTab.id,
    );

    fireEvent.keyDown(viewTablist, { key: 'Home' });
    const overviewTab = within(viewTablist).getByRole('tab', { name: 'Overview' });
    expect(overviewTab).toHaveAttribute('aria-selected', 'true');
    expect(overviewTab).toHaveFocus();
    expect(screen.getByRole('tabpanel', { name: 'Overview' })).toHaveAttribute(
      'aria-labelledby',
      overviewTab.id,
    );

    fireEvent.keyDown(viewTablist, { key: 'ArrowRight' });
    expect(historyTab).toHaveAttribute('aria-selected', 'true');

    // 2. History view mode tablist in CommitWorkspaceView
    const modeTablist = screen.getByRole('tablist', { name: 'History view mode' });
    const modeTabs = within(modeTablist).getAllByRole('tab');
    const modePanel = screen.getByRole('tabpanel', { name: 'Split' });
    for (const tab of modeTabs) {
      expect(tab).toHaveAttribute('aria-controls', modePanel.id);
    }
    const splitTab = within(modeTablist).getByRole('tab', { name: 'Split' });
    expect(modePanel).toHaveAttribute('aria-labelledby', splitTab.id);

    splitTab.focus();
    fireEvent.keyDown(modeTablist, { key: 'ArrowRight' });
    const graphTab = within(modeTablist).getByRole('tab', { name: 'Graph' });
    expect(graphTab).toHaveAttribute('aria-selected', 'true');
    expect(graphTab).toHaveFocus();
    expect(screen.getByRole('tabpanel', { name: 'Graph' })).toHaveAttribute(
      'aria-labelledby',
      graphTab.id,
    );

    // 3. Commit inspection sections tablist in CommitDetailPanel
    const inspectTablist = await screen.findByRole('tablist', {
      name: 'Commit inspection sections',
    });
    const inspectTabs = within(inspectTablist).getAllByRole('tab');
    const inspectPanel = screen.getByRole('tabpanel', { name: 'All' });
    for (const tab of inspectTabs) {
      expect(tab).toHaveAttribute('aria-controls', inspectPanel.id);
    }
    const allTab = within(inspectTablist).getByRole('tab', { name: 'All' });
    expect(inspectPanel).toHaveAttribute('aria-labelledby', allTab.id);

    allTab.focus();
    fireEvent.keyDown(inspectTablist, { key: 'End' });
    const diffTab = within(inspectTablist).getByRole('tab', { name: 'Diff' });
    expect(diffTab).toHaveAttribute('aria-selected', 'true');
    expect(diffTab).toHaveFocus();
    expect(screen.getByRole('tabpanel', { name: 'Diff' })).toHaveAttribute(
      'aria-labelledby',
      diffTab.id,
    );

    fireEvent.keyDown(inspectTablist, { key: 'ArrowLeft' });
    const filesTab = within(inspectTablist).getByRole('tab', { name: /Files \(1\)/i });
    expect(filesTab).toHaveAttribute('aria-selected', 'true');
    expect(filesTab).toHaveFocus();
  });

  it(
    'bounds inspection cache to MAX_INSPECTION_CACHE_ENTRIES with LRU eviction in helper and App session',
    async () => {
      // Unit verification of LRU helper
      expect(MAX_INSPECTION_CACHE_ENTRIES).toBe(30);
      let cache: Record<string, number> = {};
      for (let i = 1; i <= 32; i += 1) {
        const key = String(i).padStart(40, '0');
        cache = upsertBoundedCache(cache, key, i);
      }
      expect(Object.keys(cache)).toHaveLength(30);
      expect(cache[String(1).padStart(40, '0')]).toBeUndefined();
      expect(cache[String(2).padStart(40, '0')]).toBeUndefined();
      expect(cache[String(3).padStart(40, '0')]).toBe(3);

      // Touching commit #3 promotes it so commit #4 is evicted next
      cache = touchBoundedCache(cache, String(3).padStart(40, '0'));
      cache = upsertBoundedCache(cache, String(33).padStart(40, '0'), 33);
      expect(Object.keys(cache)).toHaveLength(30);
      expect(cache[String(3).padStart(40, '0')]).toBe(3);
      expect(cache[String(4).padStart(40, '0')]).toBeUndefined();

      // End-to-end App session verification across 31 commits
      const api = createPolishApi(32);
      render(<App api={api} />);

      fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));
      const commitsList = await screen.findByRole('list', { name: 'Commits' });

      const oidFor = (n: number) => String(n).padStart(40, '0');

      // Pre-query all commit buttons once to avoid repeated ARIA role scans inside the loop
      const commitButtons = within(commitsList).getAllByRole('button');
      const commitButtonByNumber = new Map<number, HTMLElement>();
      for (const button of commitButtons) {
        const match = button.textContent?.match(/\bCommit #(\d+)\b/);
        if (match) {
          commitButtonByNumber.set(Number(match[1]), button);
        }
      }
      const getCommitButton = (n: number): HTMLElement => {
        const button = commitButtonByNumber.get(n);
        if (!button) {
          throw new Error(`Expected commit button for Commit #${n}`);
        }
        return button;
      };

      // Commit #1 is auto-selected on open
      await waitFor(() => {
        expect(api.getCommitDiff).toHaveBeenCalledWith('session-a11y', oidFor(1));
      });

      // Inspect commits #2..#31 so #1 is evicted from the 30-entry cache (#2..#31 remain)
      for (let i = 2; i <= 31; i += 1) {
        fireEvent.click(getCommitButton(i));
        await waitFor(() => {
          expect(api.getCommitDiff).toHaveBeenCalledWith('session-a11y', oidFor(i));
        });
      }

      expect(api.getCommitDetail).toHaveBeenCalledTimes(31);
      expect(api.getCommitDiff).toHaveBeenCalledTimes(31);

      // Revisiting commit #2 hits the cache (no new IPC calls)
      fireEvent.click(getCommitButton(2));
      expect(screen.getByText(oidFor(2))).toBeInTheDocument();
      expect(api.getCommitDetail).toHaveBeenCalledTimes(31);
      expect(api.getCommitDiff).toHaveBeenCalledTimes(31);

      // Revisiting evicted commit #1 triggers a fresh inspection fetch
      fireEvent.click(getCommitButton(1));
      await waitFor(() => {
        expect(api.getCommitDetail).toHaveBeenCalledTimes(32);
        expect(api.getCommitDiff).toHaveBeenCalledTimes(32);
      });
      expect(api.getCommitDetail).toHaveBeenLastCalledWith('session-a11y', oidFor(1));
    },
    20_000,
  );
});
