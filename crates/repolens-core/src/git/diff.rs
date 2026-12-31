use git2::{
    Commit, Diff, DiffDelta, DiffFile, DiffFindOptions, FileMode, Odb, Oid, Patch, Repository, Tree,
};

use crate::errors::CoreError;
use crate::git::history::build_commit_summary;
use crate::git::references::discover_references;
use crate::models::{
    ChangedFileSummary, CommitDetail, CommitDiff, DiffHunk, DiffLine, DiffLineKind, DiffOptions,
    FileChangeStatus, FileDiff, ParentComparisonMode, DEFAULT_MAX_DIFF_BYTES,
    DEFAULT_MAX_DIFF_FILES, DEFAULT_MAX_DIFF_LINES, DEFAULT_MAX_FILE_DIFF_BYTES,
    DEFAULT_MAX_FILE_DIFF_LINES, MAX_DIFF_BYTES, MAX_DIFF_FILES, MAX_DIFF_LINES,
};

const RENAME_DETECTION_MAX_DELTAS: usize = 500;
const RENAME_DETECTION_LIMIT: usize = 200;
pub(crate) const MAX_INSPECTABLE_BLOB_BYTES: usize = DEFAULT_MAX_FILE_DIFF_BYTES * 2;

#[derive(Debug, Clone, Copy)]
struct ResolvedDiffLimits {
    max_files: usize,
    max_lines: usize,
    max_bytes: usize,
    max_file_lines: usize,
    max_file_bytes: usize,
}

