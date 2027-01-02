use std::collections::{HashMap, HashSet};
use std::process::Command;

use git2::{Oid, Repository, Signature, Time};
use repolens_core::{
    build_commit_graph, build_commit_graph_from_history, open_repository_at, CommitGraph,
    CommitHistory, CommitSummary, ErrorCode, HeadState, HistoryOptions, ReferenceKind,
    ReferencesSnapshot, DEFAULT_HISTORY_LIMIT,
};
use tempfile::TempDir;

fn make_sig(seconds: i64) -> Signature<'static> {
    Signature::new("Waiz", "waiz@example.com", &Time::new(seconds, 0)).expect("sig")
}

fn commit_step(
    repo: &Repository,
    file: &str,
    body: &str,
    msg: &str,
    parents: &[Oid],
    ts: i64,
) -> Oid {
    let blob = repo.blob(body.as_bytes()).expect("blob");
    let mut tb = repo.treebuilder(None).expect("tb");
    tb.insert(file, blob, 0o100644).expect("insert");
    let tree_oid = tb.write().expect("tree");
    let tree = repo.find_tree(tree_oid).expect("find tree");
    let parent_commits: Vec<_> = parents
        .iter()
        .map(|id| repo.find_commit(*id).expect("parent"))
        .collect();
    let parent_refs: Vec<_> = parent_commits.iter().collect();
    let sig = make_sig(ts);
    repo.commit(None, &sig, &sig, msg, &tree, &parent_refs)
        .expect("commit")
}

fn assert_graph_invariants(graph: &CommitGraph) {
    assert_eq!(graph.visible_commit_count, graph.nodes.len());

    if graph.nodes.is_empty() {
        assert_eq!(graph.lane_count, 0);
        assert!(graph.edges.is_empty());
        return;
    }

    assert!(graph.lane_count >= 1);

    let mut positions: HashSet<(usize, usize)> = HashSet::with_capacity(graph.nodes.len());
    let mut node_by_oid: HashMap<&str, (usize, usize)> = HashMap::with_capacity(graph.nodes.len());

    for (expected_row, node) in graph.nodes.iter().enumerate() {
        assert_eq!(node.row, expected_row, "row index must be sequential");
        assert!(
            node.lane < graph.lane_count,
            "node {} lane {} exceeds lane_count {}",
            node.short_oid,
            node.lane,
            graph.lane_count
        );
        assert!(
            positions.insert((node.row, node.lane)),
            "overlapping node position ({}, {})",
            node.row,
            node.lane
        );
        node_by_oid.insert(node.oid.as_str(), (node.row, node.lane));
    }

    // Track lane reservations by edges: no node may sit on an edge's vertical route_lane
    // strictly between from_row + 1 and to_row - 1.
    for edge in &graph.edges {
        let &(from_row, from_lane) = node_by_oid
            .get(edge.from_oid.as_str())
            .expect("edge from_oid exists in nodes");
        assert_eq!(edge.from_row, from_row);
        assert_eq!(edge.from_lane, from_lane);
        assert!(edge.route_lane < graph.lane_count);

        if edge.is_boundary {
            assert!(edge.to_row.is_none());
            assert!(edge.to_lane.is_none());
            assert!(!node_by_oid.contains_key(edge.to_oid.as_str()));
        } else {
            let to_row = edge.to_row.expect("internal edge has to_row");
            let to_lane = edge.to_lane.expect("internal edge has to_lane");
            let &(expected_to_row, expected_to_lane) = node_by_oid
                .get(edge.to_oid.as_str())
                .expect("internal edge target exists in nodes");
            assert_eq!(to_row, expected_to_row);
            assert_eq!(to_lane, expected_to_lane);
            assert!(
                from_row < to_row,
                "topological invariant violated: {} (row {}) -> {} (row {})",
                edge.from_oid,
                from_row,
                edge.to_oid,
                to_row
            );

            for intermediate_row in (from_row + 1)..to_row {
                assert!(
                    !positions.contains(&(intermediate_row, edge.route_lane)),
                    "edge {}->{} route_lane {} collides with node at row {}",
                    edge.from_oid,
                    edge.to_oid,
                    edge.route_lane,
                    intermediate_row
                );
            }
        }
    }
}

