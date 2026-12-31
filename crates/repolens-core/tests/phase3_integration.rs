use std::collections::BTreeMap;
use std::process::Command;

use git2::{Oid, Repository, Signature, Time};
use repolens_core::{
    compare_references, compute_commit_diff, compute_contributor_analytics, inspect_commit_detail,
    open_repository_at, AnalyticsOptions, CompareOptions, CoreError, DiffLineKind, DiffOptions,
    ErrorCode, FileChangeStatus, ParentComparisonMode, DEFAULT_MAX_FILE_DIFF_BYTES,
    DEFAULT_MAX_FILE_DIFF_LINES,
};
use tempfile::TempDir;

fn make_sig(name: &str, email: &str, seconds: i64) -> Signature<'static> {
    Signature::new(name, email, &Time::new(seconds, 0)).expect("valid signature")
}

fn commit_tree_entries(
    repo: &Repository,
    entries: &[(&str, &[u8], i32)],
    message: &str,
    parents: &[Oid],
    author: (&str, &str, i64),
) -> Oid {
    let mut tb = repo.treebuilder(None).expect("treebuilder");
    for (path, bytes, mode) in entries {
        let blob = repo.blob(bytes).expect("blob");
        tb.insert(path, blob, *mode).expect("insert entry");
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
    commit_tree_entries(
        repo,
        &entries,
        message,
        parents,
        ("Waiz", "waiz@example.com", timestamp),
    )
}

#[test]
fn inspects_root_added_modified_deleted_renamed_typechange_binary_and_empty_commits() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");

    // 1. Root commit against EmptyTree
    let c_root = commit_files(
        &repo,
        &[
            ("keep.txt", b"line 1\nline 2\nline 3\n"),
            ("delete_me.txt", b"goodbye\nworld\n"),
            ("rename_src.txt", b"a\nb\nc\nd\ne\nf\ng\n"),
            ("kind.txt", b"regular content\n"),
        ],
        "Root commit\n\nDetailed body line",
        &[],
        1_700_000_000,
    );

    let root_detail = inspect_commit_detail(&repo, &c_root.to_string(), None).expect("root detail");
    assert!(root_detail.is_root);
    assert!(!root_detail.is_merge);
    assert_eq!(root_detail.comparison_mode, ParentComparisonMode::EmptyTree);
    assert_eq!(root_detail.compared_parent_oid, None);
    assert_eq!(root_detail.changed_file_count, 4);
    assert_eq!(root_detail.total_additions, 13);
    assert_eq!(root_detail.total_deletions, 0);
    assert!(!root_detail.stats_truncated);
    assert!(root_detail
        .files
        .iter()
        .all(|f| f.status == FileChangeStatus::Added));

    // Short prefix lookup (7 hex chars) works
    let short_prefix = &c_root.to_string()[..7];
    let root_diff = compute_commit_diff(&repo, short_prefix, None).expect("root diff by prefix");
    assert_eq!(root_diff.oid, c_root.to_string());
    assert_eq!(root_diff.comparison_mode, ParentComparisonMode::EmptyTree);
    assert!(!root_diff.is_empty);
    assert!(!root_diff.truncated);

    // 2. Commit with Modified, Deleted, Renamed, Typechange, Added, and Binary
    let png_like_binary = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x01binary";
    let c_changes = commit_tree_entries(
        &repo,
        &[
            (
                "keep.txt",
                b"line 1\r\nline 2 modified\r\nline 3\r\nline 4\r\n",
                0o100644,
            ),
            ("rename_dst.txt", b"a\nb\nc\nd\ne\nf\ng\n", 0o100644),
            ("kind.txt", b"target/path", 0o120000),
            ("added.txt", b"hello\n", 0o100644),
            ("logo.bin", png_like_binary, 0o100644),
        ],
        "Mixed changes",
        &[c_root],
        ("Waiz", "waiz@example.com", 1_700_000_100),
    );
    repo.reference("refs/heads/main", c_changes, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let detail =
        inspect_commit_detail(&repo, &c_changes.to_string(), None).expect("changes detail");
    assert_eq!(detail.comparison_mode, ParentComparisonMode::Parent);
    assert_eq!(detail.compared_parent_oid, Some(c_root.to_string()));
    assert!(detail
        .decorations
        .iter()
        .any(|d| d.name == "main" && d.is_head));

    let diff = compute_commit_diff(&repo, &c_changes.to_string(), None).expect("changes diff");
    assert!(!diff.is_empty);
    assert_eq!(diff.comparison_mode, ParentComparisonMode::Parent);

    let by_path: BTreeMap<&str, _> = diff.files.iter().map(|f| (f.path.as_str(), f)).collect();
    assert_eq!(by_path["added.txt"].status, FileChangeStatus::Added);
    assert_eq!(by_path["delete_me.txt"].status, FileChangeStatus::Deleted);
    assert_eq!(by_path["keep.txt"].status, FileChangeStatus::Modified);
    assert_eq!(by_path["kind.txt"].status, FileChangeStatus::Typechange);
    assert_eq!(by_path["rename_dst.txt"].status, FileChangeStatus::Renamed);
    assert_eq!(
        by_path["rename_dst.txt"].old_path.as_deref(),
        Some("rename_src.txt")
    );

    let bin_file = by_path["logo.bin"];
    assert!(bin_file.is_binary);
    assert!(bin_file.hunks.is_empty());
    assert_eq!(bin_file.additions, 0);
    assert_eq!(bin_file.deletions, 0);

    // Check hunk line types, line numbers, and stripped \r\n / \n
    let keep_file = by_path["keep.txt"];
    assert!(!keep_file.hunks.is_empty());
    let hunk = &keep_file.hunks[0];
    assert!(!hunk.header.ends_with('\n'));
    assert!(hunk.lines.iter().any(|l| {
        l.kind == DiffLineKind::Deleted
            && l.old_line_no == Some(2)
            && l.new_line_no.is_none()
            && l.content == "line 2"
    }));
    assert!(hunk.lines.iter().any(|l| {
        l.kind == DiffLineKind::Added
            && l.old_line_no.is_none()
            && l.new_line_no == Some(2)
            && l.content == "line 2 modified"
    }));
    assert!(hunk
        .lines
        .iter()
        .all(|l| !l.content.ends_with('\n') && !l.content.ends_with('\r')));

    // 3. Empty commit (identical tree to parent)
    let c_changes_commit = repo.find_commit(c_changes).expect("find c_changes");
    let c_changes_tree = c_changes_commit.tree().expect("tree");
    let sig = make_sig("Waiz", "waiz@example.com", 1_700_000_200);
    let c_empty = repo
        .commit(
            None,
            &sig,
            &sig,
            "Empty commit",
            &c_changes_tree,
            &[&c_changes_commit],
        )
        .expect("empty commit");

    let empty_diff = compute_commit_diff(&repo, &c_empty.to_string(), None).expect("empty diff");
    assert!(empty_diff.is_empty);
    assert_eq!(empty_diff.total_changed_files, 0);
    assert!(empty_diff.files.is_empty());
    assert!(!empty_diff.truncated);
}

#[test]
fn compares_merge_commit_against_first_parent_and_rejects_invalid_lookups() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");

    let base = commit_files(
        &repo,
        &[("base.txt", b"base\n")],
        "Base",
        &[],
        1_700_000_000,
    );
    let main_1 = commit_files(
        &repo,
        &[("base.txt", b"base\n"), ("main.txt", b"m1\n")],
        "Main 1",
        &[base],
        1_700_000_010,
    );
    let side_1 = commit_files(
        &repo,
        &[("base.txt", b"base\n"), ("side.txt", b"s1\n")],
        "Side 1",
        &[base],
        1_700_000_020,
    );
    let merge = commit_files(
        &repo,
        &[
            ("base.txt", b"base\n"),
            ("main.txt", b"m1\n"),
            ("side.txt", b"s1\n"),
        ],
        "Merge side into main",
        &[main_1, side_1],
        1_700_000_030,
    );
    repo.reference("refs/heads/main", merge, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let detail = inspect_commit_detail(&repo, &merge.to_string(), None).expect("merge detail");
    assert!(detail.is_merge);
    assert_eq!(detail.comparison_mode, ParentComparisonMode::FirstParent);
    assert_eq!(detail.compared_parent_oid, Some(main_1.to_string()));
    assert_eq!(detail.changed_file_count, 1);
    assert_eq!(detail.files[0].path, "side.txt");

    let diff = compute_commit_diff(&repo, &merge.to_string(), None).expect("merge diff");
    assert_eq!(diff.comparison_mode, ParentComparisonMode::FirstParent);
    assert_eq!(diff.compared_parent_oid, Some(main_1.to_string()));
    assert_eq!(diff.files.len(), 1);
    assert_eq!(diff.files[0].path, "side.txt");

    // Branch names and short/invalid strings must NOT resolve as commit OIDs
    for bad in [
        "main",
        "HEAD",
        "abc",
        "zzzz",
        "0000000000000000000000000000000000000000",
    ] {
        let err = compute_commit_diff(&repo, bad, None).expect_err("invalid commit should error");
        assert_eq!(err.code(), ErrorCode::CommitNotFound, "input: {bad}");
        let err2 = inspect_commit_detail(&repo, bad, None).expect_err("detail should error");
        assert_eq!(err2.code(), ErrorCode::CommitNotFound, "input: {bad}");
    }
}

#[test]
fn enforces_diff_safeguards_zero_limits_per_file_caps_and_huge_blobs() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");

    // Reject zero limits with DiffUnavailable
    for bad_opts in [
        DiffOptions {
            max_files: Some(0),
            ..DiffOptions::default()
        },
        DiffOptions {
            max_lines: Some(0),
            ..DiffOptions::default()
        },
        DiffOptions {
            max_bytes: Some(0),
            ..DiffOptions::default()
        },
    ] {
        let err = compute_commit_diff(&repo, "1234", Some(&bad_opts)).expect_err("zero fails");
        assert_eq!(err.code(), ErrorCode::DiffUnavailable);
        let err2 = inspect_commit_detail(&repo, "1234", Some(&bad_opts)).expect_err("zero fails");
        assert_eq!(err2.code(), ErrorCode::DiffUnavailable);
    }

    // Build commit with 4 files (including one >4,000-line file and one >1 MiB huge text blob)
    let many_lines: String = (0..(DEFAULT_MAX_FILE_DIFF_LINES + 250))
        .map(|i| format!("line-{i:04}\n"))
        .collect();
    let huge_blob_text = "A".repeat(DEFAULT_MAX_FILE_DIFF_BYTES * 2 + 128);

    let c1 = commit_files(
        &repo,
        &[
            ("a_small.txt", b"1\n2\n3\n4\n5\n6\n7\n8\n"),
            ("b_many_lines.txt", many_lines.as_bytes()),
            ("c_huge.txt", huge_blob_text.as_bytes()),
            ("d_tail.txt", b"tail line\n"),
        ],
        "Large diff test",
        &[],
        1_700_000_000,
    );

    // 1. max_files = 2 truncates both detail and diff
    let detail_capped = inspect_commit_detail(
        &repo,
        &c1.to_string(),
        Some(&DiffOptions {
            max_files: Some(2),
            ..DiffOptions::default()
        }),
    )
    .expect("detail max_files");
    assert_eq!(detail_capped.changed_file_count, 4);
    assert_eq!(detail_capped.files.len(), 2);
    assert!(detail_capped.stats_truncated);
    assert!(detail_capped.truncation_reason.is_some());

    let diff_capped_files = compute_commit_diff(
        &repo,
        &c1.to_string(),
        Some(&DiffOptions {
            max_files: Some(2),
            ..DiffOptions::default()
        }),
    )
    .expect("diff max_files");
    assert_eq!(diff_capped_files.total_changed_files, 4);
    assert_eq!(diff_capped_files.files.len(), 2);
    assert!(diff_capped_files.truncated);

    // 2. max_lines = 5 stops cleanly across files
    let diff_capped_lines = compute_commit_diff(
        &repo,
        &c1.to_string(),
        Some(&DiffOptions {
            max_lines: Some(5),
            ..DiffOptions::default()
        }),
    )
    .expect("diff max_lines");
    assert!(diff_capped_lines.truncated);
    let total_emitted_lines: usize = diff_capped_lines
        .files
        .iter()
        .flat_map(|f| f.hunks.iter())
        .map(|h| h.lines.len())
        .sum();
    assert_eq!(total_emitted_lines, 5);

    // 3. max_bytes = 25 stops cleanly
    let diff_capped_bytes = compute_commit_diff(
        &repo,
        &c1.to_string(),
        Some(&DiffOptions {
            max_bytes: Some(25),
            ..DiffOptions::default()
        }),
    )
    .expect("diff max_bytes");
    assert!(diff_capped_bytes.truncated);
    assert!(diff_capped_bytes.truncation_reason.is_some());

    // 4. Default options cap per-file lines at 4,000, omit huge >1 MiB blob, and still include d_tail.txt!
    let default_diff = compute_commit_diff(&repo, &c1.to_string(), None).expect("default diff");
    assert!(default_diff.truncated);
    assert_eq!(default_diff.files.len(), 4);

    let b_file = default_diff
        .files
        .iter()
        .find(|f| f.path == "b_many_lines.txt")
        .expect("b_many_lines");
    assert!(b_file.truncated);
    let b_emitted: usize = b_file.hunks.iter().map(|h| h.lines.len()).sum();
    assert_eq!(b_emitted, DEFAULT_MAX_FILE_DIFF_LINES);

    let c_file = default_diff
        .files
        .iter()
        .find(|f| f.path == "c_huge.txt")
        .expect("c_huge");
    assert!(c_file.truncated);
    assert!(c_file.hunks.is_empty());

    let d_file = default_diff
        .files
        .iter()
        .find(|f| f.path == "d_tail.txt")
        .expect("d_tail");
    assert!(!d_file.truncated);
    assert_eq!(d_file.additions, 1);

    // 5. Hard upper clamp accepts > 1000 max_files without failing
    let clamped_diff = compute_commit_diff(
        &repo,
        &c1.to_string(),
        Some(&DiffOptions {
            max_files: Some(5_000),
            max_lines: Some(500_000),
            max_bytes: Some(64 * 1024 * 1024),
        }),
    )
    .expect("clamped options succeed");
    assert_eq!(clamped_diff.files.len(), 4);
}

