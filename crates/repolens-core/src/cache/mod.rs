mod sqlite;

pub(crate) use sqlite::Sha256;
pub use sqlite::{compute_repository_fingerprint, SqliteCache};

use crate::errors::CoreError;
use crate::git::analytics::compute_contributor_analytics_with_monitor;
use crate::git::graph::build_commit_graph_from_history_with_monitor;
use crate::git::history::read_commit_history_with_monitor;
#[cfg(test)]
use crate::git::{compute_contributor_analytics, read_commit_history};
use crate::models::{
    AnalyticsOptions, CacheEntrySource, CommitGraph, CommitHistory, ContributorAnalytics,
    HeadState, HistoryOptions, RepositorySummary, DEFAULT_ANALYTICS_LIMIT, DEFAULT_HISTORY_LIMIT,
    MAX_HISTORY_LIMIT,
};
use crate::progress::{CancellationFlag, OperationMonitor, OperationProgress, OperationStage};
use crate::repository::OpenedRepository;

use sqlite::{
    compute_analytics_options_hash, compute_cache_key, compute_history_options_hash,
    compute_repo_key, CacheKind, PutEntryOutcome,
};

fn validate_history_options(options: &HistoryOptions) -> Result<(), CoreError> {
    let limit = options.limit.unwrap_or(DEFAULT_HISTORY_LIMIT);
    if limit == 0 {
        return Err(CoreError::UnsupportedRepositoryState(
            "History limit must be at least 1 commit.".to_string(),
        ));
    }
    if limit > MAX_HISTORY_LIMIT {
        return Err(CoreError::HistoryLimitReached {
            limit: MAX_HISTORY_LIMIT,
        });
    }
    let has_cursor = options
        .cursor
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    if !has_cursor && options.offset.unwrap_or(0) >= MAX_HISTORY_LIMIT {
        return Err(CoreError::HistoryLimitReached {
            limit: MAX_HISTORY_LIMIT,
        });
    }
    Ok(())
}

