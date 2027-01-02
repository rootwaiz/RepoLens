import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';

import type {
  AnalyticsOptions,
  CacheClearResult,
  CancelOperationResult,
  CommitDetail,
  CommitDiff,
  CommitGraph,
  CommitHistory,
  CompareOptions,
  ContributorAnalytics,
  DiffOptions,
  HistoryOptions,
  OpenedSessionDto,
  OperationProgressEvent,
  ReferenceComparison,
  ReferencesSnapshot,
  RepositoryCacheStatus,
  RepositorySummary,
} from '../types/repository';

export interface RepoLensApi {
  pickRepositoryDirectory: () => Promise<string | null>;
  openRepository: (path: string) => Promise<OpenedSessionDto>;
  closeRepository: (sessionId: string) => Promise<void>;
  getRepositorySummary: (
    sessionId: string,
    limit?: number,
    operationId?: string,
  ) => Promise<RepositorySummary>;
  getReferences: (sessionId: string) => Promise<ReferencesSnapshot>;
  getCommitHistory: (
    sessionId: string,
    options?: HistoryOptions,
    operationId?: string,
  ) => Promise<CommitHistory>;
  getCommitGraph: (
    sessionId: string,
    options?: HistoryOptions,
    operationId?: string,
  ) => Promise<CommitGraph>;
  getCommitDetail: (
    sessionId: string,
    commitOid: string,
    options?: DiffOptions,
  ) => Promise<CommitDetail>;
  getCommitDiff: (
    sessionId: string,
    commitOid: string,
    options?: DiffOptions,
  ) => Promise<CommitDiff>;
  compareReferences: (
    sessionId: string,
    baseRef: string,
    targetRef: string,
    options?: CompareOptions,
  ) => Promise<ReferenceComparison>;
  getContributorAnalytics: (
    sessionId: string,
    options?: AnalyticsOptions,
    operationId?: string,
  ) => Promise<ContributorAnalytics>;
  getCacheStatus: (sessionId: string) => Promise<RepositoryCacheStatus>;
  clearRepositoryCache: (
    sessionId?: string | null,
    clearAll?: boolean,
  ) => Promise<CacheClearResult>;
  cancelRepositoryOperation?: (
    operationId?: string | null,
    sessionId?: string | null,
  ) => Promise<CancelOperationResult>;
  onOperationProgress?: (
    handler: (event: OperationProgressEvent) => void,
  ) => Promise<() => void>;
}

function assertTauriRuntime(): void {
  if (!isTauri()) {
    throw {
      code: 'UnsupportedRepositoryState',
      message:
        'Desktop IPC is unavailable outside the Tauri window. Launch RepoLens via Tauri (`pnpm tauri dev`) to open local repositories.',
    };
  }
}

export const tauriRepoLensApi: RepoLensApi = {
  async pickRepositoryDirectory(): Promise<string | null> {
    assertTauriRuntime();
    const selected = await open({
      directory: true,
      multiple: false,
      title: 'Open Local Git Repository',
    });

    if (typeof selected === 'string' && selected.trim().length > 0) {
      return selected;
    }
    return null;
  },

  async openRepository(path: string): Promise<OpenedSessionDto> {
    assertTauriRuntime();
    return invoke<OpenedSessionDto>('open_repository', { path });
  },

  async closeRepository(sessionId: string): Promise<void> {
    assertTauriRuntime();
    return invoke<void>('close_repository', { sessionId });
  },

  async getRepositorySummary(
    sessionId: string,
    limit?: number,
    operationId?: string,
  ): Promise<RepositorySummary> {
    assertTauriRuntime();
    return invoke<RepositorySummary>('get_repository_summary', {
      sessionId,
      limit: limit ?? null,
      operationId: operationId ?? null,
    });
  },

  async getReferences(sessionId: string): Promise<ReferencesSnapshot> {
    assertTauriRuntime();
    return invoke<ReferencesSnapshot>('get_references', { sessionId });
  },

  async getCommitHistory(
    sessionId: string,
    options?: HistoryOptions,
    operationId?: string,
  ): Promise<CommitHistory> {
    assertTauriRuntime();
    return invoke<CommitHistory>('get_commit_history', {
      sessionId,
      options: options ?? null,
      operationId: operationId ?? null,
    });
  },

  async getCommitGraph(
    sessionId: string,
    options?: HistoryOptions,
    operationId?: string,
  ): Promise<CommitGraph> {
    assertTauriRuntime();
    return invoke<CommitGraph>('get_commit_graph', {
      sessionId,
      options: options ?? null,
      operationId: operationId ?? null,
    });
  },

  async getCommitDetail(
    sessionId: string,
    commitOid: string,
    options?: DiffOptions,
  ): Promise<CommitDetail> {
    assertTauriRuntime();
    return invoke<CommitDetail>('get_commit_detail', {
      sessionId,
      commitOid,
      options: options ?? null,
    });
  },

  async getCommitDiff(
    sessionId: string,
    commitOid: string,
    options?: DiffOptions,
  ): Promise<CommitDiff> {
    assertTauriRuntime();
    return invoke<CommitDiff>('get_commit_diff', {
      sessionId,
      commitOid,
      options: options ?? null,
    });
  },

  async compareReferences(
    sessionId: string,
    baseRef: string,
    targetRef: string,
    options?: CompareOptions,
  ): Promise<ReferenceComparison> {
    assertTauriRuntime();
    return invoke<ReferenceComparison>('compare_references', {
      sessionId,
      baseRef,
      targetRef,
      options: options ?? null,
    });
  },

  async getContributorAnalytics(
    sessionId: string,
    options?: AnalyticsOptions,
    operationId?: string,
  ): Promise<ContributorAnalytics> {
    assertTauriRuntime();
    return invoke<ContributorAnalytics>('get_contributor_analytics', {
      sessionId,
      options: options ?? null,
      operationId: operationId ?? null,
    });
  },

  async getCacheStatus(sessionId: string): Promise<RepositoryCacheStatus> {
    assertTauriRuntime();
    return invoke<RepositoryCacheStatus>('get_cache_status', { sessionId });
  },

  async clearRepositoryCache(
    sessionId?: string | null,
    clearAll?: boolean,
  ): Promise<CacheClearResult> {
    assertTauriRuntime();
    return invoke<CacheClearResult>('clear_repository_cache', {
      sessionId: sessionId ?? null,
      clearAll: clearAll ?? null,
    });
  },

  async cancelRepositoryOperation(
    operationId?: string | null,
    sessionId?: string | null,
  ): Promise<CancelOperationResult> {
    assertTauriRuntime();
    return invoke<CancelOperationResult>('cancel_repository_operation', {
      operationId: operationId ?? null,
      sessionId: sessionId ?? null,
    });
  },

  async onOperationProgress(
    handler: (event: OperationProgressEvent) => void,
  ): Promise<() => void> {
    assertTauriRuntime();
    return listen<OperationProgressEvent>('repolens://operation-progress', (event) => {
      handler(event.payload);
    });
  },
};
