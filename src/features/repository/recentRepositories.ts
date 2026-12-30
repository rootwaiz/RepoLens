export interface RecentRepositoryItem {
  path: string;
  name: string;
  lastOpenedAt: string;
}

const STORAGE_KEY = 'repolens.recentRepos.v1';
const MAX_RECENT = 8;

function isValidItem(value: unknown): value is RecentRepositoryItem {
  if (typeof value !== 'object' || value === null) {
    return false;
  }
  const obj = value as Record<string, unknown>;
  return (
    typeof obj.path === 'string' &&
    obj.path.length > 0 &&
    typeof obj.name === 'string' &&
    typeof obj.lastOpenedAt === 'string'
  );
}

export function loadRecentRepositories(): RecentRepositoryItem[] {
  try {
    if (typeof window === 'undefined' || !window.localStorage) {
      return [];
    }
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) {
      return [];
    }
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) {
      return [];
    }
    return parsed.filter(isValidItem).slice(0, MAX_RECENT);
  } catch {
    return [];
  }
}

export function saveRecentRepository(item: Omit<RecentRepositoryItem, 'lastOpenedAt'>): RecentRepositoryItem[] {
  const existing = loadRecentRepositories();
  const nextEntry: RecentRepositoryItem = {
    path: item.path,
    name: item.name,
    lastOpenedAt: new Date().toISOString(),
  };

  const deduped = [nextEntry, ...existing.filter((entry) => entry.path !== item.path)].slice(0, MAX_RECENT);

  try {
    if (typeof window !== 'undefined' && window.localStorage) {
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify(deduped));
    }
  } catch {
    // Ignore storage quota or private mode failures
  }

  return deduped;
}

export function removeRecentRepository(path: string): RecentRepositoryItem[] {
  const next = loadRecentRepositories().filter((entry) => entry.path !== path);
  try {
    if (typeof window !== 'undefined' && window.localStorage) {
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
    }
  } catch {
    // Ignore storage errors
  }
  return next;
}
