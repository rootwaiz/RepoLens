use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

use git2::{Oid, Repository, Signature, Time};
use repolens_core::{
    build_commit_graph_cached, compute_contributor_analytics_cached,
    compute_repository_fingerprint, open_repository_at, read_commit_history,
    read_commit_history_cached, summarize_repository, summarize_repository_cached,
    AnalyticsOptions, CacheEntrySource, ErrorCode, HeadState, HistoryOptions, SqliteCache,
    CACHE_SCHEMA_VERSION, DEFAULT_HISTORY_LIMIT, MAX_HISTORY_LIMIT,
};
use rusqlite::{Connection, TransactionBehavior};
use tempfile::TempDir;

fn make_sig(name: &str, email: &str, seconds: i64) -> Signature<'static> {
    Signature::new(name, email, &Time::new(seconds, 0)).expect("valid signature")
}

fn commit_files(
    repo: &Repository,
    files: &[(&str, &[u8])],
    message: &str,
    parents: &[Oid],
    author: (&str, &str, i64),
) -> Oid {
    if let Some(workdir) = repo.workdir() {
        let mut index = repo.index().expect("index");
        for (rel_path, bytes) in files {
            let full_path = workdir.join(rel_path);
            if let Some(parent) = full_path.parent() {
                fs::create_dir_all(parent).expect("create parent dir");
            }
            fs::write(&full_path, bytes).expect("write worktree file");
            index.add_path(Path::new(rel_path)).expect("add to index");
        }
        let tree_oid = index.write_tree().expect("write tree from index");
        let tree = repo.find_tree(tree_oid).expect("find tree");

        let parent_commits: Vec<git2::Commit<'_>> = parents
            .iter()
            .map(|oid| repo.find_commit(*oid).expect("find parent"))
            .collect();
        let parent_refs: Vec<&git2::Commit<'_>> = parent_commits.iter().collect();

        let sig = make_sig(author.0, author.1, author.2);
        return repo
            .commit(None, &sig, &sig, message, &tree, &parent_refs)
            .expect("create commit");
    }

    let mut tb = repo.treebuilder(None).expect("treebuilder");
    for (rel_path, bytes) in files {
        let blob = repo.blob(bytes).expect("blob");
        tb.insert(*rel_path, blob, 0o100644).expect("insert blob");
    }
    let tree_oid = tb.write().expect("write tree");
    let tree = repo.find_tree(tree_oid).expect("find tree");

    let parent_commits: Vec<git2::Commit<'_>> = parents
        .iter()
        .map(|oid| repo.find_commit(*oid).expect("find parent"))
        .collect();
    let parent_refs: Vec<&git2::Commit<'_>> = parent_commits.iter().collect();

    let sig = make_sig(author.0, author.1, author.2);
    repo.commit(None, &sig, &sig, message, &tree, &parent_refs)
        .expect("create commit")
}

fn create_sample_repo() -> (TempDir, Repository, Vec<Oid>) {
    let dir = TempDir::new().expect("tempdir");
    let (repo, commits) = init_sample_repo_at(dir.path());
    (dir, repo, commits)
}

fn init_sample_repo_at(path: &Path) -> (Repository, Vec<Oid>) {
    let repo = Repository::init(path).expect("init repo");
    let c1 = commit_files(
        &repo,
        &[("README.md", b"# RepoLens\nline 2\n")],
        "Initial commit",
        &[],
        ("Alice", "alice@example.com", 1_700_000_000),
    );
    let c2 = commit_files(
        &repo,
        &[
            ("README.md", b"# RepoLens\nline 2\nline 3\n"),
            ("src/lib.rs", b"pub fn hello() {}\n"),
        ],
        "Add lib module",
        &[c1],
        ("Bob", "bob@example.com", 1_700_001_000),
    );
    let c3 = commit_files(
        &repo,
        &[
            ("README.md", b"# RepoLens\nline 2\nline 3\n"),
            ("src/lib.rs", b"pub fn hello() -> usize { 42 }\n"),
        ],
        "Return 42",
        &[c2],
        ("Alice", "alice@example.com", 1_700_002_000),
    );

    repo.reference("refs/heads/main", c3, true, "main")
        .expect("main branch");
    repo.set_head("refs/heads/main").expect("set HEAD");

    (repo, vec![c1, c2, c3])
}