fn validate_analytics_options(options: &AnalyticsOptions) -> Result<(), CoreError> {
    let limit = options.limit.unwrap_or(DEFAULT_ANALYTICS_LIMIT);
    if limit == 0 {
        return Err(CoreError::UnsupportedRepositoryState(
            "History limit must be at least 1 commit.".to_string(),
        ));
    }
    if limit > MAX_HISTORY_LIMIT {
        return Err(CoreError::HistoryLimitReached {
            limit: MAX_HISTORY_LIMIT,
        });
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn finish_cached_write(
    opened: &OpenedRepository,
    repo_key: &str,
    kind: CacheKind,
    pre_fingerprint: &str,
    had_cache_error: bool,
    cache: &SqliteCache,
    monitor: &mut OperationMonitor<'_>,
    write_fn: impl FnOnce(Option<&CancellationFlag>) -> PutEntryOutcome,
    record_source: impl FnOnce(CacheEntrySource),
) -> Result<(), CoreError> {
    let cancel = monitor.cancellation();
    monitor.report(OperationStage::WritingCache, 0, Some(1), true);

    let fingerprint_stable = matches!(
        compute_repository_fingerprint(&opened.repo),
        Ok(post_fingerprint) if post_fingerprint == pre_fingerprint
    );
    if !fingerprint_stable {
        if cancel.is_some_and(CancellationFlag::is_cancelled) {
            cache.record_cancelled_run_with_key(
                &opened.canonical_root,
                &opened.name,
                repo_key,
                kind,
                pre_fingerprint,
                None,
            );
            return Err(CoreError::OperationCancelled);
        }
        record_source(CacheEntrySource::Live);
        return Ok(());
    }

    match write_fn(cancel) {
        PutEntryOutcome::Written | PutEntryOutcome::SkippedBudget => {
            monitor.report(OperationStage::WritingCache, 1, Some(1), true);
            if !had_cache_error {
                cache.clear_last_error();
            }
            record_source(CacheEntrySource::Live);
            Ok(())
        }
        PutEntryOutcome::Cancelled => Err(CoreError::OperationCancelled),
        PutEntryOutcome::Error => {
            record_source(CacheEntrySource::Unavailable);
            Ok(())
        }
    }
}

/// Reads commit history with persistent SQLite caching and live `git2` fallback.
pub fn read_commit_history_cached(
    opened: &OpenedRepository,
    options: &HistoryOptions,
    cache: &SqliteCache,
) -> Result<CommitHistory, CoreError> {
    read_commit_history_cached_with_control(opened, options, cache, None, None)
}

/// Reads commit history with persistent SQLite caching, cooperative cancellation, and progress reporting.
pub fn read_commit_history_cached_with_control(
    opened: &OpenedRepository,
    options: &HistoryOptions,
    cache: &SqliteCache,
    cancel: Option<&CancellationFlag>,
    on_progress: Option<&(dyn Fn(OperationProgress) + Send + Sync)>,
) -> Result<CommitHistory, CoreError> {
    let mut monitor = OperationMonitor::new(cancel, on_progress);
    read_commit_history_cached_with_monitor(opened, options, cache, &mut monitor)
}

pub(crate) fn read_commit_history_cached_with_monitor(
    opened: &OpenedRepository,
    options: &HistoryOptions,
    cache: &SqliteCache,
    monitor: &mut OperationMonitor<'_>,
) -> Result<CommitHistory, CoreError> {
    read_commit_history_cached_with(
        opened,
        options,
        cache,
        monitor,
        read_commit_history_with_monitor,
    )
}

fn read_commit_history_cached_with<F>(
    opened: &OpenedRepository,
    options: &HistoryOptions,
    cache: &SqliteCache,
    monitor: &mut OperationMonitor<'_>,
    compute_live: F,
) -> Result<CommitHistory, CoreError>
where
    F: FnOnce(
        &git2::Repository,
        &HistoryOptions,
        &mut OperationMonitor<'_>,
    ) -> Result<CommitHistory, CoreError>,
{
    monitor.check_cancelled()?;
    validate_history_options(options)?;

    let fingerprint = compute_repository_fingerprint(&opened.repo)?;
    let repo_key = compute_repo_key(&opened.canonical_root);
    let options_hash = compute_history_options_hash(options);
    let cache_key = compute_cache_key(CacheKind::History, &repo_key, &fingerprint, &options_hash);

    if monitor.check_cancelled().is_err() {
        cache.record_cancelled_run_with_key(
            &opened.canonical_root,
            &opened.name,
            &repo_key,
            CacheKind::History,
            &fingerprint,
            None,
        );
        return Err(CoreError::OperationCancelled);
    }

    let mut had_cache_error = false;
    if !options.bypass_cache {
        monitor.report(OperationStage::ReadingCache, 0, None, true);
        let outcome = cache.get_history(&repo_key, &fingerprint, &options_hash, &cache_key);
        if monitor.check_cancelled().is_err() {
            cache.record_cancelled_run_with_key(
                &opened.canonical_root,
                &opened.name,
                &repo_key,
                CacheKind::History,
                &fingerprint,
                None,
            );
            return Err(CoreError::OperationCancelled);
        }
        had_cache_error = outcome.had_error;
        if let Some(mut cached) = outcome.value {
            cached.cache_hit = Some(true);
            monitor.report(
                OperationStage::ReadingCache,
                cached.commits.len(),
                Some(cached.commits.len()),
                true,
            );
            cache.record_history_source(&repo_key, CacheEntrySource::SqliteCache);
            cache.clear_last_error();
            return Ok(cached);
        }
    }

    let mut history = match compute_live(&opened.repo, options, monitor) {
        Ok(history) => history,
        Err(CoreError::OperationCancelled) => {
            cache.record_cancelled_run_with_key(
                &opened.canonical_root,
                &opened.name,
                &repo_key,
                CacheKind::History,
                &fingerprint,
                None,
            );
            return Err(CoreError::OperationCancelled);
        }
        Err(err) => return Err(err),
    };
    history.cache_hit = Some(false);

    if history.cursor_stale {
        if monitor.check_cancelled().is_err() {
            cache.record_cancelled_run_with_key(
                &opened.canonical_root,
                &opened.name,
                &repo_key,
                CacheKind::History,
                &fingerprint,
                None,
            );
            return Err(CoreError::OperationCancelled);
        }
        cache.record_history_source(&repo_key, CacheEntrySource::Live);
        if !had_cache_error {
            cache.clear_last_error();
        }
        return Ok(history);
    }

    finish_cached_write(
        opened,
        &repo_key,
        CacheKind::History,
        &fingerprint,
        had_cache_error,
        cache,
        monitor,
        |cancel| {
            cache.put_history_with_cancel(
                &opened.canonical_root,
                &opened.name,
                &repo_key,
                &fingerprint,
                &options_hash,
                &cache_key,
                &history,
                cancel,
            )
        },
        |src| cache.record_history_source(&repo_key, src),
    )?;

    Ok(history)
}

/// Summarizes an opened repository using cached commit history when available.
pub fn summarize_repository_cached(
    opened: &OpenedRepository,
    options: &HistoryOptions,
    cache: &SqliteCache,
) -> Result<RepositorySummary, CoreError> {
    summarize_repository_cached_with_control(opened, options, cache, None, None)
}

/// Summarizes an opened repository using cached commit history with cooperative cancellation and progress reporting.
pub fn summarize_repository_cached_with_control(
    opened: &OpenedRepository,
    options: &HistoryOptions,
    cache: &SqliteCache,
    cancel: Option<&CancellationFlag>,
    on_progress: Option<&(dyn Fn(OperationProgress) + Send + Sync)>,
) -> Result<RepositorySummary, CoreError> {
    let summary_options = if options.offset.is_some() || options.cursor.is_some() {
        Some(HistoryOptions {
            offset: None,
            cursor: None,
            ..options.clone()
        })
    } else {
        None
    };
    let effective_options = summary_options.as_ref().unwrap_or(options);
    let history = read_commit_history_cached_with_control(
        opened,
        effective_options,
        cache,
        cancel,
        on_progress,
    )?;
    let repo_is_empty = matches!(history.references.head, HeadState::Unborn { .. })
        && history.references.local_branches.is_empty()
        && history.references.remote_branches.is_empty()
        && history.references.tags.is_empty();

    Ok(RepositorySummary {
        name: opened.name.clone(),
        path: opened.canonical_root.to_string_lossy().into_owned(),
        is_bare: opened.is_bare,
        is_empty: repo_is_empty,
        is_shallow: opened.repo.is_shallow(),
        head: history.references.head,
        local_branch_count: history.references.local_branches.len(),
        remote_branch_count: history.references.remote_branches.len(),
        tag_count: history.references.tags.len(),
        visible_commit_count: history.visible_commit_count,
        history_truncated: history.history_truncated,
        history_limit: history.history_limit,
    })
}

/// Builds a commit graph using cached commit history when available.
pub fn build_commit_graph_cached(
    opened: &OpenedRepository,
    options: &HistoryOptions,
    cache: &SqliteCache,
) -> Result<CommitGraph, CoreError> {
    build_commit_graph_cached_with_control(opened, options, cache, None, None)
}

/// Builds a commit graph using cached commit history with cooperative cancellation and progress reporting.
pub fn build_commit_graph_cached_with_control(
    opened: &OpenedRepository,
    options: &HistoryOptions,
    cache: &SqliteCache,
    cancel: Option<&CancellationFlag>,
    on_progress: Option<&(dyn Fn(OperationProgress) + Send + Sync)>,
) -> Result<CommitGraph, CoreError> {
    let mut monitor = OperationMonitor::new(cancel, on_progress);
    let history = read_commit_history_cached_with_monitor(opened, options, cache, &mut monitor)?;
    let cache_hit = history.cache_hit;
    let mut graph = build_commit_graph_from_history_with_monitor(&history, &mut monitor)?;
    graph.cache_hit = cache_hit;
    Ok(graph)
}

/// Computes contributor analytics and repository insights with persistent SQLite caching.
pub fn compute_contributor_analytics_cached(
    opened: &OpenedRepository,
    options: Option<&AnalyticsOptions>,
    cache: &SqliteCache,
) -> Result<ContributorAnalytics, CoreError> {
    compute_contributor_analytics_cached_with_control(opened, options, cache, None, None)
}

/// Computes contributor analytics and repository insights with persistent SQLite caching,
/// cooperative cancellation, and progress reporting.
pub fn compute_contributor_analytics_cached_with_control(
    opened: &OpenedRepository,
    options: Option<&AnalyticsOptions>,
    cache: &SqliteCache,
    cancel: Option<&CancellationFlag>,
    on_progress: Option<&(dyn Fn(OperationProgress) + Send + Sync)>,
) -> Result<ContributorAnalytics, CoreError> {
    let mut monitor = OperationMonitor::new(cancel, on_progress);
    compute_contributor_analytics_cached_with(
        opened,
        options,
        cache,
        &mut monitor,
        compute_contributor_analytics_with_monitor,
    )
}

fn compute_contributor_analytics_cached_with<F>(
    opened: &OpenedRepository,
    options: Option<&AnalyticsOptions>,
    cache: &SqliteCache,
    monitor: &mut OperationMonitor<'_>,
    compute_live: F,
) -> Result<ContributorAnalytics, CoreError>
where
    F: FnOnce(
        &OpenedRepository,
        Option<&AnalyticsOptions>,
        &mut OperationMonitor<'_>,
    ) -> Result<ContributorAnalytics, CoreError>,
{
    monitor.check_cancelled()?;
    let opts = options.cloned().unwrap_or_default();
    validate_analytics_options(&opts)?;

    let fingerprint = compute_repository_fingerprint(&opened.repo)?;
    let repo_key = compute_repo_key(&opened.canonical_root);
    let options_hash = compute_analytics_options_hash(&opts);
    let cache_key = compute_cache_key(CacheKind::Analytics, &repo_key, &fingerprint, &options_hash);

    if monitor.check_cancelled().is_err() {
        cache.record_cancelled_run_with_key(
            &opened.canonical_root,
            &opened.name,
            &repo_key,
            CacheKind::Analytics,
            &fingerprint,
            None,
        );
        return Err(CoreError::OperationCancelled);
    }

    let mut had_cache_error = false;
    if !opts.bypass_cache {
        monitor.report(OperationStage::ReadingCache, 0, None, true);
        let outcome = cache.get_analytics(&repo_key, &fingerprint, &options_hash, &cache_key);
        if monitor.check_cancelled().is_err() {
            cache.record_cancelled_run_with_key(
                &opened.canonical_root,
                &opened.name,
                &repo_key,
                CacheKind::Analytics,
                &fingerprint,
                None,
            );
            return Err(CoreError::OperationCancelled);
        }
        had_cache_error = outcome.had_error;
        if let Some(mut cached) = outcome.value {
            cached.cache_hit = Some(true);
            monitor.report(
                OperationStage::ReadingCache,
                cached.total_commits_analyzed,
                Some(cached.total_commits_analyzed),
                true,
            );
            cache.record_analytics_source(&repo_key, CacheEntrySource::SqliteCache);
            cache.clear_last_error();
            return Ok(cached);
        }
    }

    let mut analytics = match compute_live(opened, Some(&opts), monitor) {
        Ok(analytics) => analytics,
        Err(CoreError::OperationCancelled) => {
            cache.record_cancelled_run_with_key(
                &opened.canonical_root,
                &opened.name,
                &repo_key,
                CacheKind::Analytics,
                &fingerprint,
                None,
            );
            return Err(CoreError::OperationCancelled);
        }
        Err(err) => return Err(err),
    };
    analytics.cache_hit = Some(false);

    finish_cached_write(
        opened,
        &repo_key,
        CacheKind::Analytics,
        &fingerprint,
        had_cache_error,
        cache,
        monitor,
        |cancel| {
            cache.put_analytics_with_cancel(
                &opened.canonical_root,
                &opened.name,
                &repo_key,
                &fingerprint,
                &options_hash,
                &cache_key,
                &analytics,
                cancel,
            )
        },
        |src| cache.record_analytics_source(&repo_key, src),
    )?;

    Ok(analytics)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_repository_at;
    use git2::{Oid, Repository, Signature, Time};
    use std::path::Path;
    use tempfile::TempDir;

    fn add_commit(
        repo: &Repository,
        file: &str,
        content: &[u8],
        msg: &str,
        parent: Option<Oid>,
    ) -> Oid {
        let workdir = repo.workdir().expect("workdir");
        std::fs::write(workdir.join(file), content).expect("write file");
        let mut index = repo.index().expect("index");
        index.add_path(Path::new(file)).expect("add path");
        let tree_oid = index.write_tree().expect("write tree");
        let tree = repo.find_tree(tree_oid).expect("find tree");
        let sig = Signature::new("Alice", "alice@example.com", &Time::new(1_700_000_000, 0))
            .expect("sig");
        let parent_commit = parent.map(|oid| repo.find_commit(oid).expect("find parent"));
        let parents: Vec<&git2::Commit<'_>> = parent_commit.iter().collect();
        let oid = repo
            .commit(None, &sig, &sig, msg, &tree, &parents)
            .expect("commit");
        repo.reference("refs/heads/main", oid, true, "update main")
            .expect("update ref");
        repo.set_head("refs/heads/main").expect("set head");
        oid
    }

    #[test]
    fn skips_sqlite_write_when_fingerprint_changes_mid_traversal() {
        let repo_dir = TempDir::new().expect("repo dir");
        let repo = Repository::init(repo_dir.path()).expect("init");
        let c1 = add_commit(&repo, "README.md", b"v1\n", "Initial", None);

        let cache_dir = TempDir::new().expect("cache dir");
        let cache = SqliteCache::new(cache_dir.path().join("drift.sqlite"));
        let opened = open_repository_at(repo_dir.path()).expect("open");
        let hist_opts = HistoryOptions::default();

        let mut monitor = OperationMonitor::new(None, None);

        // 1. History mid-traversal mutation skips SQLite write and records Live source.
        let history_res = read_commit_history_cached_with(
            &opened,
            &hist_opts,
            &cache,
            &mut monitor,
            |r, o, _| {
                let live = read_commit_history(r, o)?;
                // Mutate repository mid-traversal after pre-traversal fingerprint was captured.
                add_commit(&repo, "README.md", b"v2\n", "Concurrent commit", Some(c1));
                Ok(live)
            },
        )
        .expect("history live fallback succeeds");

        assert_eq!(history_res.cache_hit, Some(false));
        assert_eq!(history_res.visible_commit_count, 1);

        let status_after_hist = cache.status_for_repository(repo_dir.path());
        assert_eq!(status_after_hist.history_entry_count, 0);
        assert!(!status_after_hist.repository_cached);
        assert_eq!(
            status_after_hist.last_history_source,
            Some(CacheEntrySource::Live)
        );
        assert_eq!(status_after_hist.last_error, None);

        // Next call under stable post-mutation state computes fresh live data and caches it.
        let fresh_hist =
            read_commit_history_cached(&opened, &hist_opts, &cache).expect("fresh hist");
        assert_eq!(fresh_hist.cache_hit, Some(false));
        assert_eq!(fresh_hist.visible_commit_count, 2);
        let c2 = Oid::from_str(&fresh_hist.commits[0].oid).expect("c2 oid");

        let hit_hist = read_commit_history_cached(&opened, &hist_opts, &cache).expect("hit hist");
        assert_eq!(hit_hist.cache_hit, Some(true));
        assert_eq!(hit_hist.visible_commit_count, 2);

        // 2. Analytics mid-traversal mutation skips SQLite write and records Live source.
        let analytics_res = compute_contributor_analytics_cached_with(
            &opened,
            None,
            &cache,
            &mut monitor,
            |op, o, _| {
                let live = compute_contributor_analytics(op, o)?;
                add_commit(&repo, "README.md", b"v3\n", "Third commit", Some(c2));
                Ok(live)
            },
        )
        .expect("analytics live fallback succeeds");

        assert_eq!(analytics_res.cache_hit, Some(false));
        assert_eq!(analytics_res.total_commits_analyzed, 2);

        let status_after_analytics = cache.status_for_repository(repo_dir.path());
        assert_eq!(status_after_analytics.analytics_entry_count, 0);
        assert_eq!(
            status_after_analytics.last_analytics_source,
            Some(CacheEntrySource::Live)
        );
        assert_eq!(status_after_analytics.last_error, None);

        // Next stable analytics read computes 3 commits and persists cleanly.
        let fresh_analytics =
            compute_contributor_analytics_cached(&opened, None, &cache).expect("fresh analytics");
        assert_eq!(fresh_analytics.cache_hit, Some(false));
        assert_eq!(fresh_analytics.total_commits_analyzed, 3);
        assert_eq!(
            compute_contributor_analytics_cached(&opened, None, &cache)
                .expect("hit analytics")
                .cache_hit,
            Some(true)
        );
    }

    #[test]
    fn skips_sqlite_write_when_post_traversal_fingerprint_recomputation_fails() {
        let repo_dir = TempDir::new().expect("repo dir");
        let repo = Repository::init(repo_dir.path()).expect("init");
        add_commit(&repo, "README.md", b"v1\n", "Initial", None);

        let cache_dir = TempDir::new().expect("cache dir");
        let cache = SqliteCache::new(cache_dir.path().join("fp-err.sqlite"));
        let opened = open_repository_at(repo_dir.path()).expect("open");
        let hist_opts = HistoryOptions::default();

        let head_path = repo.path().join("HEAD");
        let original_head = std::fs::read(&head_path).expect("read HEAD");

        let mut monitor = OperationMonitor::new(None, None);
        let history_res = read_commit_history_cached_with(
            &opened,
            &hist_opts,
            &cache,
            &mut monitor,
            |r, o, _| {
                let live = read_commit_history(r, o)?;
                // Corrupt HEAD temporarily so post-traversal fingerprint recomputation returns Err.
                std::fs::write(&head_path, b"not a valid ref\n").expect("corrupt HEAD");
                Ok(live)
            },
        )
        .expect("live history succeeds even if post-traversal fp fails");

        // Restore HEAD right away.
        std::fs::write(&head_path, original_head).expect("restore HEAD");

        assert_eq!(history_res.cache_hit, Some(false));
        assert_eq!(history_res.visible_commit_count, 1);

        let status = cache.status_for_repository(repo_dir.path());
        assert_eq!(status.history_entry_count, 0);
        assert!(!status.repository_cached);
        assert_eq!(status.last_history_source, Some(CacheEntrySource::Live));
    }
}
