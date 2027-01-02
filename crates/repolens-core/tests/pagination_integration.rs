use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::process::{Command, Stdio};

use git2::{Oid, Repository, Signature, Time};
use repolens_core::{
    build_commit_graph, build_commit_graph_from_history, open_repository_at, read_commit_history,
    summarize_repository, CommitGraph, CommitHistory, CommitSummary, ErrorCode, HistoryOptions,
    DEFAULT_HISTORY_LIMIT, MAX_HISTORY_LIMIT,
};
use tempfile::TempDir;

fn make_sig(seconds: i64) -> Signature<'static> {
    Signature::new("Waiz", "waiz@example.com", &Time::new(seconds, 0)).expect("valid signature")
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
    let mut tb = repo.treebuilder(None).expect("treebuilder");
    tb.insert(file, blob, 0o100644).expect("insert");
    let tree_oid = tb.write().expect("write tree");
    let tree = repo.find_tree(tree_oid).expect("find tree");
    let parent_commits: Vec<_> = parents
        .iter()
        .map(|id| repo.find_commit(*id).expect("find parent"))
        .collect();
    let parent_refs: Vec<_> = parent_commits.iter().collect();
    let sig = make_sig(ts);
    repo.commit(None, &sig, &sig, msg, &tree, &parent_refs)
        .expect("commit")
}

fn create_multi_branch_25_commit_repo() -> (TempDir, Repository) {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init repo");

    // 1..3: initial main chain
    let c01 = commit_step(&repo, "main.txt", "1", "c01 root", &[], 1_700_000_001);
    let c02 = commit_step(&repo, "main.txt", "2", "c02 main", &[c01], 1_700_000_010);
    let c03 = commit_step(&repo, "main.txt", "3", "c03 main", &[c02], 1_700_000_020);

    // 4..6: feature/alpha branch off c02
    let c04 = commit_step(
        &repo,
        "alpha.txt",
        "a1",
        "c04 alpha 1",
        &[c02],
        1_700_000_025,
    );
    let c05 = commit_step(
        &repo,
        "alpha.txt",
        "a2",
        "c05 alpha 2",
        &[c04],
        1_700_000_030,
    );
    let c06 = commit_step(
        &repo,
        "alpha.txt",
        "a3",
        "c06 alpha 3",
        &[c05],
        1_700_000_035,
    );

    // 7: merge feature/alpha into main
    let c07 = commit_step(
        &repo,
        "main.txt",
        "7",
        "c07 merge alpha",
        &[c03, c06],
        1_700_000_040,
    );

    // 8..11: feature/beta branch off c07 (interleaved timestamps with main c12..c13)
    let c08 = commit_step(&repo, "beta.txt", "b1", "c08 beta 1", &[c07], 1_700_000_050);
    let c09 = commit_step(&repo, "beta.txt", "b2", "c09 beta 2", &[c08], 1_700_000_060);
    let c10 = commit_step(&repo, "beta.txt", "b3", "c10 beta 3", &[c09], 1_700_000_070);
    let c11 = commit_step(&repo, "beta.txt", "b4", "c11 beta 4", &[c10], 1_700_000_080);

    // 12..13: main continues while feature/beta progresses
    let c12 = commit_step(&repo, "main.txt", "12", "c12 main", &[c07], 1_700_000_055);
    let c13 = commit_step(&repo, "main.txt", "13", "c13 main", &[c12], 1_700_000_075);

    // 14: merge feature/beta into main
    let c14 = commit_step(
        &repo,
        "main.txt",
        "14",
        "c14 merge beta",
        &[c13, c11],
        1_700_000_090,
    );

    // 15..17: unmerged topic/wip branch off c14
    let c15 = commit_step(&repo, "wip.txt", "w1", "c15 wip 1", &[c14], 1_700_000_100);
    let c16 = commit_step(&repo, "wip.txt", "w2", "c16 wip 2", &[c15], 1_700_000_110);
    let c17 = commit_step(&repo, "wip.txt", "w3", "c17 wip 3", &[c16], 1_700_000_120);

    // 18..20: main commits off c14
    let c18 = commit_step(&repo, "main.txt", "18", "c18 main", &[c14], 1_700_000_105);
    let c19 = commit_step(&repo, "main.txt", "19", "c19 main", &[c18], 1_700_000_115);
    let c20 = commit_step(&repo, "main.txt", "20", "c20 main", &[c19], 1_700_000_125);

    // 21..22: feature/gamma branch off c18
    let c21 = commit_step(
        &repo,
        "gamma.txt",
        "g1",
        "c21 gamma 1",
        &[c18],
        1_700_000_130,
    );
    let c22 = commit_step(
        &repo,
        "gamma.txt",
        "g2",
        "c22 gamma 2",
        &[c21],
        1_700_000_140,
    );

    // 23: merge feature/gamma into main
    let c23 = commit_step(
        &repo,
        "main.txt",
        "23",
        "c23 merge gamma",
        &[c20, c22],
        1_700_000_150,
    );

    // 24: main tip
    let c24 = commit_step(&repo, "main.txt", "24", "c24 main", &[c23], 1_700_000_160);

    // 25: remote-only release branch off c23
    let c25 = commit_step(
        &repo,
        "release.txt",
        "r1",
        "c25 release",
        &[c23],
        1_700_000_170,
    );

    repo.reference("refs/heads/main", c24, true, "main")
        .expect("main ref");
    repo.reference("refs/heads/topic/wip", c17, true, "topic wip")
        .expect("wip ref");
    repo.reference("refs/remotes/origin/release", c25, true, "origin release")
        .expect("remote ref");
    {
        let c23_obj = repo.find_object(c23, None).expect("c23 obj");
        repo.tag_lightweight("v0.2.0-rc1", &c23_obj, false)
            .expect("tag");
    }
    repo.set_head("refs/heads/main").expect("set head");

    (dir, repo)
}