#[test]
fn graph_linear_history_places_all_commits_on_lane_zero() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    let c1 = commit_step(&repo, "a.txt", "1", "Root", &[], 1_700_000_001);
    let c2 = commit_step(&repo, "a.txt", "2", "Second", &[c1], 1_700_000_002);
    let c3 = commit_step(&repo, "a.txt", "3", "Third", &[c2], 1_700_000_003);
    repo.reference("refs/heads/main", c3, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let graph = build_commit_graph(&repo, &HistoryOptions::default()).expect("graph");
    assert_graph_invariants(&graph);
    assert_eq!(graph.visible_commit_count, 3);
    assert_eq!(graph.lane_count, 1);
    assert!(!graph.history_truncated);
    assert!(!graph.is_empty);

    for (idx, expected_oid) in [c3, c2, c1].iter().enumerate() {
        assert_eq!(graph.nodes[idx].oid, expected_oid.to_string());
        assert_eq!(graph.nodes[idx].lane, 0);
        assert_eq!(graph.nodes[idx].row, idx);
    }
    assert!(graph.nodes[2].is_root);
    assert_eq!(graph.edges.len(), 2);
    assert!(graph
        .edges
        .iter()
        .all(|e| !e.is_merge_edge && !e.is_boundary));
}

#[test]
fn graph_two_diverging_branches_assigns_distinct_lanes_and_converges_at_base() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    let base = commit_step(&repo, "a.txt", "base", "Base", &[], 1_700_000_001);
    let main_tip = commit_step(&repo, "m.txt", "m1", "Main work", &[base], 1_700_000_100);
    let feat_1 = commit_step(&repo, "f.txt", "f1", "Feat 1", &[base], 1_700_000_050);
    let feat_2 = commit_step(&repo, "f.txt", "f2", "Feat 2", &[feat_1], 1_700_000_080);

    repo.reference("refs/heads/main", main_tip, true, "main")
        .expect("main");
    repo.reference("refs/heads/feature", feat_2, true, "feat")
        .expect("feat");
    repo.set_head("refs/heads/main").expect("head");

    let graph = build_commit_graph(&repo, &HistoryOptions::default()).expect("graph");
    assert_graph_invariants(&graph);
    assert_eq!(graph.visible_commit_count, 4);
    assert_eq!(graph.lane_count, 2);

    let main_node = graph
        .nodes
        .iter()
        .find(|n| n.oid == main_tip.to_string())
        .expect("main node");
    let feat2_node = graph
        .nodes
        .iter()
        .find(|n| n.oid == feat_2.to_string())
        .expect("feat2 node");
    let feat1_node = graph
        .nodes
        .iter()
        .find(|n| n.oid == feat_1.to_string())
        .expect("feat1 node");
    let base_node = graph
        .nodes
        .iter()
        .find(|n| n.oid == base.to_string())
        .expect("base node");

    assert_ne!(main_node.lane, feat2_node.lane);
    assert_eq!(feat2_node.lane, feat1_node.lane);
    assert_eq!(base_node.lane, 0);
    assert!(base_node.is_root);
}

#[test]
fn graph_two_branches_merging_keeps_mainline_lane_even_with_newer_side_timestamp() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    let base = commit_step(&repo, "a.txt", "0", "Base", &[], 1_700_000_000);
    // Main commit has an older timestamp than side branch commit, testing topological vs date behavior.
    let main_1 = commit_step(&repo, "m.txt", "1", "Main 1", &[base], 1_700_000_010);
    let side_1 = commit_step(&repo, "s.txt", "1", "Side 1", &[base], 1_700_000_500);
    let merge = commit_step(
        &repo,
        "merged.txt",
        "m",
        "Merge side into main",
        &[main_1, side_1],
        1_700_001_000,
    );

    repo.reference("refs/heads/main", merge, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let graph = build_commit_graph(&repo, &HistoryOptions::default()).expect("graph");
    assert_graph_invariants(&graph);
    assert_eq!(graph.visible_commit_count, 4);
    assert_eq!(graph.lane_count, 2);

    let node = |oid: Oid| {
        graph
            .nodes
            .iter()
            .find(|n| n.oid == oid.to_string())
            .expect("node exists")
    };

    assert_eq!(node(merge).lane, 0);
    assert!(node(merge).is_merge);
    assert_eq!(node(main_1).lane, 0);
    assert_eq!(node(side_1).lane, 1);
    assert_eq!(node(base).lane, 0);

    let merge_edge = graph
        .edges
        .iter()
        .find(|e| e.from_oid == merge.to_string() && e.to_oid == side_1.to_string())
        .expect("merge edge");
    assert!(merge_edge.is_merge_edge);
    assert_eq!(merge_edge.parent_index, 1);
}