pub(crate) struct SummarizedDiffFiles {
    pub total_changed_files: usize,
    pub total_additions: usize,
    pub total_deletions: usize,
    pub files: Vec<ChangedFileSummary>,
    pub truncated: bool,
    pub truncation_reason: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BlobCheck {
    pub is_binary: bool,
    pub is_huge: bool,
}

/// Inspects full commit metadata and bounded changed-file statistics against the commit's baseline.
pub fn inspect_commit_detail(
    repo: &Repository,
    oid_str: &str,
    options: Option<&DiffOptions>,
) -> Result<CommitDetail, CoreError> {
    let limits = resolve_diff_limits(options)?;
    let commit = resolve_commit(repo, oid_str)?;
    let (_references, decorations_map) = discover_references(repo)?;
    let summary = build_commit_summary(
        repo,
        &commit,
        decorations_map
            .get(&commit.id())
            .cloned()
            .unwrap_or_default(),
    );

    let (comparison_mode, compared_parent_oid, old_tree) = select_commit_baseline(repo, &commit)?;
    let new_tree = commit.tree().map_err(|err| {
        CoreError::DiffUnavailable(format!(
            "Target commit '{}' tree is unavailable ({}).",
            commit.id(),
            err.message()
        ))
    })?;

    let diff = build_tree_diff(repo, old_tree.as_ref(), Some(&new_tree))?;
    let summarized =
        summarize_diff_files(repo, &diff, limits.max_files, MAX_INSPECTABLE_BLOB_BYTES)?;

    Ok(CommitDetail {
        oid: summary.oid,
        short_oid: summary.short_oid,
        summary: summary.summary,
        message: summary.message,
        author_name: summary.author_name,
        author_email: summary.author_email,
        author_timestamp: summary.author_timestamp,
        author_offset_minutes: summary.author_offset_minutes,
        committer_name: summary.committer_name,
        committer_email: summary.committer_email,
        committer_timestamp: summary.committer_timestamp,
        committer_offset_minutes: summary.committer_offset_minutes,
        parent_oids: summary.parent_oids,
        is_root: summary.is_root,
        is_merge: summary.is_merge,
        decorations: summary.decorations,
        comparison_mode,
        compared_parent_oid,
        changed_file_count: summarized.total_changed_files,
        total_additions: summarized.total_additions,
        total_deletions: summarized.total_deletions,
        files: summarized.files,
        stats_truncated: summarized.truncated,
        truncation_reason: summarized.truncation_reason,
    })
}

/// Computes a bounded unified diff for a commit relative to its first parent or the empty tree.
pub fn compute_commit_diff(
    repo: &Repository,
    oid_str: &str,
    options: Option<&DiffOptions>,
) -> Result<CommitDiff, CoreError> {
    let limits = resolve_diff_limits(options)?;
    let commit = resolve_commit(repo, oid_str)?;
    let oid = commit.id().to_string();
    let short_oid = commit
        .as_object()
        .short_id()
        .ok()
        .and_then(|buf| buf.as_str().ok().map(str::to_string))
        .unwrap_or_else(|| oid.chars().take(7).collect());

    let (comparison_mode, compared_parent_oid, old_tree) = select_commit_baseline(repo, &commit)?;
    let new_tree = commit.tree().map_err(|err| {
        CoreError::DiffUnavailable(format!(
            "Target commit '{}' tree is unavailable ({}).",
            commit.id(),
            err.message()
        ))
    })?;

    let diff = build_tree_diff(repo, old_tree.as_ref(), Some(&new_tree))?;
    let total_changed_files = diff.deltas().len();

    if total_changed_files == 0 {
        return Ok(CommitDiff {
            oid,
            short_oid,
            comparison_mode,
            compared_parent_oid,
            total_changed_files: 0,
            total_additions: 0,
            total_deletions: 0,
            files: Vec::new(),
            is_empty: true,
            truncated: false,
            truncation_reason: None,
        });
    }

    let mut files = Vec::with_capacity(total_changed_files.min(limits.max_files));
    let mut total_additions: usize = 0;
    let mut total_deletions: usize = 0;
    let mut total_lines_emitted: usize = 0;
    let mut total_bytes_emitted: usize = 0;
    let mut commit_truncated = false;
    let mut commit_truncation_reason: Option<String> = None;

    for idx in 0..total_changed_files {
        if files.len() >= limits.max_files {
            commit_truncated = true;
            commit_truncation_reason = Some(format!(
                "Displayed {} of {} changed files (maxFiles limit: {}).",
                files.len(),
                total_changed_files,
                limits.max_files
            ));
            break;
        }

        if total_lines_emitted >= limits.max_lines {
            commit_truncated = true;
            commit_truncation_reason.get_or_insert_with(|| {
                format!(
                    "Diff stopped after {} total lines (maxLines limit: {}).",
                    total_lines_emitted, limits.max_lines
                )
            });
            break;
        }

        if total_bytes_emitted >= limits.max_bytes {
            commit_truncated = true;
            commit_truncation_reason.get_or_insert_with(|| {
                format!(
                    "Diff stopped after {} bytes (maxBytes limit: {}).",
                    total_bytes_emitted, limits.max_bytes
                )
            });
            break;
        }

        let Some(delta) = diff.get_delta(idx) else {
            continue;
        };
        let Some((path, old_path, status)) = delta_metadata(&delta) else {
            continue;
        };

        let blob_check = inspect_delta_blobs(repo, &delta, MAX_INSPECTABLE_BLOB_BYTES)?;
        if blob_check.is_binary {
            files.push(FileDiff {
                path,
                old_path,
                status,
                is_binary: true,
                additions: 0,
                deletions: 0,
                hunks: Vec::new(),
                truncated: false,
                truncation_reason: None,
            });
            continue;
        }

        if blob_check.is_huge {
            let reason = format!(
                "File '{}' exceeds the inspectable blob limit ({} bytes); unified diff omitted.",
                path, MAX_INSPECTABLE_BLOB_BYTES
            );
            commit_truncated = true;
            commit_truncation_reason.get_or_insert_with(|| reason.clone());
            files.push(FileDiff {
                path,
                old_path,
                status,
                is_binary: false,
                additions: 0,
                deletions: 0,
                hunks: Vec::new(),
                truncated: true,
                truncation_reason: Some(reason),
            });
            continue;
        }

        let patch_opt = Patch::from_diff(&diff, idx)
            .map_err(|err| CoreError::DiffUnavailable(err.message().to_string()))?;

        let Some(patch) = patch_opt else {
            files.push(FileDiff {
                path,
                old_path,
                status,
                is_binary: delta.flags().is_binary(),
                additions: 0,
                deletions: 0,
                hunks: Vec::new(),
                truncated: false,
                truncation_reason: None,
            });
            continue;
        };

        if patch.delta().flags().is_binary() {
            files.push(FileDiff {
                path,
                old_path,
                status,
                is_binary: true,
                additions: 0,
                deletions: 0,
                hunks: Vec::new(),
                truncated: false,
                truncation_reason: None,
            });
            continue;
        }

        let (_, file_additions, file_deletions) = patch
            .line_stats()
            .map_err(|err| CoreError::DiffUnavailable(err.message().to_string()))?;

        let remaining_file_lines = limits
            .max_lines
            .saturating_sub(total_lines_emitted)
            .min(limits.max_file_lines);
        let mut hunks = Vec::with_capacity(patch.num_hunks().min(remaining_file_lines).min(1024));
        let mut file_lines_emitted: usize = 0;
        let mut file_bytes_emitted: usize = 0;
        let mut file_truncated = false;
        let mut file_truncation_reason: Option<String> = None;
        let mut hit_global_cap = false;

        'hunks: for hunk_idx in 0..patch.num_hunks() {
            let (hunk, line_count) = patch
                .hunk(hunk_idx)
                .map_err(|err| CoreError::DiffUnavailable(err.message().to_string()))?;

            let header = strip_trailing_line_ending(&String::from_utf8_lossy(hunk.header()));
            let remaining_lines = limits
                .max_lines
                .saturating_sub(total_lines_emitted)
                .min(limits.max_file_lines.saturating_sub(file_lines_emitted));
            let mut hunk_lines = Vec::with_capacity(line_count.min(remaining_lines).min(1024));

            for line_idx in 0..line_count {
                let line = patch
                    .line_in_hunk(hunk_idx, line_idx)
                    .map_err(|err| CoreError::DiffUnavailable(err.message().to_string()))?;

                let kind = match line.origin() {
                    ' ' => DiffLineKind::Context,
                    '+' => DiffLineKind::Added,
                    '-' => DiffLineKind::Deleted,
                    _ => continue,
                };

                let raw = String::from_utf8_lossy(line.content());
                let content = strip_trailing_line_ending(&raw);
                let line_bytes = line.content().len().max(1);

                if total_lines_emitted >= limits.max_lines {
                    file_truncated = true;
                    commit_truncated = true;
                    hit_global_cap = true;
                    let reason = format!(
                        "Diff stopped after {} total lines (maxLines limit: {}).",
                        total_lines_emitted, limits.max_lines
                    );
                    file_truncation_reason.get_or_insert_with(|| reason.clone());
                    commit_truncation_reason.get_or_insert(reason);
                    break;
                }

                if total_bytes_emitted.saturating_add(line_bytes) > limits.max_bytes {
                    file_truncated = true;
                    commit_truncated = true;
                    hit_global_cap = true;
                    let reason = format!(
                        "Diff stopped at {} bytes (maxBytes limit: {}).",
                        total_bytes_emitted, limits.max_bytes
                    );
                    file_truncation_reason.get_or_insert_with(|| reason.clone());
                    commit_truncation_reason.get_or_insert(reason);
                    break;
                }

                if file_lines_emitted >= limits.max_file_lines {
                    file_truncated = true;
                    commit_truncated = true;
                    let reason = format!(
                        "File diff truncated after {} lines (per-file limit: {}).",
                        file_lines_emitted, limits.max_file_lines
                    );
                    file_truncation_reason.get_or_insert_with(|| reason.clone());
                    commit_truncation_reason.get_or_insert(reason);
                    break;
                }

                if file_bytes_emitted.saturating_add(line_bytes) > limits.max_file_bytes {
                    file_truncated = true;
                    commit_truncated = true;
                    let reason = format!(
                        "File diff truncated at {} bytes (per-file limit: {}).",
                        file_bytes_emitted, limits.max_file_bytes
                    );
                    file_truncation_reason.get_or_insert_with(|| reason.clone());
                    commit_truncation_reason.get_or_insert(reason);
                    break;
                }

                total_lines_emitted += 1;
                total_bytes_emitted += line_bytes;
                file_lines_emitted += 1;
                file_bytes_emitted += line_bytes;

                hunk_lines.push(DiffLine {
                    kind,
                    old_line_no: line.old_lineno(),
                    new_line_no: line.new_lineno(),
                    content,
                });
            }

            if !hunk_lines.is_empty() {
                if file_truncated {
                    hunk_lines.shrink_to_fit();
                }
                hunks.push(DiffHunk {
                    header,
                    old_start: hunk.old_start(),
                    old_lines: hunk.old_lines(),
                    new_start: hunk.new_start(),
                    new_lines: hunk.new_lines(),
                    lines: hunk_lines,
                });
            }

            if file_truncated {
                break 'hunks;
            }
        }

        if file_truncated {
            hunks.shrink_to_fit();
        }

        total_additions += file_additions;
        total_deletions += file_deletions;

        files.push(FileDiff {
            path,
            old_path,
            status,
            is_binary: false,
            additions: file_additions,
            deletions: file_deletions,
            hunks,
            truncated: file_truncated,
            truncation_reason: file_truncation_reason,
        });

        if hit_global_cap {
            break;
        }
    }