#[test]
fn shallow_clone_boundary_returns_diff_unavailable_while_analytics_degrades_gracefully() {
    let origin_dir = TempDir::new().expect("origin");
    let origin = Repository::init(origin_dir.path()).expect("init origin");
    let c1 = commit_files(&origin, &[("f.txt", b"v1\n")], "c1", &[], 1_700_000_001);
    let c2 = commit_files(&origin, &[("f.txt", b"v2\n")], "c2", &[c1], 1_700_000_002);
    origin
        .reference("refs/heads/main", c2, true, "main")
        .expect("main");
    origin.set_head("refs/heads/main").expect("head");

    let clone_parent = TempDir::new().expect("clone parent");
    let origin_url = format!(
        "file:///{}",
        origin_dir.path().to_string_lossy().replace('\\', "/")
    );
    let status = Command::new("git")
        .current_dir(clone_parent.path())
        .args(["clone", "--depth", "1", &origin_url, "shallow"])
        .status()
        .expect("git clone");
    assert!(status.success());

    let shallow_path = clone_parent.path().join("shallow");
    let opened = open_repository_at(&shallow_path).expect("open shallow");
    assert!(opened.is_shallow);

    let detail_err =
        inspect_commit_detail(&opened.repo, &c2.to_string(), None).expect_err("shallow detail");
    assert_eq!(detail_err.code(), ErrorCode::DiffUnavailable);

    let diff_err =
        compute_commit_diff(&opened.repo, &c2.to_string(), None).expect_err("shallow diff");
    assert_eq!(diff_err.code(), ErrorCode::DiffUnavailable);

    let analytics = compute_contributor_analytics(&opened, None).expect("shallow analytics");
    assert_eq!(analytics.total_commits_analyzed, 1);
    assert!(analytics.line_stats_truncated);
    assert!(!analytics.line_stats_available);
}

