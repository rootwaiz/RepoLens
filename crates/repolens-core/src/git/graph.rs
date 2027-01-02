use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap, HashSet};

use git2::Repository;

use crate::errors::CoreError;
use crate::git::history::read_commit_history_with_monitor;
use crate::models::{
    CommitGraph, CommitHistory, CommitSummary, GraphEdge, GraphNode, HistoryOptions,
};
use crate::progress::{CancellationFlag, OperationMonitor, OperationProgress, OperationStage};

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
    build_commit_graph_with_control(repo, options, None, None)
}

/// Reads commit history using `options` and computes the deterministic commit DAG and lane layout
/// with cooperative cancellation and progress reporting.
pub fn build_commit_graph_with_control(
    repo: &Repository,
    options: &HistoryOptions,
    cancel: Option<&CancellationFlag>,
    on_progress: Option<&(dyn Fn(OperationProgress) + Send + Sync)>,
) -> Result<CommitGraph, CoreError> {
    let mut monitor = OperationMonitor::new(cancel, on_progress);
    let history = read_commit_history_with_monitor(repo, options, &mut monitor)?;
    build_commit_graph_from_history_with_monitor(&history, &mut monitor)
}

/// Computes a deterministic commit graph layout from an existing `CommitHistory`.
///
/// Topology and lane positions are derived strictly from commit parent relationships,
/// independent of any UI or SVG rendering coordinates.
pub fn build_commit_graph_from_history(history: &CommitHistory) -> Result<CommitGraph, CoreError> {
    build_commit_graph_from_history_with_control(history, None, None)
}

/// Computes a deterministic commit graph layout from an existing `CommitHistory`
/// with cooperative cancellation and progress reporting.
pub fn build_commit_graph_from_history_with_control(
    history: &CommitHistory,
    cancel: Option<&CancellationFlag>,
    on_progress: Option<&(dyn Fn(OperationProgress) + Send + Sync)>,
) -> Result<CommitGraph, CoreError> {
    let mut monitor = OperationMonitor::new(cancel, on_progress);
    build_commit_graph_from_history_with_monitor(history, &mut monitor)
}