fn expected_missing_parents(commits: &[CommitSummary]) -> Vec<String> {
    let visible: HashSet<&str> = commits.iter().map(|c| c.oid.as_str()).collect();
    let mut missing = Vec::new();
    let mut seen = HashSet::new();
    for commit in commits {
        for parent_oid in &commit.parent_oids {
            if !visible.contains(parent_oid.as_str()) && seen.insert(parent_oid.as_str()) {
                missing.push(parent_oid.clone());
            }
        }
    }
    missing
}

fn assert_graph_invariants(graph: &CommitGraph) {
    assert_eq!(graph.visible_commit_count, graph.nodes.len());

    if graph.nodes.is_empty() {
        assert_eq!(graph.lane_count, 0);
        assert!(graph.edges.is_empty());
        assert!(graph.missing_parent_ids.is_empty());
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

    let mut expected_missing = Vec::new();
    let mut missing_seen = HashSet::new();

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
            if missing_seen.insert(edge.to_oid.as_str()) {
                expected_missing.push(edge.to_oid.clone());
            }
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

    assert_eq!(graph.missing_parent_ids, expected_missing);
}

#[test]
fn paginates_multi_branch_merge_history_without_duplicates_and_tracks_boundaries() {
    let (dir, repo) = create_multi_branch_25_commit_repo();

    let full = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(100),
            ..HistoryOptions::default()
        },
    )
    .expect("full single-pass history");

    assert_eq!(full.visible_commit_count, 25);
    assert_eq!(full.commits.len(), 25);
    assert_eq!(full.offset, 0);
    assert!(!full.history_truncated);
    assert!(!full.has_more);
    assert!(full.next_offset.is_none());
    assert!(!full.is_empty);
    assert!(full.missing_parent_ids.is_empty());

    let mut pages = Vec::new();
    let mut current_offset: Option<usize> = None;

    loop {
        let page = read_commit_history(
            &repo,
            &HistoryOptions {
                limit: Some(7),
                offset: current_offset,
                ..HistoryOptions::default()
            },
        )
        .expect("read page");

        assert_eq!(page.offset, current_offset.unwrap_or(0));
        assert_eq!(page.visible_commit_count, page.commits.len());
        assert_eq!(page.history_limit, 7);
        assert!(!page.is_empty);
        assert_eq!(
            page.missing_parent_ids,
            expected_missing_parents(&page.commits)
        );

        let next = page.next_offset;
        let has_more = page.has_more;
        pages.push(page);

        if has_more {
            assert!(next.is_some());
            current_offset = next;
        } else {
            assert!(next.is_none());
            break;
        }
    }

    assert_eq!(pages.len(), 4);
    assert_eq!(
        pages.iter().map(|p| p.offset).collect::<Vec<_>>(),
        vec![0, 7, 14, 21]
    );
    assert_eq!(
        pages
            .iter()
            .map(|p| p.visible_commit_count)
            .collect::<Vec<_>>(),
        vec![7, 7, 7, 4]
    );
    assert_eq!(
        pages.iter().map(|p| p.has_more).collect::<Vec<_>>(),
        vec![true, true, true, false]
    );
    assert_eq!(
        pages
            .iter()
            .map(|p| p.history_truncated)
            .collect::<Vec<_>>(),
        vec![true, true, true, false]
    );
    assert_eq!(
        pages.iter().map(|p| p.next_offset).collect::<Vec<_>>(),
        vec![Some(7), Some(14), Some(21), None]
    );

    assert!(!pages[0].missing_parent_ids.is_empty());
    assert!(!pages[1].missing_parent_ids.is_empty());
    assert!(!pages[2].missing_parent_ids.is_empty());
    assert!(pages[3].missing_parent_ids.is_empty());

    let mut seen_oids = HashSet::new();
    let mut combined_commits = Vec::new();
    for page in &pages {
        for commit in &page.commits {
            assert!(
                seen_oids.insert(commit.oid.clone()),
                "duplicate OID {} across pages",
                commit.oid
            );
            combined_commits.push(commit.clone());
        }
    }

    assert_eq!(combined_commits.len(), 25);
    assert_eq!(combined_commits, full.commits);

    // Explicit offset Some(0) matches default offset None
    let page_zero = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(7),
            offset: Some(0),
            ..HistoryOptions::default()
        },
    )
    .expect("explicit offset 0");
    assert_eq!(page_zero, pages[0]);

    // summarize_repository always summarizes from offset 0 cleanly
    let opened = open_repository_at(dir.path()).expect("open repo");
    let summary = summarize_repository(
        &opened,
        &HistoryOptions {
            offset: Some(10),
            ..HistoryOptions::default()
        },
    )
    .expect("summarize with offset ignored");
    assert_eq!(summary.visible_commit_count, 25);
    assert!(!summary.history_truncated);
    assert!(!summary.is_empty);
}

