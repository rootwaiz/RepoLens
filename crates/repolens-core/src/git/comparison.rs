use git2::{Commit, Oid, ReferenceType, Repository, Sort};

use crate::errors::CoreError;
use crate::git::diff::{build_tree_diff, summarize_diff_files, MAX_INSPECTABLE_BLOB_BYTES};
use crate::git::history::build_commit_summary;
use crate::git::references::{discover_references, DecorationMap};
use crate::models::{
    CommitSummary, CompareOptions, HeadState, ReferenceComparison, DEFAULT_COMPARE_COMMIT_LIMIT,
    DEFAULT_COMPARE_DIFF_FILES, MAX_COMPARE_COMMIT_LIMIT, MAX_COMPARE_DIFF_FILES,
};
use crate::repository::resolve_head;

/// Compares `base_ref` and `target_ref`, returning ahead/behind commits, merge base, and tree diff stats.
pub fn compare_references(
    repo: &Repository,
    base_ref: &str,
    target_ref: &str,
    options: Option<&CompareOptions>,
) -> Result<ReferenceComparison, CoreError> {
    let opts = options.cloned().unwrap_or_default();
    let commit_limit = opts
        .commit_limit
        .unwrap_or(DEFAULT_COMPARE_COMMIT_LIMIT)
        .clamp(1, MAX_COMPARE_COMMIT_LIMIT);
    let max_diff_files = opts
        .max_diff_files
        .unwrap_or(DEFAULT_COMPARE_DIFF_FILES)
        .clamp(1, MAX_COMPARE_DIFF_FILES);

    if matches!(resolve_head(repo)?, HeadState::Unborn { .. }) {
        let (refs, _) = discover_references(repo)?;
        if refs.local_branches.is_empty() && refs.remote_branches.is_empty() && refs.tags.is_empty()
        {
            return Err(CoreError::EmptyRepository);
        }
    }

    let base_name = base_ref.trim();
    let target_name = target_ref.trim();

    let base_commit = resolve_reference_commit(repo, base_name, base_ref)?;
    let target_commit = resolve_reference_commit(repo, target_name, target_ref)?;

    let base_oid = base_commit.id();
    let target_oid = target_commit.id();

    if base_oid == target_oid {
        return Ok(ReferenceComparison {
            base_ref: base_name.to_string(),
            target_ref: target_name.to_string(),
            base_oid: base_oid.to_string(),
            target_oid: target_oid.to_string(),
            merge_base_oid: Some(base_oid.to_string()),
            ahead_count: 0,
            behind_count: 0,
            ahead_commits: Vec::new(),
            behind_commits: Vec::new(),
            ahead_truncated: false,
            behind_truncated: false,
            changed_file_count: 0,
            total_additions: 0,
            total_deletions: 0,
            files: Vec::new(),
            files_truncated: false,
            truncation_reason: None,
            is_identical: true,
        });
    }

    let merge_base_oid = match repo.merge_base(base_oid, target_oid) {
        Ok(oid) => Some(oid.to_string()),
        Err(err) if err.code() == git2::ErrorCode::NotFound => None,
        Err(err) => return Err(CoreError::from_git_operation(err)),
    };

    let (_references, decorations_map) = discover_references(repo)?;

    let (ahead_count, ahead_commits, ahead_truncated) =
        collect_exclusive_commits(repo, target_oid, base_oid, commit_limit, &decorations_map)?;
    let (behind_count, behind_commits, behind_truncated) =
        collect_exclusive_commits(repo, base_oid, target_oid, commit_limit, &decorations_map)?;

    let base_tree = base_commit.tree().map_err(|err| {
        CoreError::DiffUnavailable(format!(
            "Tree for base reference '{base_name}' is unavailable ({}).",
            err.message()
        ))
    })?;
    let target_tree = target_commit.tree().map_err(|err| {
        CoreError::DiffUnavailable(format!(
            "Tree for target reference '{target_name}' is unavailable ({}).",
            err.message()
        ))
    })?;

    let diff = build_tree_diff(repo, Some(&base_tree), Some(&target_tree))?;
    let summarized = summarize_diff_files(repo, &diff, max_diff_files, MAX_INSPECTABLE_BLOB_BYTES)?;

    Ok(ReferenceComparison {
        base_ref: base_name.to_string(),
        target_ref: target_name.to_string(),
        base_oid: base_oid.to_string(),
        target_oid: target_oid.to_string(),
        merge_base_oid,
        ahead_count,
        behind_count,
        ahead_commits,
        behind_commits,
        ahead_truncated,
        behind_truncated,
        changed_file_count: summarized.total_changed_files,
        total_additions: summarized.total_additions,
        total_deletions: summarized.total_deletions,
        files: summarized.files,
        files_truncated: summarized.truncated,
        truncation_reason: summarized.truncation_reason,
        is_identical: false,
    })
}

fn resolve_reference_commit<'repo>(
    repo: &'repo Repository,
    trimmed_ref: &str,
    original_ref: &str,
) -> Result<Commit<'repo>, CoreError> {
    if trimmed_ref.is_empty() {
        return Err(CoreError::ReferenceNotFound(original_ref.to_string()));
    }

    let reference = repo
        .find_reference(trimmed_ref)
        .or_else(|_| repo.resolve_reference_from_short_name(trimmed_ref))
        .map_err(|_| CoreError::ReferenceNotFound(original_ref.to_string()))?;

    match reference.peel_to_commit() {
        Ok(commit) => Ok(commit),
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
            Err(CoreError::UnsupportedRepositoryState(format!(
                "Reference '{original_ref}' points to an unborn branch with no commits yet."
            )))
        }
        Err(_) => Err(CoreError::UnsupportedRepositoryState(format!(
            "Reference '{original_ref}' does not resolve to a commit."
        ))),
    }
}

fn collect_exclusive_commits(
    repo: &Repository,
    include_oid: Oid,
    exclude_oid: Oid,
    limit: usize,
    decorations_map: &DecorationMap,
) -> Result<(usize, Vec<CommitSummary>, bool), CoreError> {
    let mut revwalk = repo.revwalk().map_err(CoreError::from_git_operation)?;
    revwalk
        .set_sorting(Sort::TOPOLOGICAL | Sort::TIME)
        .map_err(CoreError::from_git_operation)?;
    revwalk
        .push(include_oid)
        .map_err(CoreError::from_git_operation)?;
    revwalk
        .hide(exclude_oid)
        .map_err(CoreError::from_git_operation)?;

    let mut total_count: usize = 0;
    let mut commits = Vec::with_capacity(limit.min(256));
    let mut truncated = false;

    for oid_res in revwalk {
        let oid = oid_res.map_err(CoreError::from_git_operation)?;
        total_count += 1;

        if commits.len() < limit {
            let commit = repo
                .find_commit(oid)
                .map_err(CoreError::from_git_operation)?;
            let summary = build_commit_summary(
                repo,
                &commit,
                decorations_map.get(&oid).cloned().unwrap_or_default(),
            );
            commits.push(summary);
        } else {
            truncated = true;
        }
    }

    Ok((total_count, commits, truncated))
}