#[test]
fn graph_multiple_merge_parents_octopus_merges_assign_non_overlapping_lanes() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    let root = commit_step(&repo, "r.txt", "0", "Root", &[], 1_700_000_000);
    let p1 = commit_step(&repo, "1.txt", "1", "P1", &[root], 1_700_000_010);
    let p2 = commit_step(&repo, "2.txt", "2", "P2", &[root], 1_700_000_020);
    let p3 = commit_step(&repo, "3.txt", "3", "P3", &[root], 1_700_000_030);
    let p4 = commit_step(&repo, "4.txt", "4", "P4", &[root], 1_700_000_040);
    let octopus = commit_step(
        &repo,
        "oct.txt",
        "oct",
        "Octopus merge",
        &[p1, p2, p3, p4],
        1_700_000_050,
    );

    repo.reference("refs/heads/main", octopus, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let graph = build_commit_graph(&repo, &HistoryOptions::default()).expect("graph");
    assert_graph_invariants(&graph);
    assert_eq!(graph.visible_commit_count, 6);
    assert_eq!(graph.lane_count, 4);

    let oct_node = &graph.nodes[0];
    assert_eq!(oct_node.oid, octopus.to_string());
    assert!(oct_node.is_merge);
    assert_eq!(oct_node.parent_oids.len(), 4);

    let parent_lanes: HashSet<usize> = [p1, p2, p3, p4]
        .iter()
        .map(|oid| {
            graph
                .nodes
                .iter()
                .find(|n| n.oid == oid.to_string())
                .expect("parent node")
                .lane
        })
        .collect();
    assert_eq!(parent_lanes.len(), 4);

    let root_node = graph.nodes.last().expect("root node");
    assert_eq!(root_node.oid, root.to_string());
    assert_eq!(root_node.lane, 0);
}

#[test]
fn graph_nested_and_criss_cross_merges_preserve_topology_without_collisions() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    let root = commit_step(&repo, "r.txt", "0", "Root", &[], 1_700_000_000);
    let integ_base = commit_step(
        &repo,
        "i.txt",
        "1",
        "Integration base",
        &[root],
        1_700_000_010,
    );
    let feat_1 = commit_step(
        &repo,
        "f.txt",
        "1",
        "Feature 1",
        &[integ_base],
        1_700_000_020,
    );
    let feat_2 = commit_step(&repo, "f.txt", "2", "Feature 2", &[feat_1], 1_700_000_030);
    let merge_integ = commit_step(
        &repo,
        "i.txt",
        "2",
        "Merge feat into integration",
        &[integ_base, feat_2],
        1_700_000_040,
    );

    let main_1 = commit_step(&repo, "m.txt", "1", "Main 1", &[root], 1_700_000_015);
    let merge_main = commit_step(
        &repo,
        "m.txt",
        "2",
        "Merge integration into main",
        &[main_1, merge_integ],
        1_700_000_050,
    );

    // Criss-cross follow-up on top
    let branch_a = commit_step(
        &repo,
        "a.txt",
        "a",
        "Branch A",
        &[merge_main],
        1_700_000_060,
    );
    let branch_b = commit_step(
        &repo,
        "b.txt",
        "b",
        "Branch B",
        &[merge_main],
        1_700_000_070,
    );
    let cross_a = commit_step(
        &repo,
        "ca.txt",
        "ca",
        "Cross merge A",
        &[branch_a, branch_b],
        1_700_000_080,
    );
    let cross_b = commit_step(
        &repo,
        "cb.txt",
        "cb",
        "Cross merge B",
        &[branch_b, branch_a],
        1_700_000_090,
    );
    let top = commit_step(
        &repo,
        "top.txt",
        "top",
        "Top merge",
        &[cross_a, cross_b],
        1_700_000_100,
    );

    repo.reference("refs/heads/main", top, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let graph = build_commit_graph(&repo, &HistoryOptions::default()).expect("graph");
    assert_graph_invariants(&graph);
    assert_eq!(graph.visible_commit_count, 12);

    // Verify nested branch merge edges are all preserved accurately
    let merge_main_node = graph
        .nodes
        .iter()
        .find(|n| n.oid == merge_main.to_string())
        .expect("merge_main");
    assert_eq!(
        merge_main_node.parent_oids,
        vec![main_1.to_string(), merge_integ.to_string()]
    );
}

