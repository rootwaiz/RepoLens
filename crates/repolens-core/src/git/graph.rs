use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use git2::Repository;

use crate::errors::CoreError;
use crate::git::history::read_commit_history;
use crate::models::{
    CommitGraph, CommitHistory, CommitSummary, GraphEdge, GraphNode, HistoryOptions,
};

#[derive(Debug)]
struct PendingEdge {
    from_row: usize,
    from_lane: usize,
    to_row: Option<usize>,
    to_oid: String,
    route_lane: usize,
    parent_index: usize,
    is_merge_edge: bool,
    is_boundary: bool,
}

/// Reads commit history using `options` and computes the deterministic commit DAG and lane layout.
pub fn build_commit_graph(
    repo: &Repository,
    options: &HistoryOptions,
) -> Result<CommitGraph, CoreError> {
    let history = read_commit_history(repo, options)?;
    build_commit_graph_from_history(&history)
}

/// Computes a deterministic commit graph layout from an existing `CommitHistory`.
///
/// Topology and lane positions are derived strictly from commit parent relationships,
/// independent of any UI or SVG rendering coordinates.
pub fn build_commit_graph_from_history(history: &CommitHistory) -> Result<CommitGraph, CoreError> {
    if history.commits.is_empty() {
        return Ok(CommitGraph {
            nodes: Vec::new(),
            edges: Vec::new(),
            references: history.references.clone(),
            visible_commit_count: 0,
            history_truncated: history.history_truncated,
            history_limit: history.history_limit,
            missing_parent_ids: history.missing_parent_ids.clone(),
            is_empty: history.is_empty,
            lane_count: 0,
        });
    }

    // Deduplicate commit OIDs defensively while preserving input order.
    let mut unique_commits: Vec<&CommitSummary> = Vec::with_capacity(history.commits.len());
    let mut raw_index_by_oid: HashMap<&str, usize> = HashMap::with_capacity(history.commits.len());
    for commit in &history.commits {
        if !raw_index_by_oid.contains_key(commit.oid.as_str()) {
            let idx = unique_commits.len();
            raw_index_by_oid.insert(commit.oid.as_str(), idx);
            unique_commits.push(commit);
        }
    }

    let ordered_indices = normalize_topological_order(&unique_commits, &raw_index_by_oid)?;
    let n = ordered_indices.len();

    let mut row_by_oid: HashMap<&str, usize> = HashMap::with_capacity(n);
    for (row, &orig_idx) in ordered_indices.iter().enumerate() {
        row_by_oid.insert(unique_commits[orig_idx].oid.as_str(), row);
    }

    let mut active_lanes: Vec<Option<usize>> = Vec::new();
    let mut node_lanes: Vec<usize> = vec![0; n];
    let mut pending_edges: Vec<PendingEdge> = Vec::with_capacity(n.saturating_mul(2));
    let mut max_lane_used: usize = 0;

    for (row, &orig_idx) in ordered_indices.iter().enumerate() {
        let commit = unique_commits[orig_idx];

        let mut matching_lanes: Vec<usize> = Vec::new();
        for (lane_idx, slot) in active_lanes.iter().enumerate() {
            if *slot == Some(row) {
                matching_lanes.push(lane_idx);
            }
        }

        let commit_lane = if let Some(&primary_lane) = matching_lanes.first() {
            for lane_idx in matching_lanes {
                active_lanes[lane_idx] = None;
            }
            primary_lane
        } else {
            let best_branch_slot = commit
                .parent_oids
                .first()
                .and_then(|parent_oid| row_by_oid.get(parent_oid.as_str()).copied())
                .and_then(|parent_row| pick_branch_lane_for_parent(&active_lanes, parent_row));

            match best_branch_slot {
                Some(lane) => lane,
                None => first_free_lane(&active_lanes),
            }
        };

        if commit_lane >= active_lanes.len() {
            active_lanes.resize(commit_lane + 1, None);
        }

        node_lanes[row] = commit_lane;
        max_lane_used = max_lane_used.max(commit_lane);

        let mut seen_parents: HashSet<&str> = HashSet::with_capacity(commit.parent_oids.len());
        let mut commit_lane_occupied_by_boundary = false;
        for (parent_index, parent_oid) in commit.parent_oids.iter().enumerate() {
            if !seen_parents.insert(parent_oid.as_str()) {
                continue;
            }

            let Some(&parent_row) = row_by_oid.get(parent_oid.as_str()) else {
                if parent_index == 0 {
                    commit_lane_occupied_by_boundary = true;
                }
                pending_edges.push(PendingEdge {
                    from_row: row,
                    from_lane: commit_lane,
                    to_row: None,
                    to_oid: parent_oid.clone(),
                    route_lane: commit_lane,
                    parent_index,
                    is_merge_edge: parent_index > 0,
                    is_boundary: true,
                });
                continue;
            };

            let existing_lane = find_best_lane_for_target(&active_lanes, parent_row, commit_lane);
            let route_lane = if parent_index == 0 {
                match existing_lane {
                    None => {
                        set_lane(&mut active_lanes, commit_lane, parent_row);
                        commit_lane
                    }
                    Some(el) if commit_lane < el => {
                        // Keep mainline straight on the leftmost lane; leave `el` reserved until
                        // `parent_row` is reached so earlier branch edges on `el` do not collide.
                        set_lane(&mut active_lanes, commit_lane, parent_row);
                        commit_lane
                    }
                    Some(el) => el,
                }
            } else {
                match existing_lane {
                    Some(el) => el,
                    None => {
                        let excluded = commit_lane_occupied_by_boundary.then_some(commit_lane);
                        let new_lane = pick_free_lane_near(&active_lanes, commit_lane, excluded);
                        set_lane(&mut active_lanes, new_lane, parent_row);
                        max_lane_used = max_lane_used.max(new_lane);
                        new_lane
                    }
                }
            };

            pending_edges.push(PendingEdge {
                from_row: row,
                from_lane: commit_lane,
                to_row: Some(parent_row),
                to_oid: parent_oid.clone(),
                route_lane,
                parent_index,
                is_merge_edge: parent_index > 0,
                is_boundary: false,
            });
        }

        while active_lanes.last() == Some(&None) {
            active_lanes.pop();
        }
    }

    let nodes: Vec<GraphNode> = ordered_indices
        .iter()
        .enumerate()
        .map(|(row, &orig_idx)| {
            let commit = unique_commits[orig_idx];
            let has_missing_parents = commit
                .parent_oids
                .iter()
                .any(|parent_oid| !row_by_oid.contains_key(parent_oid.as_str()));

            GraphNode {
                oid: commit.oid.clone(),
                short_oid: commit.short_oid.clone(),
                summary: commit.summary.clone(),
                author_name: commit.author_name.clone(),
                author_timestamp: commit.author_timestamp,
                parent_oids: commit.parent_oids.clone(),
                lane: node_lanes[row],
                row,
                is_root: commit.is_root,
                is_merge: commit.is_merge,
                has_missing_parents,
                decorations: commit.decorations.clone(),
            }
        })
        .collect();

    let edges: Vec<GraphEdge> = pending_edges
        .into_iter()
        .map(|edge| GraphEdge {
            from_oid: nodes[edge.from_row].oid.clone(),
            to_oid: edge.to_oid,
            from_row: edge.from_row,
            from_lane: edge.from_lane,
            to_row: edge.to_row,
            to_lane: edge.to_row.map(|tr| node_lanes[tr]),
            route_lane: edge.route_lane,
            parent_index: edge.parent_index,
            is_merge_edge: edge.is_merge_edge,
            is_boundary: edge.is_boundary,
        })
        .collect();

    let visible_commit_count = nodes.len();
    let lane_count = max_lane_used + 1;

    Ok(CommitGraph {
        nodes,
        edges,
        references: history.references.clone(),
        visible_commit_count,
        history_truncated: history.history_truncated,
        history_limit: history.history_limit,
        missing_parent_ids: history.missing_parent_ids.clone(),
        is_empty: false,
        lane_count,
    })
}

