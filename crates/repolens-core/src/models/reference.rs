use serde::{Deserialize, Serialize};

use super::repository::HeadState;

/// Classification of a Git reference discovered by RepoLens.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum ReferenceKind {
    LocalBranch,
    RemoteBranch,
    Tag,
}

/// Metadata for an individual branch or tag reference.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceInfo {
    pub full_name: String,
    pub name: String,
    pub kind: ReferenceKind,
    pub target_oid: String,
    pub is_head: bool,
    pub is_annotated_tag: bool,
    pub tag_message: Option<String>,
}

/// Compact decoration attached to a commit in the history or graph view.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceDecoration {
    pub full_name: String,
    pub name: String,
    pub kind: ReferenceKind,
    pub is_head: bool,
}

/// Complete snapshot of branches, tags, and HEAD state in a repository.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReferencesSnapshot {
    pub head: HeadState,
    pub local_branches: Vec<ReferenceInfo>,
    pub remote_branches: Vec<ReferenceInfo>,
    pub tags: Vec<ReferenceInfo>,
}