#[test]
fn compares_diverged_identical_disjoint_and_missing_references() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");

    // Empty unborn repo returns EmptyRepository
    repo.set_head("refs/heads/main").expect("unborn");
    let empty_err =
        compare_references(&repo, "main", "HEAD", None).expect_err("empty repo compare fails");
    assert_eq!(empty_err.code(), ErrorCode::EmptyRepository);

    let base = commit_files(
        &repo,
        &[("shared.txt", b"v1\n")],
        "Base",
        &[],
        1_700_000_000,
    );
    let main_2 = commit_files(
        &repo,
        &[("shared.txt", b"v1\n"), ("main_only.txt", b"m1\n")],
        "Main 2",
        &[base],
        1_700_000_010,
    );
    let feat_1 = commit_files(
        &repo,
        &[("shared.txt", b"v1\nv2\n"), ("feat.txt", b"f1\n")],
        "Feat 1",
        &[base],
        1_700_000_020,
    );
    let feat_2 = commit_files(
        &repo,
        &[("shared.txt", b"v1\nv2\n"), ("feat.txt", b"f1\nf2\n")],
        "Feat 2",
        &[feat_1],
        1_700_000_030,
    );
    let orphan = commit_files(
        &repo,
        &[("orphan.txt", b"orphan\n")],
        "Orphan root",
        &[],
        1_700_000_040,
    );

    repo.reference("refs/heads/main", main_2, true, "main")
        .expect("main");
    repo.reference("refs/heads/feat", feat_2, true, "feat")
        .expect("feat");
    repo.reference("refs/heads/main-alias", main_2, true, "main-alias")
        .expect("alias");
    repo.reference("refs/heads/orphan", orphan, true, "orphan")
        .expect("orphan");
    repo.set_head("refs/heads/main").expect("head");

    // 1. Diverged branches
    let cmp = compare_references(&repo, "main", "feat", None).expect("compare diverged");
    assert!(!cmp.is_identical);
    assert_eq!(cmp.base_oid, main_2.to_string());
    assert_eq!(cmp.target_oid, feat_2.to_string());
    assert_eq!(cmp.merge_base_oid, Some(base.to_string()));
    assert_eq!(cmp.ahead_count, 2);
    assert_eq!(cmp.behind_count, 1);
    assert_eq!(cmp.ahead_commits.len(), 2);
    assert_eq!(cmp.behind_commits.len(), 1);
    assert!(!cmp.ahead_truncated);
    assert!(!cmp.behind_truncated);
    assert_eq!(cmp.changed_file_count, 3);
    assert!(!cmp.files_truncated);

    // 2. Bounded commit_limit + max_diff_files
    let limited = compare_references(
        &repo,
        "main",
        "feat",
        Some(&CompareOptions {
            commit_limit: Some(1),
            max_diff_files: Some(1),
        }),
    )
    .expect("limited compare");
    assert_eq!(limited.ahead_count, 2);
    assert_eq!(limited.ahead_commits.len(), 1);
    assert!(limited.ahead_truncated);
    assert_eq!(limited.changed_file_count, 3);
    assert_eq!(limited.files.len(), 1);
    assert!(limited.files_truncated);
    assert!(limited.truncation_reason.is_some());

    // 3. Identical references
    let identical = compare_references(&repo, "main", "main-alias", None).expect("identical");
    assert!(identical.is_identical);
    assert_eq!(identical.ahead_count, 0);
    assert_eq!(identical.behind_count, 0);
    assert_eq!(identical.merge_base_oid, Some(main_2.to_string()));
    assert_eq!(identical.changed_file_count, 0);
    assert!(identical.files.is_empty());

    // 4. Disjoint orphan branch (merge_base_oid == None)
    let disjoint = compare_references(&repo, "main", "orphan", None).expect("disjoint");
    assert!(!disjoint.is_identical);
    assert_eq!(disjoint.merge_base_oid, None);
    assert_eq!(disjoint.ahead_count, 1);
    assert_eq!(disjoint.behind_count, 2);
    assert!(disjoint.changed_file_count >= 1);

    // 5. Missing reference returns ReferenceNotFound
    let missing =
        compare_references(&repo, "main", "does-not-exist", None).expect_err("missing ref");
    assert_eq!(missing.code(), ErrorCode::ReferenceNotFound);

    // 6. Blob tag returns UnsupportedRepositoryState
    let blob_oid = repo.blob(b"raw").expect("blob");
    let blob_obj = repo.find_object(blob_oid, None).expect("obj");
    repo.tag_lightweight("blob-tag", &blob_obj, false)
        .expect("blob tag");
    let non_commit = compare_references(&repo, "main", "blob-tag", None)
        .expect_err("non-commit tag compare fails");
    assert_eq!(non_commit.code(), ErrorCode::UnsupportedRepositoryState);
}