fn normalize_topological_order(
    commits: &[&CommitSummary],
    index_by_oid: &HashMap<&str, usize>,
) -> Result<Vec<usize>, CoreError> {
    let n = commits.len();
    let mut already_topological = true;

    for (idx, commit) in commits.iter().enumerate() {
        for parent_oid in &commit.parent_oids {
            if let Some(&parent_idx) = index_by_oid.get(parent_oid.as_str()) {
                if parent_idx <= idx {
                    already_topological = false;
                    break;
                }
            }
        }
        if !already_topological {
            break;
        }
    }

    if already_topological {
        return Ok((0..n).collect());
    }

    let mut remaining_children = vec![0usize; n];
    let mut visible_parents: Vec<Vec<usize>> = vec![Vec::new(); n];

    for (idx, commit) in commits.iter().enumerate() {
        let mut seen = HashSet::with_capacity(commit.parent_oids.len());
        for parent_oid in &commit.parent_oids {
            if let Some(&parent_idx) = index_by_oid.get(parent_oid.as_str()) {
                if parent_idx == idx {
                    return Err(CoreError::UnsupportedRepositoryState(format!(
                        "Commit '{}' lists itself as a parent.",
                        commit.oid
                    )));
                }
                if seen.insert(parent_idx) {
                    visible_parents[idx].push(parent_idx);
                    remaining_children[parent_idx] += 1;
                }
            }
        }
    }

    let mut ready: BinaryHeap<Reverse<usize>> = BinaryHeap::new();
    for (idx, &count) in remaining_children.iter().enumerate() {
        if count == 0 {
            ready.push(Reverse(idx));
        }
    }

    let mut ordered = Vec::with_capacity(n);
    while let Some(Reverse(idx)) = ready.pop() {
        ordered.push(idx);
        for &parent_idx in &visible_parents[idx] {
            remaining_children[parent_idx] -= 1;
            if remaining_children[parent_idx] == 0 {
                ready.push(Reverse(parent_idx));
            }
        }
    }

    if ordered.len() != n {
        return Err(CoreError::UnsupportedRepositoryState(
            "Commit history contains a cycle in parent relationships.".to_string(),
        ));
    }

    Ok(ordered)
}

