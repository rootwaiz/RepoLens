mod common;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use common::{generate_synthetic_repo, verify_synthetic_repo_sanity, SyntheticScale};
use git2::{Oid, Repository, Signature, Time};
use repolens_core::{
    build_commit_graph, build_commit_graph_cached_with_control, build_commit_graph_from_history,
    build_commit_graph_from_history_with_control, build_commit_graph_with_control,
    compute_contributor_analytics_cached_with_control, compute_contributor_analytics_with_control,
    compute_repository_fingerprint, merge_commit_history_pages, open_repository_at,
    read_commit_history, read_commit_history_cached, read_commit_history_cached_with_control,
    read_commit_history_with_control, summarize_repository, summarize_repository_cached,
    summarize_repository_cached_with_control, summarize_repository_with_control, AnalyticsOptions,
    CancellationFlag, CommitHistory, ErrorCode, HistoryCursor, HistoryOptions, OperationProgress,
    OperationStage, SqliteCache, HISTORY_CURSOR_VERSION, MAX_CURSOR_FRONTIER_OIDS,
    MAX_HISTORY_LIMIT,
};
use rusqlite::Connection;
use tempfile::TempDir;

fn make_sig(name: &str, email: &str, seconds: i64) -> Signature<'static> {
    Signature::new(name, email, &Time::new(seconds, 0)).expect("valid signature")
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
    let sig = make_sig("Waiz", "waiz@example.com", ts);
    repo.commit(None, &sig, &sig, msg, &tree, &parent_refs)
        .expect("commit")
}

fn create_multi_branch_repo() -> (TempDir, Repository, Vec<Oid>) {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init repo");

    let c01 = commit_step(&repo, "main.txt", "1", "c01 root", &[], 1_700_000_001);
    let c02 = commit_step(&repo, "main.txt", "2", "c02 main", &[c01], 1_700_000_010);
    let c03 = commit_step(&repo, "main.txt", "3", "c03 main", &[c02], 1_700_000_020);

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
    let c07 = commit_step(
        &repo,
        "main.txt",
        "7",
        "c07 merge alpha",
        &[c03, c05],
        1_700_000_040,
    );

    let c08 = commit_step(&repo, "beta.txt", "b1", "c08 beta 1", &[c07], 1_700_000_050);
    let c09 = commit_step(&repo, "beta.txt", "b2", "c09 beta 2", &[c08], 1_700_000_060);
    let c10 = commit_step(&repo, "main.txt", "10", "c10 main", &[c07], 1_700_000_055);
    let c11 = commit_step(
        &repo,
        "main.txt",
        "11",
        "c11 merge beta",
        &[c10, c09],
        1_700_000_070,
    );

    let c12 = commit_step(&repo, "wip.txt", "w1", "c12 wip 1", &[c11], 1_700_000_080);
    let c13 = commit_step(&repo, "wip.txt", "w2", "c13 wip 2", &[c12], 1_700_000_090);

    let c14 = commit_step(&repo, "main.txt", "14", "c14 main", &[c11], 1_700_000_085);
    let c15 = commit_step(&repo, "main.txt", "15", "c15 main", &[c14], 1_700_000_095);

    let c16 = commit_step(
        &repo,
        "release.txt",
        "r1",
        "c16 remote release",
        &[c14],
        1_700_000_105,
    );
    let c17 = commit_step(
        &repo,
        "tag_only.txt",
        "t1",
        "c17 tag only",
        &[c11],
        1_700_000_115,
    );

    repo.reference("refs/heads/main", c15, true, "main")
        .expect("main ref");
    repo.reference("refs/heads/topic/wip", c13, true, "topic wip")
        .expect("wip ref");
    repo.reference("refs/remotes/origin/release", c16, true, "origin release")
        .expect("remote ref");
    {
        let c17_obj = repo.find_object(c17, None).expect("c17 obj");
        repo.tag_lightweight("v0.3.0-tag", &c17_obj, false)
            .expect("tag");
    }
    repo.set_head("refs/heads/main").expect("set head");

    (
        dir,
        repo,
        vec![
            c01, c02, c03, c04, c05, c07, c08, c09, c10, c11, c12, c13, c14, c15, c16, c17,
        ],
    )
}

fn create_linear_repo(count: usize) -> (TempDir, Repository, Oid) {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init repo");
    let mut prev: Option<Oid> = None;
    for i in 0..count {
        let parents: Vec<Oid> = prev.into_iter().collect();
        let oid = commit_step(
            &repo,
            "file.txt",
            &format!("revision {i}\n"),
            &format!("Commit {i}"),
            &parents,
            1_700_000_000 + (i as i64) * 10,
        );
        prev = Some(oid);
    }
    let tip = prev.expect("at least 1 commit");
    repo.reference("refs/heads/main", tip, true, "main")
        .expect("main ref");
    repo.set_head("refs/heads/main").expect("head");
    (dir, repo, tip)
}

