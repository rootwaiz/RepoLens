import { fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { ContributorAnalyticsView } from '../src/features/analytics/ContributorAnalyticsView';
import { BranchComparisonView } from '../src/features/compare/BranchComparisonView';
import { RepositoryOverviewView } from '../src/features/overview/RepositoryOverviewView';
import type {
  ActivityBucket,
  AppError,
  CommitSummary,
  ContributorAnalytics,
  ReferenceComparison,
  ReferencesSnapshot,
  RepositorySummary,
} from '../src/types/repository';

const HEAD_OID = '1111111111111111111111111111111111111111';
const FEATURE_OID = '2222222222222222222222222222222222222222';
const MERGE_BASE_OID = '0000000000000000000000000000000000000001';

function buildReferences(): ReferencesSnapshot {
  return {
    head: {
      kind: 'attached',
      fullName: 'refs/heads/main',
      shorthand: 'main',
      oid: HEAD_OID,
    },
    localBranches: [
      {
        fullName: 'refs/heads/main',
        name: 'main',
        kind: 'localBranch',
        targetOid: HEAD_OID,
        isHead: true,
        isAnnotatedTag: false,
        tagMessage: null,
      },
      {
        fullName: 'refs/heads/feature/analytics',
        name: 'feature/analytics',
        kind: 'localBranch',
        targetOid: FEATURE_OID,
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
        targetOid: HEAD_OID,
        isHead: false,
        isAnnotatedTag: false,
        tagMessage: null,
      },
    ],
    tags: [
      {
        fullName: 'refs/tags/v0.3.0',
        name: 'v0.3.0',
        kind: 'tag',
        targetOid: HEAD_OID,
        isHead: false,
        isAnnotatedTag: true,
        tagMessage: 'Phase 3 release',
      },
    ],
  };
}

function buildSummary(overrides: Partial<RepositorySummary> = {}): RepositorySummary {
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
      oid: HEAD_OID,
    },
    localBranchCount: 2,
    remoteBranchCount: 1,
    tagCount: 1,
    visibleCommitCount: 12,
    historyTruncated: false,
    historyLimit: 2000,
    ...overrides,
  };
}

function buildAnalytics(overrides: Partial<ContributorAnalytics> = {}): ContributorAnalytics {
  const contributors = [
    {
      identityKey: 'waiz@example.com',
      displayName: 'Waiz',
      email: 'waiz@example.com',
      commitCount: 9,
      sharePercent: 75,
      additions: 420,
      deletions: 85,
      firstCommitTimestamp: 1_700_000_000, // 2023-11-14 22:13 UTC
      lastCommitTimestamp: 1_700_200_000, // 2023-11-17 05:46 UTC
    },
    {
      identityKey: 'name:bot',
      displayName: 'Release Bot',
      email: null,
      commitCount: 3,
      sharePercent: 25,
      additions: 40,
      deletions: 10,
      firstCommitTimestamp: 1_700_100_000,
      lastCommitTimestamp: 1_700_150_000,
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
        oid: HEAD_OID,
      },
      isBare: false,
      isEmpty: false,
      isShallow: false,
      localBranchCount: 2,
      remoteBranchCount: 1,
      tagCount: 1,
      visibleCommitCount: 12,
      contributorCount: 2,
      historyTruncated: false,
      isPartial: false,
      latestCommitTimestamp: 1_700_200_000,
      earliestVisibleTimestamp: 1_700_000_000,
      activeDaysCount: 4,
    },
    totalCommitsAnalyzed: 12,
    historyTruncated: false,
    isPartial: false,
    lineStatsAvailable: true,
    lineStatsCommitsAnalyzed: 12,
    lineStatsTruncated: false,
    totalAdditions: 460,
    totalDeletions: 95,
    contributorCount: 2,
    contributors,
    mostActiveContributors: contributors,
    activityByDay: [
      { period: '2023-11-14', commitCount: 4, additions: 200, deletions: 20 },
      { period: '2023-11-15', commitCount: 3, additions: 120, deletions: 35 },
      { period: '2023-11-16', commitCount: 2, additions: 80, deletions: 20 },
      { period: '2023-11-17', commitCount: 3, additions: 60, deletions: 20 },
    ],
    activityByMonth: [
      { period: '2023-10', commitCount: 2, additions: 50, deletions: 5 },
      { period: '2023-11', commitCount: 10, additions: 410, deletions: 90 },
    ],
    ...overrides,
  };
}