fn find_best_lane_for_target(
    active_lanes: &[Option<usize>],
    target_row: usize,
    anchor_lane: usize,
) -> Option<usize> {
    active_lanes
        .iter()
        .enumerate()
        .filter(|(_, slot)| **slot == Some(target_row))
        .min_by_key(|&(lane, _)| {
            (
                crossing_count(active_lanes, anchor_lane, lane),
                lane.abs_diff(anchor_lane),
                lane,
            )
        })
        .map(|(lane, _)| lane)
}

fn pick_branch_lane_for_parent(active_lanes: &[Option<usize>], parent_row: usize) -> Option<usize> {
    active_lanes
        .iter()
        .enumerate()
        .filter(|(_, slot)| **slot == Some(parent_row))
        .map(|(anchor_lane, _)| {
            let candidate = pick_free_lane_near(active_lanes, anchor_lane, None);
            let score = (
                crossing_count(active_lanes, anchor_lane, candidate),
                candidate.abs_diff(anchor_lane),
                candidate,
            );
            (candidate, score)
        })
        .min_by_key(|&(_, score)| score)
        .map(|(candidate, _)| candidate)
}

fn first_free_lane(active_lanes: &[Option<usize>]) -> usize {
    active_lanes
        .iter()
        .position(Option::is_none)
        .unwrap_or(active_lanes.len())
}

fn crossing_count(active_lanes: &[Option<usize>], from_lane: usize, to_lane: usize) -> usize {
    let lo = from_lane.min(to_lane);
    let hi = from_lane.max(to_lane);
    if hi <= lo + 1 {
        return 0;
    }
    active_lanes
        .iter()
        .enumerate()
        .skip(lo + 1)
        .take(hi - lo - 1)
        .filter(|(_, slot)| slot.is_some())
        .count()
}

fn pick_free_lane_near(
    active_lanes: &[Option<usize>],
    anchor_lane: usize,
    excluded_lane: Option<usize>,
) -> usize {
    let mut best_lane = active_lanes.len();
    let mut best_score = (
        crossing_count(active_lanes, anchor_lane, best_lane),
        best_lane.abs_diff(anchor_lane),
        best_lane,
    );

    for (candidate, slot) in active_lanes.iter().enumerate() {
        if slot.is_some() || excluded_lane == Some(candidate) {
            continue;
        }
        let score = (
            crossing_count(active_lanes, anchor_lane, candidate),
            candidate.abs_diff(anchor_lane),
            candidate,
        );
        if score < best_score {
            best_score = score;
            best_lane = candidate;
        }
    }

    best_lane
}

fn set_lane(active_lanes: &mut Vec<Option<usize>>, lane: usize, target_row: usize) {
    if lane >= active_lanes.len() {
        active_lanes.resize(lane + 1, None);
    }
    active_lanes[lane] = Some(target_row);
}