    Ok(CommitDiff {
        oid,
        short_oid,
        comparison_mode,
        compared_parent_oid,
        total_changed_files,
        total_additions,
        total_deletions,
        files,
        is_empty: false,
        truncated: commit_truncated,
        truncation_reason: commit_truncation_reason,
    })
}

pub(crate) fn build_tree_diff<'repo>(
    repo: &'repo Repository,
    old_tree: Option<&Tree<'repo>>,
    new_tree: Option<&Tree<'repo>>,
) -> Result<Diff<'repo>, CoreError> {
    let mut git_diff_opts = git2::DiffOptions::new();
    git_diff_opts.include_typechange(true);

    let mut diff = repo
        .diff_tree_to_tree(old_tree, new_tree, Some(&mut git_diff_opts))
        .map_err(|err| CoreError::DiffUnavailable(err.message().to_string()))?;

    if diff.deltas().len() <= RENAME_DETECTION_MAX_DELTAS && has_rename_candidates(&diff) {
        let odb = repo.odb().map_err(CoreError::from_git_operation)?;
        let exact_match_only = diff_has_oversized_rename_candidate(&diff, &odb)?;

        let mut find_opts = DiffFindOptions::new();
        find_opts.renames(true).rename_limit(RENAME_DETECTION_LIMIT);
        if exact_match_only {
            find_opts.exact_match_only(true);
        }
        diff.find_similar(Some(&mut find_opts))
            .map_err(|err| CoreError::DiffUnavailable(err.message().to_string()))?;
    }

    Ok(diff)
}