#[test]
fn merging_paginated_history_preserves_graph_lanes_and_connects_boundary_edges() {
    let (_dir, repo) = create_multi_branch_25_commit_repo();

    let page1 = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(7),
            offset: None,
            ..HistoryOptions::default()
        },
    )
    .expect("page 1");
    let page2 = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(7),
            offset: Some(7),
            ..HistoryOptions::default()
        },
    )
    .expect("page 2");
    let page3 = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(7),
            offset: Some(14),
            ..HistoryOptions::default()
        },
    )
    .expect("page 3");
    let page4 = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(7),
            offset: Some(21),
            ..HistoryOptions::default()
        },
    )
    .expect("page 4");

    // Individual page graphs via build_commit_graph match build_commit_graph_from_history
    let graph1_direct = build_commit_graph(
        &repo,
        &HistoryOptions {
            limit: Some(7),
            offset: None,
            ..HistoryOptions::default()
        },
    )
    .expect("graph 1 direct");
    let graph1_from_hist = build_commit_graph_from_history(&page1).expect("graph 1 from hist");
    assert_eq!(graph1_direct, graph1_from_hist);
    assert_graph_invariants(&graph1_direct);
    assert!(graph1_direct.has_more);
    assert!(graph1_direct.history_truncated);

    let boundary_edges_page1: Vec<_> = graph1_direct
        .edges
        .iter()
        .filter(|e| e.is_boundary)
        .cloned()
        .collect();
    assert!(!boundary_edges_page1.is_empty());

    let graph2_direct = build_commit_graph(
        &repo,
        &HistoryOptions {
            limit: Some(7),
            offset: Some(7),
            ..HistoryOptions::default()
        },
    )
    .expect("graph 2 direct");
    assert_graph_invariants(&graph2_direct);
    assert!(graph2_direct.has_more);
    assert!(graph2_direct.history_truncated);
    assert!(!graph2_direct.is_empty);
    assert!(graph2_direct.edges.iter().any(|e| e.is_boundary));

    // Merge pages 1 + 2 (14 commits) and compare with single-pass build_commit_graph(limit=14)
    let page2_oids: HashSet<&str> = page2.commits.iter().map(|c| c.oid.as_str()).collect();
    let mut merged_1_2_commits = page1.commits.clone();
    merged_1_2_commits.extend(page2.commits.iter().cloned());
    let merged_1_2 = CommitHistory {
        commits: merged_1_2_commits,
        visible_commit_count: 14,
        history_truncated: page2.history_truncated,
        history_limit: 14,
        missing_parent_ids: page1.missing_parent_ids.clone(),
        is_empty: false,
        references: page2.references.clone(),
        offset: 0,
        has_more: page2.has_more,
        next_offset: page2.next_offset,
        next_cursor: page2.next_cursor.clone(),
        cursor_stale: false,
        cache_hit: None,
    };

    let graph_1_2 = build_commit_graph_from_history(&merged_1_2).expect("graph 1+2");
    let single_pass_14 = build_commit_graph(
        &repo,
        &HistoryOptions {
            limit: Some(14),
            offset: None,
            ..HistoryOptions::default()
        },
    )
    .expect("single pass 14");

    assert_graph_invariants(&graph_1_2);
    assert_eq!(graph_1_2, single_pass_14);

    // Every boundary edge from page 1 whose target was in page 2 is now cleanly connected
    let connected_from_page1 = boundary_edges_page1
        .iter()
        .filter(|edge| page2_oids.contains(edge.to_oid.as_str()))
        .count();
    assert!(
        connected_from_page1 > 0,
        "at least one boundary edge from page 1 must target page 2"
    );

    for old_boundary in boundary_edges_page1
        .iter()
        .filter(|edge| page2_oids.contains(edge.to_oid.as_str()))
    {
        let connected_edge = graph_1_2
            .edges
            .iter()
            .find(|e| e.from_oid == old_boundary.from_oid && e.to_oid == old_boundary.to_oid)
            .expect("previously boundary edge exists in merged graph");
        assert!(!connected_edge.is_boundary);
        let to_row = connected_edge
            .to_row
            .expect("connected edge has target row");
        assert!(connected_edge.to_lane.is_some());
        assert!(connected_edge.from_row < to_row);
    }

    // Merge all 4 pages (25 commits) and compare with single-pass full graph
    let mut merged_all_commits = Vec::with_capacity(25);
    merged_all_commits.extend(page1.commits);
    merged_all_commits.extend(page2.commits);
    merged_all_commits.extend(page3.commits);
    merged_all_commits.extend(page4.commits);

    let mut merged_all = CommitHistory {
        commits: merged_all_commits,
        visible_commit_count: 25,
        history_truncated: page4.history_truncated,
        history_limit: 100,
        missing_parent_ids: Vec::new(),
        is_empty: false,
        references: page4.references,
        offset: 0,
        has_more: page4.has_more,
        next_offset: page4.next_offset,
        next_cursor: page4.next_cursor.clone(),
        cursor_stale: false,
        cache_hit: None,
    };

    let graph_all = build_commit_graph_from_history(&merged_all).expect("graph all merged");
    let single_pass_all = build_commit_graph(
        &repo,
        &HistoryOptions {
            limit: Some(100),
            offset: None,
            ..HistoryOptions::default()
        },
    )
    .expect("single pass all");

    assert_graph_invariants(&graph_all);
    assert_eq!(graph_all, single_pass_all);
    assert!(!graph_all.has_more);
    assert!(!graph_all.history_truncated);
    assert!(graph_all.missing_parent_ids.is_empty());
    assert!(graph_all.edges.iter().all(|e| !e.is_boundary));
    assert!(graph_all.nodes.iter().all(|n| !n.has_missing_parents));

    // Verify cache_hit and has_more propagation on both non-empty and empty CommitHistory
    merged_all.cache_hit = Some(true);
    merged_all.has_more = true;
    let cached_graph = build_commit_graph_from_history(&merged_all).expect("cached graph");
    assert_eq!(cached_graph.cache_hit, Some(true));
    assert!(cached_graph.has_more);

    let empty_cached_history = CommitHistory {
        commits: Vec::new(),
        visible_commit_count: 0,
        history_truncated: false,
        history_limit: DEFAULT_HISTORY_LIMIT,
        missing_parent_ids: Vec::new(),
        is_empty: false,
        references: merged_all.references,
        offset: 25,
        has_more: false,
        next_offset: None,
        next_cursor: None,
        cursor_stale: false,
        cache_hit: Some(true),
    };
    let empty_cached_graph =
        build_commit_graph_from_history(&empty_cached_history).expect("empty cached graph");
    assert_eq!(empty_cached_graph.cache_hit, Some(true));
    assert!(!empty_cached_graph.has_more);
    assert!(!empty_cached_graph.is_empty);
    assert_eq!(empty_cached_graph.lane_count, 0);
}