function buildCommit(oid: string, summary: string, authorName: string): CommitSummary {
  return {
    oid,
    shortOid: oid.slice(0, 7),
    summary,
    message: summary,
    authorName,
    authorEmail: `${authorName.toLowerCase()}@example.com`,
    authorTimestamp: 1_700_100_000,
    authorOffsetMinutes: 0,
    committerName: authorName,
    committerEmail: `${authorName.toLowerCase()}@example.com`,
    committerTimestamp: 1_700_100_000,
    committerOffsetMinutes: 0,
    parentOids: [MERGE_BASE_OID],
    isRoot: false,
    isMerge: false,
    decorations: [],
  };
}

function buildComparison(overrides: Partial<ReferenceComparison> = {}): ReferenceComparison {
  return {
    baseRef: 'refs/heads/main',
    targetRef: 'refs/heads/feature/analytics',
    baseOid: HEAD_OID,
    targetOid: FEATURE_OID,
    mergeBaseOid: MERGE_BASE_OID,
    aheadCount: 2,
    behindCount: 1,
    aheadCommits: [
      buildCommit(FEATURE_OID, 'Add contributor timeline chart', 'Waiz'),
      buildCommit('3333333333333333333333333333333333333333', 'Compute monthly buckets', 'Alice'),
    ],
    behindCommits: [buildCommit('4444444444444444444444444444444444444444', 'Update README badges', 'Waiz')],
    aheadTruncated: false,
    behindTruncated: false,
    changedFileCount: 4,
    totalAdditions: 145,
    totalDeletions: 28,
    files: [
      {
        path: 'src/features/analytics/ContributorAnalyticsView.tsx',
        oldPath: null,
        status: 'added',
        isBinary: false,
        additions: 120,
        deletions: 0,
      },
      {
        path: 'src/app/App.tsx',
        oldPath: null,
        status: 'modified',
        isBinary: false,
        additions: 15,
        deletions: 8,
      },
      {
        path: 'src/old-file.ts',
        oldPath: null,
        status: 'deleted',
        isBinary: false,
        additions: 0,
        deletions: 20,
      },
      {
        path: 'docs/new-guide.md',
        oldPath: 'docs/old-guide.md',
        status: 'renamed',
        isBinary: false,
        additions: 10,
        deletions: 0,
      },
      {
        path: 'assets/logo.png',
        oldPath: null,
        status: 'copied',
        isBinary: true,
        additions: 0,
        deletions: 0,
      },
    ],
    filesTruncated: false,
    truncationReason: null,
    isIdentical: false,
    ...overrides,
  };
}