#[test]
fn graph_multiple_branch_references_and_duplicate_references_on_same_commit() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    let c1 = commit_step(&repo, "a.txt", "1", "Root", &[], 1_700_000_001);
    let c2 = commit_step(&repo, "a.txt", "2", "Shared release", &[c1], 1_700_000_010);
    let c3 = commit_step(&repo, "b.txt", "3", "Hotfix tip", &[c2], 1_700_000_020);

    // Multiple references (2 local branches, 1 remote branch, lightweight + annotated tag) all on c2
    repo.reference("refs/heads/main", c2, true, "main")
        .expect("main");
    repo.reference("refs/heads/release/1.0", c2, true, "release")
        .expect("release");
    repo.reference("refs/remotes/origin/main", c2, true, "origin/main")
        .expect("remote");
    let c2_obj = repo.find_commit(c2).expect("c2");
    repo.tag_lightweight("v1.0.0-rc1", c2_obj.as_object(), false)
        .expect("rc tag");
    repo.tag(
        "v1.0.0",
        c2_obj.as_object(),
        &make_sig(1_700_000_015),
        "Release 1.0.0",
        false,
    )
    .expect("annotated tag");

    // Another branch pointing to c3
    repo.reference("refs/heads/hotfix", c3, true, "hotfix")
        .expect("hotfix");
    repo.set_head("refs/heads/main").expect("head");

    let graph = build_commit_graph(&repo, &HistoryOptions::default()).expect("graph");
    assert_graph_invariants(&graph);
    assert_eq!(graph.visible_commit_count, 3);
    assert_eq!(graph.references.local_branches.len(), 3);
    assert_eq!(graph.references.remote_branches.len(), 1);
    assert_eq!(graph.references.tags.len(), 2);

    let c2_node = graph
        .nodes
        .iter()
        .find(|n| n.oid == c2.to_string())
        .expect("c2 node");
    assert_eq!(c2_node.decorations.len(), 5);
    assert_eq!(c2_node.decorations[0].name, "main");
    assert!(c2_node.decorations[0].is_head);
    assert!(c2_node
        .decorations
        .iter()
        .any(|d| d.name == "release/1.0" && d.kind == ReferenceKind::LocalBranch));
    assert!(c2_node
        .decorations
        .iter()
        .any(|d| d.name == "origin/main" && d.kind == ReferenceKind::RemoteBranch));
    assert!(c2_node
        .decorations
        .iter()
        .any(|d| d.name == "v1.0.0" && d.kind == ReferenceKind::Tag));

    let c3_node = graph
        .nodes
        .iter()
        .find(|n| n.oid == c3.to_string())
        .expect("c3 node");
    assert_eq!(c3_node.decorations.len(), 1);
    assert_eq!(c3_node.decorations[0].name, "hotfix");
}

#[test]
fn graph_handles_multiple_disjoint_root_commits() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    let root_main = commit_step(&repo, "main.txt", "1", "Main root", &[], 1_700_000_001);
    let main_2 = commit_step(
        &repo,
        "main.txt",
        "2",
        "Main 2",
        &[root_main],
        1_700_000_020,
    );
    let root_orphan = commit_step(&repo, "docs.txt", "1", "Docs root", &[], 1_700_000_010);
    let orphan_2 = commit_step(
        &repo,
        "docs.txt",
        "2",
        "Docs 2",
        &[root_orphan],
        1_700_000_030,
    );

    repo.reference("refs/heads/main", main_2, true, "main")
        .expect("main");
    repo.reference("refs/heads/gh-pages", orphan_2, true, "gh-pages")
        .expect("gh-pages");
    repo.set_head("refs/heads/main").expect("head");

    let graph = build_commit_graph(&repo, &HistoryOptions::default()).expect("graph");
    assert_graph_invariants(&graph);
    assert_eq!(graph.visible_commit_count, 4);

    let roots: Vec<_> = graph.nodes.iter().filter(|n| n.is_root).collect();
    assert_eq!(roots.len(), 2);
    assert!(roots.iter().any(|n| n.oid == root_main.to_string()));
    assert!(roots.iter().any(|n| n.oid == root_orphan.to_string()));
    assert_eq!(graph.edges.len(), 2);
}