#[test]
fn handles_pagination_edge_cases_and_bounds_cleanly() {
    let (_dir, repo) = create_multi_branch_25_commit_repo();

    // 1. Offset at exact end and past end of non-empty repository
    for past_offset in [25usize, 100usize] {
        let past = read_commit_history(
            &repo,
            &HistoryOptions {
                limit: Some(10),
                offset: Some(past_offset),
                ..HistoryOptions::default()
            },
        )
        .expect("past end history");

        assert!(past.commits.is_empty());
        assert_eq!(past.visible_commit_count, 0);
        assert_eq!(past.offset, past_offset);
        assert!(!past.has_more);
        assert!(!past.history_truncated);
        assert!(past.next_offset.is_none());
        assert!(!past.is_empty, "non-empty repo must keep is_empty == false");
        assert!(past.missing_parent_ids.is_empty());

        let past_graph = build_commit_graph(
            &repo,
            &HistoryOptions {
                limit: Some(10),
                offset: Some(past_offset),
                ..HistoryOptions::default()
            },
        )
        .expect("past end graph");
        assert!(past_graph.nodes.is_empty());
        assert!(past_graph.edges.is_empty());
        assert_eq!(past_graph.lane_count, 0);
        assert!(!past_graph.has_more);
        assert!(!past_graph.history_truncated);
        assert!(!past_graph.is_empty);
    }

    // 2. Unborn empty repository (offset None and offset > 0)
    let empty_dir = TempDir::new().expect("empty tempdir");
    let empty_repo = Repository::init(empty_dir.path()).expect("init empty");
    empty_repo.set_head("refs/heads/main").expect("unborn head");

    for offset in [None, Some(5)] {
        let empty_hist = read_commit_history(
            &empty_repo,
            &HistoryOptions {
                limit: Some(10),
                offset,
                ..HistoryOptions::default()
            },
        )
        .expect("empty history");
        assert!(empty_hist.is_empty);
        assert!(empty_hist.commits.is_empty());
        assert_eq!(empty_hist.visible_commit_count, 0);
        assert!(!empty_hist.has_more);
        assert!(!empty_hist.history_truncated);
        assert!(empty_hist.next_offset.is_none());

        let empty_graph = build_commit_graph(
            &empty_repo,
            &HistoryOptions {
                limit: Some(10),
                offset,
                ..HistoryOptions::default()
            },
        )
        .expect("empty graph");
        assert!(empty_graph.is_empty);
        assert!(empty_graph.nodes.is_empty());
        assert_eq!(empty_graph.lane_count, 0);
        assert!(!empty_graph.has_more);
    }

    // 3. offset >= MAX_HISTORY_LIMIT returns ErrorCode::HistoryLimitReached
    for bad_offset in [MAX_HISTORY_LIMIT, MAX_HISTORY_LIMIT + 1, usize::MAX] {
        let err = read_commit_history(
            &repo,
            &HistoryOptions {
                limit: Some(10),
                offset: Some(bad_offset),
                ..HistoryOptions::default()
            },
        )
        .expect_err("offset >= MAX_HISTORY_LIMIT must fail");
        assert_eq!(err.code(), ErrorCode::HistoryLimitReached);

        let graph_err = build_commit_graph(
            &repo,
            &HistoryOptions {
                limit: Some(10),
                offset: Some(bad_offset),
                ..HistoryOptions::default()
            },
        )
        .expect_err("graph offset >= MAX_HISTORY_LIMIT must fail");
        assert_eq!(graph_err.code(), ErrorCode::HistoryLimitReached);
    }

    // 4. limit == 0 returns ErrorCode::UnsupportedRepositoryState
    let zero_err = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(0),
            offset: Some(0),
            ..HistoryOptions::default()
        },
    )
    .expect_err("limit == 0 must fail");
    assert_eq!(zero_err.code(), ErrorCode::UnsupportedRepositoryState);

    let zero_graph_err = build_commit_graph(
        &repo,
        &HistoryOptions {
            limit: Some(0),
            ..HistoryOptions::default()
        },
    )
    .expect_err("graph limit == 0 must fail");
    assert_eq!(zero_graph_err.code(), ErrorCode::UnsupportedRepositoryState);

    // 5. limit > MAX_HISTORY_LIMIT returns ErrorCode::HistoryLimitReached
    let over_limit_err = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(MAX_HISTORY_LIMIT + 1),
            ..HistoryOptions::default()
        },
    )
    .expect_err("limit > MAX_HISTORY_LIMIT must fail");
    assert_eq!(over_limit_err.code(), ErrorCode::HistoryLimitReached);

    // 6. offset + limit near MAX_HISTORY_LIMIT clamps cleanly without overflow
    let near_cap_small = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(MAX_HISTORY_LIMIT),
            offset: Some(MAX_HISTORY_LIMIT - 5),
            ..HistoryOptions::default()
        },
    )
    .expect("clamped near cap on small repo");
    assert!(near_cap_small.commits.is_empty());
    assert!(!near_cap_small.has_more);
    assert!(!near_cap_small.history_truncated);
    assert!(near_cap_small.next_offset.is_none());
    assert!(!near_cap_small.is_empty);
}

