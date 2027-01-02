use std::collections::HashSet;

use git2::{Commit, Oid, ReferenceType, Repository, Sort};

use crate::errors::CoreError;
use crate::git::references::discover_references;
use crate::models::{
    CommitHistory, CommitSummary, HeadState, HistoryOptions, RepositorySummary,
    DEFAULT_HISTORY_LIMIT, MAX_HISTORY_LIMIT,
};
use crate::repository::OpenedRepository;

/// Traverses commits reachable from relevant references in topological order.
pub fn read_commit_history(
    repo: &Repository,
    options: &HistoryOptions,
) -> Result<CommitHistory, CoreError> {
    let limit = resolve_history_limit(options.limit)?;
    let offset = options.offset.unwrap_or(0);
    if offset >= MAX_HISTORY_LIMIT {
        return Err(CoreError::HistoryLimitReached {
            limit: MAX_HISTORY_LIMIT,
        });
    }
    let effective_take = limit.min(MAX_HISTORY_LIMIT - offset);
    let (references, decorations_map) = discover_references(repo)?;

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
        return Ok(CommitHistory {
            commits: Vec::new(),
            visible_commit_count: 0,
            history_truncated: false,
            history_limit: limit,
            missing_parent_ids: Vec::new(),
            is_empty: true,
            references,
            offset,
            has_more: false,
            next_offset: None,
            cache_hit: None,
        });
    }

    let mut revwalk = repo.revwalk().map_err(CoreError::from_git_operation)?;
    revwalk
        .set_sorting(Sort::TOPOLOGICAL | Sort::TIME)
        .map_err(CoreError::from_git_operation)?;

    for oid in tip_oids {
        revwalk.push(oid).map_err(CoreError::from_git_operation)?;
    }

    let mut commits: Vec<CommitSummary> = Vec::with_capacity(effective_take.min(512));
    let mut seen_oids: HashSet<Oid> =
        HashSet::with_capacity(offset.saturating_add(effective_take).min(4096));
    let mut skipped: usize = 0;
    let mut more_available = false;

    for oid_res in revwalk {
        let oid = oid_res.map_err(CoreError::from_git_operation)?;
        if !seen_oids.insert(oid) {
            continue;
        }

        if skipped < offset {
            skipped += 1;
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
    }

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
    let reached_hard_cap = offset.saturating_add(visible_commit_count) >= MAX_HISTORY_LIMIT;
    let history_truncated = more_available;
    let has_more = more_available && !reached_hard_cap;
    let next_offset = if has_more {
        Some(offset + visible_commit_count)
    } else {
        None
    };
    let is_empty = offset == 0 && commits.is_empty() && !more_available;

    Ok(CommitHistory {
        commits,
        visible_commit_count,
        history_truncated,
        history_limit: limit,
        missing_parent_ids,
        is_empty,
        references,
        offset,
        has_more,
        next_offset,
        cache_hit: None,
    })
}

/// Computes a high-level summary of an opened repository, consistent with commit traversal limits.
pub fn summarize_repository(
    opened: &OpenedRepository,
    options: &HistoryOptions,
) -> Result<RepositorySummary, CoreError> {
    let summary_options = options.offset.map(|_| HistoryOptions {
        offset: None,
        ..options.clone()
    });
    let effective_options = summary_options.as_ref().unwrap_or(options);
    let history = read_commit_history(&opened.repo, effective_options)?;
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
