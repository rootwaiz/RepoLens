import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '../src/app/App';
import { CommitGraphCanvas } from '../src/features/graph/CommitGraphCanvas';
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

function buildMultiBranchFixture(): {
  summary: RepositorySummary;
  history: CommitHistory;
  graph: CommitGraph;
} {
  const c4 = '4444444444444444444444444444444444444444';
  const c3 = '3333333333333333333333333333333333333333';
  const c2 = '2222222222222222222222222222222222222222';
  const c1 = '1111111111111111111111111111111111111111';

  const commits: CommitSummary[] = [
    {
      oid: c4,
      shortOid: '4444444',
      summary: 'Merge feat/svg-graph into main',
      message: 'Merge feat/svg-graph into main',
      authorName: 'Waiz',
      authorEmail: 'waiz@example.com',
      authorTimestamp: 1_700_000_400,
      authorOffsetMinutes: 0,
      committerName: 'Waiz',
      committerEmail: 'waiz@example.com',
      committerTimestamp: 1_700_000_400,
      committerOffsetMinutes: 0,
      parentOids: [c3, c2],
      isRoot: false,
      isMerge: true,
      decorations: [
        { fullName: 'refs/heads/main', name: 'main', kind: 'localBranch', isHead: true },
        { fullName: 'refs/heads/release', name: 'release', kind: 'localBranch', isHead: false },
        { fullName: 'refs/tags/v0.2.0', name: 'v0.2.0', kind: 'tag', isHead: false },
      ],
    },
    {
      oid: c3,
      shortOid: '3333333',
      summary: 'Mainline docs update',
      message: 'Mainline docs update',
      authorName: 'Waiz',
      authorEmail: 'waiz@example.com',
      authorTimestamp: 1_700_000_300,
      authorOffsetMinutes: 0,
      committerName: 'Waiz',
      committerEmail: 'waiz@example.com',
      committerTimestamp: 1_700_000_300,
      committerOffsetMinutes: 0,
      parentOids: [c1],
      isRoot: false,
      isMerge: false,
      decorations: [],
    },
    {
      oid: c2,
      shortOid: '2222222',
      summary: 'Implement deterministic lane layout',
      message: 'Implement deterministic lane layout',
      authorName: 'Alice',
      authorEmail: 'alice@example.com',
      authorTimestamp: 1_700_000_200,
      authorOffsetMinutes: 0,
      committerName: 'Alice',
      committerEmail: 'alice@example.com',
      committerTimestamp: 1_700_000_200,
      committerOffsetMinutes: 0,
      parentOids: [c1],
      isRoot: false,
      isMerge: false,
      decorations: [
        {
          fullName: 'refs/heads/feat/svg-graph',
          name: 'feat/svg-graph',
          kind: 'localBranch',
          isHead: false,
        },
      ],
    },
    {
      oid: c1,
      shortOid: '1111111',
      summary: 'Initial root commit',
      message: 'Initial root commit',
      authorName: 'Waiz',
      authorEmail: 'waiz@example.com',
      authorTimestamp: 1_700_000_100,
      authorOffsetMinutes: 0,
      committerName: 'Waiz',
      committerEmail: 'waiz@example.com',
      committerTimestamp: 1_700_000_100,
      committerOffsetMinutes: 0,
      parentOids: [],
      isRoot: true,
      isMerge: false,
      decorations: [],
    },
  ];

  const references = {
    head: {
      kind: 'attached' as const,
      fullName: 'refs/heads/main',
      shorthand: 'main',
      oid: c4,
    },
    localBranches: [
      {
        fullName: 'refs/heads/main',
        name: 'main',
        kind: 'localBranch' as const,
        targetOid: c4,
        isHead: true,
        isAnnotatedTag: false,
        tagMessage: null,
      },
      {
        fullName: 'refs/heads/release',
        name: 'release',
        kind: 'localBranch' as const,
        targetOid: c4,
        isHead: false,
        isAnnotatedTag: false,
        tagMessage: null,
      },
      {
        fullName: 'refs/heads/feat/svg-graph',
        name: 'feat/svg-graph',
        kind: 'localBranch' as const,
        targetOid: c2,
        isHead: false,
        isAnnotatedTag: false,
        tagMessage: null,
      },
    ],
    remoteBranches: [],
    tags: [
      {
        fullName: 'refs/tags/v0.2.0',
        name: 'v0.2.0',
        kind: 'tag' as const,
        targetOid: c4,
        isHead: false,
        isAnnotatedTag: true,
        tagMessage: 'Phase 2 release',
      },
    ],
  };

  const summary: RepositorySummary = {
    name: 'RepoLens',
    path: 'C:\\projects\\RepoLens',
    isBare: false,
    isEmpty: false,
    isShallow: false,
    head: references.head,
    localBranchCount: 3,
    remoteBranchCount: 0,
    tagCount: 1,
    visibleCommitCount: 4,
    historyTruncated: false,
    historyLimit: 2000,
  };

  const history: CommitHistory = {
    commits,
    visibleCommitCount: 4,
    historyTruncated: false,
    historyLimit: 2000,
    missingParentIds: [],
    isEmpty: false,
    references,
  };

  const nodes: GraphNode[] = [
    {
      oid: c4,
      shortOid: '4444444',
      summary: 'Merge feat/svg-graph into main',
      authorName: 'Waiz',
      authorTimestamp: 1_700_000_400,
      parentOids: [c3, c2],
      lane: 0,
      row: 0,
      isRoot: false,
      isMerge: true,
      hasMissingParents: false,
      decorations: commits[0]!.decorations,
    },
    {
      oid: c3,
      shortOid: '3333333',
      summary: 'Mainline docs update',
      authorName: 'Waiz',
      authorTimestamp: 1_700_000_300,
      parentOids: [c1],
      lane: 0,
      row: 1,
      isRoot: false,
      isMerge: false,
      hasMissingParents: false,
      decorations: [],
    },
    {
      oid: c2,
      shortOid: '2222222',
      summary: 'Implement deterministic lane layout',
      authorName: 'Alice',
      authorTimestamp: 1_700_000_200,
      parentOids: [c1],
      lane: 1,
      row: 2,
      isRoot: false,
      isMerge: false,
      hasMissingParents: false,
      decorations: commits[2]!.decorations,
    },
    {
      oid: c1,
      shortOid: '1111111',
      summary: 'Initial root commit',
      authorName: 'Waiz',
      authorTimestamp: 1_700_000_100,
      parentOids: [],
      lane: 0,
      row: 3,
      isRoot: true,
      isMerge: false,
      hasMissingParents: false,
      decorations: [],
    },
  ];

  const edges: GraphEdge[] = [
    {
      fromOid: c4,
      toOid: c3,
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
      fromOid: c4,
      toOid: c2,
      fromRow: 0,
      fromLane: 0,
      toRow: 2,
      toLane: 1,
      routeLane: 1,
      parentIndex: 1,
      isMergeEdge: true,
      isBoundary: false,
    },
    {
      fromOid: c3,
      toOid: c1,
      fromRow: 1,
      fromLane: 0,
      toRow: 3,
      toLane: 0,
      routeLane: 0,
      parentIndex: 0,
      isMergeEdge: false,
      isBoundary: false,
    },
    {
      fromOid: c2,
      toOid: c1,
      fromRow: 2,
      fromLane: 1,
      toRow: 3,
      toLane: 0,
      routeLane: 0,
      parentIndex: 0,
      isMergeEdge: false,
      isBoundary: false,
    },
  ];

  const graph: CommitGraph = {
    nodes,
    edges,
    references,
    visibleCommitCount: 4,
    historyTruncated: false,
    historyLimit: 2000,
    missingParentIds: [],
    isEmpty: false,
    laneCount: 2,
  };

  return { summary, history, graph };
}

