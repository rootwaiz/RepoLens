use serde::{Deserialize, Serialize};

use super::commit::CommitSummary;
use super::diff::ChangedFileSummary;

/// Default maximum commits listed in ahead/behind sections of a reference comparison.
pub const DEFAULT_COMPARE_COMMIT_LIMIT: usize = 200;

/// Hard upper bound for ahead/behind commit lists in a reference comparison.
pub const MAX_COMPARE_COMMIT_LIMIT: usize = 2_000;

/// Default maximum changed file summaries returned by a reference comparison.
pub const DEFAULT_COMPARE_DIFF_FILES: usize = 200;

/// Hard upper bound for changed file summaries in a reference comparison.
pub const MAX_COMPARE_DIFF_FILES: usize = 1_000;

/// Bounded options controlling reference comparison traversal and tree diffing.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct CompareOptions {
    pub commit_limit: Option<usize>,
    pub max_diff_files: Option<usize>,
}

impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            commit_limit: Some(DEFAULT_COMPARE_COMMIT_LIMIT),
            max_diff_files: Some(DEFAULT_COMPARE_DIFF_FILES),
        }
    }
}

/// Complete comparison between a base reference and a target reference.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceComparison {
    pub base_ref: String,
    pub target_ref: String,
    pub base_oid: String,
    pub target_oid: String,
    pub merge_base_oid: Option<String>,
    pub ahead_count: usize,
    pub behind_count: usize,
    pub ahead_commits: Vec<CommitSummary>,
    pub behind_commits: Vec<CommitSummary>,
    pub ahead_truncated: bool,
    pub behind_truncated: bool,
    pub changed_file_count: usize,
    pub total_additions: usize,
    pub total_deletions: usize,
    pub files: Vec<ChangedFileSummary>,
    pub files_truncated: bool,
    pub truncation_reason: Option<String>,
    pub is_identical: bool,
}
