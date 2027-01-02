use std::collections::HashSet;

use git2::{Commit, Oid, ReferenceType, Repository, Sort};

use crate::cache::{compute_repository_fingerprint, Sha256};
use crate::errors::CoreError;
use crate::git::references::discover_references;
use crate::models::{
    CommitHistory, CommitSummary, HeadState, HistoryCursor, HistoryOptions, RepositorySummary,
    DEFAULT_HISTORY_LIMIT, HISTORY_CURSOR_VERSION, MAX_CURSOR_FRONTIER_OIDS, MAX_HISTORY_LIMIT,
};
use crate::progress::{CancellationFlag, OperationMonitor, OperationProgress, OperationStage};
use crate::repository::OpenedRepository;

enum TraverseWindowOutcome {
    Completed {
        commits: Vec<CommitSummary>,
        more_available: bool,
    },
    CursorMismatch,
}

/// Computes the deterministic SHA-256 hash of history traversal scope options
/// (`include_remote_branches`, `include_tags`, and normalized `reference_filter`),
/// deliberately excluding pagination and cache-control fields.
pub(crate) fn compute_history_scope_hash(options: &HistoryOptions) -> String {
    let ref_filter = options
        .reference_filter
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut hasher = Sha256::new();
    hasher.update_str("repolens:history-scope:v1");
    hasher.update_bool(options.include_remote_branches);
    hasher.update_bool(options.include_tags);
    hasher.update_bool(ref_filter.is_some());
    if let Some(rf) = ref_filter {
        hasher.update_str(rf);
    }
    hasher.finalize_hex()
}

/// Traverses commits reachable from relevant references in topological order.
pub fn read_commit_history(
    repo: &Repository,
    options: &HistoryOptions,
) -> Result<CommitHistory, CoreError> {
    read_commit_history_with_control(repo, options, None, None)
}

/// Traverses commits reachable from relevant references in topological order with
/// cooperative cancellation and progress reporting.
pub fn read_commit_history_with_control(
    repo: &Repository,
    options: &HistoryOptions,
    cancel: Option<&CancellationFlag>,
    on_progress: Option<&(dyn Fn(OperationProgress) + Send + Sync)>,
) -> Result<CommitHistory, CoreError> {
    let mut monitor = OperationMonitor::new(cancel, on_progress);
    read_commit_history_with_monitor(repo, options, &mut monitor)
}