pub(crate) fn build_commit_graph_from_history_with_monitor(
    history: &CommitHistory,
    monitor: &mut OperationMonitor<'_>,
) -> Result<CommitGraph, CoreError> {
    monitor.check_cancelled()?;

    if history.commits.is_empty() {
        monitor.report(OperationStage::BuildingGraph, 0, Some(0), true);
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
            has_more: history.has_more,
            next_cursor: history.next_cursor.clone(),
            cursor_stale: history.cursor_stale,
            cache_hit: history.cache_hit,
        });
    }

    // Deduplicate commit OIDs defensively while preserving input order.
    let mut unique_commits: Vec<&CommitSummary> = Vec::with_capacity(history.commits.len());
    let mut raw_index_by_oid: HashMap<&str, usize> = HashMap::with_capacity(history.commits.len());
    for commit in &history.commits {
        monitor.check_cancelled()?;
        if !raw_index_by_oid.contains_key(commit.oid.as_str()) {
            let idx = unique_commits.len();
            raw_index_by_oid.insert(commit.oid.as_str(), idx);
            unique_commits.push(commit);
        }
    }

    let ordered_indices = normalize_topological_order(&unique_commits, &raw_index_by_oid, monitor)?;
    let n = ordered_indices.len();

    monitor.report(OperationStage::BuildingGraph, 0, Some(n), true);

    let mut row_by_oid: HashMap<&str, usize> = HashMap::with_capacity(n);
    for (row, &orig_idx) in ordered_indices.iter().enumerate() {
        row_by_oid.insert(unique_commits[orig_idx].oid.as_str(), row);
    }

    let mut active_lanes = ActiveLanes::new();
    let mut node_lanes: Vec<usize> = vec![0; n];
    let mut pending_edges: Vec<PendingEdge> = Vec::with_capacity(n.saturating_mul(2));
    let mut max_lane_used: usize = 0;

    for (row, &orig_idx) in ordered_indices.iter().enumerate() {
        monitor.check_cancelled()?;
        let commit = unique_commits[orig_idx];

        let commit_lane = if let Some(primary_lane) = active_lanes.clear_target_row(row) {
            primary_lane
        } else {
            let best_branch_slot = commit
                .parent_oids
                .first()
                .and_then(|parent_oid| row_by_oid.get(parent_oid.as_str()).copied())
                .and_then(|parent_row| active_lanes.pick_branch_lane_for_parent(parent_row));

            match best_branch_slot {
                Some(lane) => lane,
                None => active_lanes.first_free_lane(),
            }
        };

        active_lanes.ensure_lane_slot(commit_lane);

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

            let existing_lane = active_lanes.find_best_lane_for_target(parent_row, commit_lane);
            let route_lane = if parent_index == 0 {
                match existing_lane {
                    None => {
                        active_lanes.set_lane(commit_lane, parent_row);
                        commit_lane
                    }
                    Some(el) if commit_lane < el => {
                        // Keep mainline straight on the leftmost lane; leave `el` reserved until
                        // `parent_row` is reached so earlier branch edges on `el` do not collide.
                        active_lanes.set_lane(commit_lane, parent_row);
                        commit_lane
                    }
                    Some(el) => el,
                }
            } else {
                match existing_lane {
                    Some(el) => el,
                    None => {
                        let excluded = commit_lane_occupied_by_boundary.then_some(commit_lane);
                        let new_lane = active_lanes.pick_free_lane_near(commit_lane, excluded);
                        active_lanes.set_lane(new_lane, parent_row);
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

        active_lanes.trim_trailing_none();
        monitor.report(
            OperationStage::BuildingGraph,
            row + 1,
            Some(n),
            row + 1 == n,
        );
    }

    let mut nodes: Vec<GraphNode> = Vec::with_capacity(n);
    for (row, &orig_idx) in ordered_indices.iter().enumerate() {
        monitor.check_cancelled()?;
        let commit = unique_commits[orig_idx];
        let has_missing_parents = commit
            .parent_oids
            .iter()
            .any(|parent_oid| !row_by_oid.contains_key(parent_oid.as_str()));

        nodes.push(GraphNode {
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
        });
    }

    let mut edges: Vec<GraphEdge> = Vec::with_capacity(pending_edges.len());
    for edge in pending_edges {
        monitor.check_cancelled()?;
        edges.push(GraphEdge {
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
        });
    }

    let mut missing_parent_ids: Vec<String> = Vec::new();
    let mut missing_seen: HashSet<&str> = HashSet::new();
    for edge in &edges {
        if edge.is_boundary && missing_seen.insert(edge.to_oid.as_str()) {
            missing_parent_ids.push(edge.to_oid.clone());
        }
    }

    let visible_commit_count = nodes.len();
    let lane_count = max_lane_used + 1;

    Ok(CommitGraph {
        nodes,
        edges,
        references: history.references.clone(),
        visible_commit_count,
        history_truncated: history.history_truncated,
        history_limit: history.history_limit,
        missing_parent_ids,
        is_empty: false,
        lane_count,
        has_more: history.has_more,
        next_cursor: history.next_cursor.clone(),
        cursor_stale: history.cursor_stale,
        cache_hit: history.cache_hit,
    })
}

fn normalize_topological_order(
    commits: &[&CommitSummary],
    index_by_oid: &HashMap<&str, usize>,
    monitor: &OperationMonitor<'_>,
) -> Result<Vec<usize>, CoreError> {
    let n = commits.len();
    let mut already_topological = true;

    for (idx, commit) in commits.iter().enumerate() {
        monitor.check_cancelled()?;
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
        monitor.check_cancelled()?;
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
        monitor.check_cancelled()?;
        if count == 0 {
            ready.push(Reverse(idx));
        }
    }

    let mut ordered = Vec::with_capacity(n);
    while let Some(Reverse(idx)) = ready.pop() {
        monitor.check_cancelled()?;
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

#[derive(Debug)]
struct FenwickTree {
    cap: usize,
    tree: Vec<usize>,
}

impl FenwickTree {
    fn new() -> Self {
        Self {
            cap: 0,
            tree: Vec::new(),
        }
    }

    fn ensure_len(&mut self, required_len: usize, slots: &[Option<usize>]) {
        if required_len <= self.cap {
            return;
        }
        let min_cap = required_len.max(16);
        let new_cap = match min_cap.checked_next_power_of_two() {
            Some(pow2) => pow2,
            None => min_cap,
        };
        self.tree.clear();
        self.tree.resize(new_cap + 1, 0);
        self.cap = new_cap;

        for (idx, slot) in slots.iter().take(new_cap).enumerate() {
            if slot.is_some() {
                self.tree[idx + 1] = 1;
            }
        }

        for i in 1..=new_cap {
            let parent = i + i.isolate_lowest_one();
            if parent <= new_cap {
                self.tree[parent] += self.tree[i];
            }
        }
    }

    fn increment(&mut self, idx: usize) {
        let mut i = idx + 1;
        while i <= self.cap {
            self.tree[i] += 1;
            i += i.isolate_lowest_one();
        }
    }

    fn decrement(&mut self, idx: usize) {
        let mut i = idx + 1;
        while i <= self.cap {
            self.tree[i] = self.tree[i].saturating_sub(1);
            i += i.isolate_lowest_one();
        }
    }

    fn prefix_sum(&self, end_exclusive: usize) -> usize {
        let mut i = end_exclusive.min(self.cap);
        let mut sum = 0;
        while i > 0 {
            sum += self.tree[i];
            i -= i.isolate_lowest_one();
        }
        sum
    }
}

#[derive(Debug)]
struct ActiveLanes {
    slots: Vec<Option<usize>>,
    free_lanes: BTreeSet<usize>,
    lanes_by_target: HashMap<usize, BTreeSet<usize>>,
    occupied_bit: FenwickTree,
}

impl ActiveLanes {
    fn new() -> Self {
        Self {
            slots: Vec::new(),
            free_lanes: BTreeSet::new(),
            lanes_by_target: HashMap::new(),
            occupied_bit: FenwickTree::new(),
        }
    }

    fn clear_target_row(&mut self, row: usize) -> Option<usize> {
        let lanes = self.lanes_by_target.remove(&row)?;
        let primary_lane = lanes.first().copied()?;
        for lane in lanes {
            self.slots[lane] = None;
            self.free_lanes.insert(lane);
            self.occupied_bit.decrement(lane);
        }
        Some(primary_lane)
    }

    fn ensure_lane_slot(&mut self, lane: usize) {
        if lane < self.slots.len() {
            return;
        }
        let old_len = self.slots.len();
        let new_len = lane + 1;
        self.slots.resize(new_len, None);
        self.free_lanes.extend(old_len..new_len);
        self.occupied_bit.ensure_len(new_len, &self.slots);
    }

    fn set_lane(&mut self, lane: usize, target_row: usize) {
        self.ensure_lane_slot(lane);
        match self.slots[lane] {
            Some(old_target) if old_target == target_row => return,
            Some(old_target) => {
                if let Some(lanes) = self.lanes_by_target.get_mut(&old_target) {
                    lanes.remove(&lane);
                    if lanes.is_empty() {
                        self.lanes_by_target.remove(&old_target);
                    }
                }
            }
            None => {
                self.free_lanes.remove(&lane);
                self.occupied_bit.increment(lane);
            }
        }
        self.slots[lane] = Some(target_row);
        self.lanes_by_target
            .entry(target_row)
            .or_default()
            .insert(lane);
    }

    fn trim_trailing_none(&mut self) {
        while self.slots.last() == Some(&None) {
            self.slots.pop();
            self.free_lanes.remove(&self.slots.len());
        }
    }

    fn first_free_lane(&self) -> usize {
        match self.free_lanes.first() {
            Some(&lane) => lane,
            None => self.slots.len(),
        }
    }

    fn crossing_count(&self, from_lane: usize, to_lane: usize) -> usize {
        let lo = from_lane.min(to_lane);
        let hi = from_lane.max(to_lane);
        if hi.saturating_sub(lo) <= 1 {
            return 0;
        }
        let upper = self.occupied_bit.prefix_sum(hi);
        let lower = self.occupied_bit.prefix_sum(lo + 1);
        upper.saturating_sub(lower)
    }

    fn lane_score(&self, anchor_lane: usize, candidate: usize) -> (usize, usize, usize) {
        (
            self.crossing_count(anchor_lane, candidate),
            candidate.abs_diff(anchor_lane),
            candidate,
        )
    }

    fn update_best_score(
        &self,
        best: &mut Option<(usize, usize, usize)>,
        anchor_lane: usize,
        candidate: usize,
    ) {
        let score = self.lane_score(anchor_lane, candidate);
        if let Some(current) = *best {
            if score < current {
                *best = Some(score);
            }
        } else {
            *best = Some(score);
        }
    }

    fn find_best_lane_for_target(&self, target_row: usize, anchor_lane: usize) -> Option<usize> {
        let lanes = self.lanes_by_target.get(&target_row)?;
        let pred = lanes.range(..=anchor_lane).next_back().copied();
        let succ = lanes.range(anchor_lane..).next().copied();

        let mut best: Option<(usize, usize, usize)> = None;
        for lane in [pred, succ].into_iter().flatten() {
            self.update_best_score(&mut best, anchor_lane, lane);
        }

        best.map(|(_, _, lane)| lane)
    }

    fn pick_free_lane_near(&self, anchor_lane: usize, excluded_lane: Option<usize>) -> usize {
        let left = self
            .free_lanes
            .range(..=anchor_lane)
            .rev()
            .copied()
            .find(|&lane| excluded_lane != Some(lane));
        let right = self
            .free_lanes
            .range(anchor_lane..)
            .copied()
            .find(|&lane| excluded_lane != Some(lane));

        let fallback = self.slots.len();
        let mut best = Some(self.lane_score(anchor_lane, fallback));
        for lane in [left, right].into_iter().flatten() {
            self.update_best_score(&mut best, anchor_lane, lane);
        }

        match best {
            Some((_, _, lane)) => lane,
            None => fallback,
        }
    }

    fn pick_branch_lane_for_parent(&self, parent_row: usize) -> Option<usize> {
        let anchors = self.lanes_by_target.get(&parent_row)?;
        if anchors.is_empty() {
            return None;
        }

        let mut best: Option<(usize, usize, usize)> = None;
        if anchors.len() <= self.free_lanes.len() + 1 {
            for &anchor_lane in anchors {
                let candidate = self.pick_free_lane_near(anchor_lane, None);
                self.update_best_score(&mut best, anchor_lane, candidate);
            }
        } else {
            for &candidate in &self.free_lanes {
                if let Some(&left_anchor) = anchors.range(..candidate).next_back() {
                    self.update_best_score(&mut best, left_anchor, candidate);
                }
                if let Some(&right_anchor) = anchors.range(candidate..).next() {
                    self.update_best_score(&mut best, right_anchor, candidate);
                }
            }
            let end_candidate = self.slots.len();
            if let Some(&left_anchor) = anchors.range(..end_candidate).next_back() {
                self.update_best_score(&mut best, left_anchor, end_candidate);
            }
        }

        best.map(|(_, _, candidate)| candidate)
    }
}
