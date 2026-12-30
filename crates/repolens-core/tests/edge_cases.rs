use std::process::Command;

use git2::{Oid, Repository, Signature, Time};
use repolens_core::{
    canonicalize_clean_path, discover_references, open_repository_at, read_commit_history,
    summarize_repository, ErrorCode, HeadState, HistoryOptions, DEFAULT_HISTORY_LIMIT,
};
use tempfile::TempDir;

fn run_git(dir: &std::path::Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run git cli");
    assert!(
        output.status.success(),
        "git {:?} failed: stdout={}, stderr={}",
        args,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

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

#[test]
fn handles_shallow_clone_gracefully() {
    let origin_dir = TempDir::new().expect("origin tempdir");
    let origin = Repository::init(origin_dir.path()).expect("init origin");
    let c1 = commit_step(&origin, "f.txt", "1", "c1", &[], 1_700_000_001);
    let c2 = commit_step(&origin, "f.txt", "2", "c2", &[c1], 1_700_000_002);
    let c3 = commit_step(&origin, "f.txt", "3", "c3", &[c2], 1_700_000_003);
    origin
        .reference("refs/heads/main", c3, true, "main")
        .expect("main");
    origin.set_head("refs/heads/main").expect("head");

    let clone_parent = TempDir::new().expect("clone parent");
    let origin_url = format!(
        "file:///{}",
        origin_dir.path().to_string_lossy().replace('\\', "/")
    );
    run_git(
        clone_parent.path(),
        &["clone", "--depth", "1", &origin_url, "shallow-repo"],
    );

    let shallow_path = clone_parent.path().join("shallow-repo");
    let opened = open_repository_at(&shallow_path).expect("open shallow repo");
    assert!(opened.is_shallow);

    let summary = summarize_repository(&opened, &HistoryOptions::default()).expect("summary");
    assert!(summary.is_shallow);
    assert!(!summary.is_empty);
    assert_eq!(summary.visible_commit_count, 1);

    let history =
        read_commit_history(&opened.repo, &HistoryOptions::default()).expect("shallow history");
    assert_eq!(history.visible_commit_count, 1);
    assert!(!history.history_truncated);
    assert_eq!(history.commits[0].oid, c3.to_string());
}

#[test]
fn opens_linked_git_worktree_with_independent_head() {
    let main_dir = TempDir::new().expect("main tempdir");
    let repo = Repository::init(main_dir.path()).expect("init");
    let c1 = commit_step(&repo, "a.txt", "1", "root", &[], 1_700_000_001);
    let c2 = commit_step(&repo, "a.txt", "2", "feat", &[c1], 1_700_000_002);
    repo.reference("refs/heads/main", c1, true, "main")
        .expect("main");
    repo.reference("refs/heads/feature", c2, true, "feat")
        .expect("feat");
    repo.set_head("refs/heads/main").expect("head");

    let wt_parent = TempDir::new().expect("wt parent");
    let wt_path = wt_parent.path().join("wt-feature");
    run_git(
        main_dir.path(),
        &[
            "worktree",
            "add",
            wt_path.to_str().expect("utf8 path"),
            "feature",
        ],
    );

    let opened = open_repository_at(&wt_path).expect("open worktree");
    assert_eq!(
        opened.canonical_root,
        canonicalize_clean_path(&wt_path).expect("canonical wt")
    );

    let summary = summarize_repository(&opened, &HistoryOptions::default()).expect("summary");
    assert_eq!(
        summary.head,
        HeadState::Attached {
            full_name: "refs/heads/feature".to_string(),
            shorthand: "feature".to_string(),
            oid: c2.to_string(),
        }
    );

    let (refs, _) = discover_references(&opened.repo).expect("refs");
    let head_branches: Vec<_> = refs.local_branches.iter().filter(|b| b.is_head).collect();
    assert_eq!(head_branches.len(), 1);
    assert_eq!(head_branches[0].name, "feature");
}

#[test]
fn opens_dot_git_directory_directly_resolving_workdir_root() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    let c1 = commit_step(&repo, "a.txt", "1", "root", &[], 1_700_000_001);
    repo.reference("refs/heads/main", c1, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let dot_git = dir.path().join(".git");
    let opened = open_repository_at(&dot_git).expect("open .git directly");
    assert_eq!(
        opened.canonical_root,
        canonicalize_clean_path(dir.path()).expect("canonical root")
    );
    assert!(!opened.is_bare);
}

#[test]
fn discovers_nested_tags_and_skips_symbolic_remote_refs() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    let c1 = commit_step(&repo, "a.txt", "1", "root", &[], 1_700_000_001);
    repo.reference("refs/heads/main", c1, true, "main")
        .expect("main");
    repo.reference("refs/heads/team/alice/feat", c1, true, "nested branch")
        .expect("nested branch");
    repo.reference("refs/tags/release/v1.0.0", c1, true, "nested tag")
        .expect("nested tag");
    repo.reference("refs/remotes/origin/main", c1, true, "remote main")
        .expect("remote main");
    repo.reference_symbolic(
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
        true,
        "sym remote head",
    )
    .expect("sym remote head");
    repo.reference_symbolic(
        "refs/remotes/origin/default",
        "refs/remotes/origin/main",
        true,
        "sym remote alias",
    )
    .expect("sym remote alias");
    repo.set_head("refs/heads/main").expect("head");

    let (refs, _) = discover_references(&repo).expect("refs");
    assert!(refs.tags.iter().any(|t| t.name == "release/v1.0.0"));
    assert!(refs
        .local_branches
        .iter()
        .any(|b| b.name == "team/alice/feat"));
    assert_eq!(refs.remote_branches.len(), 1);
    assert_eq!(refs.remote_branches[0].name, "origin/main");
}

#[test]
fn handles_unborn_head_with_existing_branch_and_head_filter() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    let c1 = commit_step(&repo, "a.txt", "1", "other commit", &[], 1_700_000_001);
    repo.reference("refs/heads/other", c1, true, "other")
        .expect("other");
    repo.set_head("refs/heads/unborn-main")
        .expect("unborn head");

    let opened = open_repository_at(dir.path()).expect("open");
    let summary = summarize_repository(&opened, &HistoryOptions::default()).expect("summary");
    assert!(!summary.is_empty);
    assert_eq!(summary.visible_commit_count, 1);

    let head_filtered = read_commit_history(
        &repo,
        &HistoryOptions {
            reference_filter: Some("HEAD".to_string()),
            ..HistoryOptions::default()
        },
    )
    .expect("filtering by unborn HEAD should yield empty history rather than error");
    assert!(head_filtered.is_empty);
    assert_eq!(head_filtered.visible_commit_count, 0);

    // Summary still reports repo is non-empty even if filtered to unborn HEAD
    let filtered_summary = summarize_repository(
        &opened,
        &HistoryOptions {
            reference_filter: Some("HEAD".to_string()),
            ..HistoryOptions::default()
        },
    )
    .expect("filtered summary");
    assert!(!filtered_summary.is_empty);

    // Missing branch name still returns ReferenceNotFound
    let err = read_commit_history(
        &repo,
        &HistoryOptions {
            reference_filter: Some("refs/heads/missing".to_string()),
            ..HistoryOptions::default()
        },
    )
    .expect_err("missing ref errors");
    assert_eq!(err.code(), ErrorCode::ReferenceNotFound);
}