#[test]
fn cursor_pagination_preserves_order_zero_duplicates_and_resolves_merged_boundaries() {
    let (dir, repo, _commits) = create_multi_branch_repo();
    let full = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(100),
            ..HistoryOptions::default()
        },
    )
    .expect("full traversal");
    assert_eq!(full.visible_commit_count, 16);
    assert!(!full.cursor_stale);
    assert!(full.next_cursor.is_none());

    let mut pages: Vec<CommitHistory> = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = read_commit_history(
            &repo,
            &HistoryOptions {
                limit: Some(5),
                cursor: cursor.clone(),
                ..HistoryOptions::default()
            },
        )
        .expect("paginated cursor read");

        assert!(!page.cursor_stale);
        assert_eq!(page.visible_commit_count, page.commits.len());

        if page.has_more {
            let token = page.next_cursor.clone().expect("has_more implies cursor");
            let decoded = HistoryCursor::decode(&token).expect("decode cursor");
            assert_eq!(decoded.version, HISTORY_CURSOR_VERSION);
            assert_eq!(decoded.next_offset, page.offset + page.visible_commit_count);
            assert_eq!(
                decoded.last_oid.as_deref(),
                page.commits.last().map(|c| c.oid.as_str())
            );
            assert!(!decoded.frontier_oids.is_empty());
            assert!(!decoded.frontier_truncated);
            cursor = Some(token);
            pages.push(page);
        } else {
            assert!(page.next_cursor.is_none());
            assert!(page.next_offset.is_none());
            pages.push(page);
            break;
        }
    }

    assert_eq!(pages.len(), 4);
    assert_eq!(
        pages.iter().map(|p| p.commits.len()).collect::<Vec<_>>(),
        vec![5, 5, 5, 1]
    );

    // Verify zero duplicates and exact order match against full single-pass traversal
    let mut seen_oids = HashSet::new();
    let mut combined_oids = Vec::new();
    for page in &pages {
        for commit in &page.commits {
            assert!(seen_oids.insert(commit.oid.clone()), "duplicate OID");
            combined_oids.push(commit.oid.clone());
        }
    }
    let full_oids: Vec<String> = full.commits.iter().map(|c| c.oid.clone()).collect();
    assert_eq!(combined_oids, full_oids);

    // Merge pages incrementally using merge_commit_history_pages and verify boundary resolution
    assert!(!pages[0].missing_parent_ids.is_empty());
    let mut merged = pages[0].clone();
    for next_page in pages.iter().skip(1) {
        merged = merge_commit_history_pages(&merged, next_page);
    }
    assert_eq!(merged.visible_commit_count, 16);
    assert!(merged.missing_parent_ids.is_empty());
    assert!(!merged.has_more);
    assert!(merged.next_cursor.is_none());
    assert!(merged.next_offset.is_none());
    assert!(!merged.cursor_stale);

    // Merging overlapping duplicate commits deduplicates cleanly
    let duplicate_merged = merge_commit_history_pages(&pages[0], &pages[0]);
    assert_eq!(duplicate_merged.commits.len(), pages[0].commits.len());

    let merged_graph = build_commit_graph_from_history(&merged).expect("merged graph");
    let full_graph = build_commit_graph(
        &repo,
        &HistoryOptions {
            limit: Some(100),
            ..HistoryOptions::default()
        },
    )
    .expect("full graph");
    assert_eq!(merged_graph.nodes, full_graph.nodes);
    assert_eq!(merged_graph.edges, full_graph.edges);
    assert!(merged_graph.missing_parent_ids.is_empty());
    assert!(merged_graph.edges.iter().all(|e| !e.is_boundary));
    assert!(merged_graph.nodes.iter().all(|n| !n.has_missing_parents));

    // summarize_repository and summarize_repository_cached clear both offset and cursor
    let opened = open_repository_at(dir.path()).expect("open");
    let summary_live = summarize_repository(
        &opened,
        &HistoryOptions {
            offset: Some(10),
            cursor: pages[0].next_cursor.clone(),
            ..HistoryOptions::default()
        },
    )
    .expect("summarize live");
    assert_eq!(summary_live.visible_commit_count, 16);
    assert!(!summary_live.history_truncated);

    let cache_dir = TempDir::new().expect("cache dir");
    let cache = SqliteCache::new(cache_dir.path().join("summary.sqlite"));
    let summary_cached = summarize_repository_cached(
        &opened,
        &HistoryOptions {
            offset: Some(10),
            cursor: pages[0].next_cursor.clone(),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("summarize cached");
    assert_eq!(summary_cached, summary_live);
}

#[test]
fn cursor_bounds_frontier_oids_at_128_when_parallel_branches_exceed_limit() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    let root = commit_step(&repo, "r.txt", "0", "root", &[], 1_700_000_000);
    let mut parents = Vec::with_capacity(140);
    for i in 0..140 {
        let p = commit_step(
            &repo,
            "b.txt",
            &format!("b{i}"),
            &format!("branch {i}"),
            &[root],
            1_700_000_010 + i as i64,
        );
        parents.push(p);
    }
    let octopus = commit_step(&repo, "oct.txt", "oct", "octopus", &parents, 1_700_001_000);
    repo.reference("refs/heads/main", octopus, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let page1 = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(1),
            ..HistoryOptions::default()
        },
    )
    .expect("page 1");
    assert_eq!(page1.missing_parent_ids.len(), 140);
    let cursor = HistoryCursor::decode(page1.next_cursor.as_deref().expect("cursor"))
        .expect("decode octopus cursor");
    assert_eq!(cursor.frontier_oids.len(), MAX_CURSOR_FRONTIER_OIDS);
    assert!(cursor.frontier_truncated);
}

#[test]
fn stale_cursors_auto_invalidate_and_malformed_cursors_error_cleanly() {
    let (dir, repo, commits) = create_multi_branch_repo();
    let opened = open_repository_at(dir.path()).expect("open");
    let cache_dir = TempDir::new().expect("cache dir");
    let cache = SqliteCache::new(cache_dir.path().join("stale.sqlite"));

    let page1 = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(5),
            ..HistoryOptions::default()
        },
    )
    .expect("page 1");
    let token = page1.next_cursor.clone().expect("page 1 cursor");

    // 1. reference_filter change -> auto-invalidate & restart at offset 0
    let ref_filtered = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(5),
            cursor: Some(token.clone()),
            reference_filter: Some("refs/heads/main".to_string()),
            ..HistoryOptions::default()
        },
    )
    .expect("ref filter changed");
    assert!(ref_filtered.cursor_stale);
    assert_eq!(ref_filtered.offset, 0);
    assert!(ref_filtered.next_cursor.is_some());

    // Whitespace-only difference in reference_filter normalizes cleanly (NOT stale)
    let scoped_p1 = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(3),
            reference_filter: Some("main".to_string()),
            ..HistoryOptions::default()
        },
    )
    .expect("scoped p1");
    let scoped_p2 = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(3),
            cursor: scoped_p1.next_cursor.clone(),
            reference_filter: Some("  main  ".to_string()),
            ..HistoryOptions::default()
        },
    )
    .expect("scoped p2 normalized");
    assert!(!scoped_p2.cursor_stale);
    assert_eq!(scoped_p2.offset, 3);

    // 2. include_remote_branches toggle -> auto-invalidate
    let no_remote = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(5),
            cursor: Some(token.clone()),
            include_remote_branches: false,
            ..HistoryOptions::default()
        },
    )
    .expect("include_remote_branches toggled");
    assert!(no_remote.cursor_stale);
    assert_eq!(no_remote.offset, 0);

    // 3. include_tags toggle -> auto-invalidate
    let no_tags = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(5),
            cursor: Some(token.clone()),
            include_tags: false,
            ..HistoryOptions::default()
        },
    )
    .expect("include_tags toggled");
    assert!(no_tags.cursor_stale);
    assert_eq!(no_tags.offset, 0);

    // 4. last_oid mismatch with valid fingerprint/scope -> fallback cleanly to offset 0
    let mut tampered = HistoryCursor::decode(&token).expect("decode");
    tampered.last_oid = Some(commits[0].to_string());
    let tampered_token = tampered.encode().expect("encode tampered");
    let mismatch_res = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(5),
            cursor: Some(tampered_token),
            ..HistoryOptions::default()
        },
    )
    .expect("last_oid mismatch falls back cleanly");
    assert!(mismatch_res.cursor_stale);
    assert_eq!(mismatch_res.offset, 0);
    assert_eq!(mismatch_res.commits, page1.commits);

    // 5. New commit advancing main -> fingerprint change -> auto-invalidate, graph propagates,
    //    cached read skips writing stale-cursor entry to history_cache!
    let c_new = commit_step(
        &repo,
        "main.txt",
        "18",
        "c18 new tip",
        &[commits[13]],
        1_700_000_500,
    );
    repo.reference("refs/heads/main", c_new, true, "advance main")
        .expect("advance main");

    let stale_after_commit = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(5),
            cursor: Some(token.clone()),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("stale after commit");
    assert!(stale_after_commit.cursor_stale);
    assert_eq!(stale_after_commit.offset, 0);
    assert_eq!(stale_after_commit.cache_hit, Some(false));
    assert_eq!(stale_after_commit.commits[0].oid, c_new.to_string());
    assert!(stale_after_commit.next_cursor.is_some());

    // Stale-cursor response was NOT persisted to history_cache!
    assert_eq!(
        cache.status_for_repository(dir.path()).history_entry_count,
        0
    );

    // Calling again still does not hit a bogus stale cache entry
    let stale_again = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(5),
            cursor: Some(token.clone()),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("stale again");
    assert!(stale_again.cursor_stale);
    assert_eq!(stale_again.cache_hit, Some(false));

    // Fresh cursor pagination caches page 2 cleanly (miss -> hit)
    let fresh_p1 = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(5),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("fresh p1");
    assert_eq!(fresh_p1.cache_hit, Some(false));
    let p2_opts = HistoryOptions {
        limit: Some(5),
        cursor: fresh_p1.next_cursor.clone(),
        ..HistoryOptions::default()
    };
    let fresh_p2_miss =
        read_commit_history_cached(&opened, &p2_opts, &cache).expect("fresh p2 miss");
    assert_eq!(fresh_p2_miss.cache_hit, Some(false));
    assert!(!fresh_p2_miss.cursor_stale);
    let fresh_p2_hit = read_commit_history_cached(&opened, &p2_opts, &cache).expect("fresh p2 hit");
    assert_eq!(fresh_p2_hit.cache_hit, Some(true));
    assert_eq!(fresh_p2_hit.commits, fresh_p2_miss.commits);

    // merge_commit_history_pages replaces stale base cleanly when cursor_stale == true at offset 0
    let merged_reset = merge_commit_history_pages(&page1, &stale_after_commit);
    assert!(merged_reset.cursor_stale);
    assert_eq!(merged_reset.offset, 0);
    assert_eq!(merged_reset.commits, stale_after_commit.commits);

    // Graph propagates cursor_stale and next_cursor
    let stale_graph = build_commit_graph(
        &repo,
        &HistoryOptions {
            limit: Some(5),
            cursor: Some(token),
            ..HistoryOptions::default()
        },
    )
    .expect("stale graph");
    assert!(stale_graph.cursor_stale);
    assert!(stale_graph.next_cursor.is_some());

    // 6. Corrupt / malformed cursors return UnsupportedRepositoryState
    for bad in [
        "not-a-cursor",
        "rlc1:",
        "rlc2:abc",
        "rlc1:!!!",
        "rlc1:a",
        "rlc1:e30",
    ] {
        let err = read_commit_history(
            &repo,
            &HistoryOptions {
                cursor: Some(bad.to_string()),
                ..HistoryOptions::default()
            },
        )
        .expect_err("malformed cursor must fail");
        assert_eq!(
            err.code(),
            ErrorCode::UnsupportedRepositoryState,
            "bad cursor: {bad}"
        );
    }
}