fn collect_relative_paths(root: &Path) -> BTreeSet<PathBuf> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeSet<PathBuf>) {
        let entries = fs::read_dir(dir).expect("read_dir");
        for entry in entries {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            let rel = path.strip_prefix(base).expect("strip prefix").to_path_buf();
            out.insert(rel);
            if entry.file_type().expect("file_type").is_dir() {
                walk(base, &path, out);
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(root, root, &mut out);
    out
}

#[test]
fn caches_history_summary_graph_and_analytics_across_sessions_and_creates_zero_repo_files() {
    let (repo_dir, _repo, _commits) = create_sample_repo();
    let cache_dir = TempDir::new().expect("cache dir");
    let db_path = cache_dir
        .path()
        .join("nested")
        .join("repolens-cache.sqlite");

    let before_repo_tree = collect_relative_paths(repo_dir.path());

    let opened = open_repository_at(repo_dir.path()).expect("open repo");
    let cache_session_1 = SqliteCache::new(&db_path);
    assert_eq!(cache_session_1.db_path(), db_path.as_path());
    assert!(!SqliteCache::sqlite_version().is_empty());

    let hist_opts = HistoryOptions::default();

    // 1. First read misses and populates SQLite cache.
    let hist_miss =
        read_commit_history_cached(&opened, &hist_opts, &cache_session_1).expect("hist miss");
    assert_eq!(hist_miss.cache_hit, Some(false));
    assert_eq!(hist_miss.visible_commit_count, 3);

    let live_hist = read_commit_history(&opened.repo, &hist_opts).expect("live hist");
    assert_eq!(hist_miss.commits, live_hist.commits);
    assert_eq!(hist_miss.references, live_hist.references);

    let status_after_miss = cache_session_1.status_for_repository(repo_dir.path());
    assert!(status_after_miss.cache_available);
    assert_eq!(status_after_miss.schema_version, CACHE_SCHEMA_VERSION);
    assert!(status_after_miss.repository_cached);
    assert_eq!(status_after_miss.history_entry_count, 1);
    assert_eq!(status_after_miss.analytics_entry_count, 0);
    assert_eq!(
        status_after_miss.last_history_source,
        Some(CacheEntrySource::Live)
    );
    assert_eq!(status_after_miss.last_error, None);

    // 2. Second read hits in the same session.
    let hist_hit =
        read_commit_history_cached(&opened, &hist_opts, &cache_session_1).expect("hist hit");
    assert_eq!(hist_hit.cache_hit, Some(true));
    assert_eq!(hist_hit.commits, live_hist.commits);

    // 3. Summary & Graph wrappers reuse cached history and preserve cache_hit.
    let summary =
        summarize_repository_cached(&opened, &hist_opts, &cache_session_1).expect("cached summary");
    let live_summary = summarize_repository(&opened, &hist_opts).expect("live summary");
    assert_eq!(summary, live_summary);
    let summary_with_offset = summarize_repository_cached(
        &opened,
        &HistoryOptions {
            offset: Some(2),
            ..hist_opts.clone()
        },
        &cache_session_1,
    )
    .expect("cached summary resets offset");
    assert_eq!(summary_with_offset, live_summary);

    let graph =
        build_commit_graph_cached(&opened, &hist_opts, &cache_session_1).expect("cached graph");
    assert_eq!(graph.cache_hit, Some(true));
    assert_eq!(graph.visible_commit_count, 3);

    // 4. Analytics wrapper misses then hits.
    let analytics_opts = AnalyticsOptions::default();
    let analytics_miss =
        compute_contributor_analytics_cached(&opened, Some(&analytics_opts), &cache_session_1)
            .expect("analytics miss");
    assert_eq!(analytics_miss.cache_hit, Some(false));
    assert_eq!(analytics_miss.total_commits_analyzed, 3);

    let analytics_hit =
        compute_contributor_analytics_cached(&opened, Some(&analytics_opts), &cache_session_1)
            .expect("analytics hit");
    assert_eq!(analytics_hit.cache_hit, Some(true));
    assert_eq!(analytics_hit.contributors, analytics_miss.contributors);
    assert_eq!(analytics_hit.cadence, analytics_miss.cadence);
    assert_eq!(analytics_hit.hotspots, analytics_miss.hotspots);

    let status_after_hits = cache_session_1.status_for_repository(repo_dir.path());
    assert_eq!(
        status_after_hits.last_history_source,
        Some(CacheEntrySource::SqliteCache)
    );
    assert_eq!(
        status_after_hits.last_analytics_source,
        Some(CacheEntrySource::SqliteCache)
    );
    assert_eq!(status_after_hits.history_entry_count, 1);
    assert_eq!(status_after_hits.analytics_entry_count, 1);
    assert_eq!(status_after_hits.total_cache_entries, 2);
    assert!(status_after_hits.last_cached_at.is_some());

    // 5. Cross-session persistence across a brand-new SqliteCache::new and OpenedRepository.
    drop(cache_session_1);
    drop(opened);

    let opened_2 = open_repository_at(repo_dir.path()).expect("reopen repo");
    let cache_session_2 = SqliteCache::new(&db_path);

    let hist_cross =
        read_commit_history_cached(&opened_2, &hist_opts, &cache_session_2).expect("cross hist");
    assert_eq!(hist_cross.cache_hit, Some(true));
    assert_eq!(hist_cross.commits, live_hist.commits);

    let graph_cross =
        build_commit_graph_cached(&opened_2, &hist_opts, &cache_session_2).expect("cross graph");
    assert_eq!(graph_cross.cache_hit, Some(true));

    let analytics_cross =
        compute_contributor_analytics_cached(&opened_2, Some(&analytics_opts), &cache_session_2)
            .expect("cross analytics");
    assert_eq!(analytics_cross.cache_hit, Some(true));

    // 6. Verify ZERO files or directories were created inside the Git repository.
    let after_repo_tree = collect_relative_paths(repo_dir.path());
    assert_eq!(before_repo_tree, after_repo_tree);
}

#[test]
fn invalidates_on_commit_branch_tag_head_shallow_and_options_changes() {
    let (repo_dir, repo, commits) = create_sample_repo();
    let cache_dir = TempDir::new().expect("cache dir");
    let db_path = cache_dir.path().join("cache.sqlite");
    let cache = SqliteCache::new(&db_path);
    let opened = open_repository_at(repo_dir.path()).expect("open");
    let opts = HistoryOptions::default();

    // Warm both history and analytics caches.
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("warm hist")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        compute_contributor_analytics_cached(&opened, None, &cache)
            .expect("warm analytics")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("hit hist")
            .cache_hit,
        Some(true)
    );

    // 1. New commit advancing main invalidates fingerprint and prunes stale rows.
    let c4 = commit_files(
        &repo,
        &[("extra.txt", b"new commit\n")],
        "Fourth commit",
        &[commits[2]],
        ("Bob", "bob@example.com", 1_700_003_000),
    );
    repo.reference("refs/heads/main", c4, true, "advance main")
        .expect("advance main");

    let after_commit =
        read_commit_history_cached(&opened, &opts, &cache).expect("miss after commit");
    assert_eq!(after_commit.cache_hit, Some(false));
    assert_eq!(after_commit.visible_commit_count, 4);
    let status = cache.status_for_repository(repo_dir.path());
    // Stale fingerprint analytics + old history were pruned when writing new fingerprint!
    assert_eq!(status.history_entry_count, 1);
    assert_eq!(status.analytics_entry_count, 0);

    // 2. Branch creation / movement without changing HEAD invalidates fingerprint.
    repo.reference("refs/heads/side", commits[1], true, "create side branch")
        .expect("side branch");
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("miss after side branch")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("hit after side branch")
            .cache_hit,
        Some(true)
    );

    // 3. Updating an annotated tag pointing to the SAME commit invalidates fingerprint!
    let c4_obj = repo.find_commit(c4).expect("find c4");
    let tag_sig_1 = make_sig("Tagger", "tag@example.com", 1_700_004_000);
    repo.tag("v0.2.0", c4_obj.as_object(), &tag_sig_1, "First tag", false)
        .expect("create annotated tag");
    let fp_tag_1 = compute_repository_fingerprint(&opened.repo).expect("fp tag 1");
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("miss on new tag")
            .cache_hit,
        Some(false)
    );

    let tag_sig_2 = make_sig("Tagger", "tag@example.com", 1_700_004_050);
    repo.tag(
        "v0.2.0",
        c4_obj.as_object(),
        &tag_sig_2,
        "Updated tag message",
        true,
    )
    .expect("force-update annotated tag");
    let fp_tag_2 = compute_repository_fingerprint(&opened.repo).expect("fp tag 2");
    assert_ne!(
        fp_tag_1, fp_tag_2,
        "updating annotated tag object must change fingerprint even for same commit"
    );
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("miss on annotated tag update")
            .cache_hit,
        Some(false)
    );

    // 4. HEAD switch between two branches at the SAME commit OID invalidates fingerprint & updates decorations.
    repo.reference("refs/heads/alias", c4, true, "alias at c4")
        .expect("alias branch");
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("warm alias")
            .cache_hit,
        Some(false)
    );
    repo.set_head("refs/heads/alias")
        .expect("switch HEAD to alias");
    let after_head_switch =
        read_commit_history_cached(&opened, &opts, &cache).expect("miss on head switch");
    assert_eq!(after_head_switch.cache_hit, Some(false));
    assert_eq!(
        after_head_switch.references.head,
        HeadState::Attached {
            full_name: "refs/heads/alias".to_string(),
            shorthand: "alias".to_string(),
            oid: c4.to_string(),
        }
    );

    // Detaching HEAD at the same OID also invalidates fingerprint.
    repo.set_head_detached(c4).expect("detach HEAD");
    let after_detach =
        read_commit_history_cached(&opened, &opts, &cache).expect("miss on detached HEAD");
    assert_eq!(after_detach.cache_hit, Some(false));
    assert_eq!(
        after_detach.references.head,
        HeadState::Detached {
            oid: c4.to_string()
        }
    );

    // 5. Changing `.git/shallow` invalidates fingerprint!
    let fp_before_shallow = compute_repository_fingerprint(&opened.repo).expect("fp before");
    let shallow_file = repo.path().join("shallow");
    fs::write(&shallow_file, format!("{}\n", commits[0])).expect("write shallow");
    let fp_after_shallow_1 = compute_repository_fingerprint(&opened.repo).expect("fp shallow 1");
    assert_ne!(fp_before_shallow, fp_after_shallow_1);
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("miss after shallow add")
            .cache_hit,
        Some(false)
    );

    fs::write(&shallow_file, format!("{}\n", commits[1])).expect("modify shallow");
    let fp_after_shallow_2 = compute_repository_fingerprint(&opened.repo).expect("fp shallow 2");
    assert_ne!(fp_after_shallow_1, fp_after_shallow_2);
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("miss after shallow edit")
            .cache_hit,
        Some(false)
    );

    fs::remove_file(&shallow_file).expect("remove shallow");
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("miss after shallow delete")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("hit after shallow delete")
            .cache_hit,
        Some(true)
    );

    // 6. Query option changes create separate cache entries without clobbering existing ones.
    let opts_limit_2 = HistoryOptions {
        limit: Some(2),
        ..HistoryOptions::default()
    };
    assert_eq!(
        read_commit_history_cached(&opened, &opts_limit_2, &cache)
            .expect("miss limit 2")
            .cache_hit,
        Some(false)
    );
    let opts_offset_1 = HistoryOptions {
        limit: Some(2),
        offset: Some(1),
        ..HistoryOptions::default()
    };
    assert_eq!(
        read_commit_history_cached(&opened, &opts_offset_1, &cache)
            .expect("miss offset 1")
            .cache_hit,
        Some(false)
    );
    let opts_no_tags = HistoryOptions {
        include_tags: false,
        ..HistoryOptions::default()
    };
    assert_eq!(
        read_commit_history_cached(&opened, &opts_no_tags, &cache)
            .expect("miss no tags")
            .cache_hit,
        Some(false)
    );
    let opts_ref_main = HistoryOptions {
        reference_filter: Some("refs/heads/main".to_string()),
        ..HistoryOptions::default()
    };
    assert_eq!(
        read_commit_history_cached(&opened, &opts_ref_main, &cache)
            .expect("miss ref main")
            .cache_hit,
        Some(false)
    );
    // Original default options entry is still cached!
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("still hit default opts")
            .cache_hit,
        Some(true)
    );
    // Normalized equivalent options hit the same default entry!
    let opts_equiv = HistoryOptions {
        limit: None,
        offset: Some(0),
        reference_filter: Some("   ".to_string()),
        ..HistoryOptions::default()
    };
    assert_eq!(
        read_commit_history_cached(&opened, &opts_equiv, &cache)
            .expect("normalized equiv hit")
            .cache_hit,
        Some(true)
    );

    // Analytics options changes create distinct entries too.
    let a_default = AnalyticsOptions::default();
    let a_no_lines = AnalyticsOptions {
        include_line_stats: false,
        ..AnalyticsOptions::default()
    };
    assert_eq!(
        compute_contributor_analytics_cached(&opened, Some(&a_default), &cache)
            .expect("a default miss")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        compute_contributor_analytics_cached(&opened, Some(&a_no_lines), &cache)
            .expect("a no_lines miss")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        compute_contributor_analytics_cached(&opened, Some(&a_default), &cache)
            .expect("a default hit")
            .cache_hit,
        Some(true)
    );

    // Verify invalid limits still match core error codes.
    let zero_err = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(0),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect_err("limit 0 rejected");
    assert_eq!(zero_err.code(), ErrorCode::UnsupportedRepositoryState);

    let max_err = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(MAX_HISTORY_LIMIT + 1),
            ..HistoryOptions::default()
        },
        &cache,
    )
    .expect_err("over max limit rejected");
    assert_eq!(max_err.code(), ErrorCode::HistoryLimitReached);

    assert_eq!(DEFAULT_HISTORY_LIMIT, 2_000);
}

