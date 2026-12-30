use serde::{Deserialize, Serialize};

use super::reference::ReferenceDecoration;

/// Default maximum number of changed files returned per commit diff or detail inspection.
pub const DEFAULT_MAX_DIFF_FILES: usize = 200;

/// Default maximum total diff lines emitted across a commit diff.
pub const DEFAULT_MAX_DIFF_LINES: usize = 20_000;

/// Default maximum total diff payload bytes emitted across a commit diff (2 MiB).
pub const DEFAULT_MAX_DIFF_BYTES: usize = 2 * 1024 * 1024;

/// Default maximum diff payload bytes emitted for a single file (512 KiB).
pub const DEFAULT_MAX_FILE_DIFF_BYTES: usize = 512 * 1024;

/// Default maximum diff lines emitted for a single file.
pub const DEFAULT_MAX_FILE_DIFF_LINES: usize = 4_000;

/// Hard upper clamp on requested changed files per diff inspection.
pub const MAX_DIFF_FILES: usize = 1_000;

/// Hard upper clamp on requested diff lines per commit diff.
pub const MAX_DIFF_LINES: usize = 100_000;

/// Hard upper clamp on requested diff bytes per commit diff (8 MiB).
pub const MAX_DIFF_BYTES: usize = 8 * 1024 * 1024;

/// Indicates which baseline tree a commit was compared against.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ParentComparisonMode {
    Parent,
    FirstParent,
    EmptyTree,
}

/// Classification of a file change in a Git tree diff.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FileChangeStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    Typechange,
}

/// Classification of an individual line inside a unified diff hunk.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DiffLineKind {
    Context,
    Added,
    Deleted,
}

/// Summary of a single changed file inside a commit detail or reference comparison.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFileSummary {
    pub path: String,
    pub old_path: Option<String>,
    pub status: FileChangeStatus,
    pub is_binary: bool,
    pub additions: usize,
    pub deletions: usize,
}

/// Bounded inspection limits for commit detail and unified diff computation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct DiffOptions {
    pub max_files: Option<usize>,
    pub max_lines: Option<usize>,
    pub max_bytes: Option<usize>,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            max_files: Some(DEFAULT_MAX_DIFF_FILES),
            max_lines: Some(DEFAULT_MAX_DIFF_LINES),
            max_bytes: Some(DEFAULT_MAX_DIFF_BYTES),
        }
    }
}

/// Full metadata and bounded file-level statistics for an inspected commit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommitDetail {
    pub oid: String,
    pub short_oid: String,
    pub summary: String,
    pub message: String,
    pub author_name: String,
    pub author_email: String,
    pub author_timestamp: i64,
    pub author_offset_minutes: i32,
    pub committer_name: String,
    pub committer_email: String,
    pub committer_timestamp: i64,
    pub committer_offset_minutes: i32,
    pub parent_oids: Vec<String>,
    pub is_root: bool,
    pub is_merge: bool,
    pub decorations: Vec<ReferenceDecoration>,
    pub comparison_mode: ParentComparisonMode,
    pub compared_parent_oid: Option<String>,
    pub changed_file_count: usize,
    pub total_additions: usize,
    pub total_deletions: usize,
    pub files: Vec<ChangedFileSummary>,
    pub stats_truncated: bool,
    pub truncation_reason: Option<String>,
}

/// Single line inside a unified diff hunk.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line_no: Option<u32>,
    pub new_line_no: Option<u32>,
    pub content: String,
}

/// Contiguous hunk inside a file's unified diff.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    pub header: String,
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<DiffLine>,
}

/// Unified diff representation for a single changed file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
    pub old_path: Option<String>,
    pub status: FileChangeStatus,
    pub is_binary: bool,
    pub additions: usize,
    pub deletions: usize,
    pub hunks: Vec<DiffHunk>,
    pub truncated: bool,
    pub truncation_reason: Option<String>,
}

/// Bounded unified diff output for a single commit relative to its selected baseline.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommitDiff {
    pub oid: String,
    pub short_oid: String,
    pub comparison_mode: ParentComparisonMode,
    pub compared_parent_oid: Option<String>,
    pub total_changed_files: usize,
    pub total_additions: usize,
    pub total_deletions: usize,
    pub files: Vec<FileDiff>,
    pub is_empty: bool,
    pub truncated: bool,
    pub truncation_reason: Option<String>,
}