#[test]
fn cooperative_cancellation_and_progress_across_history_graph_and_analytics() {
    let (dir, repo, _tip) = create_linear_repo(200);
    let opened = open_repository_at(dir.path()).expect("open");

    // 1. Mid-revwalk cancellation + honest unknown total (total == None)
    let cancel_hist = CancellationFlag::new();
    let hist_events: Arc<Mutex<Vec<OperationProgress>>> = Arc::new(Mutex::new(Vec::new()));
    let hist_events_cb = Arc::clone(&hist_events);
    let cancel_hist_cb = cancel_hist.clone();

    let hist_err = read_commit_history_with_control(
        &repo,
        &HistoryOptions {
            limit: Some(200),
            ..HistoryOptions::default()
        },
        Some(&cancel_hist),
        Some(&move |p| {
            hist_events_cb.lock().expect("lock").push(p.clone());
            if p.stage == OperationStage::TraversingHistory && p.processed >= 64 {
                cancel_hist_cb.cancel();
            }
        }),
    )
    .expect_err("mid-revwalk cancel");
    assert_eq!(hist_err.code(), ErrorCode::OperationCancelled);

    let recorded_hist = hist_events.lock().expect("lock");
    assert!(recorded_hist
        .iter()
        .any(|p| p.stage == OperationStage::DiscoveringReferences && p.total.is_none()));
    assert!(recorded_hist
        .iter()
        .any(|p| p.stage == OperationStage::TraversingHistory
            && p.total.is_none()
            && p.processed >= 64));
    assert!(recorded_hist
        .iter()
        .filter(|p| p.stage == OperationStage::TraversingHistory)
        .all(|p| p.total.is_none() && p.processed < 200));

    // 2. Mid-graph cancellation on build_commit_graph_from_history_with_control
    let full_history = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(200),
            ..HistoryOptions::default()
        },
    )
    .expect("full history");

    let cancel_graph = CancellationFlag::new();
    let graph_events: Arc<Mutex<Vec<OperationProgress>>> = Arc::new(Mutex::new(Vec::new()));
    let graph_events_cb = Arc::clone(&graph_events);
    let cancel_graph_cb = cancel_graph.clone();

    let graph_err = build_commit_graph_from_history_with_control(
        &full_history,
        Some(&cancel_graph),
        Some(&move |p| {
            graph_events_cb.lock().expect("lock").push(p.clone());
            if p.stage == OperationStage::BuildingGraph && p.processed >= 64 {
                cancel_graph_cb.cancel();
            }
        }),
    )
    .expect_err("mid-graph cancel");
    assert_eq!(graph_err.code(), ErrorCode::OperationCancelled);
    let recorded_graph = graph_events.lock().expect("lock");
    assert!(recorded_graph
        .iter()
        .any(|p| p.stage == OperationStage::BuildingGraph
            && p.total == Some(200)
            && p.processed >= 64));

    // Pre-cancelled topological normalization check on build_commit_graph_with_control
    let pre_cancelled = CancellationFlag::new();
    pre_cancelled.cancel();
    let pre_graph_err = build_commit_graph_with_control(
        &repo,
        &HistoryOptions {
            limit: Some(200),
            ..HistoryOptions::default()
        },
        Some(&pre_cancelled),
        None,
    )
    .expect_err("pre-cancelled graph");
    assert_eq!(pre_graph_err.code(), ErrorCode::OperationCancelled);

    // 3. Mid-analytics cancellation during DiffingCommits
    let cancel_analytics = CancellationFlag::new();
    let analytics_events: Arc<Mutex<Vec<OperationProgress>>> = Arc::new(Mutex::new(Vec::new()));
    let analytics_events_cb = Arc::clone(&analytics_events);
    let cancel_analytics_cb = cancel_analytics.clone();

    let analytics_err = compute_contributor_analytics_with_control(
        &opened,
        Some(&AnalyticsOptions {
            limit: Some(200),
            max_diff_commits: Some(200),
            include_line_stats: true,
            ..AnalyticsOptions::default()
        }),
        Some(&cancel_analytics),
        Some(&move |p| {
            analytics_events_cb.lock().expect("lock").push(p.clone());
            if p.stage == OperationStage::DiffingCommits && p.processed >= 64 {
                cancel_analytics_cb.cancel();
            }
        }),
    )
    .expect_err("mid-analytics cancel");
    assert_eq!(analytics_err.code(), ErrorCode::OperationCancelled);
    let recorded_analytics = analytics_events.lock().expect("lock");
    assert!(recorded_analytics
        .iter()
        .any(|p| p.stage == OperationStage::DiffingCommits
            && p.total == Some(200)
            && p.processed >= 64));

    // Uncancelled analytics completes cleanly and emits ComputingAnalytics final count
    let ok_events: Arc<Mutex<Vec<OperationProgress>>> = Arc::new(Mutex::new(Vec::new()));
    let ok_events_cb = Arc::clone(&ok_events);
    let ok_analytics = compute_contributor_analytics_with_control(
        &opened,
        Some(&AnalyticsOptions {
            limit: Some(200),
            include_line_stats: false,
            ..AnalyticsOptions::default()
        }),
        None,
        Some(&move |p| {
            ok_events_cb.lock().expect("lock").push(p);
        }),
    )
    .expect("uncancelled analytics");
    assert_eq!(ok_analytics.total_commits_analyzed, 200);
    let recorded_ok = ok_events.lock().expect("lock");
    assert_eq!(
        recorded_ok.last().map(|p| (p.stage, p.processed, p.total)),
        Some((OperationStage::ComputingAnalytics, 200, Some(200)))
    );
}