#[test]
fn graph_handles_truncated_histories_and_boundary_parent_edges_cleanly() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    let c1 = commit_step(&repo, "a.txt", "1", "c1", &[], 1_700_000_001);
    let c2 = commit_step(&repo, "a.txt", "2", "c2", &[c1], 1_700_000_002);
    let side = commit_step(&repo, "s.txt", "s", "side", &[c1], 1_700_000_003);
    let c3 = commit_step(&repo, "a.txt", "3", "c3 merge", &[c2, side], 1_700_000_004);
    let c4 = commit_step(&repo, "a.txt", "4", "c4", &[c3], 1_700_000_005);

    repo.reference("refs/heads/main", c4, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let truncated = build_commit_graph(
        &repo,
        &HistoryOptions {
            limit: Some(2),
            ..HistoryOptions::default()
        },
    )
    .expect("truncated graph");

    assert_graph_invariants(&truncated);
    assert!(truncated.history_truncated);
    assert_eq!(truncated.visible_commit_count, 2);
    assert_eq!(truncated.history_limit, 2);

    // c3 (at row 1) has missing parents c2 and side -> boundary edges must exist and not leak lanes
    let boundary_node = &truncated.nodes[1];
    assert_eq!(boundary_node.oid, c3.to_string());
    assert!(boundary_node.has_missing_parents);

    let boundary_edges: Vec<_> = truncated.edges.iter().filter(|e| e.is_boundary).collect();
    assert_eq!(boundary_edges.len(), 2);
    assert!(boundary_edges.iter().all(|e| e.from_oid == c3.to_string()));
    assert_eq!(truncated.missing_parent_ids.len(), 2);

    // Shallow clone also marks boundary parents properly
    let clone_parent = TempDir::new().expect("clone parent");
    let origin_url = format!(
        "file:///{}",
        dir.path().to_string_lossy().replace('\\', "/")
    );
    let status = Command::new("git")
        .current_dir(clone_parent.path())
        .args(["clone", "--depth", "1", &origin_url, "shallow"])
        .status()
        .expect("git clone");
    assert!(status.success());

    let opened = open_repository_at(&clone_parent.path().join("shallow")).expect("open shallow");
    assert!(opened.is_shallow);
    let shallow_graph =
        build_commit_graph(&opened.repo, &HistoryOptions::default()).expect("shallow graph");
    assert_graph_invariants(&shallow_graph);
    assert_eq!(shallow_graph.visible_commit_count, 1);
    assert!(!shallow_graph.history_truncated);
    assert_eq!(shallow_graph.nodes[0].oid, c4.to_string());
}

#[test]
fn graph_handles_empty_repository_non_topological_input_and_cycles_safely() {
    // 1. Empty repository
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    repo.set_head("refs/heads/main").expect("unborn");

    let empty_graph = build_commit_graph(&repo, &HistoryOptions::default()).expect("empty graph");
    assert_graph_invariants(&empty_graph);
    assert!(empty_graph.is_empty);
    assert!(empty_graph.nodes.is_empty());
    assert!(empty_graph.edges.is_empty());
    assert_eq!(empty_graph.lane_count, 0);

    // 2. Non-topological synthetic CommitHistory gets normalized cleanly
    let make_summary = |oid: &str, parents: Vec<&str>| CommitSummary {
        oid: oid.to_string(),
        short_oid: oid[..7].to_string(),
        summary: format!("Commit {oid}"),
        message: format!("Commit {oid}"),
        author_name: "Waiz".to_string(),
        author_email: "waiz@example.com".to_string(),
        author_timestamp: 1_700_000_000,
        author_offset_minutes: 0,
        committer_name: "Waiz".to_string(),
        committer_email: "waiz@example.com".to_string(),
        committer_timestamp: 1_700_000_000,
        committer_offset_minutes: 0,
        parent_oids: parents.into_iter().map(str::to_string).collect(),
        is_root: false,
        is_merge: false,
        decorations: Vec::new(),
    };

    let mut root_summary = make_summary("1111111111111111111111111111111111111111", vec![]);
    root_summary.is_root = true;
    let child_summary = make_summary(
        "2222222222222222222222222222222222222222",
        vec!["1111111111111111111111111111111111111111"],
    );

    let out_of_order = CommitHistory {
        commits: vec![root_summary, child_summary],
        visible_commit_count: 2,
        history_truncated: false,
        history_limit: DEFAULT_HISTORY_LIMIT,
        missing_parent_ids: Vec::new(),
        is_empty: false,
        references: ReferencesSnapshot {
            head: HeadState::Unborn { branch_name: None },
            local_branches: Vec::new(),
            remote_branches: Vec::new(),
            tags: Vec::new(),
        },
        offset: 0,
        has_more: false,
        next_offset: None,
        next_cursor: None,
        cursor_stale: false,
        cache_hit: None,
    };

    let normalized = build_commit_graph_from_history(&out_of_order).expect("normalized");
    assert_graph_invariants(&normalized);
    assert_eq!(
        normalized.nodes[0].oid,
        "2222222222222222222222222222222222222222"
    );
    assert_eq!(
        normalized.nodes[1].oid,
        "1111111111111111111111111111111111111111"
    );

    // 3. Cycle detection returns structured error instead of infinite loop
    let cyclic = CommitHistory {
        commits: vec![
            make_summary(
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                vec!["bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"],
            ),
            make_summary(
                "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                vec!["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"],
            ),
        ],
        ..out_of_order
    };
    let err = build_commit_graph_from_history(&cyclic).expect_err("cycle errors");
    assert_eq!(err.code(), ErrorCode::UnsupportedRepositoryState);
}