describe('RepositoryOverviewView', () => {
  it('renders repository summary, HEAD/bare/shallow badges, analytics KPIs, top contributors, and navigation callbacks', () => {
    const onNavigateView = vi.fn();
    const onRetry = vi.fn();

    render(
      <RepositoryOverviewView
        summary={buildSummary({ isBare: true, isShallow: true })}
        references={buildReferences()}
        analytics={buildAnalytics()}
        isLoading={false}
        error={null}
        onRetry={onRetry}
        onNavigateView={onNavigateView}
      />,
    );

    expect(screen.getByRole('heading', { name: 'RepoLens' })).toBeInTheDocument();
    expect(screen.getByText('C:\\projects\\RepoLens')).toBeInTheDocument();
    expect(screen.getByText('HEAD: main')).toBeInTheDocument();
    expect(screen.getByText('Bare')).toBeInTheDocument();
    expect(screen.getByText('Shallow')).toBeInTheDocument();

    expect(screen.getByText('Visible Commits')).toBeInTheDocument();
    expect(screen.getByText('12')).toBeInTheDocument();
    expect(screen.getByText('Local Branches')).toBeInTheDocument();
    expect(screen.getByText('Remote Branches')).toBeInTheDocument();
    expect(screen.getByText('Tags')).toBeInTheDocument();
    expect(screen.getByText('Contributors')).toBeInTheDocument();
    expect(screen.getByText('Active Days')).toBeInTheDocument();

    expect(screen.getByText('2023-11-17 05:46 UTC')).toBeInTheDocument();
    expect(screen.getByText('2023-11-14 22:13 UTC')).toBeInTheDocument();
    expect(screen.getByText('#1 Waiz')).toBeInTheDocument();
    expect(screen.getByText('waiz@example.com')).toBeInTheDocument();
    expect(screen.getByText('#2 Release Bot')).toBeInTheDocument();
    expect(screen.getByText('(no email)')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /Commit History/i }));
    fireEvent.click(screen.getByRole('button', { name: /Compare Branches/i }));
    fireEvent.click(screen.getByRole('button', { name: /Contributor Analytics/i }));

    expect(onNavigateView).toHaveBeenNthCalledWith(1, 'history');
    expect(onNavigateView).toHaveBeenNthCalledWith(2, 'compare');
    expect(onNavigateView).toHaveBeenNthCalledWith(3, 'analytics');
  });

  it('explicitly labels visible commits as (partial) when historyTruncated or analytics.isPartial is true', () => {
    const analytics = buildAnalytics({
      isPartial: true,
      historyTruncated: true,
      totalCommitsAnalyzed: 500,
    });
    analytics.overview.visibleCommitCount = 500;
    analytics.overview.isPartial = true;
    analytics.overview.historyTruncated = true;

    render(
      <RepositoryOverviewView
        summary={buildSummary({
          visibleCommitCount: 500,
          historyTruncated: true,
          historyLimit: 500,
        })}
        references={buildReferences()}
        analytics={analytics}
        isLoading={false}
        error={null}
        onRetry={vi.fn()}
        onNavigateView={vi.fn()}
      />,
    );

    expect(screen.getByText('Visible Commits (partial)')).toBeInTheDocument();
    expect(screen.getByText('Partial History')).toBeInTheDocument();
    expect(screen.getByText(/Partial repository overview:/i)).toBeInTheDocument();
  });

  it('renders empty unborn repository state cleanly', () => {
    const emptyAnalytics = buildAnalytics({
      totalCommitsAnalyzed: 0,
      contributorCount: 0,
      contributors: [],
      mostActiveContributors: [],
      activityByDay: [],
      activityByMonth: [],
      totalAdditions: 0,
      totalDeletions: 0,
    });
    emptyAnalytics.overview.isEmpty = true;
    emptyAnalytics.overview.head = { kind: 'unborn', branchName: 'main' };
    emptyAnalytics.overview.visibleCommitCount = 0;
    emptyAnalytics.overview.contributorCount = 0;
    emptyAnalytics.overview.activeDaysCount = 0;
    emptyAnalytics.overview.latestCommitTimestamp = null;
    emptyAnalytics.overview.earliestVisibleTimestamp = null;

    render(
      <RepositoryOverviewView
        summary={buildSummary({
          isEmpty: true,
          head: { kind: 'unborn', branchName: 'main' },
          localBranchCount: 0,
          remoteBranchCount: 0,
          tagCount: 0,
          visibleCommitCount: 0,
        })}
        references={{
          head: { kind: 'unborn', branchName: 'main' },
          localBranches: [],
          remoteBranches: [],
          tags: [],
        }}
        analytics={emptyAnalytics}
        isLoading={false}
        error={null}
        onRetry={vi.fn()}
        onNavigateView={vi.fn()}
      />,
    );

    expect(screen.getByText('Empty Unborn Repository')).toBeInTheDocument();
    expect(screen.getByText(/unborn branch "main"/i)).toBeInTheDocument();
    expect(screen.getAllByText('No commits').length).toBe(2);
    expect(screen.getByText('No contributor commits recorded yet.')).toBeInTheDocument();
  });

  it('renders loading indicator and structured ErrorBanner with Retry button on error', () => {
    const onRetry = vi.fn();
    const { rerender } = render(
      <RepositoryOverviewView
        summary={buildSummary()}
        references={buildReferences()}
        analytics={null}
        isLoading={true}
        error={null}
        onRetry={onRetry}
        onNavigateView={vi.fn()}
      />,
    );

    expect(screen.getByRole('status')).toHaveTextContent(
      'Loading repository overview analytics...',
    );

    const err: AppError = {
      code: 'InternalError',
      message: 'Failed to aggregate repository overview.',
    };
    rerender(
      <RepositoryOverviewView
        summary={buildSummary()}
        references={buildReferences()}
        analytics={null}
        isLoading={false}
        error={err}
        onRetry={onRetry}
        onNavigateView={vi.fn()}
      />,
    );

    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent('InternalError');
    expect(alert).toHaveTextContent('Failed to aggregate repository overview.');

    fireEvent.click(screen.getByRole('button', { name: 'Retry Overview Analytics' }));
    expect(onRetry).toHaveBeenCalledTimes(1);
  });
});