#[test]
fn bypass_cache_refreshes_normal_entry_without_duplicating_rows() {
    let (repo_dir, _repo, _commits) = create_sample_repo();
    let cache_dir = TempDir::new().expect("cache dir");
    let cache = SqliteCache::new(cache_dir.path().join("cache.sqlite"));
    let opened = open_repository_at(repo_dir.path()).expect("open");

    let normal_opts = HistoryOptions::default();
    let bypass_opts = HistoryOptions {
        bypass_cache: true,
        ..HistoryOptions::default()
    };

    assert_eq!(
        read_commit_history_cached(&opened, &normal_opts, &cache)
            .expect("initial miss")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        read_commit_history_cached(&opened, &normal_opts, &cache)
            .expect("hit")
            .cache_hit,
        Some(true)
    );

    // Bypass skips reading cache, performs live read, and refreshes the SAME entry key.
    assert_eq!(
        read_commit_history_cached(&opened, &bypass_opts, &cache)
            .expect("bypass miss")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        read_commit_history_cached(&opened, &normal_opts, &cache)
            .expect("hit after bypass")
            .cache_hit,
        Some(true)
    );

    // Analytics bypass behaves identically.
    let a_normal = AnalyticsOptions::default();
    let a_bypass = AnalyticsOptions {
        bypass_cache: true,
        ..AnalyticsOptions::default()
    };
    assert_eq!(
        compute_contributor_analytics_cached(&opened, Some(&a_normal), &cache)
            .expect("a miss")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        compute_contributor_analytics_cached(&opened, Some(&a_bypass), &cache)
            .expect("a bypass")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        compute_contributor_analytics_cached(&opened, Some(&a_normal), &cache)
            .expect("a hit")
            .cache_hit,
        Some(true)
    );

    let status = cache.status_for_repository(repo_dir.path());
    assert_eq!(status.history_entry_count, 1);
    assert_eq!(status.analytics_entry_count, 1);
    assert_eq!(status.total_cache_entries, 2);
}

#[test]
fn clear_repository_clear_all_and_missing_db_behave_cleanly() {
    let (repo_a_dir, _, _) = create_sample_repo();
    let (repo_b_dir, _, _) = create_sample_repo();
    let cache_dir = TempDir::new().expect("cache dir");
    let db_path = cache_dir.path().join("cache.sqlite");
    let cache = SqliteCache::new(&db_path);

    // Missing DB returns cleanly without creating a file.
    let missing_status = cache.status_for_repository(repo_a_dir.path());
    assert!(missing_status.cache_available);
    assert!(!missing_status.repository_cached);
    assert_eq!(missing_status.total_cache_entries, 0);
    assert_eq!(missing_status.last_error, None);
    assert!(!db_path.exists());

    let clear_missing_repo = cache
        .clear_repository(repo_a_dir.path())
        .expect("clear missing repo");
    assert_eq!(clear_missing_repo.cleared_history_entries, 0);
    assert_eq!(clear_missing_repo.cleared_analytics_entries, 0);
    assert_eq!(clear_missing_repo.cleared_repositories, 0);
    assert!(!db_path.exists());

    let clear_missing_all = cache.clear_all().expect("clear missing all");
    assert_eq!(clear_missing_all.cleared_history_entries, 0);
    assert_eq!(clear_missing_all.cleared_analytics_entries, 0);
    assert_eq!(clear_missing_all.cleared_repositories, 0);
    assert!(!db_path.exists());

    // Populate both repos.
    let opened_a = open_repository_at(repo_a_dir.path()).expect("open a");
    let opened_b = open_repository_at(repo_b_dir.path()).expect("open b");
    let h_opts = HistoryOptions::default();

    assert_eq!(
        read_commit_history_cached(&opened_a, &h_opts, &cache)
            .expect("a hist")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        compute_contributor_analytics_cached(&opened_a, None, &cache)
            .expect("a analytics")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        read_commit_history_cached(&opened_b, &h_opts, &cache)
            .expect("b hist")
            .cache_hit,
        Some(false)
    );

    // Clear only repo_a; repo_b remains cached!
    let cleared_a = cache
        .clear_repository(repo_a_dir.path())
        .expect("clear repo a");
    assert_eq!(cleared_a.cleared_history_entries, 1);
    assert_eq!(cleared_a.cleared_analytics_entries, 1);
    assert_eq!(cleared_a.cleared_repositories, 1);
    assert!(!cleared_a.status.repository_cached);
    assert_eq!(cleared_a.status.total_cache_entries, 1);

    assert_eq!(
        read_commit_history_cached(&opened_b, &h_opts, &cache)
            .expect("b still hit")
            .cache_hit,
        Some(true)
    );
    assert_eq!(
        read_commit_history_cached(&opened_a, &h_opts, &cache)
            .expect("a re-missed")
            .cache_hit,
        Some(false)
    );

    // Clear all removes remaining entries across all repositories.
    let cleared_all = cache.clear_all().expect("clear all");
    assert_eq!(cleared_all.cleared_history_entries, 2);
    assert_eq!(cleared_all.cleared_analytics_entries, 0);
    assert_eq!(cleared_all.cleared_repositories, 2);
    assert_eq!(cleared_all.status.total_cache_entries, 0);
    assert_eq!(cleared_all.status.total_cache_bytes, 0);
}

#[test]
fn lru_eviction_enforces_entry_and_byte_budgets_and_cleans_orphans() {
    let (repo_a_dir, _, _) = create_sample_repo();
    let (repo_b_dir, _, _) = create_sample_repo();
    let cache_dir = TempDir::new().expect("cache dir");
    let db_path = cache_dir.path().join("lru.sqlite");

    // 1. Entry count budget (max 2 entries across all repos & tables).
    let cache = SqliteCache::with_limits(&db_path, 64 * 1024 * 1024, 2);
    let opened_a = open_repository_at(repo_a_dir.path()).expect("open a");
    let opened_b = open_repository_at(repo_b_dir.path()).expect("open b");

    let opts_1 = HistoryOptions {
        limit: Some(1),
        ..HistoryOptions::default()
    };
    let opts_2 = HistoryOptions {
        limit: Some(2),
        ..HistoryOptions::default()
    };

    read_commit_history_cached(&opened_a, &opts_1, &cache).expect("a opts_1");
    read_commit_history_cached(&opened_a, &opts_2, &cache).expect("a opts_2");

    // Age opts_2 explicitly in SQLite so LRU eviction deterministically targets opts_2 even within 1 second.
    {
        let conn = Connection::open(&db_path).expect("open db");
        conn.execute(
            "UPDATE history_cache SET last_accessed_at = 100 WHERE cache_key = ( \
                 SELECT cache_key FROM history_cache ORDER BY rowid DESC LIMIT 1 \
             )",
            [],
        )
        .expect("age opts_2");
    }

    // Inserting repo_b analytics as 3rd entry must evict oldest (opts_2) while keeping opts_1!
    compute_contributor_analytics_cached(&opened_b, None, &cache).expect("b analytics");

    let status_a = cache.status_for_repository(repo_a_dir.path());
    let status_b = cache.status_for_repository(repo_b_dir.path());
    assert_eq!(status_a.total_cache_entries, 2);
    assert_eq!(status_a.history_entry_count, 1);
    assert_eq!(status_b.analytics_entry_count, 1);

    // opts_1 is still a hit; opts_2 was evicted!
    assert_eq!(
        read_commit_history_cached(&opened_a, &opts_1, &cache)
            .expect("opts_1 still cached")
            .cache_hit,
        Some(true)
    );
    assert_eq!(
        read_commit_history_cached(&opened_a, &opts_2, &cache)
            .expect("opts_2 evicted")
            .cache_hit,
        Some(false)
    );

    // Verify zero orphaned rows in cache_repositories when all entries of a repo are evicted.
    let conn = Connection::open(&db_path).expect("open db");
    let orphan_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cache_repositories \
             WHERE NOT EXISTS (SELECT 1 FROM history_cache h WHERE h.repo_key = cache_repositories.repo_key) \
             AND NOT EXISTS (SELECT 1 FROM analytics_cache a WHERE a.repo_key = cache_repositories.repo_key)",
            [],
            |row| row.get(0),
        )
        .expect("query orphans");
    assert_eq!(orphan_count, 0);
    drop(conn);

    // 2. Byte budget enforcement.
    let single_size = status_a.repository_cache_bytes.max(1);
    let byte_db_path = cache_dir.path().join("bytes.sqlite");
    let byte_cache = SqliteCache::with_limits(&byte_db_path, single_size + 50, 100);

    read_commit_history_cached(&opened_a, &opts_1, &byte_cache).expect("byte 1");
    read_commit_history_cached(&opened_a, &opts_2, &byte_cache).expect("byte 2");
    let byte_status = byte_cache.status_for_repository(repo_a_dir.path());
    assert!(byte_status.total_cache_bytes <= single_size + 50);

    // 3. Entry larger than max_cache_bytes is skipped cleanly without failing or wiping smaller entry.
    let tiny_db_path = cache_dir.path().join("tiny.sqlite");
    let tiny_cache = SqliteCache::with_limits(&tiny_db_path, 32, 10);
    let res = read_commit_history_cached(&opened_a, &HistoryOptions::default(), &tiny_cache)
        .expect("oversized entry degrades cleanly");
    assert_eq!(res.cache_hit, Some(false));
    assert_eq!(
        tiny_cache
            .status_for_repository(repo_a_dir.path())
            .total_cache_entries,
        0
    );
}

