use serde::{Deserialize, Serialize};

/// Current HEAD resolution state of a Git repository.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HeadState {
    /// Repository has no commits yet (unborn branch).
    Unborn {
        #[serde(rename = "branchName")]
        branch_name: Option<String>,
    },
    /// HEAD points symbolically to a local branch.
    Attached {
        #[serde(rename = "fullName")]
        full_name: String,
        shorthand: String,
        oid: String,
    },
    /// HEAD points directly to a commit OID.
    Detached { oid: String },
}

/// Owned, serializable overview of an opened Git repository.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RepositorySummary {
    pub name: String,
    pub path: String,
    pub is_bare: bool,
    pub is_empty: bool,
    pub is_shallow: bool,
    pub head: HeadState,
    pub local_branch_count: usize,
    pub remote_branch_count: usize,
    pub tag_count: usize,
    pub visible_commit_count: usize,
    pub history_truncated: bool,
    pub history_limit: usize,
}