fn commit_raw_author(
    repo: &Repository,
    entries: &[(&str, &[u8], i32)],
    message: &str,
    parents: &[Oid],
    author_name: &str,
    author_email: &str,
    timestamp: i64,
) -> Oid {
    let mut tb = repo.treebuilder(None).expect("treebuilder");
    for (path, bytes, mode) in entries {
        let blob = repo.blob(bytes).expect("blob");
        tb.insert(path, blob, *mode).expect("insert entry");
    }
    let tree_oid = tb.write().expect("write tree");

    let mut raw = Vec::new();
    raw.extend_from_slice(format!("tree {tree_oid}\n").as_bytes());
    for parent in parents {
        raw.extend_from_slice(format!("parent {parent}\n").as_bytes());
    }
    raw.extend_from_slice(
        format!("author {author_name} <{author_email}> {timestamp} +0000\n").as_bytes(),
    );
    raw.extend_from_slice(
        format!("committer {author_name} <{author_email}> {timestamp} +0000\n").as_bytes(),
    );
    raw.extend_from_slice(format!("\n{message}\n").as_bytes());

    repo.odb()
        .expect("odb")
        .write(git2::ObjectType::Commit, &raw)
        .expect("write raw commit")
}

#[test]
fn computes_contributor_analytics_normalization_utc_buckets_and_truncation_bounds() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    repo.set_head("refs/heads/main").expect("unborn");

    // 1. Empty repository
    let opened_empty = open_repository_at(dir.path()).expect("open empty");
    let empty_analytics =
        compute_contributor_analytics(&opened_empty, None).expect("empty analytics");
    assert!(empty_analytics.overview.is_empty);
    assert_eq!(empty_analytics.total_commits_analyzed, 0);
    assert!(!empty_analytics.is_partial);
    assert!(!empty_analytics.line_stats_available);
    assert_eq!(empty_analytics.contributor_count, 0);
    assert!(empty_analytics.activity_by_day.is_empty());

    // 2. Commits across leap day 2024-02-29 and 2024-03-01 with mixed email casing and missing email
    // 2024-02-29 12:00:00 UTC = 1709208000
    // 2024-03-01 00:15:00 UTC = 1709252100
    let c1 = commit_tree_entries(
        &repo,
        &[("a.txt", b"1\n2\n", 0o100644)],
        "c1",
        &[],
        ("Alice Old", "  ALICE@Example.com ", 1_709_208_000),
    );
    let c2 = commit_tree_entries(
        &repo,
        &[("a.txt", b"1\n2\n3\n", 0o100644)],
        "c2",
        &[c1],
        ("Alice Smith", "alice@example.com", 1_709_252_100),
    );
    let c3 = commit_raw_author(
        &repo,
        &[("b.txt", b"bob\n", 0o100644)],
        "c3",
        &[c2],
        "Bob",
        "",
        1_709_252_200,
    );
    let c4 = commit_raw_author(
        &repo,
        &[("c.txt", b"anon\n", 0o100644)],
        "c4",
        &[c3],
        "   ",
        "   ",
        1_709_252_300,
    );

    repo.reference("refs/heads/main", c4, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let opened = open_repository_at(dir.path()).expect("open");
    let full = compute_contributor_analytics(&opened, None).expect("full analytics");

    assert!(!full.overview.is_empty);
    assert!(!full.history_truncated);
    assert!(!full.is_partial);
    assert!(!full.overview.is_partial);
    assert_eq!(full.total_commits_analyzed, 4);
    assert_eq!(full.contributor_count, 3);
    assert!(full.line_stats_available);
    assert_eq!(full.line_stats_commits_analyzed, 4);
    assert!(!full.line_stats_truncated);
    assert_eq!(full.total_additions, 5);
    assert_eq!(full.total_deletions, 4);
    assert_eq!(full.overview.active_days_count, 2);
    assert_eq!(
        full.overview.earliest_visible_timestamp,
        Some(1_709_208_000)
    );
    assert_eq!(full.overview.latest_commit_timestamp, Some(1_709_252_300));

    let alice = &full.contributors[0];
    assert_eq!(alice.identity_key, "alice@example.com");
    assert_eq!(alice.email.as_deref(), Some("alice@example.com"));
    assert_eq!(alice.display_name, "Alice Smith");
    assert_eq!(alice.commit_count, 2);
    assert_eq!(alice.share_percent, 50.0);
    assert_eq!(alice.additions, 3);
    assert_eq!(alice.first_commit_timestamp, 1_709_208_000);
    assert_eq!(alice.last_commit_timestamp, 1_709_252_100);

    let bob = full
        .contributors
        .iter()
        .find(|c| c.identity_key == "name:bob")
        .expect("bob normalized by name");
    assert_eq!(bob.email, None);
    assert_eq!(bob.share_percent, 25.0);
    assert_eq!(bob.additions, 1);
    assert_eq!(bob.deletions, 3);

    let unknown = full
        .contributors
        .iter()
        .find(|c| c.identity_key == "unknown")
        .expect("unknown contributor");
    assert_eq!(unknown.email, None);
    assert_eq!(unknown.additions, 1);
    assert_eq!(unknown.deletions, 1);

    let day_periods: Vec<&str> = full
        .activity_by_day
        .iter()
        .map(|b| b.period.as_str())
        .collect();
    assert_eq!(day_periods, vec!["2024-02-29", "2024-03-01"]);
    let month_periods: Vec<&str> = full
        .activity_by_month
        .iter()
        .map(|b| b.period.as_str())
        .collect();
    assert_eq!(month_periods, vec!["2024-02", "2024-03"]);

    // 3. Truncated history marks is_partial = true, and max_diff_commits caps line stats
    let partial = compute_contributor_analytics(
        &opened,
        Some(&AnalyticsOptions {
            limit: Some(2),
            max_diff_commits: Some(1),
            ..AnalyticsOptions::default()
        }),
    )
    .expect("partial analytics");
    assert!(partial.history_truncated);
    assert!(partial.is_partial);
    assert!(partial.overview.is_partial);
    assert_eq!(partial.total_commits_analyzed, 2);
    assert!(partial.line_stats_truncated);
    assert_eq!(partial.line_stats_commits_analyzed, 1);

    // 4. Disabling line stats leaves line_stats_available = false
    let no_lines = compute_contributor_analytics(
        &opened,
        Some(&AnalyticsOptions {
            include_line_stats: false,
            ..AnalyticsOptions::default()
        }),
    )
    .expect("no line stats");
    assert!(!no_lines.line_stats_available);
    assert!(!no_lines.line_stats_truncated);
    assert_eq!(no_lines.line_stats_commits_analyzed, 0);
    assert_eq!(no_lines.total_additions, 0);
    assert_eq!(no_lines.total_deletions, 0);

    // Verify CoreError::code compatibility for any unexpected error check
    let _ = CoreError::EmptyRepository.code();
}