#[test]
fn clamps_offset_plus_limit_at_max_history_limit_on_50k_plus_repo() {
    let dir = TempDir::new().expect("tempdir for 50k repo");
    let bare_repo = Repository::init_bare(dir.path()).expect("init bare");

    let mut child = Command::new("git")
        .current_dir(dir.path())
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn git fast-import");

    {
        let mut stdin = child.stdin.take().expect("fast-import stdin");
        let total_commits = MAX_HISTORY_LIMIT + 5;
        for idx in 1..=total_commits {
            let msg = format!("c{idx}");
            let ts = 1_700_000_000usize + idx;
            if idx == 1 {
                writeln!(
                    stdin,
                    "commit refs/heads/main\nmark :{idx}\ncommitter Waiz <waiz@example.com> {ts} +0000\ndata {}\n{msg}\nM 100644 inline README.md\ndata 2\nhi",
                    msg.len()
                )
                .expect("write root commit");
            } else {
                let prev = idx - 1;
                writeln!(
                    stdin,
                    "commit refs/heads/main\nmark :{idx}\ncommitter Waiz <waiz@example.com> {ts} +0000\ndata {}\n{msg}\nfrom :{prev}",
                    msg.len()
                )
                .expect("write commit");
            }
        }
        writeln!(stdin, "done").expect("write done");
    }

    let output = child.wait_with_output().expect("wait fast-import");
    assert!(
        output.status.success(),
        "git fast-import failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    bare_repo
        .set_head("refs/heads/main")
        .expect("set head to main");

    // Reopen fresh handle so libgit2 picks up the newly written packfile
    let repo = Repository::open_bare(dir.path()).expect("open bare repo");

    // Asking for 20 commits at offset (MAX_HISTORY_LIMIT - 5) clamps cleanly to 5 commits
    let at_cap = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(20),
            offset: Some(MAX_HISTORY_LIMIT - 5),
            ..HistoryOptions::default()
        },
    )
    .expect("read clamped tail page");

    assert_eq!(at_cap.offset, MAX_HISTORY_LIMIT - 5);
    assert_eq!(at_cap.visible_commit_count, 5);
    assert_eq!(at_cap.commits.len(), 5);
    assert!(at_cap.history_truncated);
    assert!(
        !at_cap.has_more,
        "has_more must be false once offset + commits reaches MAX_HISTORY_LIMIT"
    );
    assert!(at_cap.next_offset.is_none());
    assert!(!at_cap.is_empty);

    // Asking for 5 commits at offset (MAX_HISTORY_LIMIT - 10) still allows 1 more page up to cap
    let before_cap = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(5),
            offset: Some(MAX_HISTORY_LIMIT - 10),
            ..HistoryOptions::default()
        },
    )
    .expect("read page before cap");

    assert_eq!(before_cap.visible_commit_count, 5);
    assert!(before_cap.history_truncated);
    assert!(before_cap.has_more);
    assert_eq!(before_cap.next_offset, Some(MAX_HISTORY_LIMIT - 5));
    assert!(!before_cap.is_empty);
}