#[test]
fn graph_is_deterministic_and_handles_large_branching_history() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    let root = commit_step(&repo, "f.txt", "0", "root", &[], 1_700_000_000);
    let mut main_head = root;

    for i in 1..=400 {
        let side = commit_step(
            &repo,
            "side.txt",
            &format!("s{i}"),
            &format!("side {i}"),
            &[main_head],
            1_700_000_000 + i * 10,
        );
        let main_step = commit_step(
            &repo,
            "main.txt",
            &format!("m{i}"),
            &format!("main {i}"),
            &[main_head],
            1_700_000_000 + i * 10 + 3,
        );
        main_head = commit_step(
            &repo,
            "merge.txt",
            &format!("mg{i}"),
            &format!("merge {i}"),
            &[main_step, side],
            1_700_000_000 + i * 10 + 6,
        );
    }

    // Add an extra 850 linear commits so total > 2,000 (2,051 commits)
    for i in 401..=1250 {
        main_head = commit_step(
            &repo,
            "main.txt",
            &format!("lin{i}"),
            &format!("linear {i}"),
            &[main_head],
            1_700_010_000 + i,
        );
    }

    repo.reference("refs/heads/main", main_head, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let g1 = build_commit_graph(&repo, &HistoryOptions::default()).expect("graph 1");
    let g2 = build_commit_graph(&repo, &HistoryOptions::default()).expect("graph 2");
    assert_eq!(g1, g2, "graph output must be completely deterministic");
    assert_eq!(g1.visible_commit_count, DEFAULT_HISTORY_LIMIT);
    assert!(g1.history_truncated);
    assert_graph_invariants(&g1);
    assert!(g1.lane_count <= 4, "reclaimed lanes stay compact");
}

#[test]
fn graph_separates_visible_merge_parent_from_boundary_mainline_and_minimizes_crossings() {
    let make_summary = |oid: &str, parents: Vec<&str>| CommitSummary {
        oid: oid.to_string(),
        short_oid: oid[..7].to_string(),
        summary: format!("Commit {oid}"),
        message: format!("Commit {oid}"),
        author_name: "Waiz".to_string(),
        author_email: "waiz@example.com".to_string(),
        author_timestamp: 1_700_000_000,
        author_offset_minutes: 0,
        committer_name: "Waiz".to_string(),
        committer_email: "waiz@example.com".to_string(),
        committer_timestamp: 1_700_000_000,
        committer_offset_minutes: 0,
        parent_oids: parents.into_iter().map(str::to_string).collect(),
        is_root: false,
        is_merge: false,
        decorations: Vec::new(),
    };

    // 1. Merge with missing first parent and visible second parent does not stack both on lane 0
    let mut visible_side = make_summary("2222222222222222222222222222222222222222", vec![]);
    visible_side.is_root = true;
    let mut merge_boundary = make_summary(
        "1111111111111111111111111111111111111111",
        vec![
            "9999999999999999999999999999999999999999",
            "2222222222222222222222222222222222222222",
        ],
    );
    merge_boundary.is_merge = true;

    let boundary_history = CommitHistory {
        commits: vec![merge_boundary, visible_side],
        visible_commit_count: 2,
        history_truncated: true,
        history_limit: 2,
        missing_parent_ids: vec!["9999999999999999999999999999999999999999".to_string()],
        is_empty: false,
        references: ReferencesSnapshot {
            head: HeadState::Unborn { branch_name: None },
            local_branches: Vec::new(),
            remote_branches: Vec::new(),
            tags: Vec::new(),
        },
        offset: 0,
        has_more: false,
        next_offset: None,
        next_cursor: None,
        cursor_stale: false,
        cache_hit: None,
    };

    let boundary_graph =
        build_commit_graph_from_history(&boundary_history).expect("boundary graph");
    assert_graph_invariants(&boundary_graph);
    assert_eq!(boundary_graph.nodes[0].lane, 0);
    assert_eq!(boundary_graph.nodes[1].lane, 1);

    // 2. When two active lanes (e.g., lane 0 and lane 2) already target the same parent while
    // lane 1 is occupied by an unrelated branch, a new branch off that parent picks lane 3 and
    // connects to lane 2 (0 crossings) instead of crossing lane 1 to reach lane 0.
    let shared_parent = make_summary("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", vec![]);
    let middle_root = make_summary("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", vec![]);
    let c_main_top = make_summary(
        "cccccccccccccccccccccccccccccccccccccccc",
        vec!["dddddddddddddddddddddddddddddddddddddddd"],
    );
    let c_middle_top = make_summary(
        "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
        vec!["bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"],
    );
    let c_side_a = make_summary(
        "ffffffffffffffffffffffffffffffffffffffff",
        vec!["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"],
    );
    let c_main_mid = make_summary(
        "dddddddddddddddddddddddddddddddddddddddd",
        vec!["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"],
    );
    let c_new_branch = make_summary(
        "1212121212121212121212121212121212121212",
        vec!["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"],
    );

    let crossing_history = CommitHistory {
        commits: vec![
            c_main_top,
            c_middle_top,
            c_side_a,
            c_main_mid,
            c_new_branch,
            shared_parent,
            middle_root,
        ],
        visible_commit_count: 7,
        history_truncated: false,
        history_limit: DEFAULT_HISTORY_LIMIT,
        missing_parent_ids: Vec::new(),
        is_empty: false,
        references: ReferencesSnapshot {
            head: HeadState::Unborn { branch_name: None },
            local_branches: Vec::new(),
            remote_branches: Vec::new(),
            tags: Vec::new(),
        },
        offset: 0,
        has_more: false,
        next_offset: None,
        next_cursor: None,
        cursor_stale: false,
        cache_hit: None,
    };

    let crossing_graph =
        build_commit_graph_from_history(&crossing_history).expect("crossing graph");
    assert_graph_invariants(&crossing_graph);

    let new_branch_edge = crossing_graph
        .edges
        .iter()
        .find(|e| e.from_oid == "1212121212121212121212121212121212121212")
        .expect("new branch edge");
    assert_eq!(new_branch_edge.from_lane, 3);
    assert_eq!(new_branch_edge.route_lane, 2);
}