#[test]
fn handles_non_utf8_tree_entry_paths_without_panicking() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");

    let sig = make_sig("Waiz", "waiz@example.com", 1_700_000_000);
    let content = b"line 1\nline 2\nline 3\nline 4\n";
    let blob = repo.blob(content).expect("blob");

    let mut tb1 = repo.treebuilder(None).expect("treebuilder");
    tb1.insert(b"bad\xff.txt".as_slice(), blob, 0o100644)
        .expect("insert non-utf8 entry");
    let tree1_oid = tb1.write().expect("write tree1");
    let tree1 = repo.find_tree(tree1_oid).expect("find tree1");
    let c1 = repo
        .commit(None, &sig, &sig, "non-utf8 path root", &tree1, &[])
        .expect("commit c1");

    let detail1 = inspect_commit_detail(&repo, &c1.to_string(), None).expect("detail1");
    assert_eq!(detail1.changed_file_count, 1);
    assert_eq!(detail1.files[0].status, FileChangeStatus::Added);
    assert_eq!(detail1.files[0].path, "bad\u{FFFD}.txt");

    let diff1 = compute_commit_diff(&repo, &c1.to_string(), None).expect("diff1");
    assert_eq!(diff1.files.len(), 1);
    assert_eq!(diff1.files[0].path, "bad\u{FFFD}.txt");

    let mut tb2 = repo.treebuilder(None).expect("treebuilder2");
    tb2.insert(b"renamed\xfe.txt".as_slice(), blob, 0o100644)
        .expect("insert renamed non-utf8 entry");
    let tree2_oid = tb2.write().expect("write tree2");
    let tree2 = repo.find_tree(tree2_oid).expect("find tree2");
    let c1_commit = repo.find_commit(c1).expect("find c1");
    let sig2 = make_sig("Waiz", "waiz@example.com", 1_700_000_010);
    let c2 = repo
        .commit(
            None,
            &sig2,
            &sig2,
            "rename non-utf8 path",
            &tree2,
            &[&c1_commit],
        )
        .expect("commit c2");

    let detail2 = inspect_commit_detail(&repo, &c2.to_string(), None).expect("detail2");
    assert_eq!(detail2.files.len(), 1);
    assert_eq!(detail2.files[0].status, FileChangeStatus::Renamed);
    assert_eq!(detail2.files[0].path, "renamed\u{FFFD}.txt");
    assert_eq!(
        detail2.files[0].old_path.as_deref(),
        Some("bad\u{FFFD}.txt")
    );

    let diff2 = compute_commit_diff(&repo, &c2.to_string(), None).expect("diff2");
    assert_eq!(diff2.files.len(), 1);
    assert_eq!(diff2.files[0].status, FileChangeStatus::Renamed);
    assert_eq!(diff2.files[0].path, "renamed\u{FFFD}.txt");
    assert_eq!(diff2.files[0].old_path.as_deref(), Some("bad\u{FFFD}.txt"));

    repo.reference("refs/heads/b1", c1, true, "b1").expect("b1");
    repo.reference("refs/heads/b2", c2, true, "b2").expect("b2");
    let cmp = compare_references(&repo, "b1", "b2", None).expect("compare non-utf8");
    assert_eq!(cmp.changed_file_count, 1);
    assert_eq!(cmp.files[0].status, FileChangeStatus::Renamed);
    assert_eq!(cmp.files[0].path, "renamed\u{FFFD}.txt");
    assert_eq!(cmp.files[0].old_path.as_deref(), Some("bad\u{FFFD}.txt"));
}