#[test]
fn handles_octopus_merge_and_default_2000_commit_truncation() {
    let dir = TempDir::new().expect("tempdir");
    let repo = Repository::init(dir.path()).expect("init");
    let c1 = commit_step(&repo, "a.txt", "1", "root", &[], 1_700_000_001);
    let p1 = commit_step(&repo, "b.txt", "p1", "p1", &[c1], 1_700_000_010);
    let p2 = commit_step(&repo, "c.txt", "p2", "p2", &[c1], 1_700_000_020);
    let p3 = commit_step(&repo, "d.txt", "p3", "p3", &[c1], 1_700_000_030);
    let oct = commit_step(
        &repo,
        "e.txt",
        "oct",
        "octopus",
        &[p1, p2, p3],
        1_700_000_040,
    );

    let mut cur = oct;
    for i in 0..2050 {
        cur = commit_step(
            &repo,
            "seq.txt",
            &format!("{i}"),
            &format!("c {i}"),
            &[cur],
            1_700_001_000 + i,
        );
    }
    repo.reference("refs/heads/main", cur, true, "main")
        .expect("main");
    repo.set_head("refs/heads/main").expect("head");

    let history =
        read_commit_history(&repo, &HistoryOptions::default()).expect("default 2000 limit");
    assert_eq!(history.visible_commit_count, DEFAULT_HISTORY_LIMIT);
    assert!(history.history_truncated);
    assert_eq!(history.missing_parent_ids.len(), 1);

    let full = read_commit_history(
        &repo,
        &HistoryOptions {
            limit: Some(5000),
            ..HistoryOptions::default()
        },
    )
    .expect("5000 limit");
    assert_eq!(full.visible_commit_count, 2055);
    assert!(!full.history_truncated);
    let oct_dto = full
        .commits
        .iter()
        .find(|c| c.oid == oct.to_string())
        .expect("oct");
    assert!(oct_dto.is_merge);
    assert_eq!(oct_dto.parent_oids.len(), 3);
}