fn make_synthetic_oid(id: usize) -> String {
    format!("{id:07x}{:033x}", 0usize)
}

fn make_synthetic_commit(
    oid: String,
    parent_oids: Vec<String>,
    is_root: bool,
    is_merge: bool,
) -> CommitSummary {
    let short_oid = oid[..7].to_string();
    CommitSummary {
        oid,
        short_oid: short_oid.clone(),
        summary: format!("Commit {short_oid}"),
        message: format!("Commit {short_oid}"),
        author_name: "Waiz".to_string(),
        author_email: "waiz@example.com".to_string(),
        author_timestamp: 1_700_000_000,
        author_offset_minutes: 0,
        committer_name: "Waiz".to_string(),
        committer_email: "waiz@example.com".to_string(),
        committer_timestamp: 1_700_000_000,
        committer_offset_minutes: 0,
        parent_oids,
        is_root,
        is_merge,
        decorations: Vec::new(),
    }
}

#[test]
fn graph_handles_2000_parallel_branches_sharing_one_root_commit() {
    const BRANCH_COUNT: usize = 2_000;
    let root_oid = make_synthetic_oid(1);

    let mut commits = Vec::with_capacity(BRANCH_COUNT + 1);
    for i in 0..BRANCH_COUNT {
        let branch_oid = make_synthetic_oid(i + 2);
        let commit = make_synthetic_commit(branch_oid, vec![root_oid.clone()], false, false);
        commits.push(commit);
    }
    let root_commit = make_synthetic_commit(root_oid.clone(), Vec::new(), true, false);
    commits.push(root_commit);

    let history = CommitHistory {
        visible_commit_count: commits.len(),
        commits,
        history_truncated: false,
        history_limit: DEFAULT_HISTORY_LIMIT,
        missing_parent_ids: Vec::new(),
        is_empty: false,
        references: ReferencesSnapshot {
            head: HeadState::Unborn { branch_name: None },
            local_branches: Vec::new(),
            remote_branches: Vec::new(),
            tags: Vec::new(),
        },
        offset: 0,
        has_more: false,
        next_offset: None,
        next_cursor: None,
        cursor_stale: false,
        cache_hit: None,
    };

    let graph = build_commit_graph_from_history(&history).expect("2000-branch graph");
    assert_graph_invariants(&graph);
    assert_eq!(graph.visible_commit_count, BRANCH_COUNT + 1);
    assert_eq!(graph.nodes.len(), BRANCH_COUNT + 1);
    assert_eq!(graph.edges.len(), BRANCH_COUNT);
    assert!(graph.lane_count >= 1);

    let root_node = graph.nodes.last().expect("root node");
    assert_eq!(root_node.oid, root_oid);
    assert!(root_node.is_root);
    assert_eq!(root_node.row, BRANCH_COUNT);

    for (row, node) in graph.nodes[..BRANCH_COUNT].iter().enumerate() {
        assert_eq!(node.row, row);
        assert!(!node.is_root);
        assert!(node.lane < graph.lane_count);
    }

    for edge in &graph.edges {
        assert_eq!(edge.to_oid, root_oid);
        assert_eq!(edge.to_row, Some(BRANCH_COUNT));
        assert!(!edge.is_boundary);
        assert!(!edge.is_merge_edge);
        assert!(edge.route_lane < graph.lane_count);
    }
}