#[test]
fn handles_oversized_identical_rename_and_giant_candidates_without_binary_misclassification() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");

    let huge_size = DEFAULT_MAX_FILE_DIFF_BYTES * 2 + 256;
    let huge_renamed = "R".repeat(huge_size);
    let huge_modified_v1 = "M".repeat(huge_size);
    let huge_modified_v2 = format!("{}Z", "M".repeat(huge_size));
    let huge_added = "A".repeat(huge_size + 128);
    let huge_extra = "X".repeat(huge_size + 256);

    let c1 = commit_files(
        &repo,
        &[
            ("rename_src_huge.txt", huge_renamed.as_bytes()),
            ("modified_huge.txt", huge_modified_v1.as_bytes()),
        ],
        "Initial huge blobs",
        &[],
        1_700_000_000,
    );

    // Modified + added giant blobs with no delete/typechange candidates skip find_similar
    let c2 = commit_files(
        &repo,
        &[
            ("rename_src_huge.txt", huge_renamed.as_bytes()),
            ("modified_huge.txt", huge_modified_v2.as_bytes()),
            ("added_huge.txt", huge_added.as_bytes()),
        ],
        "Modified and added huge blobs",
        &[c1],
        1_700_000_010,
    );

    let c2_diff = compute_commit_diff(&repo, &c2.to_string(), None).expect("c2 diff");
    assert!(c2_diff.truncated);
    let c2_by_path: BTreeMap<&str, _> =
        c2_diff.files.iter().map(|f| (f.path.as_str(), f)).collect();
    assert_eq!(
        c2_by_path["modified_huge.txt"].status,
        FileChangeStatus::Modified
    );
    assert!(!c2_by_path["modified_huge.txt"].is_binary);
    assert!(c2_by_path["modified_huge.txt"].truncated);
    assert_eq!(c2_by_path["added_huge.txt"].status, FileChangeStatus::Added);
    assert!(!c2_by_path["added_huge.txt"].is_binary);
    assert!(c2_by_path["added_huge.txt"].truncated);

    // Identical >1 MiB rename + modified + added giant candidate blobs use exact OID matching
    let c3 = commit_files(
        &repo,
        &[
            ("rename_dst_huge.txt", huge_renamed.as_bytes()),
            ("modified_huge.txt", huge_modified_v1.as_bytes()),
            ("added_huge.txt", huge_added.as_bytes()),
            ("extra_huge.txt", huge_extra.as_bytes()),
        ],
        "Identical huge rename plus giant candidates",
        &[c2],
        1_700_000_020,
    );

    let c3_detail = inspect_commit_detail(&repo, &c3.to_string(), None).expect("c3 detail");
    assert!(c3_detail.stats_truncated);
    assert_eq!(c3_detail.changed_file_count, 3);
    assert!(c3_detail.files.iter().all(|f| !f.is_binary));

    let c3_diff = compute_commit_diff(&repo, &c3.to_string(), None).expect("c3 diff");
    assert!(c3_diff.truncated);
    assert_eq!(c3_diff.files.len(), 3);

    let c3_by_path: BTreeMap<&str, _> =
        c3_diff.files.iter().map(|f| (f.path.as_str(), f)).collect();
    assert_eq!(
        c3_by_path["rename_dst_huge.txt"].status,
        FileChangeStatus::Renamed
    );
    assert_eq!(
        c3_by_path["rename_dst_huge.txt"].old_path.as_deref(),
        Some("rename_src_huge.txt")
    );
    assert!(!c3_by_path["rename_dst_huge.txt"].is_binary);
    assert!(c3_by_path["rename_dst_huge.txt"].truncated);

    assert_eq!(
        c3_by_path["modified_huge.txt"].status,
        FileChangeStatus::Modified
    );
    assert!(!c3_by_path["modified_huge.txt"].is_binary);
    assert!(c3_by_path["modified_huge.txt"].truncated);

    assert_eq!(c3_by_path["extra_huge.txt"].status, FileChangeStatus::Added);
    assert!(!c3_by_path["extra_huge.txt"].is_binary);
    assert!(c3_by_path["extra_huge.txt"].truncated);
}