#[test]
fn cancelled_cached_operations_never_mark_completed_or_corrupt_sqlite() {
    let (dir, _repo, _tip) = create_linear_repo(150);
    let opened = open_repository_at(dir.path()).expect("open");
    let cache_dir = TempDir::new().expect("cache dir");
    let db_path = cache_dir.path().join("cancel-cache.sqlite");
    let cache = SqliteCache::new(&db_path);
    let opts = HistoryOptions {
        limit: Some(150),
        ..HistoryOptions::default()
    };

    // 1. Cancel mid-traversal in read_commit_history_cached_with_control
    let cancel_walk = CancellationFlag::new();
    let cancel_walk_cb = cancel_walk.clone();
    let err_walk = read_commit_history_cached_with_control(
        &opened,
        &opts,
        &cache,
        Some(&cancel_walk),
        Some(&move |p| {
            if p.stage == OperationStage::TraversingHistory && p.processed >= 64 {
                cancel_walk_cb.cancel();
            }
        }),
    )
    .expect_err("cancel mid-walk");
    assert_eq!(err_walk.code(), ErrorCode::OperationCancelled);

    // 2. Cancel during WritingCache (tests check inside put_entry before committing!)
    let cancel_write = CancellationFlag::new();
    let cancel_write_cb = cancel_write.clone();
    let err_write = read_commit_history_cached_with_control(
        &opened,
        &opts,
        &cache,
        Some(&cancel_write),
        Some(&move |p| {
            if p.stage == OperationStage::WritingCache {
                cancel_write_cb.cancel();
            }
        }),
    )
    .expect_err("cancel before commit");
    assert_eq!(err_write.code(), ErrorCode::OperationCancelled);

    // 3. Cancel analytics cached wrapper during WritingCache
    let cancel_analytics = CancellationFlag::new();
    let cancel_analytics_cb = cancel_analytics.clone();
    let err_analytics = compute_contributor_analytics_cached_with_control(
        &opened,
        Some(&AnalyticsOptions {
            limit: Some(150),
            include_line_stats: false,
            ..AnalyticsOptions::default()
        }),
        &cache,
        Some(&cancel_analytics),
        Some(&move |p| {
            if p.stage == OperationStage::WritingCache {
                cancel_analytics_cb.cancel();
            }
        }),
    )
    .expect_err("cancel analytics write");
    assert_eq!(err_analytics.code(), ErrorCode::OperationCancelled);

    // 4. Cancel build_commit_graph_cached_with_control mid-traversal (cold cache)
    let cancel_graph = CancellationFlag::new();
    let cancel_graph_cb = cancel_graph.clone();
    let err_graph = build_commit_graph_cached_with_control(
        &opened,
        &opts,
        &cache,
        Some(&cancel_graph),
        Some(&move |p| {
            if p.stage == OperationStage::TraversingHistory && p.processed >= 64 {
                cancel_graph_cb.cancel();
            }
        }),
    )
    .expect_err("cancel graph mid-traversal");
    assert_eq!(err_graph.code(), ErrorCode::OperationCancelled);

    // Verify SQLite state: 0 cached snapshots, 0 completed/in_progress runs, only 'cancelled' runs!
    let status = cache.status_for_repository(dir.path());
    assert!(status.cache_available);
    assert!(!status.repository_cached);
    assert_eq!(status.history_entry_count, 0);
    assert_eq!(status.analytics_entry_count, 0);
    assert_eq!(status.last_error, None);

    {
        let conn = Connection::open(&db_path).expect("open sqlite");
        let completed_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM indexing_runs WHERE status = 'completed'",
                [],
                |row| row.get(0),
            )
            .expect("query completed");
        assert_eq!(completed_count, 0);

        let in_progress_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM indexing_runs WHERE status = 'in_progress'",
                [],
                |row| row.get(0),
            )
            .expect("query in_progress");
        assert_eq!(in_progress_count, 0);

        struct IndexingRunRow {
            status: String,
            finished_at: Option<i64>,
            commit_count: Option<i64>,
            error_summary: Option<String>,
        }
        let mut stmt = conn
            .prepare("SELECT status, finished_at, commit_count, error_summary FROM indexing_runs")
            .expect("prepare");
        let rows: Vec<IndexingRunRow> = stmt
            .query_map([], |row| {
                Ok(IndexingRunRow {
                    status: row.get(0)?,
                    finished_at: row.get(1)?,
                    commit_count: row.get(2)?,
                    error_summary: row.get(3)?,
                })
            })
            .expect("query runs")
            .map(|r| r.expect("row"))
            .collect();
        assert_eq!(rows.len(), 4);
        for row in rows {
            assert_eq!(row.status, "cancelled");
            assert!(row.finished_at.is_some());
            assert_eq!(row.commit_count, None);
            assert!(row.error_summary.is_some());
        }
    }

    // 4b. Cancelling build_commit_graph_cached_with_control mid-BuildingGraph still returns OperationCancelled
    let cache_layout = SqliteCache::new(cache_dir.path().join("cancel-layout.sqlite"));
    let cancel_graph_layout = CancellationFlag::new();
    let cancel_graph_layout_cb = cancel_graph_layout.clone();
    let err_graph_layout = build_commit_graph_cached_with_control(
        &opened,
        &opts,
        &cache_layout,
        Some(&cancel_graph_layout),
        Some(&move |p| {
            if p.stage == OperationStage::BuildingGraph && p.processed >= 64 {
                cancel_graph_layout_cb.cancel();
            }
        }),
    )
    .expect_err("cancel graph mid-layout");
    assert_eq!(err_graph_layout.code(), ErrorCode::OperationCancelled);

    // 5. Direct record_cancelled_run sanitizes paths and survives orphan cleanup when another repo writes
    let fp = compute_repository_fingerprint(&opened.repo).expect("fp");
    let raw_repo_str = dir.path().to_string_lossy().to_string();
    cache.record_cancelled_run(
        dir.path(),
        &opened.name,
        "history",
        &fp,
        Some(&format!("Cancelled at {raw_repo_str}")),
    );

    let (other_dir, _other_repo, _other_tip) = create_linear_repo(5);
    let opened_other = open_repository_at(other_dir.path()).expect("open other");
    read_commit_history_cached_with_control(
        &opened_other,
        &HistoryOptions::default(),
        &cache,
        None,
        None,
    )
    .expect("other repo write triggers delete_orphan_repositories");

    {
        let conn = Connection::open(&db_path).expect("open sqlite");
        let cancelled_summaries: Vec<String> = conn
            .prepare("SELECT error_summary FROM indexing_runs WHERE status = 'cancelled'")
            .expect("prepare")
            .query_map([], |row| row.get::<_, String>(0))
            .expect("query")
            .map(|r| r.expect("row"))
            .collect();
        assert_eq!(cancelled_summaries.len(), 5);
        for summary in &cancelled_summaries {
            assert!(!summary.contains(&raw_repo_str));
        }
    }

    // 6. Normal uncancelled run succeeds cleanly after cancellations and populates cache
    let ok_hist = read_commit_history_cached_with_control(&opened, &opts, &cache, None, None)
        .expect("subsequent normal read");
    assert_eq!(ok_hist.cache_hit, Some(false));
    assert_eq!(ok_hist.visible_commit_count, 150);

    let hit_hist = read_commit_history_cached_with_control(&opened, &opts, &cache, None, None)
        .expect("cache hit after recovery");
    assert_eq!(hit_hist.cache_hit, Some(true));

    {
        let conn = Connection::open(&db_path).expect("open sqlite");
        let cancelled_kept: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM indexing_runs WHERE status = 'cancelled'",
                [],
                |row| row.get(0),
            )
            .expect("query cancelled");
        assert!(cancelled_kept >= 1);

        let completed_for_repo: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM indexing_runs WHERE status = 'completed' AND commit_count = 150",
                [],
                |row| row.get(0),
            )
            .expect("query completed for repo");
        assert_eq!(completed_for_repo, 1);

        let completed_total: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM indexing_runs WHERE status = 'completed'",
                [],
                |row| row.get(0),
            )
            .expect("query completed total");
        assert_eq!(completed_total, 2);
    }

    let cleared = cache.clear_repository(dir.path()).expect("clear");
    assert_eq!(cleared.cleared_repositories, 1);
}

