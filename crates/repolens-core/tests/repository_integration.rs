use std::fs;
use std::path::Path;

use git2::{Oid, Repository, Signature, Time};
use repolens_core::{
    canonicalize_clean_path, discover_references, open_repository_at, read_commit_history,
    summarize_repository, ErrorCode, HeadState, HistoryOptions, ReferenceKind, MAX_HISTORY_LIMIT,
};
use tempfile::TempDir;

fn make_sig(name: &str, email: &str, seconds: i64) -> Signature<'static> {
    Signature::new(name, email, &Time::new(seconds, 0)).expect("valid signature")
}

fn commit_file(
    repo: &Repository,
    rel_path: &str,
    content: &str,
    message: &str,
    parents: &[Oid],
    timestamp: i64,
) -> Oid {
    if let Some(workdir) = repo.workdir() {
        let full_path = workdir.join(rel_path);
        if let Some(parent) = full_path.parent() {
            fs::create_dir_all(parent).expect("create parent dirs");
        }
        fs::write(&full_path, content).expect("write file");
    }

    let blob_oid = repo.blob(content.as_bytes()).expect("create blob");
    let mut tree_builder = repo.treebuilder(None).expect("create treebuilder");
    tree_builder
        .insert(rel_path, blob_oid, 0o100644)
        .expect("insert blob");
    let tree_oid = tree_builder.write().expect("write tree");
    let tree = repo.find_tree(tree_oid).expect("find tree");

    let parent_commits: Vec<git2::Commit<'_>> = parents
        .iter()
        .map(|oid| repo.find_commit(*oid).expect("find parent commit"))
        .collect();
    let parent_refs: Vec<&git2::Commit<'_>> = parent_commits.iter().collect();

    let sig = make_sig("Waiz", "waiz@example.com", timestamp);
    repo.commit(None, &sig, &sig, message, &tree, &parent_refs)
        .expect("create commit")
}

fn advance_branch(repo: &Repository, full_ref: &str, oid: Oid) {
    repo.reference(full_ref, oid, true, "advance branch")
        .expect("advance branch reference");
}

fn create_repo_with_main() -> (TempDir, Repository, Oid) {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init repo");
    let root_oid = commit_file(
        &repo,
        "README.md",
        "# Test\n",
        "Initial commit",
        &[],
        1_700_000_000,
    );
    {
        let root_commit = repo.find_commit(root_oid).expect("find root commit");
        repo.branch("main", &root_commit, true)
            .expect("create main branch");
    }
    repo.set_head("refs/heads/main").expect("set head to main");
    (dir, repo, root_oid)
}

#[test]
fn opens_repository_and_resolves_canonical_root_from_subdirectory() {
    let (dir, _repo, root_oid) = create_repo_with_main();
    let nested = dir.path().join("packages").join("nested");
    fs::create_dir_all(&nested).expect("create nested dir");

    let opened = open_repository_at(&nested).expect("open from subdirectory");
    let expected_root = canonicalize_clean_path(dir.path()).expect("canonicalize root");
    assert_eq!(opened.canonical_root, expected_root);
    assert!(!opened.is_bare);

    let summary = summarize_repository(&opened, &HistoryOptions::default()).expect("summarize");
    assert!(!summary.is_empty);
    assert_eq!(summary.visible_commit_count, 1);
    assert!(!summary.history_truncated);
    assert_eq!(summary.local_branch_count, 1);
    assert_eq!(
        summary.head,
        HeadState::Attached {
            full_name: "refs/heads/main".to_string(),
            shorthand: "main".to_string(),
            oid: root_oid.to_string(),
        }
    );
}

#[test]
fn rejects_missing_non_git_and_file_paths() {
    let dir = TempDir::new().expect("tempdir");

    let missing = dir.path().join("does-not-exist");
    let err = open_repository_at(&missing).expect_err("missing path fails");
    assert_eq!(err.code(), ErrorCode::RepositoryNotFound);

    let non_git = dir.path().join("plain-folder");
    fs::create_dir_all(&non_git).expect("create plain folder");
    let err = open_repository_at(&non_git).expect_err("non-git folder fails");
    assert_eq!(err.code(), ErrorCode::InvalidRepository);

    let file_path = dir.path().join("file.txt");
    fs::write(&file_path, "hello").expect("write file");
    let err = open_repository_at(&file_path).expect_err("file path fails");
    assert_eq!(err.code(), ErrorCode::InvalidRepository);
}