#[test]
fn degrades_gracefully_on_corrupt_db_bad_json_unwritable_path_and_lock_timeout() {
    let (repo_dir, _repo, _commits) = create_sample_repo();
    let opened = open_repository_at(repo_dir.path()).expect("open");
    let opts = HistoryOptions::default();

    // 1. Corrupt DB file: status reports unavailable, cached read falls back to live git2,
    // quarantines corrupt file, heals DB, and sanitizes paths out of last_error.
    let corrupt_dir = TempDir::new().expect("corrupt dir");
    let corrupt_db = corrupt_dir.path().join("corrupt.sqlite");
    fs::write(&corrupt_db, b"this is definitely not a sqlite database").expect("write corrupt");

    let corrupt_cache = SqliteCache::new(&corrupt_db);
    let bad_status = corrupt_cache.status_for_repository(repo_dir.path());
    assert!(!bad_status.cache_available);
    let bad_err = bad_status.last_error.expect("sanitized error recorded");
    assert!(!bad_err.contains("corrupt.sqlite"));
    assert!(!bad_err.contains(&corrupt_dir.path().to_string_lossy().to_string()));

    let recovered_read =
        read_commit_history_cached(&opened, &opts, &corrupt_cache).expect("live fallback");
    assert_eq!(recovered_read.cache_hit, Some(false));
    assert_eq!(recovered_read.visible_commit_count, 3);

    // Corrupt file was quarantined safely inside corrupt_dir (not repo_dir!).
    let quarantined_exists = fs::read_dir(corrupt_dir.path())
        .expect("read corrupt_dir")
        .filter_map(Result::ok)
        .any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("corrupt.sqlite.corrupt-")
        });
    assert!(quarantined_exists);

    let after_recovery_status = corrupt_cache.status_for_repository(repo_dir.path());
    assert!(after_recovery_status.last_error.is_some());

    // Subsequent read hits healed DB and clears last_error.
    let healed_hit =
        read_commit_history_cached(&opened, &opts, &corrupt_cache).expect("healed hit");
    assert_eq!(healed_hit.cache_hit, Some(true));
    let healed_status = corrupt_cache.status_for_repository(repo_dir.path());
    assert!(healed_status.cache_available);
    assert_eq!(healed_status.last_error, None);

    // 2. Corrupt JSON payload in a single row falls back to live git2 and refreshes row.
    {
        let conn = Connection::open(&corrupt_db).expect("open healed db");
        conn.execute(
            "UPDATE history_cache SET payload_json = '{invalid json'",
            [],
        )
        .expect("corrupt json");
    }
    let json_fallback =
        read_commit_history_cached(&opened, &opts, &corrupt_cache).expect("json fallback");
    assert_eq!(json_fallback.cache_hit, Some(false));
    let json_repaired =
        read_commit_history_cached(&opened, &opts, &corrupt_cache).expect("json repaired hit");
    assert_eq!(json_repaired.cache_hit, Some(true));

    // 3. Unwritable path (parent is a regular file, or db_path is an existing directory).
    let file_parent = corrupt_dir.path().join("not_a_dir.txt");
    fs::write(&file_parent, b"blocker").expect("write blocker file");
    let blocked_db = file_parent.join("cache.sqlite");
    let blocked_cache = SqliteCache::new(&blocked_db);

    let blocked_hist =
        read_commit_history_cached(&opened, &opts, &blocked_cache).expect("blocked hist live");
    assert_eq!(blocked_hist.cache_hit, Some(false));
    let blocked_analytics = compute_contributor_analytics_cached(&opened, None, &blocked_cache)
        .expect("blocked analytics live");
    assert_eq!(blocked_analytics.cache_hit, Some(false));
    let blocked_status = blocked_cache.status_for_repository(repo_dir.path());
    assert!(!blocked_status.cache_available);
    let blocked_err = blocked_status.last_error.expect("blocked error recorded");
    assert!(!blocked_err.contains("not_a_dir.txt"));
    assert!(!blocked_err.contains("cache.sqlite"));

    // 4. SQLite lock timeout degrades cleanly to live read without failing.
    let lock_db = corrupt_dir.path().join("locked.sqlite");
    let lock_cache = SqliteCache::new(&lock_db);
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &lock_cache)
            .expect("seed lock db")
            .cache_hit,
        Some(false)
    );

    let mut locker = Connection::open(&lock_db).expect("open locker");
    let locker_ready = Arc::new(Barrier::new(2));
    let locker_ready_bg = Arc::clone(&locker_ready);
    let release_lock = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let release_lock_bg = Arc::clone(&release_lock);
    let locker_thread = thread::spawn(move || {
        let tx = locker
            .transaction_with_behavior(TransactionBehavior::Exclusive)
            .expect("exclusive tx");
        tx.execute(
            "UPDATE cache_repositories SET last_accessed_at = last_accessed_at",
            [],
        )
        .expect("acquire write lock");
        locker_ready_bg.wait();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !release_lock_bg.load(std::sync::atomic::Ordering::Acquire)
            && std::time::Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(50));
        }
        tx.commit().expect("commit locker tx");
    });

    locker_ready.wait();
    let locked_read = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            bypass_cache: true,
            ..HistoryOptions::default()
        },
        &lock_cache,
    )
    .expect("locked db falls back cleanly");
    release_lock.store(true, std::sync::atomic::Ordering::Release);
    assert_eq!(locked_read.cache_hit, Some(false));
    locker_thread.join().expect("join locker");
    assert!(lock_cache
        .status_for_repository(repo_dir.path())
        .last_error
        .is_some());

    // 5. Read-only DB file degrades gracefully to live git2 reads without failing.
    let ro_db = corrupt_dir.path().join("readonly.sqlite");
    let ro_cache = SqliteCache::new(&ro_db);
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &ro_cache)
            .expect("seed ro db")
            .cache_hit,
        Some(false)
    );
    let mut perms = fs::metadata(&ro_db).expect("ro metadata").permissions();
    perms.set_readonly(true);
    fs::set_permissions(&ro_db, perms).expect("set readonly");

    let ro_fallback = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(1),
            ..HistoryOptions::default()
        },
        &ro_cache,
    )
    .expect("readonly db falls back to live git2");
    assert_eq!(ro_fallback.cache_hit, Some(false));
    assert!(ro_cache
        .status_for_repository(repo_dir.path())
        .last_error
        .is_some());

    let mut writable_perms = fs::metadata(&ro_db).expect("ro metadata 2").permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    {
        writable_perms.set_readonly(false);
    }
    fs::set_permissions(&ro_db, writable_perms).expect("restore writable perms");
}

#[test]
fn resets_tables_when_pragma_user_version_mismatches_or_is_zero() {
    let (repo_dir, _repo, _commits) = create_sample_repo();
    let cache_dir = TempDir::new().expect("cache dir");
    let db_path = cache_dir.path().join("version.sqlite");
    let cache = SqliteCache::new(&db_path);
    let opened = open_repository_at(repo_dir.path()).expect("open");
    let opts = HistoryOptions::default();

    // Seed v1 schema.
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("seed")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("hit v1")
            .cache_hit,
        Some(true)
    );

    // Bump PRAGMA user_version = 99 and insert a canary row that must be dropped on reset.
    {
        let conn = Connection::open(&db_path).expect("open db");
        conn.execute("PRAGMA user_version = 99", [])
            .expect("set version 99");
    }

    let status_mismatch = cache.status_for_repository(repo_dir.path());
    assert_eq!(status_mismatch.schema_version, 99);
    assert!(!status_mismatch.repository_cached);

    // Next cached read resets schema back to 1 and misses.
    let after_reset =
        read_commit_history_cached(&opened, &opts, &cache).expect("reset on version 99");
    assert_eq!(after_reset.cache_hit, Some(false));

    {
        let conn = Connection::open(&db_path).expect("open db");
        let version: u32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("read user_version");
        assert_eq!(version, CACHE_SCHEMA_VERSION);
    }

    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("hit after reset")
            .cache_hit,
        Some(true)
    );

    // Also verify PRAGMA user_version = 0 triggers clean drop & recreate.
    {
        let conn = Connection::open(&db_path).expect("open db");
        conn.execute("PRAGMA user_version = 0", [])
            .expect("set version 0");
    }
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("reset on version 0")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("hit after version 0 reset")
            .cache_hit,
        Some(true)
    );
}