fn has_rename_candidates(diff: &Diff<'_>) -> bool {
    let mut has_delete_candidate = false;
    let mut has_add_candidate = false;

    for delta in diff.deltas() {
        match delta.status() {
            git2::Delta::Deleted => has_delete_candidate = true,
            git2::Delta::Added | git2::Delta::Copied => has_add_candidate = true,
            git2::Delta::Typechange => {
                has_delete_candidate = true;
                has_add_candidate = true;
            }
            _ => {}
        }

        if has_delete_candidate && has_add_candidate {
            return true;
        }
    }

    false
}

fn diff_has_oversized_rename_candidate(diff: &Diff<'_>, odb: &Odb<'_>) -> Result<bool, CoreError> {
    for delta in diff.deltas() {
        let check_old = matches!(
            delta.status(),
            git2::Delta::Deleted | git2::Delta::Typechange
        );
        let check_new = matches!(
            delta.status(),
            git2::Delta::Added | git2::Delta::Copied | git2::Delta::Typechange
        );

        if check_old && is_candidate_blob_oversized(odb, &delta.old_file())? {
            return Ok(true);
        }
        if check_new && is_candidate_blob_oversized(odb, &delta.new_file())? {
            return Ok(true);
        }
    }

    Ok(false)
}

fn is_candidate_blob_oversized(odb: &Odb<'_>, file: &DiffFile<'_>) -> Result<bool, CoreError> {
    let oid = file.id();
    if oid.is_zero()
        || matches!(
            file.mode(),
            FileMode::Commit | FileMode::Tree | FileMode::Unreadable
        )
    {
        return Ok(false);
    }

    let size = read_blob_header_size(odb, oid)?;
    Ok(size > MAX_INSPECTABLE_BLOB_BYTES)
}