describe('BranchComparisonView', () => {
  it('renders grouped reference selectors, triggers selection/swap/compare callbacks, and displays diverging commits & files', () => {
    const onChangeBaseRef = vi.fn();
    const onChangeTargetRef = vi.fn();
    const onCompare = vi.fn();
    const onSwapRefs = vi.fn();
    const onSelectCommit = vi.fn();

    render(
      <BranchComparisonView
        sessionId="session-1"
        references={buildReferences()}
        comparison={buildComparison()}
        baseRef="refs/heads/main"
        targetRef="refs/heads/feature/analytics"
        isComparing={false}
        error={null}
        onChangeBaseRef={onChangeBaseRef}
        onChangeTargetRef={onChangeTargetRef}
        onCompare={onCompare}
        onSwapRefs={onSwapRefs}
        onSelectCommit={onSelectCommit}
      />,
    );

    const baseSelect = screen.getByLabelText('Base Reference');
    const targetSelect = screen.getByLabelText('Target Reference');

    expect(within(baseSelect).getByRole('group', { name: 'Local Branches' })).toBeInTheDocument();
    expect(within(baseSelect).getByRole('group', { name: 'Remote Branches' })).toBeInTheDocument();
    expect(within(baseSelect).getByRole('group', { name: 'Tags' })).toBeInTheDocument();

    fireEvent.change(baseSelect, { target: { value: 'refs/tags/v0.3.0' } });
    expect(onChangeBaseRef).toHaveBeenCalledWith('refs/tags/v0.3.0');

    fireEvent.change(targetSelect, { target: { value: 'refs/remotes/origin/main' } });
    expect(onChangeTargetRef).toHaveBeenCalledWith('refs/remotes/origin/main');

    fireEvent.click(screen.getByRole('button', { name: 'Swap References' }));
    expect(onSwapRefs).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Compare' }));
    expect(onCompare).toHaveBeenCalledWith('refs/heads/main', 'refs/heads/feature/analytics');

    expect(screen.getByText(MERGE_BASE_OID)).toBeInTheDocument();
    expect(screen.getByText('Ahead Commits (2)')).toBeInTheDocument();
    expect(screen.getByText('Behind Commits (1)')).toBeInTheDocument();
    const filesSection = screen.getByRole('region', { name: 'Changed files summary' });
    expect(within(filesSection).getByText('Changed Files (4)')).toBeInTheDocument();
    expect(within(filesSection).getByText('+145')).toBeInTheDocument();
    expect(within(filesSection).getByText('-28')).toBeInTheDocument();
    expect(within(filesSection).getByText('Added')).toBeInTheDocument();
    expect(within(filesSection).getByText('Modified')).toBeInTheDocument();
    expect(within(filesSection).getByText('Deleted')).toBeInTheDocument();
    expect(within(filesSection).getByText('Renamed')).toBeInTheDocument();
    expect(within(filesSection).getByText('Copied')).toBeInTheDocument();
    expect(within(filesSection).getByText('Binary')).toBeInTheDocument();
    expect(within(filesSection).getByText('docs/old-guide.md → docs/new-guide.md')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /Add contributor timeline chart/i }));
    expect(onSelectCommit).toHaveBeenCalledWith(FEATURE_OID);

    fireEvent.click(screen.getByRole('button', { name: 'Inspect Merge Base' }));
    expect(onSelectCommit).toHaveBeenCalledWith(MERGE_BASE_OID);
  });

  it('displays identical branches state, unrelated histories message, and truncation notices', () => {
    const { rerender } = render(
      <BranchComparisonView
        sessionId="session-1"
        references={buildReferences()}
        comparison={buildComparison({
          targetRef: 'refs/heads/main',
          targetOid: HEAD_OID,
          mergeBaseOid: HEAD_OID,
          aheadCount: 0,
          behindCount: 0,
          aheadCommits: [],
          behindCommits: [],
          changedFileCount: 0,
          totalAdditions: 0,
          totalDeletions: 0,
          files: [],
          isIdentical: true,
        })}
        baseRef="refs/heads/main"
        targetRef="refs/heads/main"
        isComparing={false}
        error={null}
        onChangeBaseRef={vi.fn()}
        onChangeTargetRef={vi.fn()}
        onCompare={vi.fn()}
        onSwapRefs={vi.fn()}
      />,
    );

    expect(screen.getByText(/References are identical:/i)).toBeInTheDocument();
    expect(screen.getByText('No commits ahead of base reference.')).toBeInTheDocument();
    expect(screen.getByText('No commits behind base reference.')).toBeInTheDocument();
    expect(screen.getByText('No file differences between base and target references.')).toBeInTheDocument();

    rerender(
      <BranchComparisonView
        sessionId="session-1"
        references={buildReferences()}
        comparison={buildComparison({
          mergeBaseOid: null,
          aheadCount: 250,
          behindCount: 150,
          aheadTruncated: true,
          behindTruncated: true,
          filesTruncated: true,
          truncationReason: 'Stopped after 200 changed files.',
        })}
        baseRef="refs/heads/main"
        targetRef="refs/heads/feature/analytics"
        isComparing={false}
        error={null}
        onChangeBaseRef={vi.fn()}
        onChangeTargetRef={vi.fn()}
        onCompare={vi.fn()}
        onSwapRefs={vi.fn()}
      />,
    );

    expect(screen.getByText('No common ancestor (unrelated histories)')).toBeInTheDocument();
    expect(screen.getByText(/displaying 2 of 250 commits/i)).toBeInTheDocument();
    expect(screen.getByText(/displaying 1 of 150 commits/i)).toBeInTheDocument();
    expect(screen.getByText(/Stopped after 200 changed files\./i)).toBeInTheDocument();
  });

  it('handles unborn/empty refs, comparing status, and ErrorBanner cleanly', () => {
    const { rerender } = render(
      <BranchComparisonView
        sessionId="session-empty"
        references={{
          head: { kind: 'unborn', branchName: 'main' },
          localBranches: [],
          remoteBranches: [],
          tags: [],
        }}
        comparison={null}
        baseRef=""
        targetRef=""
        isComparing={false}
        error={null}
        onChangeBaseRef={vi.fn()}
        onChangeTargetRef={vi.fn()}
        onCompare={vi.fn()}
        onSwapRefs={vi.fn()}
      />,
    );

    expect(screen.getByText('No Comparable References')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Compare' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Swap References' })).toBeDisabled();

    rerender(
      <BranchComparisonView
        sessionId="session-1"
        references={buildReferences()}
        comparison={null}
        baseRef="refs/heads/main"
        targetRef="refs/heads/missing"
        isComparing={true}
        error={null}
        onChangeBaseRef={vi.fn()}
        onChangeTargetRef={vi.fn()}
        onCompare={vi.fn()}
        onSwapRefs={vi.fn()}
      />,
    );

    expect(screen.getByRole('status')).toHaveTextContent(
      'Comparing refs/heads/main against refs/heads/missing...',
    );

    rerender(
      <BranchComparisonView
        sessionId="session-1"
        references={buildReferences()}
        comparison={null}
        baseRef="refs/heads/main"
        targetRef="refs/heads/missing"
        isComparing={false}
        error={{
          code: 'ReferenceNotFound',
          message: 'Reference refs/heads/missing does not exist.',
        }}
        onChangeBaseRef={vi.fn()}
        onChangeTargetRef={vi.fn()}
        onCompare={vi.fn()}
        onSwapRefs={vi.fn()}
      />,
    );

    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent('ReferenceNotFound');
    expect(alert).toHaveTextContent('Reference refs/heads/missing does not exist.');
  });
});

