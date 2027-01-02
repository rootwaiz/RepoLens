use serde::{Deserialize, Serialize};

use super::reference::{ReferenceDecoration, ReferencesSnapshot};

/// Directed edge connecting a child commit node to one of its parent commits in the DAG.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    pub from_oid: String,
    pub to_oid: String,
    pub from_row: usize,
    pub from_lane: usize,
    pub to_row: Option<usize>,
    pub to_lane: Option<usize>,
    pub route_lane: usize,
    pub parent_index: usize,
    pub is_merge_edge: bool,
    pub is_boundary: bool,
}

/// Positioned commit vertex inside the deterministic commit graph layout.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GraphNode {
    pub oid: String,
    pub short_oid: String,
    pub summary: String,
    pub author_name: String,
    pub author_timestamp: i64,
    pub parent_oids: Vec<String>,
    pub lane: usize,
    pub row: usize,
    pub is_root: bool,
    pub is_merge: bool,
    pub has_missing_parents: bool,
    pub decorations: Vec<ReferenceDecoration>,
}

/// Complete deterministic topological commit graph and reference snapshot.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommitGraph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub references: ReferencesSnapshot,
    pub visible_commit_count: usize,
    pub history_truncated: bool,
    pub history_limit: usize,
    pub missing_parent_ids: Vec<String>,
    pub is_empty: bool,
    pub lane_count: usize,
    #[serde(default)]
    pub has_more: bool,
    #[serde(default)]
    pub next_cursor: Option<String>,
    #[serde(default)]
    pub cursor_stale: bool,
    #[serde(default)]
    pub cache_hit: Option<bool>,
}