fn encode_raw_base64_url(input: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        match chunk {
            [b0, b1, b2] => {
                out.push(ALPHABET[(b0 >> 2) as usize] as char);
                out.push(ALPHABET[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
                out.push(ALPHABET[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
                out.push(ALPHABET[(b2 & 0x3f) as usize] as char);
            }
            [b0, b1] => {
                out.push(ALPHABET[(b0 >> 2) as usize] as char);
                out.push(ALPHABET[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
                out.push(ALPHABET[((b1 & 0x0f) << 2) as usize] as char);
            }
            [b0] => {
                out.push(ALPHABET[(b0 >> 2) as usize] as char);
                out.push(ALPHABET[((b0 & 0x03) << 4) as usize] as char);
            }
            _ => {}
        }
    }
    out
}

#[test]
fn cursor_enforces_50k_cap_and_terminates_cleanly_at_max_history_limit() {
    // 1. Forged/expired cursors at or above MAX_HISTORY_LIMIT return HistoryLimitReached.
    let (small_dir, small_repo, _tip) = create_linear_repo(10);
    let small_opened = open_repository_at(small_dir.path()).expect("open small");
    let small_cache_dir = TempDir::new().expect("small cache dir");
    let small_cache = SqliteCache::new(small_cache_dir.path().join("cap.sqlite"));

    let p1 = read_commit_history(
        &small_repo,
        &HistoryOptions {
            limit: Some(2),
            ..HistoryOptions::default()
        },
    )
    .expect("p1");
    let mut at_cap =
        HistoryCursor::decode(p1.next_cursor.as_deref().expect("cursor")).expect("decode");

    for offset_over in [MAX_HISTORY_LIMIT, MAX_HISTORY_LIMIT + 1] {
        at_cap.next_offset = offset_over;
        let tok = at_cap.encode().expect("encode cap cursor");

        let live_err = read_commit_history(
            &small_repo,
            &HistoryOptions {
                limit: Some(5),
                cursor: Some(tok.clone()),
                ..HistoryOptions::default()
            },
        )
        .expect_err("cursor at >=50k must fail");
        assert_eq!(live_err.code(), ErrorCode::HistoryLimitReached);

        let cached_err = read_commit_history_cached(
            &small_opened,
            &HistoryOptions {
                limit: Some(5),
                cursor: Some(tok),
                ..HistoryOptions::default()
            },
            &small_cache,
        )
        .expect_err("cached cursor at >=50k must fail");
        assert_eq!(cached_err.code(), ErrorCode::HistoryLimitReached);
    }

    // 2. Real >50k synthetic repo: verify_synthetic_repo_sanity passes without root panic
    //    and final cursor page reaching 50,000 sets has_more = false and next_cursor = None.
    let (_big_dir, big_repo) = generate_synthetic_repo(SyntheticScale::Custom(50_005));
    verify_synthetic_repo_sanity(&big_repo, 50_005);

    let penultimate = read_commit_history(
        &big_repo,
        &HistoryOptions {
            offset: Some(MAX_HISTORY_LIMIT - 20),
            limit: Some(10),
            ..HistoryOptions::default()
        },
    )
    .expect("penultimate page");
    assert!(penultimate.has_more);
    assert_eq!(penultimate.next_offset, Some(MAX_HISTORY_LIMIT - 10));
    let pen_cursor = penultimate.next_cursor.clone().expect("penultimate cursor");

    let final_exact = read_commit_history(
        &big_repo,
        &HistoryOptions {
            limit: Some(10),
            cursor: Some(pen_cursor.clone()),
            ..HistoryOptions::default()
        },
    )
    .expect("final exact 50k page");
    assert!(!final_exact.cursor_stale);
    assert_eq!(final_exact.offset, MAX_HISTORY_LIMIT - 10);
    assert_eq!(final_exact.commits.len(), 10);
    assert!(final_exact.history_truncated);
    assert!(!final_exact.has_more);
    assert_eq!(final_exact.next_offset, None);
    assert_eq!(final_exact.next_cursor, None);

    // Requesting limit larger than remaining budget to 50k still clamps cleanly at 50k.
    let final_clamped = read_commit_history(
        &big_repo,
        &HistoryOptions {
            limit: Some(25),
            cursor: Some(pen_cursor),
            ..HistoryOptions::default()
        },
    )
    .expect("final clamped 50k page");
    assert!(!final_clamped.cursor_stale);
    assert_eq!(final_clamped.commits.len(), 10);
    assert!(final_clamped.history_truncated);
    assert!(!final_clamped.has_more);
    assert_eq!(final_clamped.next_offset, None);
    assert_eq!(final_clamped.next_cursor, None);
}

#[test]
fn cursor_handles_missing_last_oid_past_total_and_unborn_repo() {
    let (dir, repo, _tip) = create_linear_repo(10);
    let opened = open_repository_at(dir.path()).expect("open");
    let cache_dir = TempDir::new().expect("cache dir");
    let cache = SqliteCache::new(cache_dir.path().join("edge.sqlite"));

    let p1 = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(5),
            ..HistoryOptions::default()
        },
    )
    .expect("p1");
    let base_cursor =
        HistoryCursor::decode(p1.next_cursor.as_deref().expect("cursor")).expect("decode");

    // 1. next_offset > 0 && last_oid.is_none() -> auto-invalidate cleanly without caching
    let mut no_last_oid = base_cursor.clone();
    no_last_oid.last_oid = None;
    let no_last_tok = no_last_oid.encode().expect("encode no_last_oid");
    let no_last_res = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(5),
            cursor: Some(no_last_tok),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("no last_oid falls back cleanly");
    assert!(no_last_res.cursor_stale);
    assert_eq!(no_last_res.offset, 0);
    assert_eq!(no_last_res.commits, p1.commits);
    assert_eq!(no_last_res.cache_hit, Some(false));
    assert_eq!(
        cache.status_for_repository(dir.path()).history_entry_count,
        0
    );

    // 2. next_offset > total_commits -> CursorMismatch fallback to offset 0 without caching
    let mut past_total = base_cursor.clone();
    past_total.next_offset = 50;
    let past_total_tok = past_total.encode().expect("encode past_total");
    let past_total_res = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(5),
            cursor: Some(past_total_tok),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("past_total falls back cleanly");
    assert!(past_total_res.cursor_stale);
    assert_eq!(past_total_res.offset, 0);
    assert_eq!(past_total_res.commits, p1.commits);
    assert_eq!(past_total_res.cache_hit, Some(false));
    assert_eq!(
        cache.status_for_repository(dir.path()).history_entry_count,
        0
    );

    // 3. Unborn / empty repo cursor -> empty response with cursor_stale = true and offset = 0
    let empty_dir = TempDir::new().expect("empty dir");
    let empty_repo = Repository::init(empty_dir.path()).expect("init empty");
    empty_repo
        .set_head("refs/heads/main")
        .expect("set unborn head");
    let empty_opened = open_repository_at(empty_dir.path()).expect("open empty");
    let empty_fp = compute_repository_fingerprint(&empty_repo).expect("empty fp");

    let mut empty_cursor = base_cursor;
    empty_cursor.fingerprint = empty_fp;
    empty_cursor.next_offset = 5;
    let empty_tok = empty_cursor.encode().expect("encode empty cursor");

    let empty_res = read_commit_history_cached(
        &empty_opened,
        &HistoryOptions {
            limit: Some(5),
            cursor: Some(empty_tok),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("unborn repo cursor");
    assert!(empty_res.is_empty);
    assert!(empty_res.commits.is_empty());
    assert_eq!(empty_res.offset, 0);
    assert!(empty_res.cursor_stale);
    assert!(!empty_res.has_more);
    assert_eq!(empty_res.next_cursor, None);
    assert_eq!(
        cache
            .status_for_repository(empty_dir.path())
            .history_entry_count,
        0
    );
}

#[test]
fn malformed_cursor_token_variants_are_rejected() {
    let (_dir, repo, _tip) = create_linear_repo(5);
    let p1 = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(2),
            ..HistoryOptions::default()
        },
    )
    .expect("p1");
    let valid_token = p1.next_cursor.expect("cursor");
    let valid_cursor = HistoryCursor::decode(&valid_token).expect("decode valid");

    // Encode invalid payloads directly via HistoryCursor::encode
    for invalid in [
        HistoryCursor {
            version: 0,
            ..valid_cursor.clone()
        },
        HistoryCursor {
            version: 2,
            ..valid_cursor.clone()
        },
        HistoryCursor {
            fingerprint: "   ".to_string(),
            ..valid_cursor.clone()
        },
        HistoryCursor {
            scope_hash: "".to_string(),
            ..valid_cursor.clone()
        },
    ] {
        let err = invalid.encode().expect_err("encode invalid cursor");
        assert_eq!(err.code(), ErrorCode::UnsupportedRepositoryState);
    }

    // Raw JSON tokens bypassing encode() validation
    let bad_version_json = serde_json::to_vec(&HistoryCursor {
        version: 2,
        ..valid_cursor.clone()
    })
    .expect("json");
    let empty_fp_json = serde_json::to_vec(&HistoryCursor {
        fingerprint: "  ".to_string(),
        ..valid_cursor.clone()
    })
    .expect("json");
    let empty_scope_json = serde_json::to_vec(&HistoryCursor {
        scope_hash: "".to_string(),
        ..valid_cursor.clone()
    })
    .expect("json");

    let bad_version_tok = format!("rlc1:{}", encode_raw_base64_url(&bad_version_json));
    let empty_fp_tok = format!("rlc1:{}", encode_raw_base64_url(&empty_fp_json));
    let empty_scope_tok = format!("rlc1:{}", encode_raw_base64_url(&empty_scope_json));
    let padded_tok = format!("rlc1:{}=", encode_raw_base64_url(b"{}"));

    // Non-canonical trailing bits:
    // - 2-char base64url remainder (`len % 4 == 2`) with non-zero lower 4 bits (`v1 & 0x0f != 0`)
    // - 3-char base64url remainder (`len % 4 == 3`) with non-zero lower 2 bits (`v2 & 0x03 != 0`)
    let non_canon_2char = "rlc1:ex".to_string(); // `[0x7b]` -> "ew"; 'x' sets bit 0
    let non_canon_3char = "rlc1:e31".to_string(); // `b"{}"` -> "e30"; '1' sets bit 0

    // Also construct a full valid JSON cursor whose base64url payload ends with 2 or 3 chars
    // and flip a trailing padding bit so JSON would still decode if non-canonical bits were ignored.
    let mut padded_json = serde_json::to_vec(&valid_cursor).expect("json");
    while padded_json.len() % 3 != 2 {
        padded_json.push(b' ');
    }
    let mut non_canon_full = format!("rlc1:{}", encode_raw_base64_url(&padded_json));
    let last_ch = non_canon_full.pop().expect("non empty");
    let flipped = if last_ch == 'A' { 'B' } else { 'A' };
    non_canon_full.push(flipped);

    for bad_token in [
        bad_version_tok,
        empty_fp_tok,
        empty_scope_tok,
        padded_tok,
        non_canon_2char,
        non_canon_3char,
        non_canon_full,
    ] {
        assert_eq!(
            HistoryCursor::decode(&bad_token)
                .expect_err("decode must fail")
                .code(),
            ErrorCode::UnsupportedRepositoryState,
            "token: {bad_token}"
        );
        assert_eq!(
            read_commit_history(
                &repo,
                &HistoryOptions {
                    cursor: Some(bad_token.clone()),
                    ..HistoryOptions::default()
                },
            )
            .expect_err("read_commit_history must reject malformed token")
            .code(),
            ErrorCode::UnsupportedRepositoryState
        );
    }
}

#[test]
fn cached_cursor_unifies_offset_skips_stale_writes_and_isolates_multiple_pages() {
    let (dir, _repo, commits) = create_multi_branch_repo();
    let opened = open_repository_at(dir.path()).expect("open");
    let cache_dir = TempDir::new().expect("cache dir");
    let cache = SqliteCache::new(cache_dir.path().join("cursor-cache.sqlite"));

    let full = read_commit_history(
        &opened.repo,
        &HistoryOptions {
            limit: Some(100),
            ..HistoryOptions::default()
        },
    )
    .expect("full");

    let p1 = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(5),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("p1");
    assert_eq!(p1.cache_hit, Some(false));
    assert_eq!(
        cache.status_for_repository(dir.path()).history_entry_count,
        1
    );
    let p1_token = p1.next_cursor.clone().expect("p1 cursor");

    // 1. Stale cursor from scope_hash changes & last_oid mismatch does NOT persist to SQLite cache
    let stale_cache_dir = TempDir::new().expect("stale cache dir");
    let stale_cache = SqliteCache::new(stale_cache_dir.path().join("stale-non-persist.sqlite"));

    for stale_opts in [
        HistoryOptions {
            limit: Some(5),
            cursor: Some(p1_token.clone()),
            reference_filter: Some("refs/heads/main".to_string()),
            ..HistoryOptions::default()
        },
        HistoryOptions {
            limit: Some(5),
            cursor: Some(p1_token.clone()),
            include_remote_branches: false,
            ..HistoryOptions::default()
        },
        HistoryOptions {
            limit: Some(5),
            cursor: Some(p1_token.clone()),
            include_tags: false,
            ..HistoryOptions::default()
        },
    ] {
        let res = read_commit_history_cached(&opened, &stale_opts, &stale_cache)
            .expect("stale scope fallback");
        assert!(res.cursor_stale);
        assert_eq!(res.cache_hit, Some(false));
        assert_eq!(
            stale_cache
                .status_for_repository(dir.path())
                .history_entry_count,
            0
        );
    }

    let mut tampered = HistoryCursor::decode(&p1_token).expect("decode");
    tampered.last_oid = Some(commits[0].to_string());
    let tampered_res = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(5),
            cursor: Some(tampered.encode().expect("encode")),
            ..HistoryOptions::default()
        },
        &stale_cache,
    )
    .expect("tampered last_oid fallback");
    assert!(tampered_res.cursor_stale);
    assert_eq!(tampered_res.cache_hit, Some(false));
    assert_eq!(
        stale_cache
            .status_for_repository(dir.path())
            .history_entry_count,
        0
    );

    // 2. Offset + cursor validation & cache-key unification:
    //    `offset >= MAX_HISTORY_LIMIT` without cursor (or whitespace cursor) fails, while
    //    `{ offset: Some(n), cursor: Some(tok) }` shares one cache key with `{ offset: None, cursor: Some(tok) }`.
    for whitespace_or_none in [None, Some("   ".to_string())] {
        let err = read_commit_history_cached(
            &opened,
            &HistoryOptions {
                limit: Some(5),
                offset: Some(MAX_HISTORY_LIMIT),
                cursor: whitespace_or_none,
                ..HistoryOptions::default()
            },
            &cache,
        )
        .expect_err("offset >= 50k without cursor must fail");
        assert_eq!(err.code(), ErrorCode::HistoryLimitReached);
    }

    let p2 = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(5),
            cursor: Some(p1_token.clone()),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("p2 miss");
    assert_eq!(p2.cache_hit, Some(false));
    assert_eq!(
        cache.status_for_repository(dir.path()).history_entry_count,
        2
    );

    for extra_offset in [Some(5), Some(MAX_HISTORY_LIMIT + 42)] {
        let p2_unified = read_commit_history_cached(
            &opened,
            &HistoryOptions {
                limit: Some(5),
                offset: extra_offset,
                cursor: Some(p1_token.clone()),
                ..HistoryOptions::default()
            },
            &cache,
        )
        .expect("cursor with arbitrary offset hits unified cache key");
        assert_eq!(p2_unified.cache_hit, Some(true));
        assert_eq!(p2_unified.commits, p2.commits);
        assert_eq!(
            cache.status_for_repository(dir.path()).history_entry_count,
            2
        );
    }

    // 3. Multi-page (>page-2) cache isolation across all 4 pages
    let p3 = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(5),
            cursor: p2.next_cursor.clone(),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("p3 miss");
    assert_eq!(p3.cache_hit, Some(false));
    assert_eq!(
        cache.status_for_repository(dir.path()).history_entry_count,
        3
    );

    let p4 = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(5),
            cursor: p3.next_cursor.clone(),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("p4 miss");
    assert_eq!(p4.cache_hit, Some(false));
    assert!(!p4.has_more);
    assert_eq!(p4.next_cursor, None);
    assert_eq!(
        cache.status_for_repository(dir.path()).history_entry_count,
        4
    );

    // Re-read all 4 pages: every page hits cache independently with zero entry duplication
    let p1_hit = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(5),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("p1 hit");
    let p2_hit = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(5),
            cursor: Some(p1_token),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("p2 hit");
    let p3_hit = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(5),
            cursor: p2.next_cursor.clone(),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("p3 hit");
    let p4_hit = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(5),
            cursor: p3.next_cursor.clone(),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect("p4 hit");

    for hit in [&p1_hit, &p2_hit, &p3_hit, &p4_hit] {
        assert_eq!(hit.cache_hit, Some(true));
    }
    assert_eq!(
        cache.status_for_repository(dir.path()).history_entry_count,
        4
    );

    let reassembled: Vec<String> = [p1_hit, p2_hit, p3_hit, p4_hit]
        .into_iter()
        .flat_map(|p| p.commits.into_iter().map(|c| c.oid))
        .collect();
    let expected: Vec<String> = full.commits.into_iter().map(|c| c.oid).collect();
    assert_eq!(reassembled, expected);
}

#[test]
fn summarize_repository_and_cached_with_control_support_cancellation() {
    let (dir, _repo, _tip) = create_linear_repo(150);
    let opened = open_repository_at(dir.path()).expect("open");
    let opts = HistoryOptions {
        limit: Some(150),
        offset: Some(10),
        cursor: Some("rlc1:ignored-by-summary".to_string()),
        ..HistoryOptions::default()
    };

    // 1. Live summarize_repository_with_control: pre-cancelled & mid-traversal cancelled
    let pre_cancel = CancellationFlag::new();
    pre_cancel.cancel();
    let pre_err = summarize_repository_with_control(&opened, &opts, Some(&pre_cancel), None)
        .expect_err("pre-cancelled summarize");
    assert_eq!(pre_err.code(), ErrorCode::OperationCancelled);

    let mid_cancel = CancellationFlag::new();
    let mid_cancel_cb = mid_cancel.clone();
    let mid_err = summarize_repository_with_control(
        &opened,
        &opts,
        Some(&mid_cancel),
        Some(&move |p| {
            if p.stage == OperationStage::TraversingHistory && p.processed >= 64 {
                mid_cancel_cb.cancel();
            }
        }),
    )
    .expect_err("mid-traversal summarize cancel");
    assert_eq!(mid_err.code(), ErrorCode::OperationCancelled);

    // Uncancelled clears offset and cursor cleanly
    let live_summary =
        summarize_repository_with_control(&opened, &opts, None, None).expect("live summary");
    assert_eq!(live_summary.visible_commit_count, 150);

    // 2. Cached summarize_repository_cached_with_control: mid-traversal & WritingCache cancel
    let cache_dir = TempDir::new().expect("cache dir");
    let db_path = cache_dir.path().join("summary-cancel.sqlite");
    let cache = SqliteCache::new(&db_path);

    let cached_mid_cancel = CancellationFlag::new();
    let cached_mid_cb = cached_mid_cancel.clone();
    let cached_mid_err = summarize_repository_cached_with_control(
        &opened,
        &opts,
        &cache,
        Some(&cached_mid_cancel),
        Some(&move |p| {
            if p.stage == OperationStage::TraversingHistory && p.processed >= 64 {
                cached_mid_cb.cancel();
            }
        }),
    )
    .expect_err("cached summarize mid-traversal cancel");
    assert_eq!(cached_mid_err.code(), ErrorCode::OperationCancelled);

    let cached_write_cancel = CancellationFlag::new();
    let cached_write_cb = cached_write_cancel.clone();
    let cached_write_err = summarize_repository_cached_with_control(
        &opened,
        &opts,
        &cache,
        Some(&cached_write_cancel),
        Some(&move |p| {
            if p.stage == OperationStage::WritingCache {
                cached_write_cb.cancel();
            }
        }),
    )
    .expect_err("cached summarize WritingCache cancel");
    assert_eq!(cached_write_err.code(), ErrorCode::OperationCancelled);

    assert_eq!(
        cache.status_for_repository(dir.path()).history_entry_count,
        0
    );
    {
        let conn = Connection::open(&db_path).expect("open sqlite");
        let completed: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM indexing_runs WHERE status = 'completed'",
                [],
                |row| row.get(0),
            )
            .expect("query completed");
        let cancelled: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM indexing_runs WHERE status = 'cancelled'",
                [],
                |row| row.get(0),
            )
            .expect("query cancelled");
        assert_eq!(completed, 0);
        assert_eq!(cancelled, 2);
    }

    // Subsequent uncancelled call succeeds and populates cache
    let cached_summary =
        summarize_repository_cached_with_control(&opened, &opts, &cache, None, None)
            .expect("uncancelled cached summary");
    assert_eq!(cached_summary, live_summary);
    assert_eq!(
        cache.status_for_repository(dir.path()).history_entry_count,
        1
    );
}

