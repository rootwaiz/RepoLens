use serde::{Deserialize, Serialize};

use super::reference::{ReferenceDecoration, ReferencesSnapshot};

/// Default maximum commits returned per history traversal in v0.1.0.
pub const DEFAULT_HISTORY_LIMIT: usize = 2_000;

/// Hard upper bound to prevent unbounded memory/UI usage on massive histories.
pub const MAX_HISTORY_LIMIT: usize = 50_000;

/// Options controlling commit history traversal.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct HistoryOptions {
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    pub include_remote_branches: bool,
    pub include_tags: bool,
    pub reference_filter: Option<String>,
    pub bypass_cache: bool,
}

impl Default for HistoryOptions {
    fn default() -> Self {
        Self {
            limit: Some(DEFAULT_HISTORY_LIMIT),
            offset: None,
            include_remote_branches: true,
            include_tags: true,
            reference_filter: None,
            bypass_cache: false,
        }
    }
}

/// Serializable commit metadata returned by the commit traversal engine.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommitSummary {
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
}

/// Paginated/bounded topological traversal result.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommitHistory {
    pub commits: Vec<CommitSummary>,
    pub visible_commit_count: usize,
    pub history_truncated: bool,
    pub history_limit: usize,
    pub missing_parent_ids: Vec<String>,
    pub is_empty: bool,
    pub references: ReferencesSnapshot,
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub has_more: bool,
    #[serde(default)]
    pub next_offset: Option<usize>,
    #[serde(default)]
    pub cache_hit: Option<bool>,
}