#[test]
fn handles_empty_repository_gracefully() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init empty repo");
    repo.set_head("refs/heads/main").expect("set unborn head");

    let opened = open_repository_at(dir.path()).expect("open empty repo");
    let summary =
        summarize_repository(&opened, &HistoryOptions::default()).expect("summarize empty");

    assert!(summary.is_empty);
    assert_eq!(summary.visible_commit_count, 0);
    assert!(!summary.history_truncated);
    assert_eq!(summary.local_branch_count, 0);
    assert_eq!(summary.tag_count, 0);
    assert_eq!(
        summary.head,
        HeadState::Unborn {
            branch_name: Some("main".to_string())
        }
    );

    let history =
        read_commit_history(&opened.repo, &HistoryOptions::default()).expect("history empty");
    assert!(history.is_empty);
    assert!(history.commits.is_empty());
    assert!(history.missing_parent_ids.is_empty());
}

#[test]
fn handles_bare_repository_with_commits_and_refs() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init_bare(dir.path()).expect("init bare repo");
    let c1 = commit_file(
        &repo,
        "lib.rs",
        "pub fn ok() {}",
        "Bare root commit",
        &[],
        1_700_000_010,
    );
    let c1_commit = repo.find_commit(c1).expect("find commit");
    repo.branch("main", &c1_commit, true).expect("branch main");
    repo.set_head("refs/heads/main").expect("set head");
    repo.tag_lightweight("v0.1.0", c1_commit.as_object(), false)
        .expect("lightweight tag");

    let opened = open_repository_at(dir.path()).expect("open bare repo");
    assert!(opened.is_bare);

    let summary =
        summarize_repository(&opened, &HistoryOptions::default()).expect("summarize bare");
    assert!(summary.is_bare);
    assert!(!summary.is_empty);
    assert_eq!(summary.visible_commit_count, 1);
    assert_eq!(summary.local_branch_count, 1);
    assert_eq!(summary.tag_count, 1);
}

#[test]
fn traverses_branches_remotes_tags_and_detached_head_beyond_head() {
    let (dir, repo, c1) = create_repo_with_main();
    let c2 = commit_file(&repo, "a.txt", "v2", "Main advance", &[c1], 1_700_000_100);
    advance_branch(&repo, "refs/heads/main", c2);

    // Branch diverging from c1, not reachable from HEAD (main -> c2)
    let c3 = commit_file(&repo, "b.txt", "feat", "Feature work", &[c1], 1_700_000_200);
    let c3_commit = repo.find_commit(c3).expect("c3");
    repo.branch("feature/ui", &c3_commit, true)
        .expect("feature branch");

    // Duplicate branch + lightweight + annotated tags pointing to c3
    repo.branch("release-candidate", &c3_commit, true)
        .expect("duplicate branch on c3");
    repo.tag_lightweight("v0.1.0-rc1", c3_commit.as_object(), false)
        .expect("lightweight tag");
    let tag_sig = make_sig("Waiz", "waiz@example.com", 1_700_000_250);
    repo.tag(
        "v0.1.0",
        c3_commit.as_object(),
        &tag_sig,
        "Release v0.1.0",
        false,
    )
    .expect("annotated tag");

    // Orphan commit only reachable via remote-tracking ref
    let c_remote = commit_file(
        &repo,
        "r.txt",
        "remote",
        "Remote orphan",
        &[],
        1_700_000_300,
    );
    repo.reference(
        "refs/remotes/origin/upstream",
        c_remote,
        true,
        "remote branch",
    )
    .expect("create remote ref");

    // Orphan commit only reachable via detached HEAD
    let c_detached = commit_file(
        &repo,
        "d.txt",
        "det",
        "Detached experiment",
        &[c2],
        1_700_000_400,
    );
    repo.set_head_detached(c_detached).expect("detach head");

    let opened = open_repository_at(dir.path()).expect("open repo");
    let history = read_commit_history(&opened.repo, &HistoryOptions::default()).expect("history");

    assert_eq!(
        history.references.head,
        HeadState::Detached {
            oid: c_detached.to_string()
        }
    );
    assert_eq!(history.visible_commit_count, 5);
    assert!(!history.history_truncated);
    assert!(history.references.local_branches.iter().all(|b| !b.is_head));
    assert_eq!(history.references.remote_branches.len(), 1);
    assert_eq!(history.references.tags.len(), 2);

    let annotated = history
        .references
        .tags
        .iter()
        .find(|t| t.name == "v0.1.0")
        .expect("annotated tag exists");
    assert!(annotated.is_annotated_tag);
    assert_eq!(annotated.tag_message.as_deref(), Some("Release v0.1.0"));

    // Verify all 5 commits were discovered and deduplicated
    let oids: Vec<&str> = history.commits.iter().map(|c| c.oid.as_str()).collect();
    assert!(oids.contains(&c1.to_string().as_str()));
    assert!(oids.contains(&c2.to_string().as_str()));
    assert!(oids.contains(&c3.to_string().as_str()));
    assert!(oids.contains(&c_remote.to_string().as_str()));
    assert!(oids.contains(&c_detached.to_string().as_str()));

    // Verify duplicate decorations on c3
    let c3_dto = history
        .commits
        .iter()
        .find(|c| c.oid == c3.to_string())
        .expect("c3 in history");
    let dec_names: Vec<&str> = c3_dto.decorations.iter().map(|d| d.name.as_str()).collect();
    assert!(dec_names.contains(&"feature/ui"));
    assert!(dec_names.contains(&"release-candidate"));
    assert!(dec_names.contains(&"v0.1.0-rc1"));
    assert!(dec_names.contains(&"v0.1.0"));
}