#[test]
fn concurrent_readers_and_writers_succeed_without_errors() {
    let (repo_dir, _repo, _commits) = create_sample_repo();
    let cache_dir = TempDir::new().expect("cache dir");
    let db_path = cache_dir.path().join("concurrent.sqlite");

    let thread_count = 6usize;
    let barrier = Arc::new(Barrier::new(thread_count));
    let mut handles = Vec::with_capacity(thread_count);

    for idx in 0..thread_count {
        let repo_path = repo_dir.path().to_path_buf();
        let db = db_path.clone();
        let start = Arc::clone(&barrier);

        handles.push(thread::spawn(move || {
            let opened = open_repository_at(&repo_path).expect("open in thread");
            let cache = SqliteCache::new(&db);
            let h_opts = HistoryOptions {
                limit: Some((idx % 2) + 1),
                ..HistoryOptions::default()
            };
            let a_opts = AnalyticsOptions {
                limit: Some((idx % 2) + 1),
                ..AnalyticsOptions::default()
            };

            start.wait();

            for _ in 0..4 {
                let h = read_commit_history_cached(&opened, &h_opts, &cache)
                    .expect("concurrent history read");
                assert!(h.visible_commit_count >= 1);

                let g = build_commit_graph_cached(&opened, &h_opts, &cache)
                    .expect("concurrent graph read");
                assert_eq!(g.visible_commit_count, h.visible_commit_count);

                let a = compute_contributor_analytics_cached(&opened, Some(&a_opts), &cache)
                    .expect("concurrent analytics read");
                assert_eq!(a.total_commits_analyzed, h.visible_commit_count);

                let status = cache.status_for_repository(&repo_path);
                assert!(status.cache_available);
            }
        }));
    }

    for handle in handles {
        handle.join().expect("thread finished cleanly");
    }

    let final_cache = SqliteCache::new(&db_path);
    let final_status = final_cache.status_for_repository(repo_dir.path());
    assert!(final_status.cache_available);
    assert_eq!(final_status.history_entry_count, 2);
    assert_eq!(final_status.analytics_entry_count, 2);
    assert_eq!(final_status.last_error, None);
}

#[test]
fn empty_unborn_and_bare_repositories_cache_and_invalidate_cleanly() {
    let empty_dir = TempDir::new().expect("empty dir");
    let empty_repo = Repository::init(empty_dir.path()).expect("init empty");
    empty_repo
        .set_head("refs/heads/main")
        .expect("set unborn main");

    let cache_dir = TempDir::new().expect("cache dir");
    let cache = SqliteCache::new(cache_dir.path().join("special.sqlite"));
    let opened_empty = open_repository_at(empty_dir.path()).expect("open empty");
    let opts = HistoryOptions::default();

    let empty_miss =
        read_commit_history_cached(&opened_empty, &opts, &cache).expect("empty hist miss");
    assert!(empty_miss.is_empty);
    assert_eq!(empty_miss.cache_hit, Some(false));

    let empty_hit =
        read_commit_history_cached(&opened_empty, &opts, &cache).expect("empty hist hit");
    assert!(empty_hit.is_empty);
    assert_eq!(empty_hit.cache_hit, Some(true));

    // Changing unborn HEAD symbolic target invalidates fingerprint cleanly.
    empty_repo
        .set_head("refs/heads/develop")
        .expect("set unborn develop");
    let empty_switched =
        read_commit_history_cached(&opened_empty, &opts, &cache).expect("empty switched");
    assert_eq!(empty_switched.cache_hit, Some(false));
    assert_eq!(
        empty_switched.references.head,
        HeadState::Unborn {
            branch_name: Some("develop".to_string())
        }
    );

    // Non-canonical path with trailing `.` matches canonical repo_key for status & clear.
    let dot_path = empty_dir.path().join(".");
    let dot_status = cache.status_for_repository(&dot_path);
    assert!(dot_status.repository_cached);
    assert_eq!(dot_status.history_entry_count, 1);

    let cleared = cache.clear_repository(&dot_path).expect("clear via dot");
    assert_eq!(cleared.cleared_history_entries, 1);

    // Bare repository caching works without creating any files inside bare repo dir.
    let bare_dir = TempDir::new().expect("bare dir");
    let bare_repo = Repository::init_bare(bare_dir.path()).expect("init bare");
    let bare_c1 = commit_files(
        &bare_repo,
        &[("lib.rs", b"pub fn bare() {}\n")],
        "Bare commit",
        &[],
        ("Waiz", "waiz@example.com", 1_700_000_000),
    );
    bare_repo
        .reference("refs/heads/main", bare_c1, true, "main")
        .expect("bare main");
    bare_repo.set_head("refs/heads/main").expect("bare head");

    let before_bare = collect_relative_paths(bare_dir.path());
    let opened_bare = open_repository_at(bare_dir.path()).expect("open bare");
    let bare_summary =
        summarize_repository_cached(&opened_bare, &opts, &cache).expect("bare summary");
    assert!(bare_summary.is_bare);
    assert_eq!(bare_summary.visible_commit_count, 1);

    let bare_graph = build_commit_graph_cached(&opened_bare, &opts, &cache).expect("bare graph");
    assert_eq!(bare_graph.cache_hit, Some(true));
    assert_eq!(bare_graph.visible_commit_count, 1);
    assert_eq!(before_bare, collect_relative_paths(bare_dir.path()));
}

#[test]
fn unshallowing_and_reshallowing_while_holding_opened_repository_updates_summary_and_analytics() {
    let (repo_dir, repo, commits) = create_sample_repo();
    let shallow_file = repo.path().join("shallow");
    fs::write(&shallow_file, format!("{}\n", commits[1])).expect("write shallow file");

    let cache_dir = TempDir::new().expect("cache dir");
    let cache = SqliteCache::new(cache_dir.path().join("shallow.sqlite"));
    let opts = HistoryOptions::default();

    // Open while shallow: OpenedRepository::is_shallow snapshot is true.
    let opened = open_repository_at(repo_dir.path()).expect("open shallow repo");
    assert!(opened.is_shallow);

    assert!(
        summarize_repository(&opened, &opts)
            .expect("live shallow summary")
            .is_shallow
    );
    assert!(
        summarize_repository_cached(&opened, &opts, &cache)
            .expect("cached shallow summary")
            .is_shallow
    );
    let shallow_analytics =
        compute_contributor_analytics_cached(&opened, None, &cache).expect("shallow analytics");
    assert_eq!(shallow_analytics.cache_hit, Some(false));
    assert!(shallow_analytics.overview.is_shallow);

    // Unshallow on disk while still holding `&opened` (where `opened.is_shallow == true`).
    fs::remove_file(&shallow_file).expect("remove shallow file");

    assert!(
        !summarize_repository(&opened, &opts)
            .expect("live summary reflects unshallow")
            .is_shallow
    );
    assert!(
        !summarize_repository_cached(&opened, &opts, &cache)
            .expect("cached summary reflects unshallow")
            .is_shallow
    );

    let unshallowed_analytics =
        compute_contributor_analytics_cached(&opened, None, &cache).expect("unshallowed analytics");
    assert_eq!(unshallowed_analytics.cache_hit, Some(false));
    assert!(!unshallowed_analytics.overview.is_shallow);

    // Fresh OpenedRepository hits SQLite under the unshallowed fingerprint and must NOT receive stale `is_shallow = true`.
    let opened_fresh = open_repository_at(repo_dir.path()).expect("reopen unshallowed repo");
    assert!(!opened_fresh.is_shallow);
    let hit_after_unshallow = compute_contributor_analytics_cached(&opened_fresh, None, &cache)
        .expect("fresh analytics hit");
    assert_eq!(hit_after_unshallow.cache_hit, Some(true));
    assert!(!hit_after_unshallow.overview.is_shallow);

    // Re-shallowing while holding `&opened_fresh` (`opened_fresh.is_shallow == false`) also updates dynamically.
    fs::write(&shallow_file, format!("{}\n", commits[1])).expect("re-write shallow file");
    assert!(
        summarize_repository(&opened_fresh, &opts)
            .expect("live summary reflects reshallow")
            .is_shallow
    );
    assert!(
        summarize_repository_cached(&opened_fresh, &opts, &cache)
            .expect("cached summary reflects reshallow")
            .is_shallow
    );
    let reshallowed_analytics = compute_contributor_analytics_cached(&opened_fresh, None, &cache)
        .expect("reshallowed analytics");
    assert_eq!(reshallowed_analytics.cache_hit, Some(false));
    assert!(reshallowed_analytics.overview.is_shallow);
}