pub(crate) fn read_commit_history_with_monitor(
    repo: &Repository,
    options: &HistoryOptions,
    monitor: &mut OperationMonitor<'_>,
) -> Result<CommitHistory, CoreError> {
    monitor.check_cancelled()?;
    let limit = resolve_history_limit(options.limit)?;

    let normalized_cursor = options
        .cursor
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let scope_hash = compute_history_scope_hash(options);

    let (
        mut effective_offset,
        mut cursor_stale,
        mut expected_last_oid,
        is_cursor_mode,
        cached_fingerprint,
    ) = if let Some(token) = normalized_cursor {
        let decoded = HistoryCursor::decode(token)?;
        let current_fingerprint = compute_repository_fingerprint(repo)?;
        monitor.check_cancelled()?;

        if decoded.fingerprint != current_fingerprint || decoded.scope_hash != scope_hash {
            (0usize, true, None, true, Some(current_fingerprint))
        } else if decoded.next_offset >= MAX_HISTORY_LIMIT {
            return Err(CoreError::HistoryLimitReached {
                limit: MAX_HISTORY_LIMIT,
            });
        } else if decoded.next_offset > 0 && decoded.last_oid.is_none() {
            (0usize, true, None, true, Some(current_fingerprint))
        } else {
            (
                decoded.next_offset,
                false,
                decoded.last_oid,
                true,
                Some(current_fingerprint),
            )
        }
    } else {
        let offset = options.offset.unwrap_or(0);
        if offset >= MAX_HISTORY_LIMIT {
            return Err(CoreError::HistoryLimitReached {
                limit: MAX_HISTORY_LIMIT,
            });
        }
        (offset, false, None, false, None)
    };

    monitor.report(OperationStage::DiscoveringReferences, 0, None, true);
    let (references, decorations_map) = discover_references(repo)?;
    monitor.check_cancelled()?;

    let mut tip_oids: Vec<Oid> = Vec::new();
    let mut tip_seen: HashSet<Oid> = HashSet::new();

    if let Some(ref_filter) = options
        .reference_filter
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let reference = repo
            .find_reference(ref_filter)
            .or_else(|_| repo.resolve_reference_from_short_name(ref_filter))
            .map_err(|_| CoreError::ReferenceNotFound(ref_filter.to_string()))?;

        match reference.peel_to_commit() {
            Ok(commit) => {
                if tip_seen.insert(commit.id()) {
                    tip_oids.push(commit.id());
                }
            }
            Err(err)
                if err.code() == git2::ErrorCode::UnbornBranch
                    || (reference.kind() == Some(ReferenceType::Symbolic)
                        && reference.resolve().is_err_and(|resolve_err| {
                            matches!(
                                resolve_err.code(),
                                git2::ErrorCode::NotFound | git2::ErrorCode::UnbornBranch
                            )
                        })) =>
            {
                // Unborn HEAD / symbolic reference pointing to an unborn branch yields an empty history.
            }
            Err(_) => {
                return Err(CoreError::UnsupportedRepositoryState(format!(
                    "Reference '{ref_filter}' does not resolve to a commit."
                )));
            }
        }
    } else {
        match &references.head {
            HeadState::Attached { oid, .. } | HeadState::Detached { oid } => {
                if let Ok(parsed) = Oid::from_str(oid) {
                    if tip_seen.insert(parsed) {
                        tip_oids.push(parsed);
                    }
                }
            }
            HeadState::Unborn { .. } => {}
        }

        for branch in &references.local_branches {
            if let Ok(parsed) = Oid::from_str(&branch.target_oid) {
                if tip_seen.insert(parsed) {
                    tip_oids.push(parsed);
                }
            }
        }

        if options.include_remote_branches {
            for branch in &references.remote_branches {
                if let Ok(parsed) = Oid::from_str(&branch.target_oid) {
                    if tip_seen.insert(parsed) {
                        tip_oids.push(parsed);
                    }
                }
            }
        }

        if options.include_tags {
            for tag in &references.tags {
                if let Ok(parsed) = Oid::from_str(&tag.target_oid) {
                    if tip_seen.insert(parsed) {
                        tip_oids.push(parsed);
                    }
                }
            }
        }
    }

    if tip_oids.is_empty() {
        if is_cursor_mode && effective_offset > 0 {
            effective_offset = 0;
            cursor_stale = true;
        }
        return Ok(CommitHistory {
            commits: Vec::new(),
            visible_commit_count: 0,
            history_truncated: false,
            history_limit: limit,
            missing_parent_ids: Vec::new(),
            is_empty: true,
            references,
            offset: effective_offset,
            has_more: false,
            next_offset: None,
            next_cursor: None,
            cursor_stale,
            cache_hit: None,
        });
    }

    let (commits, more_available) = match traverse_history_window(
        repo,
        &tip_oids,
        &decorations_map,
        effective_offset,
        limit,
        expected_last_oid.as_deref(),
        is_cursor_mode,
        monitor,
    )? {
        TraverseWindowOutcome::Completed {
            commits,
            more_available,
        } => (commits, more_available),
        TraverseWindowOutcome::CursorMismatch => {
            effective_offset = 0;
            cursor_stale = true;
            expected_last_oid = None;
            let _ = expected_last_oid;
            match traverse_history_window(
                repo,
                &tip_oids,
                &decorations_map,
                0,
                limit,
                None,
                false,
                monitor,
            )? {
                TraverseWindowOutcome::Completed {
                    commits,
                    more_available,
                } => (commits, more_available),
                TraverseWindowOutcome::CursorMismatch => {
                    return Err(CoreError::InternalError(
                        "Unexpected cursor mismatch while restarting traversal at offset 0."
                            .to_string(),
                    ));
                }
            }
        }
    };

    let visible_oid_strings: HashSet<&str> = commits.iter().map(|c| c.oid.as_str()).collect();
    let mut missing_parent_ids: Vec<String> = Vec::new();
    let mut missing_seen: HashSet<&str> = HashSet::new();

    for commit in &commits {
        for parent_oid in &commit.parent_oids {
            if !visible_oid_strings.contains(parent_oid.as_str())
                && missing_seen.insert(parent_oid.as_str())
            {
                missing_parent_ids.push(parent_oid.clone());
            }
        }
    }

    let visible_commit_count = commits.len();
    let reached_hard_cap =
        effective_offset.saturating_add(visible_commit_count) >= MAX_HISTORY_LIMIT;
    let history_truncated = more_available;
    let has_more = more_available && !reached_hard_cap;
    let next_offset = if has_more {
        Some(effective_offset + visible_commit_count)
    } else {
        None
    };
    let next_cursor = if has_more {
        let fp = match cached_fingerprint {
            Some(fp) => fp,
            None => compute_repository_fingerprint(repo)?,
        };
        let frontier_truncated = missing_parent_ids.len() > MAX_CURSOR_FRONTIER_OIDS;
        let frontier_oids: Vec<String> = missing_parent_ids
            .iter()
            .take(MAX_CURSOR_FRONTIER_OIDS)
            .cloned()
            .collect();
        let cursor = HistoryCursor {
            version: HISTORY_CURSOR_VERSION,
            fingerprint: fp,
            scope_hash,
            next_offset: effective_offset + visible_commit_count,
            last_oid: commits.last().map(|c| c.oid.clone()),
            frontier_oids,
            frontier_truncated,
        };
        Some(cursor.encode()?)
    } else {
        None
    };
    let is_empty = effective_offset == 0 && commits.is_empty() && !more_available;

    Ok(CommitHistory {
        commits,
        visible_commit_count,
        history_truncated,
        history_limit: limit,
        missing_parent_ids,
        is_empty,
        references,
        offset: effective_offset,
        has_more,
        next_offset,
        next_cursor,
        cursor_stale,
        cache_hit: None,
    })
}