#[test]
fn respects_topological_ordering_even_with_inverted_timestamps_and_merges() {
    let (dir, repo, c1) = create_repo_with_main();
    // Child has an OLDER timestamp than parent (clock skew)
    let c_skewed_child = commit_file(&repo, "skew.txt", "1", "Skewed child", &[c1], 1_600_000_000);
    let c_side = commit_file(&repo, "side.txt", "2", "Side branch", &[c1], 1_700_000_500);
    let c_merge = commit_file(
        &repo,
        "merged.txt",
        "3",
        "Merge side into main",
        &[c_skewed_child, c_side],
        1_700_001_000,
    );
    advance_branch(&repo, "refs/heads/main", c_merge);

    let opened = open_repository_at(dir.path()).expect("open");
    let history = read_commit_history(&opened.repo, &HistoryOptions::default()).expect("history");

    let idx = |oid: Oid| -> usize {
        history
            .commits
            .iter()
            .position(|c| c.oid == oid.to_string())
            .expect("commit present")
    };

    // Topological invariant: every child appears strictly before its parents
    assert!(idx(c_merge) < idx(c_skewed_child));
    assert!(idx(c_merge) < idx(c_side));
    assert!(idx(c_skewed_child) < idx(c1));
    assert!(idx(c_side) < idx(c1));

    let merge_dto = &history.commits[idx(c_merge)];
    assert!(merge_dto.is_merge);
    assert!(!merge_dto.is_root);
    assert_eq!(
        merge_dto.parent_oids,
        vec![c_skewed_child.to_string(), c_side.to_string()]
    );

    let root_dto = &history.commits[idx(c1)];
    assert!(root_dto.is_root);
    assert!(!root_dto.is_merge);
}

#[test]
fn enforces_history_limits_and_reports_missing_parent_ids_accurately() {
    let (_dir, repo, mut prev) = create_repo_with_main();
    let mut chain = vec![prev];
    for i in 1..10 {
        prev = commit_file(
            &repo,
            "chain.txt",
            &format!("step {i}"),
            &format!("Commit {i}"),
            &[prev],
            1_700_000_000 + i * 60,
        );
        chain.push(prev);
    }
    advance_branch(&repo, "refs/heads/main", prev);

    // Exact match at limit = 10 should NOT mark truncated
    let exact = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(10),
            ..HistoryOptions::default()
        },
    )
    .expect("exact limit");
    assert_eq!(exact.visible_commit_count, 10);
    assert!(!exact.history_truncated);
    assert!(exact.missing_parent_ids.is_empty());

    // Truncated at limit = 4 should report 6th commit (index 5) as missing parent
    let truncated = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(4),
            ..HistoryOptions::default()
        },
    )
    .expect("truncated history");
    assert_eq!(truncated.visible_commit_count, 4);
    assert!(truncated.history_truncated);
    assert_eq!(truncated.missing_parent_ids, vec![chain[5].to_string()]);

    // Above MAX_HISTORY_LIMIT returns HistoryLimitReached
    let over_limit = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(MAX_HISTORY_LIMIT + 1),
            ..HistoryOptions::default()
        },
    )
    .expect_err("over limit fails");
    assert_eq!(over_limit.code(), ErrorCode::HistoryLimitReached);

    // Zero limit returns structured error
    let zero_limit = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(0),
            ..HistoryOptions::default()
        },
    )
    .expect_err("zero limit fails");
    assert_eq!(zero_limit.code(), ErrorCode::UnsupportedRepositoryState);
}