#[test]
fn shallow_clone_boundary_with_non_utf8_author_returns_diff_unavailable() {
    let origin_dir = TempDir::new().expect("origin");
    let origin = Repository::init(origin_dir.path()).expect("init origin");
    let c1 = commit_files(&origin, &[("f.txt", b"v1\n")], "c1", &[], 1_700_000_001);

    let mut tb = origin.treebuilder(None).expect("treebuilder");
    let blob_v2 = origin.blob(b"v2\n").expect("blob");
    tb.insert("f.txt", blob_v2, 0o100644).expect("insert");
    let tree_oid = tb.write().expect("write tree");

    let mut raw_commit = Vec::new();
    raw_commit.extend_from_slice(format!("tree {tree_oid}\n").as_bytes());
    raw_commit.extend_from_slice(format!("parent {c1}\n").as_bytes());
    raw_commit.extend_from_slice(b"author Non\xffUtf8 <bad@example.com> 1700000002 +0000\n");
    raw_commit.extend_from_slice(b"committer Non\xffUtf8 <bad@example.com> 1700000002 +0000\n");
    raw_commit.extend_from_slice(b"\nc2 non-utf8 author\n");
    let c2 = origin
        .odb()
        .expect("odb")
        .write(git2::ObjectType::Commit, &raw_commit)
        .expect("write raw commit");

    origin
        .reference("refs/heads/main", c2, true, "main")
        .expect("main");
    origin.set_head("refs/heads/main").expect("head");

    let clone_parent = TempDir::new().expect("clone parent");
    let origin_url = format!(
        "file:///{}",
        origin_dir.path().to_string_lossy().replace('\\', "/")
    );
    let status = Command::new("git")
        .current_dir(clone_parent.path())
        .args(["clone", "--depth", "1", &origin_url, "shallow"])
        .status()
        .expect("git clone");
    assert!(status.success());

    let shallow_path = clone_parent.path().join("shallow");
    let opened = open_repository_at(&shallow_path).expect("open shallow");
    assert!(opened.is_shallow);

    let detail_err = inspect_commit_detail(&opened.repo, &c2.to_string(), None)
        .expect_err("shallow detail must fail");
    assert_eq!(detail_err.code(), ErrorCode::DiffUnavailable);

    let diff_err = compute_commit_diff(&opened.repo, &c2.to_string(), None)
        .expect_err("shallow diff must fail");
    assert_eq!(diff_err.code(), ErrorCode::DiffUnavailable);
}

#[test]
fn comparing_unborn_head_against_existing_branch_returns_unsupported_state() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");

    let c1 = commit_files(
        &repo,
        &[("a.txt", b"hello\n")],
        "Initial",
        &[],
        1_700_000_000,
    );
    repo.reference("refs/heads/main", c1, true, "main")
        .expect("main");
    repo.set_head("refs/heads/unborn").expect("unborn head");

    let err_base = compare_references(&repo, "HEAD", "main", None)
        .expect_err("comparing unborn HEAD base must fail");
    assert_eq!(err_base.code(), ErrorCode::UnsupportedRepositoryState);
    assert!(err_base.to_string().contains("unborn"));

    let err_target = compare_references(&repo, "main", "HEAD", None)
        .expect_err("comparing unborn HEAD target must fail");
    assert_eq!(err_target.code(), ErrorCode::UnsupportedRepositoryState);
    assert!(err_target.to_string().contains("unborn"));
}