#[allow(clippy::too_many_arguments)]
fn traverse_history_window(
    repo: &Repository,
    tip_oids: &[Oid],
    decorations_map: &crate::git::references::DecorationMap,
    offset: usize,
    limit: usize,
    expected_last_oid: Option<&str>,
    verify_cursor_boundary: bool,
    monitor: &mut OperationMonitor<'_>,
) -> Result<TraverseWindowOutcome, CoreError> {
    let effective_take = limit.min(MAX_HISTORY_LIMIT - offset);
    let mut revwalk = repo.revwalk().map_err(CoreError::from_git_operation)?;
    revwalk
        .set_sorting(Sort::TOPOLOGICAL | Sort::TIME)
        .map_err(CoreError::from_git_operation)?;

    for &oid in tip_oids {
        revwalk.push(oid).map_err(CoreError::from_git_operation)?;
    }

    let mut commits: Vec<CommitSummary> = Vec::with_capacity(effective_take.min(512));
    let mut seen_oids: HashSet<Oid> =
        HashSet::with_capacity(offset.saturating_add(effective_take).min(4096));
    let mut skipped: usize = 0;
    let mut more_available = false;

    monitor.report(OperationStage::TraversingHistory, 0, None, true);

    for oid_res in revwalk {
        monitor.check_cancelled()?;
        let oid = oid_res.map_err(CoreError::from_git_operation)?;
        if !seen_oids.insert(oid) {
            continue;
        }

        if skipped < offset {
            if skipped + 1 == offset {
                if let Some(expected) = expected_last_oid {
                    if oid.to_string() != expected {
                        return Ok(TraverseWindowOutcome::CursorMismatch);
                    }
                }
            }
            skipped += 1;
            monitor.report(OperationStage::TraversingHistory, skipped, None, false);
            continue;
        }

        if commits.len() >= effective_take {
            more_available = true;
            break;
        }

        let commit = repo
            .find_commit(oid)
            .map_err(CoreError::from_git_operation)?;
        let summary = build_commit_summary(
            repo,
            &commit,
            decorations_map.get(&oid).cloned().unwrap_or_default(),
        );
        commits.push(summary);
        monitor.report(
            OperationStage::TraversingHistory,
            skipped + commits.len(),
            None,
            false,
        );
    }

    if verify_cursor_boundary && offset > 0 && skipped < offset {
        return Ok(TraverseWindowOutcome::CursorMismatch);
    }

    monitor.report(
        OperationStage::TraversingHistory,
        skipped + commits.len(),
        None,
        true,
    );

    Ok(TraverseWindowOutcome::Completed {
        commits,
        more_available,
    })
}