fn read_blob_header_size(odb: &Odb<'_>, oid: Oid) -> Result<usize, CoreError> {
    let (size, _obj_type) = odb.read_header(oid).map_err(|err| {
        CoreError::DiffUnavailable(format!(
            "Blob object '{}' is unavailable ({}).",
            oid,
            err.message()
        ))
    })?;
    Ok(size)
}

pub(crate) fn summarize_diff_files(
    repo: &Repository,
    diff: &Diff<'_>,
    max_files: usize,
    max_blob_bytes: usize,
) -> Result<SummarizedDiffFiles, CoreError> {
    let total_changed_files = diff.deltas().len();
    let mut files = Vec::with_capacity(total_changed_files.min(max_files));
    let mut total_additions: usize = 0;
    let mut total_deletions: usize = 0;
    let mut truncated = false;
    let mut truncation_reason: Option<String> = None;

    for idx in 0..total_changed_files {
        if files.len() >= max_files {
            truncated = true;
            truncation_reason = Some(format!(
                "Showing {} of {} changed files (maxFiles limit: {}).",
                files.len(),
                total_changed_files,
                max_files
            ));
            break;
        }

        let Some(delta) = diff.get_delta(idx) else {
            continue;
        };
        let Some((path, old_path, status)) = delta_metadata(&delta) else {
            continue;
        };

        let blob_check = inspect_delta_blobs(repo, &delta, max_blob_bytes)?;
        if blob_check.is_binary {
            files.push(ChangedFileSummary {
                path,
                old_path,
                status,
                is_binary: true,
                additions: 0,
                deletions: 0,
            });
            continue;
        }

        if blob_check.is_huge {
            truncated = true;
            truncation_reason.get_or_insert_with(|| {
                format!(
                    "Line statistics omitted for oversized file(s) exceeding {} bytes.",
                    max_blob_bytes
                )
            });
            files.push(ChangedFileSummary {
                path,
                old_path,
                status,
                is_binary: false,
                additions: 0,
                deletions: 0,
            });
            continue;
        }

        let patch_opt = Patch::from_diff(diff, idx)
            .map_err(|err| CoreError::DiffUnavailable(err.message().to_string()))?;

        let (is_binary, additions, deletions) = match patch_opt {
            Some(patch) => {
                if patch.delta().flags().is_binary() {
                    (true, 0, 0)
                } else {
                    let (_, add, del) = patch
                        .line_stats()
                        .map_err(|err| CoreError::DiffUnavailable(err.message().to_string()))?;
                    (false, add, del)
                }
            }
            None => (delta.flags().is_binary(), 0, 0),
        };

        total_additions += additions;
        total_deletions += deletions;

        files.push(ChangedFileSummary {
            path,
            old_path,
            status,
            is_binary,
            additions,
            deletions,
        });
    }

    Ok(SummarizedDiffFiles {
        total_changed_files,
        total_additions,
        total_deletions,
        files,
        truncated,
        truncation_reason,
    })
}