#[test]
fn read_only_cache_db_reports_cache_available_false_and_sanitized_diagnostic() {
    let (repo_dir, _repo, _commits) = create_sample_repo();
    let opened = open_repository_at(repo_dir.path()).expect("open repo");
    let opts = HistoryOptions::default();

    let dir = TempDir::new().expect("tempdir");
    let ro_db = dir.path().join("readonly-status.sqlite");
    let seed_cache = SqliteCache::new(&ro_db);

    assert_eq!(
        read_commit_history_cached(&opened, &opts, &seed_cache)
            .expect("seed history")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        compute_contributor_analytics_cached(&opened, None, &seed_cache)
            .expect("seed analytics")
            .cache_hit,
        Some(false)
    );

    let mut perms = fs::metadata(&ro_db).expect("metadata").permissions();
    perms.set_readonly(true);
    fs::set_permissions(&ro_db, perms).expect("set readonly");

    // Brand-new SqliteCache handle (last_error initially unset) must still detect RO and report unavailable.
    let fresh_ro_cache = SqliteCache::new(&ro_db);
    let fresh_status = fresh_ro_cache.status_for_repository(repo_dir.path());
    assert!(!fresh_status.cache_available);
    let fresh_err = fresh_status
        .last_error
        .expect("read-only diagnostic recorded when unset");
    assert!(!fresh_err.contains("readonly-status.sqlite"));
    assert!(!fresh_err.contains(&dir.path().to_string_lossy().to_string()));

    // Cached reads (both previously-cached and new options) degrade cleanly to live git2 reads.
    let hist_same = read_commit_history_cached(&opened, &opts, &fresh_ro_cache)
        .expect("ro fallback for existing key");
    assert_eq!(hist_same.cache_hit, Some(false));
    assert_eq!(hist_same.visible_commit_count, 3);

    let hist_new = read_commit_history_cached(
        &opened,
        &HistoryOptions {
            limit: Some(1),
            ..HistoryOptions::default()
        },
        &fresh_ro_cache,
    )
    .expect("ro fallback for new key");
    assert_eq!(hist_new.cache_hit, Some(false));
    assert_eq!(hist_new.visible_commit_count, 1);

    let analytics_ro = compute_contributor_analytics_cached(&opened, None, &fresh_ro_cache)
        .expect("ro fallback for analytics");
    assert_eq!(analytics_ro.cache_hit, Some(false));
    assert_eq!(analytics_ro.total_commits_analyzed, 3);

    let post_op_status = fresh_ro_cache.status_for_repository(repo_dir.path());
    assert!(!post_op_status.cache_available);
    assert_eq!(
        post_op_status.last_history_source,
        Some(CacheEntrySource::Unavailable)
    );
    assert_eq!(
        post_op_status.last_analytics_source,
        Some(CacheEntrySource::Unavailable)
    );
    assert!(post_op_status.last_error.is_some());

    // Restoring writable permissions allows subsequent operations to recover cleanly.
    let mut writable_perms = fs::metadata(&ro_db).expect("metadata 2").permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    {
        writable_perms.set_readonly(false);
    }
    fs::set_permissions(&ro_db, writable_perms).expect("restore writable");

    let recovered = read_commit_history_cached(&opened, &opts, &fresh_ro_cache).expect("recovered");
    assert_eq!(recovered.cache_hit, Some(true));
    let recovered_status = fresh_ro_cache.status_for_repository(repo_dir.path());
    assert!(recovered_status.cache_available);
    assert_eq!(recovered_status.last_error, None);
}

#[test]
fn auto_heals_user_version_1_missing_or_renamed_columns() {
    let (repo_dir, _repo, _commits) = create_sample_repo();
    let opened = open_repository_at(repo_dir.path()).expect("open repo");
    let opts = HistoryOptions::default();

    let dir = TempDir::new().expect("tempdir");
    let db_path = dir.path().join("column-drift.sqlite");
    let cache = SqliteCache::new(&db_path);

    // Seed v1 schema with history and analytics entries.
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("seed history")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        compute_contributor_analytics_cached(&opened, None, &cache)
            .expect("seed analytics")
            .cache_hit,
        Some(false)
    );

    // 1. Missing column in `history_cache` while `PRAGMA user_version = 1`.
    {
        let conn = Connection::open(&db_path).expect("open db");
        conn.execute_batch(
            "DROP TABLE history_cache;
             CREATE TABLE history_cache (cache_key TEXT PRIMARY KEY, repo_key TEXT NOT NULL);
             PRAGMA user_version = 1;",
        )
        .expect("inject missing column drift");
    }

    let drift_status = cache.status_for_repository(repo_dir.path());
    assert!(drift_status.cache_available);
    assert!(!drift_status.repository_cached);
    assert_eq!(drift_status.last_error, None);

    let rebuilt_hist =
        read_commit_history_cached(&opened, &opts, &cache).expect("auto-heal missing column");
    assert_eq!(rebuilt_hist.cache_hit, Some(false));
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("hit after missing column rebuild")
            .cache_hit,
        Some(true)
    );
    assert_eq!(
        cache.status_for_repository(repo_dir.path()).last_error,
        None
    );

    // 2. Renamed column in `analytics_cache` while `PRAGMA user_version = 1`.
    {
        let conn = Connection::open(&db_path).expect("open db");
        conn.execute(
            "ALTER TABLE analytics_cache RENAME COLUMN payload_json TO legacy_payload",
            [],
        )
        .expect("rename analytics_cache column");
    }

    let rebuilt_analytics = compute_contributor_analytics_cached(&opened, None, &cache)
        .expect("auto-heal renamed analytics column");
    assert_eq!(rebuilt_analytics.cache_hit, Some(false));
    assert_eq!(
        compute_contributor_analytics_cached(&opened, None, &cache)
            .expect("hit after analytics rebuild")
            .cache_hit,
        Some(true)
    );
    assert_eq!(
        cache.status_for_repository(repo_dir.path()).last_error,
        None
    );

    // 3. Renamed column in `cache_repositories` triggers clean rebuild in `clear_repository` and `clear_all`.
    {
        let conn = Connection::open(&db_path).expect("open db");
        conn.execute(
            "ALTER TABLE cache_repositories RENAME COLUMN last_fingerprint TO stale_fp",
            [],
        )
        .expect("rename cache_repositories column");
    }

    let cleared_repo = cache
        .clear_repository(repo_dir.path())
        .expect("clear_repository heals drifted schema");
    assert_eq!(cleared_repo.cleared_history_entries, 0);
    assert!(cleared_repo.status.cache_available);
    assert_eq!(cleared_repo.status.last_error, None);

    // Re-introduce column drift on `history_cache` and verify `clear_all` also rebuilds cleanly.
    {
        let conn = Connection::open(&db_path).expect("open db");
        conn.execute(
            "ALTER TABLE history_cache RENAME COLUMN options_hash TO stale_opts",
            [],
        )
        .expect("rename history_cache column");
    }

    let cleared_all = cache.clear_all().expect("clear_all heals drifted schema");
    assert!(cleared_all.status.cache_available);
    assert_eq!(cleared_all.status.last_error, None);

    // Confirm rebuilt schema works end-to-end.
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("post-clear miss")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("post-clear hit")
            .cache_hit,
        Some(true)
    );
}

const EXPECTED_V1_TABLES_SQL: &str = "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ( \
     'schema_migrations', 'cache_repositories', 'history_cache', 'analytics_cache', 'indexing_runs')";

fn query_count(db_path: &Path, sql: &str) -> i64 {
    let conn = Connection::open(db_path).expect("open db for count");
    conn.query_row(sql, [], |row| row.get(0))
        .expect("count query")
}

fn read_schema_migrations(db_path: &Path) -> Vec<(i64, String, i64)> {
    let conn = Connection::open(db_path).expect("open db for migrations");
    let mut stmt = conn
        .prepare("SELECT version, description, applied_at FROM schema_migrations ORDER BY version")
        .expect("prepare migrations query");
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .expect("query migrations");
    rows.map(|row| row.expect("migration row")).collect()
}

fn assert_v1_migration_recorded(db_path: &Path) {
    let migrations = read_schema_migrations(db_path);
    assert_eq!(migrations.len(), 1, "exactly one migration row expected");
    assert_eq!(migrations[0].0, 1);
    assert_eq!(
        migrations[0].1,
        "Initial RepoLens v0.2.0 SQLite cache schema"
    );
    assert!(migrations[0].2 > 0, "applied_at must be a unix timestamp");
    assert_eq!(query_count(db_path, EXPECTED_V1_TABLES_SQL), 5);
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("create copy dir");
    for entry in fs::read_dir(src).expect("read src dir") {
        let entry = entry.expect("src entry");
        let target = dst.join(entry.file_name());
        if entry.file_type().expect("src file type").is_dir() {
            copy_dir_recursive(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).expect("copy file");
        }
    }
}

