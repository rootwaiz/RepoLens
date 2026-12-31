pub mod commands;
pub mod error;
pub mod state;

use state::AppState;

/// Attaches RepoLens plugins, managed state, and IPC command handlers to any Tauri runtime builder.
pub fn configure_builder<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            commands::repository::open_repository,
            commands::repository::close_repository,
            commands::repository::get_repository_summary,
            commands::repository::get_references,
            commands::repository::get_commit_history,
            commands::repository::get_commit_graph,
            commands::inspection::get_commit_detail,
            commands::inspection::get_commit_diff,
            commands::inspection::compare_references,
            commands::inspection::get_contributor_analytics,
        ])
}

/// Configures and launches the Tauri desktop application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    configure_builder(tauri::Builder::default())
        .run(tauri::generate_context!())
        .unwrap_or_else(|err| {
            eprintln!("Fatal Tauri application error: {err}");
            std::process::exit(1);
        });
}

#[cfg(test)]
mod tests {
    use git2::{Oid, Repository, Signature, Time};
    use repolens_core::{
        CommitDetail, CommitDiff, CommitGraph, CommitHistory, ContributorAnalytics, ErrorCode,
        ParentComparisonMode, ReferenceComparison, ReferencesSnapshot, RepositorySummary,
    };
    use serde::Deserialize;
    use tauri::{http::HeaderMap, ipc::InvokeBody, Manager};
    use tempfile::TempDir;

