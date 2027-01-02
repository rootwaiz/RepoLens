use std::process::Command;

use git2::{IndexEntry, IndexTime, ObjectType, Oid, Repository, Signature, Time};
use repolens_core::{
    compute_contributor_analytics, open_repository_at, AnalyticsOptions, RepositoryHotspots,
    DEFAULT_EXTENSION_HOTSPOTS_LIMIT, DEFAULT_FILE_HOTSPOTS_LIMIT, DEFAULT_MAX_FILE_DIFF_BYTES,
};
use tempfile::TempDir;

fn build_tree_from_byte_entries(repo: &Repository, entries: &[(&[u8], &[u8], i32)]) -> Oid {
    let mut index = repo.index().expect("repo index");
    index.clear().expect("clear index");
    for (path, bytes, mode) in entries {
        let entry = IndexEntry {
            ctime: IndexTime::new(0, 0),
            mtime: IndexTime::new(0, 0),
            dev: 0,
            ino: 0,
            mode: *mode as u32,
            uid: 0,
            gid: 0,
            file_size: bytes.len() as u32,
            id: Oid::from_bytes(&[0; 20]).expect("zero oid"),
            flags: 0,
            flags_extended: 0,
            path: path.to_vec(),
        };
        index.add_frombuffer(&entry, bytes).expect("add_frombuffer");
    }
    index.write_tree().expect("write_tree")
}

fn build_tree_from_entries(repo: &Repository, entries: &[(&str, &[u8], i32)]) -> Oid {
    let byte_entries: Vec<(&[u8], &[u8], i32)> = entries
        .iter()
        .map(|(path, bytes, mode)| (path.as_bytes(), *bytes, *mode))
        .collect();
    build_tree_from_byte_entries(repo, &byte_entries)
}

fn commit_entries(
    repo: &Repository,
    entries: &[(&str, &[u8], i32)],
    message: &str,
    parents: &[Oid],
    author: (&str, &str, i64),
) -> Oid {
    let tree_oid = build_tree_from_entries(repo, entries);
    let tree = repo.find_tree(tree_oid).expect("find tree");

    let parent_commits: Vec<git2::Commit<'_>> = parents
        .iter()
        .map(|oid| repo.find_commit(*oid).expect("find parent"))
        .collect();
    let parent_refs: Vec<&git2::Commit<'_>> = parent_commits.iter().collect();

    let sig = Signature::new(author.0, author.1, &Time::new(author.2, 0)).expect("signature");
    repo.commit(None, &sig, &sig, message, &tree, &parent_refs)
        .expect("commit")
}

fn commit_files(
    repo: &Repository,
    files: &[(&str, &[u8])],
    message: &str,
    parents: &[Oid],
    timestamp: i64,
) -> Oid {
    let entries: Vec<(&str, &[u8], i32)> = files
        .iter()
        .map(|(path, bytes)| (*path, *bytes, 0o100644))
        .collect();
    commit_entries(
        repo,
        &entries,
        message,
        parents,
        ("Waiz", "waiz@example.com", timestamp),
    )
}

fn commit_raw_timestamp(
    repo: &Repository,
    files: &[(&str, &[u8])],
    message: &str,
    parents: &[Oid],
    timestamp: i64,
) -> Oid {
    let entries: Vec<(&str, &[u8], i32)> = files
        .iter()
        .map(|(path, bytes)| (*path, *bytes, 0o100644))
        .collect();
    let tree_oid = build_tree_from_entries(repo, &entries);

    let mut raw = Vec::new();
    raw.extend_from_slice(format!("tree {tree_oid}\n").as_bytes());
    for parent in parents {
        raw.extend_from_slice(format!("parent {parent}\n").as_bytes());
    }
    raw.extend_from_slice(format!("author Waiz <waiz@example.com> {timestamp} +0000\n").as_bytes());
    raw.extend_from_slice(
        format!("committer Waiz <waiz@example.com> {timestamp} +0000\n").as_bytes(),
    );
    raw.extend_from_slice(format!("\n{message}\n").as_bytes());

    repo.odb()
        .expect("odb")
        .write(ObjectType::Commit, &raw)
        .expect("write raw commit")
}