#[test]
fn schema_migrations_recorded_on_fresh_init_and_auto_healed_when_tables_missing() {
    let (repo_dir, _repo, _commits) = create_sample_repo();
    let opened = open_repository_at(repo_dir.path()).expect("open repo");
    let opts = HistoryOptions::default();

    let cache_dir = TempDir::new().expect("cache dir");
    let db_path = cache_dir.path().join("migrations.sqlite");
    let cache = SqliteCache::new(&db_path);

    // Fresh DB init records schema_migrations v1 and a completed indexing run.
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("fresh miss")
            .cache_hit,
        Some(false)
    );
    assert_v1_migration_recorded(&db_path);
    {
        let conn = Connection::open(&db_path).expect("open db");
        let version: u32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("user_version");
        assert_eq!(version, CACHE_SCHEMA_VERSION);

        let (status, finished_at, commit_count, error_summary): (
            String,
            Option<i64>,
            Option<i64>,
            Option<String>,
        ) = conn
            .query_row(
                "SELECT status, finished_at, commit_count, error_summary \
                 FROM indexing_runs WHERE kind = 'history'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("history run row");
        assert_eq!(status, "completed");
        assert!(finished_at.is_some());
        assert_eq!(commit_count, Some(3));
        assert_eq!(error_summary, None);
    }
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("fresh hit")
            .cache_hit,
        Some(true)
    );

    // 1. `schema_migrations` missing in an existing `user_version = 1` DB auto-heals.
    {
        let conn = Connection::open(&db_path).expect("open db");
        conn.execute_batch("DROP TABLE schema_migrations; PRAGMA user_version = 1;")
            .expect("drop schema_migrations");
    }
    let drift_status = cache.status_for_repository(repo_dir.path());
    assert!(drift_status.cache_available);
    assert!(!drift_status.repository_cached);
    assert_eq!(drift_status.last_error, None);

    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("heal missing schema_migrations")
            .cache_hit,
        Some(false)
    );
    assert_v1_migration_recorded(&db_path);
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("hit after schema_migrations heal")
            .cache_hit,
        Some(true)
    );

    // 2. `indexing_runs` missing in an existing `user_version = 1` DB auto-heals.
    {
        let conn = Connection::open(&db_path).expect("open db");
        conn.execute_batch("DROP TABLE indexing_runs; PRAGMA user_version = 1;")
            .expect("drop indexing_runs");
    }
    assert_eq!(
        compute_contributor_analytics_cached(&opened, None, &cache)
            .expect("heal missing indexing_runs")
            .cache_hit,
        Some(false)
    );
    assert_v1_migration_recorded(&db_path);
    assert_eq!(
        query_count(
            &db_path,
            "SELECT COUNT(*) FROM indexing_runs WHERE kind = 'analytics' AND status = 'completed'"
        ),
        1
    );
    // Whole schema was rebuilt, so history misses once and then hits again.
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("history miss after rebuild")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("history hit after rebuild")
            .cache_hit,
        Some(true)
    );

    // 3. A deleted migration row (tables intact) is restored on the next write without
    // dropping existing cached snapshots.
    {
        let conn = Connection::open(&db_path).expect("open db");
        conn.execute("DELETE FROM schema_migrations", [])
            .expect("delete migration row");
    }
    assert_eq!(
        read_commit_history_cached(
            &opened,
            &HistoryOptions {
                bypass_cache: true,
                ..HistoryOptions::default()
            },
            &cache,
        )
        .expect("bypass write restores migration row")
        .cache_hit,
        Some(false)
    );
    assert_v1_migration_recorded(&db_path);
    let kept_status = cache.status_for_repository(repo_dir.path());
    assert_eq!(kept_status.history_entry_count, 1);
    assert_eq!(kept_status.analytics_entry_count, 1);
    assert_eq!(
        compute_contributor_analytics_cached(&opened, None, &cache)
            .expect("analytics still cached")
            .cache_hit,
        Some(true)
    );
}