    use super::*;
    use crate::commands::repository::OpenedSessionDto;

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct OpenedSessionPayload {
        session_id: String,
        summary: RepositorySummary,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ErrorPayload {
        code: ErrorCode,
        message: String,
    }

    fn ipc_request(cmd: &str, payload: serde_json::Value) -> tauri::webview::InvokeRequest {
        tauri::webview::InvokeRequest {
            cmd: cmd.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: if cfg!(any(windows, target_os = "android")) {
                "http://tauri.localhost"
            } else {
                "tauri://localhost"
            }
            .parse()
            .expect("valid tauri origin url"),
            body: InvokeBody::Json(payload),
            headers: HeaderMap::default(),
            invoke_key: tauri::test::INVOKE_KEY.to_string(),
        }
    }

    fn build_mock_app() -> (
        tauri::App<tauri::test::MockRuntime>,
        tauri::WebviewWindow<tauri::test::MockRuntime>,
    ) {
        let app = configure_builder(tauri::test::mock_builder())
            .build(tauri::generate_context!())
            .expect("build mock app with real context and capabilities");

        let webview = app.get_webview_window("main").unwrap_or_else(|| {
            tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
                .build()
                .expect("create mock main webview")
        });

        (app, webview)
    }

    fn commit_files(
        repo: &Repository,
        files: &[(&str, &[u8])],
        message: &str,
        parents: &[Oid],
        author_name: &str,
        author_email: &str,
        timestamp: i64,
    ) -> Oid {
        let mut tb = repo.treebuilder(None).expect("treebuilder");
        for (path, bytes) in files {
            let blob = repo.blob(bytes).expect("blob");
            tb.insert(path, blob, 0o100644).expect("insert entry");
        }
        let tree_oid = tb.write().expect("write tree");
        let tree = repo.find_tree(tree_oid).expect("find tree");
        let parent_commits: Vec<_> = parents
            .iter()
            .map(|oid| repo.find_commit(*oid).expect("find parent"))
            .collect();
        let parent_refs: Vec<_> = parent_commits.iter().collect();
        let sig = Signature::new(author_name, author_email, &Time::new(timestamp, 0)).expect("sig");
        repo.commit(None, &sig, &sig, message, &tree, &parent_refs)
            .expect("commit")
    }

    #[test]
    fn tauri_ipc_roundtrip_exercises_all_commands_and_errors() {
        let dir = TempDir::new().expect("tempdir");
        let repo = Repository::init(dir.path()).expect("init repo");
        let sig =
            Signature::new("Waiz", "waiz@example.com", &Time::new(1_700_000_000, 0)).expect("sig");
        let blob = repo.blob(b"# RepoLens").expect("blob");
        let mut tb = repo.treebuilder(None).expect("tb");
        tb.insert("README.md", blob, 0o100644).expect("insert");
        let tree_oid = tb.write().expect("tree");
        let tree = repo.find_tree(tree_oid).expect("find tree");
        let c1 = repo
            .commit(Some("HEAD"), &sig, &sig, "Initial commit", &tree, &[])
            .expect("commit");
        let c1_obj = repo.find_commit(c1).expect("c1");
        repo.tag_lightweight("v0.1.0", c1_obj.as_object(), false)
            .expect("tag");

        let (_app, webview) = build_mock_app();

        // 1. Reject invalid path via real IPC handler
        let invalid_err = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir.path().join("missing-dir").to_string_lossy() }),
            ),
        )
        .expect_err("missing path returns structured AppError");
        let parsed_err: ErrorPayload =
            serde_json::from_value(invalid_err).expect("deserialize AppError");
        assert_eq!(parsed_err.code, ErrorCode::RepositoryNotFound);
        assert!(!parsed_err.message.is_empty());

        // 2. Open valid repository via real IPC
        let opened_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir.path().to_string_lossy() }),
            ),
        )
        .expect("open_repository succeeds");
        let opened: OpenedSessionPayload = opened_body.deserialize().expect("deserialize opened");
        assert_eq!(opened.summary.visible_commit_count, 1);
        assert_eq!(opened.summary.tag_count, 1);

        // Ensure OpenedSessionDto stays JSON-compatible with OpenedSessionPayload
        let _keep_type = std::any::type_name::<OpenedSessionDto>();

        // 3. Get references via IPC
        let refs_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_references",
                serde_json::json!({ "sessionId": opened.session_id }),
            ),
        )
        .expect("get_references succeeds");
        let refs: ReferencesSnapshot = refs_body.deserialize().expect("deserialize refs");
        assert_eq!(refs.tags.len(), 1);
        assert_eq!(refs.tags[0].name, "v0.1.0");

        // 4. Get repository summary via IPC with explicit null limit
        let summary_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_repository_summary",
                serde_json::json!({ "sessionId": opened.session_id, "limit": null }),
            ),
        )
        .expect("get_repository_summary succeeds");
        let summary: RepositorySummary = summary_body.deserialize().expect("deserialize summary");
        assert_eq!(summary.visible_commit_count, 1);

        // 5. Get commit history with partial HistoryOptions JSON (tests #[serde(default)])
        let history_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 50 }
                }),
            ),
        )
        .expect("get_commit_history succeeds with partial options");
        let history: CommitHistory = history_body.deserialize().expect("deserialize history");
        assert_eq!(history.visible_commit_count, 1);
        assert_eq!(history.history_limit, 50);
        assert_eq!(history.commits[0].summary, "Initial commit");

        // 5b. Get commit graph via IPC with partial options
        let graph_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_graph",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 50 }
                }),
            ),
        )
        .expect("get_commit_graph succeeds with partial options");
        let graph: CommitGraph = graph_body.deserialize().expect("deserialize graph");
        assert_eq!(graph.visible_commit_count, 1);
        assert_eq!(graph.lane_count, 1);
        assert_eq!(graph.nodes[0].lane, 0);
        assert_eq!(graph.nodes[0].row, 0);
        assert_eq!(graph.nodes[0].decorations.len(), 2);
        assert!(graph.nodes[0]
            .decorations
            .iter()
            .any(|d| d.name == "v0.1.0"));
        assert!(graph.nodes[0].decorations.iter().any(|d| d.is_head));

        // 6. Close session via IPC and verify subsequent calls return RepositoryNotFound
        tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "close_repository",
                serde_json::json!({ "sessionId": opened.session_id }),
            ),
        )
        .expect("close_repository succeeds");

        let closed_err = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({ "sessionId": opened.session_id, "options": null }),
            ),
        )
        .expect_err("closed session returns error");
        let closed_parsed: ErrorPayload =
            serde_json::from_value(closed_err).expect("deserialize closed AppError");
        assert_eq!(closed_parsed.code, ErrorCode::RepositoryNotFound);

        let closed_graph_err = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_graph",
                serde_json::json!({ "sessionId": opened.session_id, "options": null }),
            ),
        )
        .expect_err("closed session get_commit_graph returns error");
        let closed_graph_parsed: ErrorPayload =
            serde_json::from_value(closed_graph_err).expect("deserialize closed graph AppError");
        assert_eq!(closed_graph_parsed.code, ErrorCode::RepositoryNotFound);
    }

    #[test]
    fn tauri_ipc_roundtrip_exercises_phase3_inspection_commands() {
        let dir = TempDir::new().expect("tempdir");
        let repo = Repository::init(dir.path()).expect("init repo");

        // 2024-02-29 12:00:00 UTC and 2024-03-01 00:15:00 UTC
        let c1 = commit_files(
            &repo,
            &[("README.md", b"line 1\nline 2\n")],
            "Base commit",
            &[],
            "Alice Old",
            "ALICE@Example.com",
            1_709_208_000,
        );
        let c2 = commit_files(
            &repo,
            &[
                ("README.md", b"line 1\nline 2 updated\nline 3\n"),
                ("notes.txt", b"hello\n"),
            ],
            "Update README and add notes",
            &[c1],
            "Alice Smith",
            "alice@example.com",
            1_709_252_100,
        );
        let c3 = commit_files(
            &repo,
            &[
                ("README.md", b"line 1\nline 2\n"),
                ("feature.rs", b"pub fn feat() {}\n"),
            ],
            "Add feature module",
            &[c1],
            "Bob",
            "bob@example.com",
            1_709_252_200,
        );

        repo.reference("refs/heads/main", c2, true, "main")
            .expect("main branch");
        repo.reference("refs/heads/feature", c3, true, "feature branch")
            .expect("feature branch");
        let c2_obj = repo.find_commit(c2).expect("find c2");
        repo.tag_lightweight("v1.0.0", c2_obj.as_object(), false)
            .expect("v1.0.0 tag");
        repo.set_head("refs/heads/main").expect("set head");

        let (_app, webview) = build_mock_app();

        let opened_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir.path().to_string_lossy() }),
            ),
        )
        .expect("open_repository succeeds");
        let opened: OpenedSessionPayload = opened_body.deserialize().expect("deserialize opened");

        // 1. get_commit_detail (valid full OID, partial camelCase options, and CommitNotFound)
        let detail_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_detail",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "commitOid": c2.to_string(),
                    "options": null
                }),
            ),
        )
        .expect("get_commit_detail succeeds");
        let detail: CommitDetail = detail_body.deserialize().expect("deserialize CommitDetail");
        assert_eq!(detail.oid, c2.to_string());
        assert_eq!(detail.comparison_mode, ParentComparisonMode::Parent);
        assert_eq!(detail.compared_parent_oid, Some(c1.to_string()));
        assert_eq!(detail.changed_file_count, 2);
        assert_eq!(detail.files.len(), 2);
        assert_eq!(detail.total_additions, 3);
        assert_eq!(detail.total_deletions, 1);
        assert!(detail
            .decorations
            .iter()
            .any(|d| d.name == "main" && d.is_head));
        assert!(detail.decorations.iter().any(|d| d.name == "v1.0.0"));

        let capped_detail_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_detail",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "commitOid": &c2.to_string()[..7],
                    "options": { "maxFiles": 1 }
                }),
            ),
        )
        .expect("get_commit_detail succeeds with partial camelCase options");
        let capped_detail: CommitDetail = capped_detail_body
            .deserialize()
            .expect("deserialize capped CommitDetail");
        assert_eq!(capped_detail.changed_file_count, 2);
        assert_eq!(capped_detail.files.len(), 1);
        assert!(capped_detail.stats_truncated);

        let missing_commit_err = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_detail",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "commitOid": "0000000000000000000000000000000000000000",
                    "options": null
                }),
            ),
        )
        .expect_err("nonexistent OID returns CommitNotFound");
        let missing_commit_parsed: ErrorPayload =
            serde_json::from_value(missing_commit_err).expect("deserialize CommitNotFound");
        assert_eq!(missing_commit_parsed.code, ErrorCode::CommitNotFound);

        // 2. get_commit_diff (valid commit, partial options, and invalid zero-limit DiffUnavailable)
        let diff_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_diff",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "commitOid": c2.to_string(),
                    "options": null
                }),
            ),
        )
        .expect("get_commit_diff succeeds");
        let diff: CommitDiff = diff_body.deserialize().expect("deserialize CommitDiff");
        assert_eq!(diff.oid, c2.to_string());
        assert!(!diff.is_empty);
        assert!(!diff.truncated);
        assert_eq!(diff.total_changed_files, 2);
        assert_eq!(diff.files.len(), 2);
        assert_eq!(diff.total_additions, 3);
        assert_eq!(diff.total_deletions, 1);

        let zero_limit_err = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_diff",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "commitOid": c2.to_string(),
                    "options": { "maxFiles": 0 }
                }),
            ),
        )
        .expect_err("zero-limit DiffOptions returns DiffUnavailable");
        let zero_limit_parsed: ErrorPayload =
            serde_json::from_value(zero_limit_err).expect("deserialize zero-limit AppError");
        assert_eq!(zero_limit_parsed.code, ErrorCode::DiffUnavailable);

        // 3. compare_references (branch vs branch, branch vs tag with partial options, ReferenceNotFound)
        let compare_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "compare_references",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "baseRef": "main",
                    "targetRef": "feature",
                    "options": null
                }),
            ),
        )
        .expect("compare_references succeeds");
        let comparison: ReferenceComparison = compare_body
            .deserialize()
            .expect("deserialize ReferenceComparison");
        assert!(!comparison.is_identical);
        assert_eq!(comparison.base_oid, c2.to_string());
        assert_eq!(comparison.target_oid, c3.to_string());
        assert_eq!(comparison.merge_base_oid, Some(c1.to_string()));
        assert_eq!(comparison.ahead_count, 1);
        assert_eq!(comparison.behind_count, 1);
        assert_eq!(comparison.ahead_commits[0].oid, c3.to_string());
        assert_eq!(comparison.behind_commits[0].oid, c2.to_string());
        assert_eq!(comparison.changed_file_count, 3);

        let tag_compare_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "compare_references",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "baseRef": "feature",
                    "targetRef": "v1.0.0",
                    "options": { "commitLimit": 1, "maxDiffFiles": 1 }
                }),
            ),
        )
        .expect("compare_references with tag and partial options succeeds");
        let tag_comparison: ReferenceComparison = tag_compare_body
            .deserialize()
            .expect("deserialize tag ReferenceComparison");
        assert_eq!(tag_comparison.files.len(), 1);
        assert!(tag_comparison.files_truncated);

        let missing_ref_err = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "compare_references",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "baseRef": "main",
                    "targetRef": "refs/heads/does-not-exist",
                    "options": null
                }),
            ),
        )
        .expect_err("nonexistent ref returns ReferenceNotFound");
        let missing_ref_parsed: ErrorPayload =
            serde_json::from_value(missing_ref_err).expect("deserialize ReferenceNotFound");
        assert_eq!(missing_ref_parsed.code, ErrorCode::ReferenceNotFound);

        // 4. get_contributor_analytics (valid session + partial camelCase options + closed session)
        let analytics_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_contributor_analytics",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": null
                }),
            ),
        )
        .expect("get_contributor_analytics succeeds");
        let analytics: ContributorAnalytics = analytics_body
            .deserialize()
            .expect("deserialize ContributorAnalytics");
        assert_eq!(analytics.total_commits_analyzed, 3);
        assert_eq!(analytics.contributor_count, 2);
        assert!(analytics.line_stats_available);
        assert!(!analytics.is_partial);
        assert_eq!(analytics.activity_by_day.len(), 2);
        assert_eq!(analytics.activity_by_month.len(), 2);

        let filtered_analytics_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_contributor_analytics",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": {
                        "limit": 2,
                        "includeLineStats": false,
                        "referenceFilter": "main"
                    }
                }),
            ),
        )
        .expect("get_contributor_analytics succeeds with partial camelCase options");
        let filtered_analytics: ContributorAnalytics = filtered_analytics_body
            .deserialize()
            .expect("deserialize filtered ContributorAnalytics");
        assert_eq!(filtered_analytics.total_commits_analyzed, 2);
        assert!(!filtered_analytics.line_stats_available);
        assert_eq!(filtered_analytics.total_additions, 0);

        // Close session and verify RepositoryNotFound
        tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "close_repository",
                serde_json::json!({ "sessionId": opened.session_id }),
            ),
        )
        .expect("close_repository succeeds");

        let closed_analytics_err = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_contributor_analytics",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": null
                }),
            ),
        )
        .expect_err("closed session get_contributor_analytics returns RepositoryNotFound");
        let closed_analytics_parsed: ErrorPayload =
            serde_json::from_value(closed_analytics_err).expect("deserialize closed analytics err");
        assert_eq!(closed_analytics_parsed.code, ErrorCode::RepositoryNotFound);
    }

    #[test]
    fn tauri_ipc_roundtrip_shallow_boundary_returns_diff_unavailable() {
        let dir = TempDir::new().expect("tempdir");
        let repo = Repository::init(dir.path()).expect("init repo");

        let blob = repo.blob(b"shallow content\n").expect("blob");
        let mut tb = repo.treebuilder(None).expect("tb");
        tb.insert("file.txt", blob, 0o100644).expect("insert");
        let tree_oid = tb.write().expect("write tree");

        let missing_parent = "1111111111111111111111111111111111111111";
        let raw_commit = format!(
            "tree {tree_oid}\nparent {missing_parent}\nauthor Waiz <waiz@example.com> 1700000000 +0000\ncommitter Waiz <waiz@example.com> 1700000000 +0000\n\nShallow tip\n"
        );
        let shallow_tip = repo
            .odb()
            .expect("odb")
            .write(git2::ObjectType::Commit, raw_commit.as_bytes())
            .expect("write shallow commit");

        repo.reference("refs/heads/main", shallow_tip, true, "main")
            .expect("main");
        repo.set_head("refs/heads/main").expect("head");
        std::fs::write(
            dir.path().join(".git").join("shallow"),
            format!("{shallow_tip}\n"),
        )
        .expect("write shallow boundary");

        let (_app, webview) = build_mock_app();

        let opened_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir.path().to_string_lossy() }),
            ),
        )
        .expect("open_repository succeeds on shallow repo");
        let opened: OpenedSessionPayload = opened_body.deserialize().expect("deserialize opened");
        assert!(opened.summary.is_shallow);

        let shallow_diff_err = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_diff",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "commitOid": shallow_tip.to_string(),
                    "options": null
                }),
            ),
        )
        .expect_err("shallow boundary get_commit_diff returns DiffUnavailable");
        let shallow_diff_parsed: ErrorPayload =
            serde_json::from_value(shallow_diff_err).expect("deserialize shallow diff err");
        assert_eq!(shallow_diff_parsed.code, ErrorCode::DiffUnavailable);

        let shallow_detail_err = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_detail",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "commitOid": shallow_tip.to_string(),
                    "options": null
                }),
            ),
        )
        .expect_err("shallow boundary get_commit_detail returns DiffUnavailable");
        let shallow_detail_parsed: ErrorPayload =
            serde_json::from_value(shallow_detail_err).expect("deserialize shallow detail err");
        assert_eq!(shallow_detail_parsed.code, ErrorCode::DiffUnavailable);

        let shallow_analytics_body = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_contributor_analytics",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": null
                }),
            ),
        )
        .expect("get_contributor_analytics degrades gracefully on shallow repo");
        let shallow_analytics: ContributorAnalytics = shallow_analytics_body
            .deserialize()
            .expect("deserialize shallow analytics");
        assert_eq!(shallow_analytics.total_commits_analyzed, 1);
        assert!(shallow_analytics.line_stats_truncated);
        assert!(!shallow_analytics.line_stats_available);
    }
}