#[test]
fn graph_handles_2000_concurrent_parallel_lanes_with_shared_ancestors() {
    const BRANCH_COUNT: usize = 2_000;
    const EXTRA_TIPS: usize = 100;
    let root_oid = make_synthetic_oid(1);
    let octopus_oid = make_synthetic_oid(2);
    let sub_root_oid = make_synthetic_oid(3);
    let branch_oids: Vec<String> = (0..BRANCH_COUNT)
        .map(|i| make_synthetic_oid(100 + i))
        .collect();

    let mut commits = Vec::with_capacity(BRANCH_COUNT + EXTRA_TIPS + 3);
    let octopus = make_synthetic_commit(octopus_oid.clone(), branch_oids.clone(), false, true);
    commits.push(octopus);

    // Descending convergence onto `root` occupies 500 upper lanes simultaneously.
    for oid in branch_oids[1_500..2_000].iter().rev() {
        let commit = make_synthetic_commit(oid.clone(), vec![root_oid.clone()], false, false);
        commits.push(commit);
    }

    // Converge a middle band onto `sub_root` to create free interior lanes alongside 500+ anchors.
    for oid in branch_oids[1_450..1_500].iter().rev() {
        let commit = make_synthetic_commit(oid.clone(), vec![sub_root_oid.clone()], false, false);
        commits.push(commit);
    }
    let sub_root = make_synthetic_commit(sub_root_oid, vec![root_oid.clone()], false, false);
    commits.push(sub_root);

    // New parallel tips branching off `root` while 500+ anchors and 49 interior free lanes coexist.
    for i in 0..EXTRA_TIPS {
        let tip_oid = make_synthetic_oid(3_000 + i);
        let commit = make_synthetic_commit(tip_oid, vec![root_oid.clone()], false, false);
        commits.push(commit);
    }

    for oid in branch_oids[..1_450].iter().rev() {
        let commit = make_synthetic_commit(oid.clone(), vec![root_oid.clone()], false, false);
        commits.push(commit);
    }

    let root_commit = make_synthetic_commit(root_oid.clone(), Vec::new(), true, false);
    commits.push(root_commit);

    let expected_nodes = commits.len();
    let history = CommitHistory {
        visible_commit_count: expected_nodes,
        commits,
        history_truncated: false,
        history_limit: DEFAULT_HISTORY_LIMIT,
        missing_parent_ids: Vec::new(),
        is_empty: false,
        references: ReferencesSnapshot {
            head: HeadState::Unborn { branch_name: None },
            local_branches: Vec::new(),
            remote_branches: Vec::new(),
            tags: Vec::new(),
        },
        offset: 0,
        has_more: false,
        next_offset: None,
        next_cursor: None,
        cursor_stale: false,
        cache_hit: None,
    };

    let graph = build_commit_graph_from_history(&history).expect("2000-lane graph");
    assert_graph_invariants(&graph);
    assert_eq!(graph.visible_commit_count, expected_nodes);
    assert_eq!(graph.nodes.len(), expected_nodes);
    assert_eq!(graph.lane_count, BRANCH_COUNT);

    let root_node = graph.nodes.last().expect("root node");
    assert_eq!(root_node.oid, root_oid);
    assert!(root_node.is_root);

    let octopus_node = &graph.nodes[0];
    assert_eq!(octopus_node.oid, octopus_oid);
    assert!(octopus_node.is_merge);
    assert_eq!(octopus_node.parent_oids.len(), BRANCH_COUNT);
}