function createApi(overrides: Partial<RepoLensApi> = {}): RepoLensApi {
  const { summary, history, graph } = buildMultiBranchFixture();
  return {
    pickRepositoryDirectory: vi.fn(async () => 'C:\\projects\\RepoLens'),
    openRepository: vi.fn(async (): Promise<OpenedSessionDto> => ({ sessionId: 's1', summary })),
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
        changedFileCount: 0,
        totalAdditions: 0,
        totalDeletions: 0,
        files: [],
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
        baseOid: history.commits[0]?.oid ?? '',
        targetOid: history.commits[0]?.oid ?? '',
        mergeBaseOid: history.commits[0]?.oid ?? null,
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
          isBare: summary.isBare,
          isEmpty: summary.isEmpty,
          isShallow: summary.isShallow,
          localBranchCount: summary.localBranchCount,
          remoteBranchCount: summary.remoteBranchCount,
          tagCount: summary.tagCount,
          visibleCommitCount: summary.visibleCommitCount,
          contributorCount: 1,
          historyTruncated: summary.historyTruncated,
          isPartial: summary.historyTruncated,
          latestCommitTimestamp: 1_700_000_400,
          earliestVisibleTimestamp: 1_700_000_100,
          activeDaysCount: 1,
        },
        totalCommitsAnalyzed: summary.visibleCommitCount,
        historyTruncated: summary.historyTruncated,
        isPartial: summary.historyTruncated,
        lineStatsAvailable: false,
        lineStatsCommitsAnalyzed: 0,
        lineStatsTruncated: false,
        totalAdditions: 0,
        totalDeletions: 0,
        contributorCount: 1,
        contributors: [],
        mostActiveContributors: [],
        activityByDay: [],
        activityByMonth: [],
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

describe('RepoLens Phase 2 Graph UI', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  it('renders SVG commit graph nodes/edges, syncs click selection with Commit Inspector, and handles duplicate refs overflow pill', async () => {
    const api = createApi();
    render(<App api={api} />);

    fireEvent.change(screen.getByLabelText(/Or enter a repository path/i), {
      target: { value: 'C:\\projects\\RepoLens' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Open Path' }));

    const listbox = await screen.findByRole('listbox', { name: 'Commit graph nodes' });
    expect(screen.getByText('4 nodes')).toBeInTheDocument();
    expect(screen.getByText('2 lanes')).toBeInTheDocument();

    // Merge commit has 3 decorations -> 2 rendered inline pills + '+1' indicator
    expect(within(listbox).getByText('+1')).toBeInTheDocument();

    // Click side-branch node in SVG graph -> Commit Inspector updates to Alice's commit
    const featOption = within(listbox).getByRole('option', {
      name: /Implement deterministic lane layout/i,
    });
    fireEvent.click(featOption);

    expect(featOption).toHaveAttribute('aria-selected', 'true');
    const inspector = screen.getByRole('complementary', { name: 'Commit details' });
    expect(within(inspector).getByText('2222222222222222222222222222222222222222')).toBeInTheDocument();

    // Click parent jump button inside inspector -> graph selection syncs to root commit
    fireEvent.click(within(inspector).getByRole('button', { name: /#1 111111111111/i }));
    const rootOption = within(listbox).getByRole('option', { name: /Initial root commit/i });
    expect(rootOption).toHaveAttribute('aria-selected', 'true');
    await waitFor(() => {
      expect(api.getCommitDiff).toHaveBeenCalledWith(
        's1',
        '1111111111111111111111111111111111111111',
      );
    });
  });

  it('supports zoom controls, reset, fit, wheel zoom, pointer pan, and graph keyboard navigation', async () => {
    const api = createApi();
    render(<App api={api} />);

    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));
    const listbox = await screen.findByRole('listbox', { name: 'Commit graph nodes' });

    const transformGroup = screen.getByTestId('commit-graph-transform');
    expect(screen.getByLabelText('Graph zoom level')).toHaveTextContent('100%');

    // Zoom in button -> 120%
    fireEvent.click(screen.getByRole('button', { name: 'Zoom in graph' }));
    expect(screen.getByLabelText('Graph zoom level')).toHaveTextContent('120%');
    expect(transformGroup.getAttribute('transform')).toContain('scale(1.2)');

    // Zoom out button -> 100%
    fireEvent.click(screen.getByRole('button', { name: 'Zoom out graph' }));
    expect(screen.getByLabelText('Graph zoom level')).toHaveTextContent('100%');

    // Ctrl+Wheel zoom in & plain Wheel pan
    const viewport = screen.getByTestId('commit-graph-viewport');
    fireEvent.wheel(viewport, { deltaY: -100, ctrlKey: true, clientX: 200, clientY: 150 });
    expect(screen.getByLabelText('Graph zoom level')).toHaveTextContent('112%');

    // Pointer drag pan > 4px updates panX/panY without breaking subsequent reset
    fireEvent.pointerDown(viewport, { button: 0, pointerId: 1, clientX: 300, clientY: 200 });
    fireEvent.pointerMove(viewport, { pointerId: 1, clientX: 240, clientY: 160 });
    fireEvent.pointerUp(viewport, { pointerId: 1, clientX: 240, clientY: 160 });
    expect(transformGroup.getAttribute('transform')).not.toBe('translate(0, 0) scale(1.12)');

    // Reset view returns to 100% at (0, 0)
    fireEvent.click(screen.getByRole('button', { name: 'Reset graph zoom and pan' }));
    expect(screen.getByLabelText('Graph zoom level')).toHaveTextContent('100%');
    expect(transformGroup.getAttribute('transform')).toBe('translate(0, 0) scale(1)');

    // Fit graph & focus selected
    fireEvent.click(screen.getByRole('button', { name: 'Fit graph to view' }));
    expect(screen.getByLabelText('Graph zoom level')).toHaveTextContent('110%');
    fireEvent.click(screen.getByRole('button', { name: 'Center graph on selected commit' }));

    // Reset back to 100% before verifying keyboard zoom shortcuts
    fireEvent.click(screen.getByRole('button', { name: 'Reset graph zoom and pan' }));
    expect(screen.getByLabelText('Graph zoom level')).toHaveTextContent('100%');

    // Keyboard navigation directly on SVG graph listbox
    fireEvent.keyDown(listbox, { key: 'ArrowDown' });
    expect(
      within(listbox).getByRole('option', { name: /Mainline docs update/i }),
    ).toHaveAttribute('aria-selected', 'true');

    fireEvent.keyDown(listbox, { key: 'End' });
    expect(
      within(listbox).getByRole('option', { name: /Initial root commit/i }),
    ).toHaveAttribute('aria-selected', 'true');

    fireEvent.keyDown(listbox, { key: 'Home' });
    expect(
      within(listbox).getByRole('option', { name: /Merge feat\/svg-graph into main/i }),
    ).toHaveAttribute('aria-selected', 'true');

    fireEvent.keyDown(listbox, { key: '+' });
    expect(screen.getByLabelText('Graph zoom level')).toHaveTextContent('120%');

    fireEvent.keyDown(listbox, { key: '0' });
    expect(screen.getByLabelText('Graph zoom level')).toHaveTextContent('100%');
    await waitFor(() => {
      expect(api.getCommitDiff).toHaveBeenCalledWith(
        's1',
        '4444444444444444444444444444444444444444',
      );
    });
  });

  it('highlights search matches in graph, supports match navigation, and switches view modes cleanly', async () => {
    const api = createApi();
    render(<App api={api} />);

    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));
    await screen.findByRole('listbox', { name: 'Commit graph nodes' });

    // Search narrows list AND highlights matching node in graph
    const searchInput = screen.getByLabelText(/Search commits by message, author, or hash/i);
    fireEvent.change(searchInput, { target: { value: 'Alice' } });

    await waitFor(() => {
      expect(screen.getByText('1 match')).toBeInTheDocument();
    });

    // Next match button selects Alice's commit
    fireEvent.click(screen.getByRole('button', { name: 'Next matching commit' }));
    expect(
      screen.getByRole('option', { name: /Implement deterministic lane layout/i }),
    ).toHaveAttribute('aria-selected', 'true');

    // Switch view modes with tabs and keyboard arrows
    const tablist = screen.getByRole('tablist', { name: 'History view mode' });
    const graphTab = within(tablist).getByRole('tab', { name: 'Graph' });
    const listTab = within(tablist).getByRole('tab', { name: 'List' });
    const splitTab = within(tablist).getByRole('tab', { name: 'Split' });

    expect(splitTab).toHaveAttribute('aria-selected', 'true');
    fireEvent.click(graphTab);
    expect(graphTab).toHaveAttribute('aria-selected', 'true');
    expect(screen.queryByRole('list', { name: 'Commits' })).not.toBeInTheDocument();

    // In Graph-only mode, 0 matches displays No Matching Commits cleanly
    fireEvent.change(searchInput, { target: { value: 'no-such-commit' } });
    await waitFor(() => {
      expect(screen.getByText('No Matching Commits')).toBeInTheDocument();
    });

    // ArrowRight moves from Graph tab -> List tab
    fireEvent.keyDown(tablist, { key: 'ArrowRight' });
    expect(listTab).toHaveAttribute('aria-selected', 'true');
    expect(screen.queryByRole('listbox', { name: 'Commit graph nodes' })).not.toBeInTheDocument();
    expect(screen.getByText('No Matching Commits')).toBeInTheDocument();
  });

  it('virtualizes 2,000-node graph and commit list without excessive DOM rendering', async () => {
    const total = 2000;
    const commits: CommitSummary[] = [];
    const nodes: GraphNode[] = [];
    const edges: GraphEdge[] = [];

    for (let i = 0; i < total; i += 1) {
      const oid = String(i + 1).padStart(40, '0');
      const parentOid = i + 1 < total ? String(i + 2).padStart(40, '0') : null;
      commits.push({
        oid,
        shortOid: oid.slice(0, 7),
        summary: `Commit entry #${i}`,
        message: `Commit entry #${i}`,
        authorName: 'Waiz',
        authorEmail: 'waiz@example.com',
        authorTimestamp: 1_700_000_000 - i,
        authorOffsetMinutes: 0,
        committerName: 'Waiz',
        committerEmail: 'waiz@example.com',
        committerTimestamp: 1_700_000_000 - i,
        committerOffsetMinutes: 0,
        parentOids: parentOid ? [parentOid] : [],
        isRoot: parentOid === null,
        isMerge: false,
        decorations: [],
      });
      nodes.push({
        oid,
        shortOid: oid.slice(0, 7),
        summary: `Commit entry #${i}`,
        authorName: 'Waiz',
        authorTimestamp: 1_700_000_000 - i,
        parentOids: parentOid ? [parentOid] : [],
        lane: 0,
        row: i,
        isRoot: parentOid === null,
        isMerge: false,
        hasMissingParents: false,
        decorations: [],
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

    const references = {
      head: {
        kind: 'attached' as const,
        fullName: 'refs/heads/main',
        shorthand: 'main',
        oid: commits[0]!.oid,
      },
      localBranches: [],
      remoteBranches: [],
      tags: [],
    };

    const summary: RepositorySummary = {
      name: 'MassiveRepo',
      path: 'C:\\repos\\MassiveRepo',
      isBare: false,
      isEmpty: false,
      isShallow: false,
      head: references.head,
      localBranchCount: 1,
      remoteBranchCount: 0,
      tagCount: 0,
      visibleCommitCount: total,
      historyTruncated: true,
      historyLimit: 2000,
    };

    const api = createApi({
      openRepository: vi.fn(async () => ({ sessionId: 's-2k', summary })),
      getCommitHistory: vi.fn(async () => ({
        commits,
        visibleCommitCount: total,
        historyTruncated: true,
        historyLimit: 2000,
        missingParentIds: [],
        isEmpty: false,
        references,
      })),
      getCommitGraph: vi.fn(async () => ({
        nodes,
        edges,
        references,
        visibleCommitCount: total,
        historyTruncated: true,
        historyLimit: 2000,
        missingParentIds: [],
        isEmpty: false,
        laneCount: 1,
      })),
    });

    render(<App api={api} />);
    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));

    const listbox = await screen.findByRole('listbox', { name: 'Commit graph nodes' });
    const renderedGraphOptions = within(listbox).getAllByRole('option');
    expect(renderedGraphOptions.length).toBeGreaterThan(0);
    expect(renderedGraphOptions.length).toBeLessThan(60);

    const commitsList = screen.getByRole('list', { name: 'Commits' });
    const renderedListItems = within(commitsList).getAllByRole('listitem');
    expect(renderedListItems.length).toBeGreaterThan(0);
    expect(renderedListItems.length).toBeLessThan(60);

    // Jumping to End via graph keyboard nav brings node #1999 into view & selects it
    fireEvent.keyDown(listbox, { key: 'End' });
    await waitFor(() => {
      expect(
        within(listbox).getByRole('option', { name: /Commit entry #1999/i }),
      ).toHaveAttribute('aria-selected', 'true');
      // CommitHistoryList also syncs scroll position so #1999 is rendered & selected
      expect(
        within(commitsList).getByRole('button', { name: /Commit entry #1999/i }),
      ).toHaveAttribute('aria-pressed', 'true');
    });

    // Narrowing a deeply-scrolled 2,000-commit list down to 1,111 matches (still > 150 virtualized,
    // with old scrollTop past the new maxScrollTop) must clamp scrollTop instead of rendering a blank void
    const searchInput = screen.getByLabelText(/Search commits by message, author, or hash/i);
    fireEvent.change(searchInput, { target: { value: 'Commit entry #1' } });
    await waitFor(() => {
      const filteredItems = within(commitsList).getAllByRole('listitem');
      expect(filteredItems.length).toBeGreaterThan(0);
      expect(filteredItems.length).toBeLessThan(60);
    });
  });

  it('exposes SVG listbox via group role, moves DOM focus on visible ArrowDown, and resets drag state', async () => {
    const api = createApi();
    render(<App api={api} />);

    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));
    const listbox = await screen.findByRole('listbox', { name: 'Commit graph nodes' });

    // Outer SVG uses role="group" (never role="img", which hides interactive listbox children)
    const svgEl = listbox.closest('svg');
    expect(svgEl).toHaveAttribute('role', 'group');

    // Moving between already-visible rows immediately transfers focus to the newly selected option
    const firstOption = within(listbox).getByRole('option', {
      name: /Merge feat\/svg-graph into main/i,
    });
    const secondOption = within(listbox).getByRole('option', {
      name: /Mainline docs update/i,
    });
    firstOption.focus();
    fireEvent.keyDown(listbox, { key: 'ArrowDown' });
    expect(secondOption).toHaveAttribute('aria-selected', 'true');
    expect(secondOption).toHaveFocus();

    // Pointer drag over empty viewport followed by pointerUp resets didDragRef so clicks still work
    const viewport = screen.getByTestId('commit-graph-viewport');
    fireEvent.pointerDown(viewport, { button: 0, pointerId: 2, clientX: 400, clientY: 300 });
    fireEvent.pointerMove(viewport, { pointerId: 2, clientX: 350, clientY: 260 });
    fireEvent.pointerUp(viewport, { pointerId: 2, clientX: 350, clientY: 260 });

    await waitFor(() => {
      fireEvent.click(firstOption);
      expect(firstOption).toHaveAttribute('aria-selected', 'true');
    });

    // Switching List -> Graph syncs off-screen selected commit into Graph viewport
    const tablist = screen.getByRole('tablist', { name: 'History view mode' });
    fireEvent.click(within(tablist).getByRole('tab', { name: 'List' }));
    fireEvent.click(screen.getByRole('button', { name: /Implement deterministic lane layout/i }));
    fireEvent.click(within(tablist).getByRole('tab', { name: 'Graph' }));

    const remountedListbox = await screen.findByRole('listbox', { name: 'Commit graph nodes' });
    expect(
      within(remountedListbox).getByRole('option', {
        name: /Implement deterministic lane layout/i,
      }),
    ).toHaveAttribute('aria-selected', 'true');
  });

  it('displays structured error banner when getCommitGraph fails', async () => {
    const api = createApi({
      getCommitGraph: vi.fn(async () => {
        throw {
          code: 'InternalError',
          message: 'Graph computation failed',
        };
      }),
    });

    render(<App api={api} />);
    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('InternalError');
    expect(alert).toHaveTextContent('Graph computation failed');
    expect(api.closeRepository).toHaveBeenCalledWith('s1');
  });

  it('preserves graph viewport pan and zoom on Load More growth when selectedCommitOid is unchanged', () => {
    function buildLinearSlice(total: number, hasMore: boolean): CommitGraph {
      const nodes: GraphNode[] = [];
      const edges: GraphEdge[] = [];
      const headOid = String(1).padStart(40, '0');

      for (let i = 0; i < total; i += 1) {
        const oid = String(i + 1).padStart(40, '0');
        const parentOid = i + 1 < total ? String(i + 2).padStart(40, '0') : null;
        nodes.push({
          oid,
          shortOid: oid.slice(0, 7),
          summary: `Paged commit #${i}`,
          authorName: 'Waiz',
          authorTimestamp: 1_700_000_000 - i,
          parentOids: parentOid ? [parentOid] : [],
          lane: 0,
          row: i,
          isRoot: !hasMore && parentOid === null,
          isMerge: false,
          hasMissingParents: hasMore && parentOid === null,
          decorations: [],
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

      return {
        nodes,
        edges,
        references: {
          head: {
            kind: 'attached',
            fullName: 'refs/heads/main',
            shorthand: 'main',
            oid: headOid,
          },
          localBranches: [],
          remoteBranches: [],
          tags: [],
        },
        visibleCommitCount: total,
        historyTruncated: hasMore,
        historyLimit: 2000,
        hasMore,
        missingParentIds: [],
        isEmpty: false,
        laneCount: 1,
      };
    }

    const initialGraph = buildLinearSlice(40, true);
    const expandedGraph = buildLinearSlice(80, false);
    const selectedHeadOid = initialGraph.nodes[0]!.oid;
    const onSelectCommit = vi.fn();

    const { rerender } = render(
      <CommitGraphCanvas
        graph={initialGraph}
        selectedCommitOid={selectedHeadOid}
        matchingCommitOids={null}
        isListVisible={true}
        onSelectCommit={onSelectCommit}
      />,
    );

    const transformGroup = screen.getByTestId('commit-graph-transform');
    const viewport = screen.getByTestId('commit-graph-viewport');
    expect(transformGroup.getAttribute('transform')).toBe('translate(0, 0) scale(1)');

    // Zoom in and scroll away from row 0 so row 0 is off-screen above the viewport
    fireEvent.click(screen.getByRole('button', { name: 'Zoom in graph' }));
    fireEvent.wheel(viewport, { deltaY: 600 });

    const pannedTransform = transformGroup.getAttribute('transform');
    expect(pannedTransform).toBe('translate(-40, -642) scale(1.2)');
    expect(screen.queryByRole('option', { name: /Paged commit #0\b/i })).not.toBeInTheDocument();

    // Appending rows (Load More) with unchanged selectedCommitOid must preserve pan/zoom
    rerender(
      <CommitGraphCanvas
        graph={expandedGraph}
        selectedCommitOid={selectedHeadOid}
        matchingCommitOids={null}
        isListVisible={true}
        onSelectCommit={onSelectCommit}
      />,
    );

    expect(screen.getByText('80 nodes')).toBeInTheDocument();
    expect(transformGroup.getAttribute('transform')).toBe(pannedTransform);
    expect(screen.queryByRole('option', { name: /Paged commit #0\b/i })).not.toBeInTheDocument();

    // Changing selectedCommitOid to an appended off-screen node still pans cleanly to reveal it
    const appendedCommitOid = expandedGraph.nodes[70]!.oid;
    rerender(
      <CommitGraphCanvas
        graph={expandedGraph}
        selectedCommitOid={appendedCommitOid}
        matchingCommitOids={null}
        isListVisible={true}
        onSelectCommit={onSelectCommit}
      />,
    );

    expect(transformGroup.getAttribute('transform')).not.toBe(pannedTransform);
    expect(screen.getByRole('option', { name: /Paged commit #70\b/i })).toHaveAttribute(
      'aria-selected',
      'true',
    );
  });

  it('pans cleanly when selectedCommitOid first resolves into graph and preserves panY across App Load More Commits', async () => {
    const pageSize = 40;
    const total = 80;
    const allCommits: CommitSummary[] = [];
    const allNodes: GraphNode[] = [];
    const allEdges: GraphEdge[] = [];

    for (let i = 0; i < total; i += 1) {
      const oid = String(i + 1).padStart(40, '0');
      const parentOid = i + 1 < total ? String(i + 2).padStart(40, '0') : null;
      allCommits.push({
        oid,
        shortOid: oid.slice(0, 7),
        summary: `Streamed commit #${i}`,
        message: `Streamed commit #${i}`,
        authorName: 'Waiz',
        authorEmail: 'waiz@example.com',
        authorTimestamp: 1_700_000_000 - i,
        authorOffsetMinutes: 0,
        committerName: 'Waiz',
        committerEmail: 'waiz@example.com',
        committerTimestamp: 1_700_000_000 - i,
        committerOffsetMinutes: 0,
        parentOids: parentOid ? [parentOid] : [],
        isRoot: parentOid === null,
        isMerge: false,
        decorations: [],
      });
      allNodes.push({
        oid,
        shortOid: oid.slice(0, 7),
        summary: `Streamed commit #${i}`,
        authorName: 'Waiz',
        authorTimestamp: 1_700_000_000 - i,
        parentOids: parentOid ? [parentOid] : [],
        lane: 0,
        row: i,
        isRoot: parentOid === null,
        isMerge: false,
        hasMissingParents: false,
        decorations: [],
      });
      if (parentOid) {
        allEdges.push({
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

    const references = {
      head: {
        kind: 'attached' as const,
        fullName: 'refs/heads/main',
        shorthand: 'main',
        oid: allCommits[0]!.oid,
      },
      localBranches: [],
      remoteBranches: [],
      tags: [],
    };

    const page1Graph: CommitGraph = {
      nodes: allNodes.slice(0, pageSize).map((n, idx) =>
        idx === pageSize - 1 ? { ...n, hasMissingParents: true } : n,
      ),
      edges: allEdges.slice(0, pageSize - 1),
      references,
      visibleCommitCount: pageSize,
      historyTruncated: true,
      historyLimit: 2000,
      hasMore: true,
      missingParentIds: [allCommits[pageSize]!.oid],
      isEmpty: false,
      laneCount: 1,
    };

    const extendedGraph: CommitGraph = {
      nodes: allNodes,
      edges: allEdges,
      references,
      visibleCommitCount: total,
      historyTruncated: false,
      historyLimit: 2000,
      hasMore: false,
      missingParentIds: [],
      isEmpty: false,
      laneCount: 1,
    };

    // First verify direct CommitGraphCanvas behavior when selectedCommitOid initially sits outside page 1
    const deferredTargetOid = allNodes[65]!.oid;
    const { rerender, unmount } = render(
      <CommitGraphCanvas
        graph={page1Graph}
        selectedCommitOid={deferredTargetOid}
        matchingCommitOids={null}
        isListVisible={true}
        onSelectCommit={vi.fn()}
      />,
    );

    expect(screen.getByTestId('commit-graph-transform').getAttribute('transform')).toBe(
      'translate(0, 0) scale(1)',
    );
    rerender(
      <CommitGraphCanvas
        graph={extendedGraph}
        selectedCommitOid={deferredTargetOid}
        matchingCommitOids={null}
        isListVisible={true}
        onSelectCommit={vi.fn()}
      />,
    );
    expect(screen.getByTestId('commit-graph-transform').getAttribute('transform')).not.toBe(
      'translate(0, 0) scale(1)',
    );
    expect(screen.getByRole('option', { name: /Streamed commit #65\b/i })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    unmount();

    // Now verify full App Load More Commits flow preserves scrolled graph viewport
    const summary: RepositorySummary = {
      name: 'PagedRepo',
      path: 'C:\\projects\\PagedRepo',
      isBare: false,
      isEmpty: false,
      isShallow: false,
      head: references.head,
      localBranchCount: 1,
      remoteBranchCount: 0,
      tagCount: 0,
      visibleCommitCount: pageSize,
      historyTruncated: true,
      historyLimit: 2000,
    };

    const api = createApi({
      openRepository: vi.fn(async () => ({ sessionId: 's-paged', summary })),
      getCommitHistory: vi.fn(async (_sessionId: string, options?: { offset?: number }) => {
        if (options?.offset === pageSize) {
          return {
            commits: allCommits.slice(pageSize),
            visibleCommitCount: total,
            historyTruncated: false,
            historyLimit: 2000,
            offset: pageSize,
            hasMore: false,
            nextOffset: null,
            missingParentIds: [],
            isEmpty: false,
            references,
          };
        }
        return {
          commits: allCommits.slice(0, pageSize),
          visibleCommitCount: pageSize,
          historyTruncated: true,
          historyLimit: 2000,
          offset: 0,
          hasMore: true,
          nextOffset: pageSize,
          missingParentIds: [allCommits[pageSize]!.oid],
          isEmpty: false,
          references,
        };
      }),
      getCommitGraph: vi.fn(async (_sessionId: string, options?: { limit?: number }) => {
        if ((options?.limit ?? 0) > 2000) {
          return extendedGraph;
        }
        return page1Graph;
      }),
    });

    render(<App api={api} />);
    fireEvent.click(screen.getByRole('button', { name: /Open Local Repository/i }));

    await screen.findByRole('listbox', { name: 'Commit graph nodes' });
    const viewport = screen.getByTestId('commit-graph-viewport');
    const transformGroup = screen.getByTestId('commit-graph-transform');

    fireEvent.wheel(viewport, { deltaY: 600 });
    expect(transformGroup.getAttribute('transform')).toBe('translate(0, -600) scale(1)');

    fireEvent.click(screen.getByRole('button', { name: 'Load More Commits' }));

    await waitFor(() => {
      expect(screen.getByText('80 nodes')).toBeInTheDocument();
    });
    expect(transformGroup.getAttribute('transform')).toBe('translate(0, -600) scale(1)');
  });
});