pub(crate) fn inspect_delta_blobs(
    repo: &Repository,
    delta: &DiffDelta<'_>,
    max_blob_bytes: usize,
) -> Result<BlobCheck, CoreError> {
    let old_check = inspect_diff_file(repo, &delta.old_file(), max_blob_bytes)?;
    let new_check = inspect_diff_file(repo, &delta.new_file(), max_blob_bytes)?;

    Ok(BlobCheck {
        is_binary: delta.flags().is_binary() || old_check.is_binary || new_check.is_binary,
        is_huge: old_check.is_huge || new_check.is_huge,
    })
}

fn inspect_diff_file(
    repo: &Repository,
    file: &DiffFile<'_>,
    max_blob_bytes: usize,
) -> Result<BlobCheck, CoreError> {
    let oid = file.id();
    if oid.is_zero() || matches!(file.mode(), FileMode::Commit | FileMode::Tree) {
        return Ok(BlobCheck {
            is_binary: false,
            is_huge: false,
        });
    }

    let odb = repo.odb().map_err(CoreError::from_git_operation)?;
    let size = read_blob_header_size(&odb, oid)?;

    if size > max_blob_bytes.min(MAX_DIFF_BYTES) {
        return Ok(BlobCheck {
            is_binary: false,
            is_huge: true,
        });
    }

    let blob = repo.find_blob(oid).map_err(|err| {
        CoreError::DiffUnavailable(format!(
            "Blob object '{}' could not be read ({}).",
            oid,
            err.message()
        ))
    })?;

    Ok(BlobCheck {
        is_binary: blob.is_binary(),
        is_huge: blob.size() > max_blob_bytes,
    })
}

fn resolve_diff_limits(options: Option<&DiffOptions>) -> Result<ResolvedDiffLimits, CoreError> {
    let opts = options.cloned().unwrap_or_default();
    let raw_files = opts.max_files.unwrap_or(DEFAULT_MAX_DIFF_FILES);
    let raw_lines = opts.max_lines.unwrap_or(DEFAULT_MAX_DIFF_LINES);
    let raw_bytes = opts.max_bytes.unwrap_or(DEFAULT_MAX_DIFF_BYTES);

    if raw_files == 0 || raw_lines == 0 || raw_bytes == 0 {
        return Err(CoreError::DiffUnavailable(
            "Diff limits (maxFiles, maxLines, maxBytes) must be greater than zero.".to_string(),
        ));
    }

    let max_files = raw_files.min(MAX_DIFF_FILES);
    let max_lines = raw_lines.min(MAX_DIFF_LINES);
    let max_bytes = raw_bytes.min(MAX_DIFF_BYTES);

    Ok(ResolvedDiffLimits {
        max_files,
        max_lines,
        max_bytes,
        max_file_lines: DEFAULT_MAX_FILE_DIFF_LINES.min(max_lines),
        max_file_bytes: DEFAULT_MAX_FILE_DIFF_BYTES.min(max_bytes),
    })
}

fn resolve_commit<'repo>(
    repo: &'repo Repository,
    oid_str: &str,
) -> Result<Commit<'repo>, CoreError> {
    let trimmed = oid_str.trim();
    if trimmed.len() < 4 || trimmed.len() > 40 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CoreError::CommitNotFound(oid_str.to_string()));
    }

    if trimmed.len() == 40 {
        let oid =
            Oid::from_str(trimmed).map_err(|_| CoreError::CommitNotFound(oid_str.to_string()))?;
        return repo
            .find_commit(oid)
            .map_err(|_| CoreError::CommitNotFound(oid_str.to_string()));
    }

    repo.find_commit_by_prefix(trimmed)
        .map_err(|_| CoreError::CommitNotFound(oid_str.to_string()))
}