#[test]
fn computes_utc_weekday_and_hour_cadence_epoch_leap_day_pre_1970_and_ties() {
    // 1. Empty repository yields default cadence and default hotspots
    let empty_dir = TempDir::new().expect("empty tempdir");
    let empty_repo = Repository::init(empty_dir.path()).expect("init empty");
    empty_repo.set_head("refs/heads/main").expect("unborn head");
    let opened_empty = open_repository_at(empty_dir.path()).expect("open empty");

    let empty_analytics =
        compute_contributor_analytics(&opened_empty, None).expect("empty analytics");
    assert_eq!(empty_analytics.cadence.by_weekday.len(), 7);
    assert_eq!(
        empty_analytics
            .cadence
            .by_weekday
            .iter()
            .map(|d| (d.weekday, d.label.as_str(), d.commit_count))
            .collect::<Vec<_>>(),
        vec![
            (0, "Mon", 0),
            (1, "Tue", 0),
            (2, "Wed", 0),
            (3, "Thu", 0),
            (4, "Fri", 0),
            (5, "Sat", 0),
            (6, "Sun", 0),
        ]
    );
    assert_eq!(empty_analytics.cadence.by_hour.len(), 24);
    assert!(empty_analytics
        .cadence
        .by_hour
        .iter()
        .enumerate()
        .all(|(idx, h)| h.hour as usize == idx && h.commit_count == 0));
    assert_eq!(empty_analytics.cadence.weekday_hour_matrix.len(), 7);
    assert!(empty_analytics
        .cadence
        .weekday_hour_matrix
        .iter()
        .all(|row| row.len() == 24 && row.iter().all(|&count| count == 0)));
    assert_eq!(empty_analytics.cadence.peak_weekday, None);
    assert_eq!(empty_analytics.cadence.peak_hour_utc, None);
    assert_eq!(empty_analytics.hotspots, RepositoryHotspots::default());

    // 2. Repo with pre-1970 negative timestamps, Unix epoch, and leap day 2024-02-29
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");

    // 1969-12-29 05:00:00 UTC -> Mon (0), hour 5
    let ts_pre_1970_mon = -3 * 86_400 + 5 * 3_600;
    // 1969-12-31 23:59:59 UTC -> Wed (2), hour 23
    let ts_pre_1970_wed = -1;
    // 1970-01-01 00:00:00 UTC -> Thu (3), hour 0
    let ts_epoch_thu = 0;
    // 2024-02-29 12:00:00 UTC -> Thu (3), hour 12
    let ts_leap_day_thu = 1_709_208_000;
    // 2024-03-01 00:15:00 UTC -> Fri (4), hour 0
    let ts_post_leap_fri = 1_709_252_100;

    let c1 = commit_raw_timestamp(
        &repo,
        &[("a.txt", b"1\n")],
        "pre-1970 mon",
        &[],
        ts_pre_1970_mon,
    );
    let c2 = commit_raw_timestamp(
        &repo,
        &[("a.txt", b"2\n")],
        "pre-1970 wed",
        &[c1],
        ts_pre_1970_wed,
    );
    let c3 = commit_files(
        &repo,
        &[("a.txt", b"3\n")],
        "epoch thu",
        &[c2],
        ts_epoch_thu,
    );
    let c4 = commit_files(
        &repo,
        &[("a.txt", b"4\n")],
        "leap day thu",
        &[c3],
        ts_leap_day_thu,
    );
    let c5 = commit_files(
        &repo,
        &[("a.txt", b"5\n")],
        "post leap fri",
        &[c4],
        ts_post_leap_fri,
    );
    repo.reference("refs/heads/main", c5, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let opened = open_repository_at(dir.path()).expect("open");
    // Cadence must aggregate ALL analyzed commits even when line stats diffs are disabled!
    let analytics = compute_contributor_analytics(
        &opened,
        Some(&AnalyticsOptions {
            include_line_stats: false,
            ..AnalyticsOptions::default()
        }),
    )
    .expect("analytics");

    assert_eq!(
        analytics
            .cadence
            .by_weekday
            .iter()
            .map(|d| d.commit_count)
            .collect::<Vec<_>>(),
        vec![1, 0, 1, 2, 1, 0, 0]
    );
    assert_eq!(analytics.cadence.by_hour[0].commit_count, 2);
    assert_eq!(analytics.cadence.by_hour[5].commit_count, 1);
    assert_eq!(analytics.cadence.by_hour[12].commit_count, 1);
    assert_eq!(analytics.cadence.by_hour[23].commit_count, 1);
    assert_eq!(analytics.cadence.weekday_hour_matrix[0][5], 1);
    assert_eq!(analytics.cadence.weekday_hour_matrix[2][23], 1);
    assert_eq!(analytics.cadence.weekday_hour_matrix[3][0], 1);
    assert_eq!(analytics.cadence.weekday_hour_matrix[3][12], 1);
    assert_eq!(analytics.cadence.weekday_hour_matrix[4][0], 1);
    assert_eq!(analytics.cadence.peak_weekday.as_deref(), Some("Thu"));
    assert_eq!(analytics.cadence.peak_hour_utc, Some(0));
    assert!(!analytics.hotspots.available);
    assert_eq!(analytics.hotspots.commits_analyzed, 0);
    assert!(!analytics.hotspots.truncated);
    assert!(analytics.hotspots.files.is_empty());
    assert!(analytics.hotspots.extensions.is_empty());

    // 3. Deterministic tie-breaking: earliest weekday (Mon before Wed/Fri) and earliest hour (8 before 14)
    let tie_dir = TempDir::new().expect("tie tempdir");
    let tie_repo = Repository::init(tie_dir.path()).expect("init tie");
    // 2024-02-26 is Monday; 2024-02-28 is Wednesday; 2024-03-01 is Friday; 2024-03-03 is Sunday.
    let mon_14 = 1_708_956_000; // 2024-02-26 14:00:00 UTC
    let wed_14 = 1_709_128_800; // 2024-02-28 14:00:00 UTC
    let fri_08 = 1_709_280_000; // 2024-03-01 08:00:00 UTC
    let sun_08 = 1_709_452_800; // 2024-03-03 08:00:00 UTC

    let t1 = commit_files(&tie_repo, &[("x.txt", b"1\n")], "t1", &[], sun_08);
    let t2 = commit_files(&tie_repo, &[("x.txt", b"2\n")], "t2", &[t1], wed_14);
    let t3 = commit_files(&tie_repo, &[("x.txt", b"3\n")], "t3", &[t2], fri_08);
    let t4 = commit_files(&tie_repo, &[("x.txt", b"4\n")], "t4", &[t3], mon_14);
    tie_repo
        .reference("refs/heads/main", t4, true, "main")
        .expect("main");
    tie_repo.set_head("refs/heads/main").expect("head");

    let opened_tie = open_repository_at(tie_dir.path()).expect("open tie");
    let tie_analytics = compute_contributor_analytics(&opened_tie, None).expect("tie analytics");
    assert_eq!(tie_analytics.cadence.peak_weekday.as_deref(), Some("Mon"));
    assert_eq!(tie_analytics.cadence.peak_hour_utc, Some(8));
}

#[test]
fn computes_hotspots_ranking_no_ext_binary_huge_deleted_renamed_and_limits() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");

    let bin_v1 = b"\x89PNG\r\n\x1a\n\x00\x01\x02";
    let bin_v2 = b"\x89PNG\r\n\x1a\n\x00\x01\x03\x04";
    let rename_body = b"line a\nline b\nline c\nline d\nline e\n";

    // Commit 1: root commit
    let c1 = commit_files(
        &repo,
        &[
            ("src/hot.rs", b"fn a() {}\n"),
            ("src/tie_big.rs", b"1\n2\n3\n4\n"),
            ("src/a_tie_mid.rs", b"1\n2\n"),
            ("src/b_tie_eq.rs", b"1\n"),
            ("src/a_tie_eq.rs", b"1\n"),
            ("z_readme_no_ext", b"hello\n"),
            (".gitignore", b"target/\n"),
            ("docs/Guide.MD", b"# Guide\n"),
            ("assets/logo.bin", bin_v1),
            ("src/rename_old.rs", rename_body),
        ],
        "c1",
        &[],
        1_700_000_000,
    );

    // Commit 2: second touch + Makefile (no ext) + second md file + non-UTF8 path
    let c2_tree_oid = build_tree_from_byte_entries(
        &repo,
        &[
            (b"src/hot.rs", b"fn a() {}\nfn b() {}\n", 0o100644),
            (b"src/tie_big.rs", b"1\n2\n3\n4\n5\n6\n", 0o100644),
            (b"src/a_tie_mid.rs", b"1\n2\n3\n", 0o100644),
            (b"src/b_tie_eq.rs", b"1\n2\n", 0o100644),
            (b"src/a_tie_eq.rs", b"1\n2\n", 0o100644),
            (b"z_readme_no_ext", b"hello\nworld\n", 0o100644),
            (b".gitignore", b"target/\n", 0o100644),
            (b"Makefile", b"all:\n", 0o100644),
            (b"docs/Guide.MD", b"# Guide\n", 0o100644),
            (b"docs/notes.md", b"# Notes\n", 0o100644),
            (b"assets/logo.bin", bin_v2, 0o100644),
            (b"src/rename_old.rs", rename_body, 0o100644),
            (b"bad\xff.txt", b"bytes\n", 0o100644),
        ],
    );
    let c1_commit = repo.find_commit(c1).expect("find c1");
    let sig2 =
        Signature::new("Waiz", "waiz@example.com", &Time::new(1_700_000_100, 0)).expect("sig");
    let c2_tree = repo.find_tree(c2_tree_oid).expect("find c2 tree");
    let c2 = repo
        .commit(None, &sig2, &sig2, "c2", &c2_tree, &[&c1_commit])
        .expect("c2");

    // Commit 3: third touch on src/hot.rs + delete docs/notes.md + rename src/rename_old.rs -> src/rename_new.rs
    let c3_tree_oid = build_tree_from_byte_entries(
        &repo,
        &[
            (
                b"src/hot.rs",
                b"fn a() {}\nfn b() {}\nfn c() {}\n",
                0o100644,
            ),
            (b"src/tie_big.rs", b"1\n2\n3\n4\n5\n6\n", 0o100644),
            (b"src/a_tie_mid.rs", b"1\n2\n3\n", 0o100644),
            (b"src/b_tie_eq.rs", b"1\n2\n", 0o100644),
            (b"src/a_tie_eq.rs", b"1\n2\n", 0o100644),
            (b"z_readme_no_ext", b"hello\nworld\n", 0o100644),
            (b".gitignore", b"target/\n", 0o100644),
            (b"Makefile", b"all:\n", 0o100644),
            (b"docs/Guide.MD", b"# Guide\n", 0o100644),
            (b"assets/logo.bin", bin_v2, 0o100644),
            (b"src/rename_new.rs", rename_body, 0o100644),
            (b"bad\xff.txt", b"bytes\n", 0o100644),
        ],
    );
    let c2_commit = repo.find_commit(c2).expect("find c2");
    let sig3 =
        Signature::new("Waiz", "waiz@example.com", &Time::new(1_700_000_200, 0)).expect("sig");
    let c3_tree = repo.find_tree(c3_tree_oid).expect("find c3 tree");
    let c3 = repo
        .commit(None, &sig3, &sig3, "c3", &c3_tree, &[&c2_commit])
        .expect("c3");

    repo.reference("refs/heads/main", c3, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let opened = open_repository_at(dir.path()).expect("open");
    let analytics = compute_contributor_analytics(&opened, None).expect("analytics");

    assert!(analytics.hotspots.available);
    assert_eq!(analytics.hotspots.commits_analyzed, 3);
    assert!(!analytics.hotspots.truncated);

    // Check file ranking:
    // 1. src/hot.rs (touch_count = 3, churn = 3, last = 1_700_000_200)
    // 2. src/tie_big.rs (touch_count = 2, churn = 6)
    // 3. src/a_tie_mid.rs (touch_count = 2, churn = 3)
    // 4. docs/notes.md (touch_count = 2 [added c2, deleted c3], churn = 2) -> "docs/notes.md" < "src/..."
    // 5. src/a_tie_eq.rs (touch_count = 2, churn = 2)
    // 6. src/b_tie_eq.rs (touch_count = 2, churn = 2)
    // 7. z_readme_no_ext (touch_count = 2, churn = 2)
    let files = &analytics.hotspots.files;
    assert_eq!(files[0].path, "src/hot.rs");
    assert_eq!(files[0].touch_count, 3);
    assert_eq!(files[0].additions, 3);
    assert_eq!(files[0].deletions, 0);
    assert_eq!(files[0].last_touched_timestamp, 1_700_000_200);

    assert_eq!(files[1].path, "src/tie_big.rs");
    assert_eq!(files[1].touch_count, 2);
    assert_eq!(files[1].additions + files[1].deletions, 6);

    assert_eq!(files[2].path, "src/a_tie_mid.rs");
    assert_eq!(files[3].path, "docs/notes.md");
    assert_eq!(files[3].additions, 1);
    assert_eq!(files[3].deletions, 1);
    assert_eq!(files[4].path, "src/a_tie_eq.rs");
    assert_eq!(files[5].path, "src/b_tie_eq.rs");
    assert_eq!(files[6].path, "z_readme_no_ext");

    // Renamed destination tracked cleanly
    let renamed_dst = files
        .iter()
        .find(|f| f.path == "src/rename_new.rs")
        .expect("renamed destination hotspot");
    assert_eq!(renamed_dst.touch_count, 1);
    assert_eq!(renamed_dst.last_touched_timestamp, 1_700_000_200);

    // Non-UTF8 path tracked cleanly without panicking or dropping
    let non_utf8 = files
        .iter()
        .find(|f| f.path == "bad\u{FFFD}.txt")
        .expect("non-utf8 path hotspot");
    assert_eq!(non_utf8.touch_count, 1);
    assert_eq!(non_utf8.additions, 1);

    // Binary file was recorded with 0 line stats and did NOT mark hotspots truncated
    let bin_hotspot = files
        .iter()
        .find(|f| f.path == "assets/logo.bin")
        .expect("binary file hotspot");
    assert_eq!(bin_hotspot.touch_count, 2);
    assert_eq!(bin_hotspot.additions, 0);
    assert_eq!(bin_hotspot.deletions, 0);

    // Extensions: "rs", "(no ext)", "bin", "md", "txt"
    let no_ext = analytics
        .hotspots
        .extensions
        .iter()
        .find(|e| e.extension == "(no ext)")
        .expect("no ext bucket");
    assert_eq!(no_ext.distinct_file_count, 3); // z_readme_no_ext, .gitignore, Makefile
    assert_eq!(no_ext.touch_count, 4); // z_readme_no_ext(2) + .gitignore(1) + Makefile(1)

    let md_ext = analytics
        .hotspots
        .extensions
        .iter()
        .find(|e| e.extension == "md")
        .expect("md bucket");
    assert_eq!(md_ext.distinct_file_count, 2); // Guide.MD + notes.md normalized lowercase
    assert_eq!(md_ext.touch_count, 3); // Guide.MD(1) + notes.md(2: add+delete)

    // Commit 4: huge >2 MiB blob triggers line_stats_truncated and hotspots.truncated, with 0 line stats on that blob
    let huge_text = "A".repeat(DEFAULT_MAX_FILE_DIFF_BYTES * 2 + 256);
    let c4 = commit_files(
        &repo,
        &[("data/huge.log", huge_text.as_bytes())],
        "c4 huge",
        &[c3],
        1_700_000_300,
    );
    repo.reference("refs/heads/main", c4, true, "main")
        .expect("update main");
    let opened_huge = open_repository_at(dir.path()).expect("open huge");
    let huge_analytics = compute_contributor_analytics(&opened_huge, None).expect("huge analytics");
    assert!(huge_analytics.hotspots.available);
    assert!(huge_analytics.hotspots.truncated);
    assert!(huge_analytics.line_stats_truncated);
    let log_ext = huge_analytics
        .hotspots
        .extensions
        .iter()
        .find(|e| e.extension == "log")
        .expect("log ext");
    assert_eq!(log_ext.additions, 0);
    assert_eq!(log_ext.deletions, 0);

    // Verify DEFAULT_FILE_HOTSPOTS_LIMIT (15) and DEFAULT_EXTENSION_HOTSPOTS_LIMIT (12) bounds
    let cap_dir = TempDir::new().expect("cap tempdir");
    let cap_repo = Repository::init(cap_dir.path()).expect("init cap");
    let mut owned_paths: Vec<(String, &'static [u8])> = Vec::new();
    for i in 1..=20 {
        let ext_idx = if i <= 15 { i } else { 1 };
        owned_paths.push((format!("f_{i:02}.e{ext_idx:02}"), b"line\n"));
    }
    let path_refs: Vec<(&str, &[u8])> = owned_paths.iter().map(|(p, b)| (p.as_str(), *b)).collect();
    let cap_c1 = commit_files(&cap_repo, &path_refs, "many files", &[], 1_700_000_000);
    cap_repo
        .reference("refs/heads/main", cap_c1, true, "main")
        .expect("main");
    cap_repo.set_head("refs/heads/main").expect("head");
    let opened_cap = open_repository_at(cap_dir.path()).expect("open cap");
    let cap_analytics = compute_contributor_analytics(&opened_cap, None).expect("cap analytics");
    assert_eq!(
        cap_analytics.hotspots.files.len(),
        DEFAULT_FILE_HOTSPOTS_LIMIT
    );
    assert_eq!(
        cap_analytics.hotspots.extensions.len(),
        DEFAULT_EXTENSION_HOTSPOTS_LIMIT
    );
    assert!(!cap_analytics.hotspots.truncated);
    // Extension e01 has 6 files (1 + 16..=20) so it must rank first
    assert_eq!(cap_analytics.hotspots.extensions[0].extension, "e01");
    assert_eq!(cap_analytics.hotspots.extensions[0].distinct_file_count, 6);
}

#[test]
fn enforces_truncation_truthfulness_delta_caps_and_shallow_boundaries() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");

    // Create 505 files in commit c1 (> MAX_ANALYTICS_DELTAS_PER_COMMIT = 500)
    // and keep them intact in c2 and c3 so c2/c3 each touch only 1 file.
    let many_paths: Vec<String> = (0..505).map(|i| format!("bulk/f_{i:04}.txt")).collect();
    let c1_refs: Vec<(&str, &[u8])> = many_paths
        .iter()
        .map(|p| (p.as_str(), b"x\n".as_slice()))
        .collect();
    let c1 = commit_files(&repo, &c1_refs, "c1 bulk", &[], 1_700_000_000);

    let mut c2_refs = c1_refs.clone();
    c2_refs.push(("recent/one.rs", b"pub fn one() {}\n"));
    let c2 = commit_files(&repo, &c2_refs, "c2", &[c1], 1_700_000_100);

    let mut c3_refs = c2_refs.clone();
    c3_refs.push(("recent/two.rs", b"pub fn two() {}\n"));
    let c3 = commit_files(&repo, &c3_refs, "c3", &[c2], 1_700_000_200);

    repo.reference("refs/heads/main", c3, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let opened = open_repository_at(dir.path()).expect("open");

    // 1. max_diff_commits = 2 stops before c1, setting truncated = true while cadence covers all 3 commits
    let diff_capped = compute_contributor_analytics(
        &opened,
        Some(&AnalyticsOptions {
            max_diff_commits: Some(2),
            ..AnalyticsOptions::default()
        }),
    )
    .expect("diff capped");
    assert_eq!(diff_capped.total_commits_analyzed, 3);
    assert_eq!(
        diff_capped
            .cadence
            .by_weekday
            .iter()
            .map(|w| w.commit_count)
            .sum::<usize>(),
        3
    );
    assert!(diff_capped.hotspots.available);
    assert_eq!(diff_capped.hotspots.commits_analyzed, 2);
    assert!(diff_capped.hotspots.truncated);
    assert_eq!(diff_capped.hotspots.files.len(), 2);

    // 2. limit = 2 truncates history (is_partial = true), which sets hotspots.truncated = true even with max_diff_commits = 10
    let history_capped = compute_contributor_analytics(
        &opened,
        Some(&AnalyticsOptions {
            limit: Some(2),
            max_diff_commits: Some(10),
            ..AnalyticsOptions::default()
        }),
    )
    .expect("history capped");
    assert!(history_capped.is_partial);
    assert!(history_capped.hotspots.available);
    assert_eq!(history_capped.hotspots.commits_analyzed, 2);
    assert!(history_capped.hotspots.truncated);

    // 3. max_diff_commits = 0 with include_line_stats = true -> available false, truncated true
    let zero_diff = compute_contributor_analytics(
        &opened,
        Some(&AnalyticsOptions {
            max_diff_commits: Some(0),
            ..AnalyticsOptions::default()
        }),
    )
    .expect("zero diff");
    assert!(!zero_diff.hotspots.available);
    assert_eq!(zero_diff.hotspots.commits_analyzed, 0);
    assert!(zero_diff.hotspots.truncated);
    assert!(zero_diff.hotspots.files.is_empty());

    // 4. Full diff cap hits 500-delta limit in c1 -> truncated true, distinct .txt files capped at 500
    let bulk_analytics = compute_contributor_analytics(&opened, None).expect("bulk analytics");
    assert!(bulk_analytics.hotspots.available);
    assert_eq!(bulk_analytics.hotspots.commits_analyzed, 3);
    assert!(bulk_analytics.hotspots.truncated);
    let txt_ext = bulk_analytics
        .hotspots
        .extensions
        .iter()
        .find(|e| e.extension == "txt")
        .expect("txt ext");
    assert_eq!(txt_ext.distinct_file_count, 500);

    // 5. Shallow clone boundary degrades gracefully and marks hotspots truncated
    let origin_dir = TempDir::new().expect("origin");
    let origin = Repository::init(origin_dir.path()).expect("init origin");
    let sc1 = commit_files(&origin, &[("f.rs", b"v1\n")], "sc1", &[], 1_700_000_000);
    let sc2 = commit_files(&origin, &[("f.rs", b"v2\n")], "sc2", &[sc1], 1_700_000_100);
    let sc3 = commit_files(&origin, &[("f.rs", b"v3\n")], "sc3", &[sc2], 1_700_000_200);
    origin
        .reference("refs/heads/main", sc3, true, "main")
        .expect("main");
    origin.set_head("refs/heads/main").expect("head");

    let clone_parent = TempDir::new().expect("clone parent");
    let origin_url = format!(
        "file:///{}",
        origin_dir.path().to_string_lossy().replace('\\', "/")
    );

    let depth1_status = Command::new("git")
        .current_dir(clone_parent.path())
        .args(["clone", "--depth", "1", &origin_url, "shallow1"])
        .status()
        .expect("git clone depth 1");
    assert!(depth1_status.success());

    let opened_shallow1 =
        open_repository_at(&clone_parent.path().join("shallow1")).expect("open shallow1");
    assert!(opened_shallow1.is_shallow);
    let shallow1 =
        compute_contributor_analytics(&opened_shallow1, None).expect("shallow1 analytics");
    assert_eq!(shallow1.total_commits_analyzed, 1);
    assert!(shallow1.cadence.peak_weekday.is_some());
    assert!(shallow1.cadence.peak_hour_utc.is_some());
    assert!(!shallow1.hotspots.available);
    assert_eq!(shallow1.hotspots.commits_analyzed, 0);
    assert!(shallow1.hotspots.truncated);
    assert!(shallow1.hotspots.files.is_empty());
    assert!(shallow1.hotspots.extensions.is_empty());

    // Depth 2: sc3 diffs cleanly against sc2, sc2 stops at shallow boundary -> available true, analyzed 1, truncated true
    let depth2_status = Command::new("git")
        .current_dir(clone_parent.path())
        .args(["clone", "--depth", "2", &origin_url, "shallow2"])
        .status()
        .expect("git clone depth 2");
    assert!(depth2_status.success());

    let opened_shallow2 =
        open_repository_at(&clone_parent.path().join("shallow2")).expect("open shallow2");
    let shallow2 =
        compute_contributor_analytics(&opened_shallow2, None).expect("shallow2 analytics");
    assert_eq!(shallow2.total_commits_analyzed, 2);
    assert!(shallow2.hotspots.available);
    assert_eq!(shallow2.hotspots.commits_analyzed, 1);
    assert!(shallow2.hotspots.truncated);
    assert_eq!(shallow2.hotspots.files.len(), 1);
    assert_eq!(shallow2.hotspots.files[0].path, "f.rs");
}