#[test]
fn sqlite_cancel_propagation_across_corrupt_heal_budget_open_error_and_redaction() {
    let (dir, _repo, _tip) = create_linear_repo(10);
    let opened = open_repository_at(dir.path()).expect("open");
    let cache_dir = TempDir::new().expect("cache dir");

    // 1. Corrupt DB + bypass_cache + cancel during WritingCache -> heals/quarantines and cancels
    let corrupt_db = cache_dir.path().join("corrupt-cancel.sqlite");
    std::fs::write(&corrupt_db, b"not a valid sqlite file").expect("write corrupt");
    let corrupt_cache = SqliteCache::new(&corrupt_db);
    let cancel_corrupt = CancellationFlag::new();
    let cancel_corrupt_cb = cancel_corrupt.clone();
    let corrupt_err = read_commit_history_cached_with_control(
        &opened,
        &HistoryOptions {
            bypass_cache: true,
            ..HistoryOptions::default()
        },
        &corrupt_cache,
        Some(&cancel_corrupt),
        Some(&move |p| {
            if p.stage == OperationStage::WritingCache {
                cancel_corrupt_cb.cancel();
            }
        }),
    )
    .expect_err("corrupt heal cancel must return OperationCancelled");
    assert_eq!(corrupt_err.code(), ErrorCode::OperationCancelled);

    let quarantined = std::fs::read_dir(cache_dir.path())
        .expect("read dir")
        .filter_map(Result::ok)
        .any(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("corrupt-cancel.sqlite.corrupt-")
        });
    assert!(quarantined, "expected corrupt DB to be quarantined");
    assert_eq!(
        corrupt_cache
            .status_for_repository(dir.path())
            .history_entry_count,
        0
    );

    // 2. SkippedBudget path + cancel during WritingCache -> returns OperationCancelled
    let budget_db = cache_dir.path().join("budget-cancel.sqlite");
    let budget_cache = SqliteCache::with_limits(&budget_db, 16, 16);
    let cancel_budget = CancellationFlag::new();
    let cancel_budget_cb = cancel_budget.clone();
    let budget_err = read_commit_history_cached_with_control(
        &opened,
        &HistoryOptions::default(),
        &budget_cache,
        Some(&cancel_budget),
        Some(&move |p| {
            if p.stage == OperationStage::WritingCache {
                cancel_budget_cb.cancel();
            }
        }),
    )
    .expect_err("SkippedBudget with cancel must return OperationCancelled");
    assert_eq!(budget_err.code(), ErrorCode::OperationCancelled);

    // 3. open_rw_and_ensure_schema error (parent is regular file) + cancel -> OperationCancelled
    let file_blocker = cache_dir.path().join("blocker.txt");
    std::fs::write(&file_blocker, b"blocker").expect("write blocker");
    let blocked_db = file_blocker.join("blocked.sqlite");
    let blocked_cache = SqliteCache::new(&blocked_db);
    let cancel_blocked = CancellationFlag::new();
    let cancel_blocked_cb = cancel_blocked.clone();
    let blocked_err = read_commit_history_cached_with_control(
        &opened,
        &HistoryOptions::default(),
        &blocked_cache,
        Some(&cancel_blocked),
        Some(&move |p| {
            if p.stage == OperationStage::WritingCache {
                cancel_blocked_cb.cancel();
            }
        }),
    )
    .expect_err("open_rw error with cancel must return OperationCancelled");
    assert_eq!(blocked_err.code(), ErrorCode::OperationCancelled);

    // 4. Quoted, delimited, UNC, and custom repo_path redaction in record_cancelled_run
    let redact_db = cache_dir.path().join("redact.sqlite");
    let redact_cache = SqliteCache::new(&redact_db);
    let fp = compute_repository_fingerprint(&opened.repo).expect("fp");
    let custom_repo = std::path::Path::new("/opt/private/my repo");
    let summary_with_paths = concat!(
        r#"Cancelled at /opt/private/my repo and "C:\Secret\Project\repo" "#,
        r#"and 'D:/Other/Work', [\\fileserver\shares\repo], ("\\nas01\team\repo"); "#,
        r#"<\\?\E:\Ext\Repo> "/users/alice/code" '/home/bob/src' (`/tmp/scratch`) (/var/db/x)"#
    );
    redact_cache.record_cancelled_run(
        custom_repo,
        "custom-repo",
        "history",
        &fp,
        Some(summary_with_paths),
    );

    let conn = Connection::open(&redact_db).expect("open redact db");
    let stored_summary: String = conn
        .query_row(
            "SELECT error_summary FROM indexing_runs WHERE status = 'cancelled'",
            [],
            |row| row.get(0),
        )
        .expect("query stored summary");
    for leak in [
        "/opt/private/my repo",
        "Secret",
        "Other",
        "fileserver",
        "nas01",
        "Ext",
        "alice",
        "bob",
        "/tmp/",
        "/var/",
    ] {
        assert!(
            !stored_summary.contains(leak),
            "expected `{leak}` to be redacted in `{stored_summary}`"
        );
    }
    assert!(stored_summary.contains("<repo-path>"));
    assert!(stored_summary.contains("<path>"));
}