pub(crate) fn find_shallow_missing_parent(
    repo: &Repository,
    commit: &Commit<'_>,
) -> Option<String> {
    if commit.parent_count() > 0 || !repo.is_shallow() {
        return None;
    }
    let odb = repo.odb().ok()?;
    let obj = odb.read(commit.id()).ok()?;
    let data = obj.data();
    let header_end = data
        .windows(2)
        .position(|w| w == b"\n\n")
        .unwrap_or(data.len());
    for line in data[..header_end].split(|&b| b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let Some(parent_bytes) = line.strip_prefix(b"parent ") else {
            continue;
        };
        let Ok(parent_hex) = std::str::from_utf8(parent_bytes) else {
            continue;
        };
        let trimmed = parent_hex.trim();
        if let Ok(parent_oid) = Oid::from_str(trimmed) {
            if repo.find_commit(parent_oid).is_err() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn select_commit_baseline<'repo>(
    repo: &'repo Repository,
    commit: &Commit<'repo>,
) -> Result<(ParentComparisonMode, Option<String>, Option<Tree<'repo>>), CoreError> {
    let parent_count = commit.parent_count();
    if parent_count == 0 {
        if let Some(missing_parent) = find_shallow_missing_parent(repo, commit) {
            return Err(CoreError::DiffUnavailable(format!(
                "Parent commit '{missing_parent}' for '{}' is unavailable at the shallow clone boundary.",
                commit.id()
            )));
        }
        return Ok((ParentComparisonMode::EmptyTree, None, None));
    }

    let mode = if parent_count == 1 {
        ParentComparisonMode::Parent
    } else {
        ParentComparisonMode::FirstParent
    };

    let parent_id_hint = commit.parent_id(0).ok().map(|id| id.to_string());
    let parent_commit = commit.parent(0).map_err(|err| {
        let target_label = parent_id_hint.as_deref().unwrap_or("unknown");
        CoreError::DiffUnavailable(format!(
            "Parent commit '{target_label}' for '{}' is unavailable in this repository ({}).",
            commit.id(),
            err.message()
        ))
    })?;

    let parent_oid = parent_commit.id().to_string();
    let parent_tree = parent_commit.tree().map_err(|err| {
        CoreError::DiffUnavailable(format!(
            "Tree for parent commit '{parent_oid}' is unavailable ({}).",
            err.message()
        ))
    })?;

    Ok((mode, Some(parent_oid), Some(parent_tree)))
}

fn map_delta_status(status: git2::Delta) -> Option<FileChangeStatus> {
    match status {
        git2::Delta::Added => Some(FileChangeStatus::Added),
        git2::Delta::Deleted => Some(FileChangeStatus::Deleted),
        git2::Delta::Modified => Some(FileChangeStatus::Modified),
        git2::Delta::Renamed => Some(FileChangeStatus::Renamed),
        git2::Delta::Copied => Some(FileChangeStatus::Copied),
        git2::Delta::Typechange => Some(FileChangeStatus::Typechange),
        git2::Delta::Unmodified | git2::Delta::Ignored | git2::Delta::Untracked => None,
        git2::Delta::Unreadable | git2::Delta::Conflicted => Some(FileChangeStatus::Modified),
    }
}

fn delta_metadata(delta: &DiffDelta<'_>) -> Option<(String, Option<String>, FileChangeStatus)> {
    let status = map_delta_status(delta.status())?;
    let new_path = delta
        .new_file()
        .path_bytes()
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned());
    let old_path = delta
        .old_file()
        .path_bytes()
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned());

    let (path, recorded_old_path) = match status {
        FileChangeStatus::Deleted => (old_path.or(new_path).unwrap_or_default(), None),
        FileChangeStatus::Renamed | FileChangeStatus::Copied => {
            let primary = new_path.or_else(|| old_path.clone()).unwrap_or_default();
            (primary, old_path)
        }
        FileChangeStatus::Added | FileChangeStatus::Modified | FileChangeStatus::Typechange => {
            (new_path.or(old_path).unwrap_or_default(), None)
        }
    };

    Some((path, recorded_old_path, status))
}

fn strip_trailing_line_ending(raw: &str) -> String {
    raw.strip_suffix("\r\n")
        .or_else(|| raw.strip_suffix('\n'))
        .unwrap_or(raw)
        .to_string()
}
