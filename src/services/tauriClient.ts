import { invoke, isTauri } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';

import type {
  CommitGraph,
  CommitHistory,
  HistoryOptions,
  OpenedSessionDto,
  ReferencesSnapshot,
  RepositorySummary,
} from '../types/repository';

export interface RepoLensApi {
  pickRepositoryDirectory: () => Promise<string | null>;
  openRepository: (path: string) => Promise<OpenedSessionDto>;
  closeRepository: (sessionId: string) => Promise<void>;
  getRepositorySummary: (sessionId: string, limit?: number) => Promise<RepositorySummary>;
  getReferences: (sessionId: string) => Promise<ReferencesSnapshot>;
  getCommitHistory: (sessionId: string, options?: HistoryOptions) => Promise<CommitHistory>;
  getCommitGraph: (sessionId: string, options?: HistoryOptions) => Promise<CommitGraph>;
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

  async getRepositorySummary(sessionId: string, limit?: number): Promise<RepositorySummary> {
    assertTauriRuntime();
    return invoke<RepositorySummary>('get_repository_summary', {
      sessionId,
      limit: limit ?? null,
    });
  },

  async getReferences(sessionId: string): Promise<ReferencesSnapshot> {
    assertTauriRuntime();
    return invoke<ReferencesSnapshot>('get_references', { sessionId });
  },

  async getCommitHistory(sessionId: string, options?: HistoryOptions): Promise<CommitHistory> {
    assertTauriRuntime();
    return invoke<CommitHistory>('get_commit_history', {
      sessionId,
      options: options ?? null,
    });
  },

  async getCommitGraph(sessionId: string, options?: HistoryOptions): Promise<CommitGraph> {
    assertTauriRuntime();
    return invoke<CommitGraph>('get_commit_graph', {
      sessionId,
      options: options ?? null,
    });
  },
};