#[test]
fn filters_by_reference_and_remote_or_tag_flags() {
    let (dir, repo, c1) = create_repo_with_main();
    let c_main2 = commit_file(&repo, "main.txt", "m", "Main 2", &[c1], 1_700_000_010);
    advance_branch(&repo, "refs/heads/main", c_main2);

    let c_feat = commit_file(&repo, "feat.txt", "f", "Feature only", &[c1], 1_700_000_020);
    let c_feat_obj = repo.find_commit(c_feat).expect("c_feat");
    repo.branch("feat", &c_feat_obj, true).expect("feat branch");

    let c_remote = commit_file(&repo, "rem.txt", "r", "Remote only", &[], 1_700_000_030);
    repo.reference("refs/remotes/origin/next", c_remote, true, "remote")
        .expect("remote ref");

    let c_tag = commit_file(&repo, "tag.txt", "t", "Tag only", &[], 1_700_000_040);
    let c_tag_obj = repo.find_commit(c_tag).expect("c_tag");
    repo.tag_lightweight("archive-v0", c_tag_obj.as_object(), false)
        .expect("tag");

    // Filter to single local branch
    let feat_only = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(100),
            include_remote_branches: true,
            include_tags: true,
            reference_filter: Some("refs/heads/feat".to_string()),
            ..HistoryOptions::default()
        },
    )
    .expect("feat filter");
    assert_eq!(feat_only.visible_commit_count, 2);
    assert!(feat_only
        .commits
        .iter()
        .any(|c| c.oid == c_feat.to_string()));
    assert!(feat_only.commits.iter().any(|c| c.oid == c1.to_string()));
    assert!(!feat_only
        .commits
        .iter()
        .any(|c| c.oid == c_main2.to_string()));

    // Missing reference returns ReferenceNotFound
    let missing_ref = read_commit_history(
        &repo,
        &HistoryOptions {
            reference_filter: Some("refs/heads/nope".to_string()),
            ..HistoryOptions::default()
        },
    )
    .expect_err("missing ref fails");
    assert_eq!(missing_ref.code(), ErrorCode::ReferenceNotFound);

    // Exclude remote branches and tags
    let local_only = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(100),
            include_remote_branches: false,
            include_tags: false,
            reference_filter: None,
            ..HistoryOptions::default()
        },
    )
    .expect("local only");
    assert!(!local_only
        .commits
        .iter()
        .any(|c| c.oid == c_remote.to_string()));
    assert!(!local_only
        .commits
        .iter()
        .any(|c| c.oid == c_tag.to_string()));

    let (refs, _) = discover_references(&repo).expect("discover refs");
    assert_eq!(
        refs.local_branches
            .iter()
            .filter(|b| b.kind == ReferenceKind::LocalBranch && b.is_head)
            .count(),
        1
    );
    let _ = Path::new(dir.path());
}

#[test]
fn handles_non_commit_tags_and_clean_canonical_paths() {
    let (dir, repo, _c1) = create_repo_with_main();

    // Tag pointing directly to a blob instead of a commit must not break ref discovery
    let blob_oid = repo.blob(b"raw blob payload").expect("blob");
    let blob_obj = repo.find_object(blob_oid, None).expect("find blob");
    repo.tag_lightweight("blob-tag", &blob_obj, false)
        .expect("create blob tag");

    let (refs, _) = discover_references(&repo).expect("discover refs with blob tag");
    assert!(refs.tags.iter().all(|t| t.name != "blob-tag"));

    let clean = canonicalize_clean_path(dir.path()).expect("canonicalize");
    let clean_str = clean.to_string_lossy();
    assert!(!clean_str.starts_with(r"\\?\"));

    // Filtering by a non-commit tag returns UnsupportedRepositoryState
    let err = read_commit_history(
        &repo,
        &HistoryOptions {
            reference_filter: Some("refs/tags/blob-tag".to_string()),
            ..HistoryOptions::default()
        },
    )
    .expect_err("blob tag filter should error");
    assert_eq!(err.code(), ErrorCode::UnsupportedRepositoryState);
}

#[test]
fn handles_non_utf8_commit_metadata_gracefully() {
    let (dir, repo, c1) = create_repo_with_main();
    let c1_commit = repo.find_commit(c1).expect("c1");
    let tree_oid = c1_commit.tree_id();

    let mut raw_commit = Vec::new();
    raw_commit.extend_from_slice(format!("tree {tree_oid}\n").as_bytes());
    raw_commit.extend_from_slice(format!("parent {c1}\n").as_bytes());
    raw_commit.extend_from_slice(b"author Non\xffUtf8 <bad\xfe@example.com> 1700000500 +0000\n");
    raw_commit.extend_from_slice(b"committer Non\xffUtf8 <bad\xfe@example.com> 1700000500 +0000\n");
    raw_commit.extend_from_slice(b"\nSubject with bad \xff bytes\n\nBody \xfe line\n");

    let raw_oid = repo
        .odb()
        .expect("odb")
        .write(git2::ObjectType::Commit, &raw_commit)
        .expect("write raw commit");
    advance_branch(&repo, "refs/heads/main", raw_oid);

    let opened = open_repository_at(dir.path()).expect("open");
    let history = read_commit_history(&opened.repo, &HistoryOptions::default()).expect("history");
    let bad_commit = history
        .commits
        .iter()
        .find(|c| c.oid == raw_oid.to_string())
        .expect("raw commit present");
    assert!(bad_commit.summary.contains("Subject with bad"));
    assert!(bad_commit.author_name.contains("Non"));
}