describe('ContributorAnalyticsView', () => {
  it('renders KPI strip, semantic contributor leaderboard table, and monthly/daily activity charts and tables', () => {
    const manyDays: ActivityBucket[] = Array.from({ length: 35 }, (_, idx) => {
      const day = String(idx + 1).padStart(2, '0');
      const month = idx < 30 ? '10' : '11';
      const dom = idx < 30 ? day : String(idx - 29).padStart(2, '0');
      return {
        period: `2023-${month}-${dom}`,
        commitCount: (idx % 4) + 1,
        additions: 10 + idx,
        deletions: 2,
      };
    });

    render(
      <ContributorAnalyticsView
        analytics={buildAnalytics({ activityByDay: manyDays })}
        isLoading={false}
        error={null}
        historyLimit={2000}
        onRetry={vi.fn()}
      />,
    );

    expect(screen.getByText('+460')).toBeInTheDocument();
    expect(screen.getByText('-95')).toBeInTheDocument();

    const table = screen.getByRole('table', { name: 'Contributor leaderboard' });
    const columnHeaders = within(table).getAllByRole('columnheader');
    expect(columnHeaders.map((th) => th.textContent)).toEqual([
      'Rank',
      'Contributor',
      'Commits',
      'Share',
      'Changes',
      'First / Last Active',
    ]);
    columnHeaders.forEach((th) => expect(th).toHaveAttribute('scope', 'col'));

    expect(within(table).getByText('#1')).toBeInTheDocument();
    expect(within(table).getByText('Waiz')).toBeInTheDocument();
    expect(within(table).getByText('waiz@example.com')).toBeInTheDocument();
    expect(within(table).getByText('75.0%')).toBeInTheDocument();
    expect(within(table).getByRole('progressbar', { name: 'Waiz commit share' })).toHaveAttribute(
      'aria-valuenow',
      '75',
    );
    expect(within(table).getByText('Release Bot')).toBeInTheDocument();
    expect(within(table).getByText('(no email)')).toBeInTheDocument();

    expect(screen.getByRole('img', { name: /Monthly Activity/i })).toBeInTheDocument();
    expect(screen.getByRole('img', { name: /Daily Activity/i })).toBeInTheDocument();
    expect(screen.getByText('Latest 30 of 35 active days')).toBeInTheDocument();
    expect(screen.getByRole('table', { name: 'Monthly Activity table' })).toBeInTheDocument();
    expect(screen.getByRole('table', { name: 'Daily Activity table' })).toBeInTheDocument();
  });

  it('displays partial-history warning banner and bounded line-stats notice', () => {
    render(
      <ContributorAnalyticsView
        analytics={buildAnalytics({
          isPartial: true,
          historyTruncated: true,
          totalCommitsAnalyzed: 500,
          lineStatsTruncated: true,
          lineStatsCommitsAnalyzed: 100,
        })}
        isLoading={false}
        error={null}
        historyLimit={500}
        onRetry={vi.fn()}
      />,
    );

    expect(screen.getByText('Partial History')).toBeInTheDocument();
    expect(screen.getByText('Commits Analyzed (partial)')).toBeInTheDocument();
    expect(
      screen.getByText(
        /Partial history: Analytics reflect the loaded 500 commits within the 500-commit history limit/i,
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        /Bounded line statistics: Addition and deletion totals cover 100 of 500 analyzed commits/i,
      ),
    ).toBeInTheDocument();
  });

  it('handles empty repository, loading state, unavailable line stats, and error retry state cleanly', () => {
    const onRetry = vi.fn();
    const { rerender } = render(
      <ContributorAnalyticsView
        analytics={null}
        isLoading={true}
        error={null}
        historyLimit={2000}
        onRetry={onRetry}
      />,
    );

    expect(screen.getByRole('status')).toHaveTextContent(
      'Analyzing contributor commits and activity timelines...',
    );

    rerender(
      <ContributorAnalyticsView
        analytics={null}
        isLoading={false}
        error={{
          code: 'InternalError',
          message: 'Analytics failed to compute.',
        }}
        historyLimit={2000}
        onRetry={onRetry}
      />,
    );

    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent('InternalError');
    expect(alert).toHaveTextContent('Analytics failed to compute.');
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    expect(onRetry).toHaveBeenCalledTimes(1);

    const empty = buildAnalytics({
      totalCommitsAnalyzed: 0,
      contributorCount: 0,
      contributors: [],
      mostActiveContributors: [],
      activityByDay: [],
      activityByMonth: [],
      lineStatsAvailable: false,
      lineStatsCommitsAnalyzed: 0,
      totalAdditions: 0,
      totalDeletions: 0,
    });
    empty.overview.activeDaysCount = 0;

    rerender(
      <ContributorAnalyticsView
        analytics={empty}
        isLoading={false}
        error={null}
        historyLimit={2000}
        onRetry={onRetry}
      />,
    );

    expect(screen.getByText('No Commits Analyzed')).toBeInTheDocument();
    expect(screen.getByText('Unavailable')).toBeInTheDocument();
  });
});