/// Merges a base `CommitHistory` with a subsequent paginated `CommitHistory` page,
/// deduplicating OIDs, updating boundary `missing_parent_ids`, and advancing pagination cursors.
pub fn merge_commit_history_pages(
    base: &CommitHistory,
    next_page: &CommitHistory,
) -> CommitHistory {
    if next_page.cursor_stale && next_page.offset == 0 {
        return next_page.clone();
    }

    let capacity = base.commits.len().saturating_add(next_page.commits.len());
    let mut selected: Vec<&CommitSummary> = Vec::with_capacity(capacity);
    let mut seen_oids: HashSet<&str> = HashSet::with_capacity(capacity);

    for commit in base.commits.iter().chain(next_page.commits.iter()) {
        if seen_oids.insert(commit.oid.as_str()) {
            selected.push(commit);
        }
    }

    let mut missing_parent_ids: Vec<String> = Vec::new();
    let mut missing_seen: HashSet<&str> = HashSet::new();
    for commit in &selected {
        for parent_oid in &commit.parent_oids {
            if !seen_oids.contains(parent_oid.as_str()) && missing_seen.insert(parent_oid.as_str())
            {
                missing_parent_ids.push(parent_oid.clone());
            }
        }
    }

    let commits: Vec<CommitSummary> = selected.into_iter().cloned().collect();
    let visible_commit_count = commits.len();
    let history_limit = visible_commit_count
        .max(base.history_limit)
        .max(next_page.history_limit);
    let cache_hit = match (base.cache_hit, next_page.cache_hit) {
        (Some(a), Some(b)) => Some(a && b),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };

    CommitHistory {
        commits,
        visible_commit_count,
        history_truncated: next_page.history_truncated,
        history_limit,
        missing_parent_ids,
        is_empty: visible_commit_count == 0 && base.is_empty && next_page.is_empty,
        references: next_page.references.clone(),
        offset: base.offset,
        has_more: next_page.has_more,
        next_offset: next_page.next_offset,
        next_cursor: next_page.next_cursor.clone(),
        cursor_stale: next_page.cursor_stale,
        cache_hit,
    }
}

/// Computes a high-level summary of an opened repository, consistent with commit traversal limits.
pub fn summarize_repository(
    opened: &OpenedRepository,
    options: &HistoryOptions,
) -> Result<RepositorySummary, CoreError> {
    summarize_repository_with_control(opened, options, None, None)
}

/// Computes a high-level summary of an opened repository with cooperative cancellation and
/// progress reporting, clearing pagination cursors and offsets.
pub fn summarize_repository_with_control(
    opened: &OpenedRepository,
    options: &HistoryOptions,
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
    let history =
        read_commit_history_with_control(&opened.repo, effective_options, cancel, on_progress)?;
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

pub(crate) fn resolve_history_limit(requested: Option<usize>) -> Result<usize, CoreError> {
    let limit = requested.unwrap_or(DEFAULT_HISTORY_LIMIT);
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
    Ok(limit)
}

pub(crate) fn build_commit_summary(
    _repo: &Repository,
    commit: &Commit<'_>,
    decorations: Vec<crate::models::ReferenceDecoration>,
) -> CommitSummary {
    let oid = commit.id().to_string();
    let short_oid = commit
        .as_object()
        .short_id()
        .ok()
        .and_then(|buf| buf.as_str().ok().map(str::to_string))
        .unwrap_or_else(|| oid.chars().take(7).collect());

    let message = String::from_utf8_lossy(commit.message_bytes()).into_owned();
    let summary = commit
        .summary_bytes()
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        .unwrap_or_else(|| message.lines().next().unwrap_or_default().to_string());

    let author = commit.author();
    let author_name = String::from_utf8_lossy(author.name_bytes()).into_owned();
    let author_email = String::from_utf8_lossy(author.email_bytes()).into_owned();
    let author_when = author.when();

    let committer = commit.committer();
    let committer_name = String::from_utf8_lossy(committer.name_bytes()).into_owned();
    let committer_email = String::from_utf8_lossy(committer.email_bytes()).into_owned();
    let committer_when = committer.when();

    let parent_oids: Vec<String> = commit.parent_ids().map(|id| id.to_string()).collect();
    let is_root = parent_oids.is_empty();
    let is_merge = parent_oids.len() > 1;

    CommitSummary {
        oid,
        short_oid,
        summary,
        message,
        author_name,
        author_email,
        author_timestamp: author_when.seconds(),
        author_offset_minutes: author_when.offset_minutes(),
        committer_name,
        committer_email,
        committer_timestamp: committer_when.seconds(),
        committer_offset_minutes: committer_when.offset_minutes(),
        parent_oids,
        is_root,
        is_merge,
        decorations,
    }
}