#[test]
fn interrupted_and_failed_indexing_runs_never_produce_false_hits_and_recover() {
    let (repo_dir, _repo, _commits) = create_sample_repo();
    let opened = open_repository_at(repo_dir.path()).expect("open repo");
    let opts = HistoryOptions::default();

    let cache_dir = TempDir::new().expect("cache dir");
    let db_path = cache_dir.path().join("indexing-runs.sqlite");
    let cache = SqliteCache::new(&db_path);

    // Seed schema + repository row via an analytics write.
    assert_eq!(
        compute_contributor_analytics_cached(&opened, None, &cache)
            .expect("seed analytics")
            .cache_hit,
        Some(false)
    );
    let (repo_key, fingerprint): (String, String) = {
        let conn = Connection::open(&db_path).expect("open db");
        conn.query_row(
            "SELECT repo_key, fingerprint FROM indexing_runs \
             WHERE kind = 'analytics' AND status = 'completed'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("analytics run identity")
    };

    // 1. Simulate a history write interrupted after its `in_progress` marker (crash before commit).
    {
        let conn = Connection::open(&db_path).expect("open db");
        conn.execute(
            "INSERT INTO indexing_runs ( \
                 run_id, repo_key, kind, fingerprint, status, started_at, finished_at, \
                 commit_count, error_summary \
             ) VALUES ('interrupted-run', ?1, 'history', ?2, 'in_progress', 100, NULL, NULL, NULL)",
            rusqlite::params![repo_key, fingerprint],
        )
        .expect("insert interrupted run");
    }
    assert_eq!(
        cache
            .status_for_repository(repo_dir.path())
            .history_entry_count,
        0
    );

    let after_interrupt =
        read_commit_history_cached(&opened, &opts, &cache).expect("miss despite in_progress row");
    assert_eq!(
        after_interrupt.cache_hit,
        Some(false),
        "in_progress run must never produce a cache hit"
    );
    {
        let conn = Connection::open(&db_path).expect("open db");
        let (status, finished_at, commit_count, error_summary): (
            String,
            Option<i64>,
            Option<i64>,
            Option<String>,
        ) = conn
            .query_row(
                "SELECT status, finished_at, commit_count, error_summary \
                 FROM indexing_runs WHERE run_id = 'interrupted-run'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("interrupted run row");
        assert_eq!(status, "failed");
        assert!(finished_at.is_some());
        assert_eq!(commit_count, None);
        assert!(error_summary.is_some());
    }
    assert_eq!(
        query_count(
            &db_path,
            "SELECT COUNT(*) FROM indexing_runs \
             WHERE kind = 'history' AND status = 'completed' AND commit_count = 3 \
             AND finished_at IS NOT NULL AND error_summary IS NULL"
        ),
        1
    );
    assert_eq!(
        query_count(
            &db_path,
            "SELECT COUNT(*) FROM indexing_runs WHERE status = 'in_progress'"
        ),
        0
    );
    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("hit after recovery")
            .cache_hit,
        Some(true)
    );

    // 2. A failed snapshot write (injected trigger abort) leaves no false completed run.
    {
        let conn = Connection::open(&db_path).expect("open db");
        conn.execute_batch(
            "CREATE TRIGGER inject_history_failure BEFORE INSERT ON history_cache \
             BEGIN SELECT RAISE(ABORT, 'injected history write failure'); END;",
        )
        .expect("create failure trigger");
    }
    let limited_opts = HistoryOptions {
        limit: Some(2),
        ..HistoryOptions::default()
    };
    let failed_write =
        read_commit_history_cached(&opened, &limited_opts, &cache).expect("live fallback");
    assert_eq!(failed_write.cache_hit, Some(false));
    assert_eq!(failed_write.visible_commit_count, 2);

    let failed_status = cache.status_for_repository(repo_dir.path());
    assert_eq!(
        failed_status.last_history_source,
        Some(CacheEntrySource::Unavailable)
    );
    assert_eq!(failed_status.history_entry_count, 1);
    let failed_err = failed_status
        .last_error
        .expect("failed write diagnostic recorded");
    assert!(!failed_err.contains("indexing-runs.sqlite"));
    assert!(!failed_err.contains(&cache_dir.path().to_string_lossy().to_string()));

    {
        let conn = Connection::open(&db_path).expect("open db");
        let (failed_count, summary): (i64, Option<String>) = conn
            .query_row(
                "SELECT COUNT(*), MAX(error_summary) FROM indexing_runs \
                 WHERE kind = 'history' AND status = 'failed' AND run_id != 'interrupted-run' \
                 AND finished_at IS NOT NULL AND commit_count IS NULL",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("failed run row");
        assert_eq!(failed_count, 1);
        let summary = summary.expect("sanitized error summary");
        assert!(!summary.is_empty());
        assert!(!summary.contains("indexing-runs.sqlite"));
        assert!(!summary.contains(&cache_dir.path().to_string_lossy().to_string()));
    }
    assert_eq!(
        query_count(
            &db_path,
            "SELECT COUNT(*) FROM indexing_runs WHERE kind = 'history' AND status = 'completed'"
        ),
        1,
        "failed write must not produce a completed run"
    );
    assert_eq!(
        query_count(
            &db_path,
            "SELECT COUNT(*) FROM indexing_runs WHERE status = 'in_progress'"
        ),
        0
    );

    // Still failing: no false hit for the aborted snapshot.
    assert_eq!(
        read_commit_history_cached(&opened, &limited_opts, &cache)
            .expect("still live while failing")
            .cache_hit,
        Some(false)
    );

    // Removing the fault lets the next write complete cleanly.
    {
        let conn = Connection::open(&db_path).expect("open db");
        conn.execute_batch("DROP TRIGGER inject_history_failure;")
            .expect("drop failure trigger");
    }
    assert_eq!(
        read_commit_history_cached(&opened, &limited_opts, &cache)
            .expect("recovered write")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        read_commit_history_cached(&opened, &limited_opts, &cache)
            .expect("recovered hit")
            .cache_hit,
        Some(true)
    );
    assert_eq!(
        query_count(
            &db_path,
            "SELECT COUNT(*) FROM indexing_runs WHERE kind = 'history' AND status = 'completed'"
        ),
        2
    );
    assert_eq!(
        query_count(
            &db_path,
            "SELECT COUNT(*) FROM indexing_runs WHERE status = 'in_progress'"
        ),
        0
    );
    assert_eq!(
        cache.status_for_repository(repo_dir.path()).last_error,
        None
    );

    // 3. clear_repository and clear_all remove indexing_runs rows too.
    let cleared = cache
        .clear_repository(repo_dir.path())
        .expect("clear repository");
    assert_eq!(cleared.cleared_repositories, 1);
    assert_eq!(
        query_count(&db_path, "SELECT COUNT(*) FROM indexing_runs"),
        0
    );

    assert_eq!(
        read_commit_history_cached(&opened, &opts, &cache)
            .expect("repopulate after clear")
            .cache_hit,
        Some(false)
    );
    assert_eq!(
        query_count(&db_path, "SELECT COUNT(*) FROM indexing_runs"),
        1
    );
    cache.clear_all().expect("clear all");
    assert_eq!(
        query_count(&db_path, "SELECT COUNT(*) FROM indexing_runs"),
        0
    );
    assert_eq!(
        query_count(&db_path, "SELECT COUNT(*) FROM cache_repositories"),
        0
    );
}

#[test]
fn moved_and_copied_repositories_keep_isolated_cache_entries() {
    let workspace = TempDir::new().expect("workspace dir");
    let original_path = workspace.path().join("original").join("repo");
    fs::create_dir_all(&original_path).expect("create original dir");
    let (repo, _commits) = init_sample_repo_at(&original_path);
    drop(repo);

    let cache_dir = TempDir::new().expect("cache dir");
    let db_path = cache_dir.path().join("moves.sqlite");
    let cache = SqliteCache::new(&db_path);
    let opts = HistoryOptions::default();

    let original_fingerprint = {
        let opened = open_repository_at(&original_path).expect("open original");
        assert_eq!(
            read_commit_history_cached(&opened, &opts, &cache)
                .expect("original miss")
                .cache_hit,
            Some(false)
        );
        assert_eq!(
            read_commit_history_cached(&opened, &opts, &cache)
                .expect("original hit")
                .cache_hit,
            Some(true)
        );
        compute_repository_fingerprint(&opened.repo).expect("original fingerprint")
    };

    // 1. Moving the repository to a new canonical path creates an isolated entry (no stale hit).
    let moved_parent = workspace.path().join("moved");
    fs::create_dir_all(&moved_parent).expect("create moved parent");
    let moved_path = moved_parent.join("repo");
    fs::rename(&original_path, &moved_path).expect("move repository");

    {
        let opened_moved = open_repository_at(&moved_path).expect("open moved");
        assert_eq!(
            compute_repository_fingerprint(&opened_moved.repo).expect("moved fingerprint"),
            original_fingerprint,
            "refs are unchanged, so only the canonical path differs"
        );
        let moved_miss =
            read_commit_history_cached(&opened_moved, &opts, &cache).expect("moved miss");
        assert_eq!(
            moved_miss.cache_hit,
            Some(false),
            "moved repository must not reuse the old path's cache entry"
        );
        assert_eq!(moved_miss.visible_commit_count, 3);
        assert_eq!(
            read_commit_history_cached(&opened_moved, &opts, &cache)
                .expect("moved hit")
                .cache_hit,
            Some(true)
        );
    }

    let moved_status = cache.status_for_repository(&moved_path);
    assert!(moved_status.repository_cached);
    assert_eq!(moved_status.history_entry_count, 1);
    assert_eq!(moved_status.total_cache_entries, 2);
    assert_eq!(
        query_count(
            &db_path,
            "SELECT COUNT(DISTINCT repo_key) FROM cache_repositories"
        ),
        2
    );
    assert_eq!(
        query_count(
            &db_path,
            "SELECT COUNT(*) FROM cache_repositories WHERE canonical_path LIKE '%moved%'"
        ),
        1
    );
    assert_eq!(
        query_count(
            &db_path,
            "SELECT COUNT(DISTINCT repo_key) FROM indexing_runs WHERE status = 'completed'"
        ),
        2
    );

    // 2. Copying the repository to a second path isolates each copy's cache entries.
    let copy_path = workspace.path().join("copy").join("repo");
    copy_dir_recursive(&moved_path, &copy_path);

    let opened_copy = open_repository_at(&copy_path).expect("open copy");
    assert_eq!(
        read_commit_history_cached(&opened_copy, &opts, &cache)
            .expect("copy miss")
            .cache_hit,
        Some(false),
        "identical copy at a different path must not hit another path's entry"
    );
    assert_eq!(
        read_commit_history_cached(&opened_copy, &opts, &cache)
            .expect("copy hit")
            .cache_hit,
        Some(true)
    );

    // Add a commit only in the copy.
    {
        let copy_repo = Repository::open(&copy_path).expect("open copy repo");
        let head_oid = copy_repo
            .refname_to_id("refs/heads/main")
            .expect("copy main oid");
        let c4 = commit_files(
            &copy_repo,
            &[("copy-only.txt", b"only in the copy\n")],
            "Copy-only commit",
            &[head_oid],
            ("Carol", "carol@example.com", 1_700_003_000),
        );
        copy_repo
            .reference("refs/heads/main", c4, true, "advance copy main")
            .expect("advance copy main");
    }

    let opened_moved = open_repository_at(&moved_path).expect("reopen moved");
    let moved_hit =
        read_commit_history_cached(&opened_moved, &opts, &cache).expect("moved still hit");
    assert_eq!(moved_hit.cache_hit, Some(true));
    assert_eq!(moved_hit.visible_commit_count, 3);

    let copy_miss =
        read_commit_history_cached(&opened_copy, &opts, &cache).expect("copy miss after commit");
    assert_eq!(copy_miss.cache_hit, Some(false));
    assert_eq!(copy_miss.visible_commit_count, 4);
    let copy_hit =
        read_commit_history_cached(&opened_copy, &opts, &cache).expect("copy hit after commit");
    assert_eq!(copy_hit.cache_hit, Some(true));
    assert_eq!(copy_hit.visible_commit_count, 4);

    // The copy's new fingerprint pruned only its own stale entry; the moved repo is untouched.
    assert_eq!(
        cache.status_for_repository(&moved_path).history_entry_count,
        1
    );
    assert_eq!(
        cache.status_for_repository(&copy_path).history_entry_count,
        1
    );
    assert_eq!(
        query_count(&db_path, "SELECT COUNT(*) FROM history_cache"),
        3
    );
    assert_eq!(
        query_count(
            &db_path,
            "SELECT COUNT(DISTINCT fingerprint) FROM history_cache"
        ),
        2
    );
    assert_eq!(
        read_commit_history_cached(&opened_moved, &opts, &cache)
            .expect("moved hit after copy commit")
            .visible_commit_count,
        3
    );
    drop(opened_moved);

    // 3. Moving back to the original path reuses that path's still-valid isolated entry.
    fs::rename(&moved_path, &original_path).expect("move repository back");
    let opened_back = open_repository_at(&original_path).expect("open moved-back repo");
    let back_hit = read_commit_history_cached(&opened_back, &opts, &cache).expect("moved-back hit");
    assert_eq!(back_hit.cache_hit, Some(true));
    assert_eq!(back_hit.visible_commit_count, 3);
}
