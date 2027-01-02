pub mod commands;
pub mod error;
pub mod state;

use std::path::PathBuf;

use state::AppState;
use tauri::Manager;

fn configure_common_builder<R: tauri::Runtime>(
    builder: tauri::Builder<R>,
    state: AppState,
) -> tauri::Builder<R> {
    builder
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::repository::open_repository,
            commands::repository::close_repository,
            commands::repository::cancel_repository_operation,
            commands::repository::get_repository_summary,
            commands::repository::get_references,
            commands::repository::get_commit_history,
            commands::repository::get_commit_graph,
            commands::repository::get_cache_status,
            commands::repository::clear_repository_cache,
            commands::inspection::get_commit_detail,
            commands::inspection::get_commit_diff,
            commands::inspection::compare_references,
            commands::inspection::get_contributor_analytics,
        ])
}

/// Attaches RepoLens plugins, managed state, and IPC command handlers to any Tauri runtime builder.
pub fn configure_builder<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    configure_common_builder(builder, AppState::new()).setup(|app| {
        let cache_dir = app.path().app_cache_dir().ok();
        if let Err(err) = app.state::<AppState>().set_cache_dir(cache_dir) {
            eprintln!(
                "[repolens] Failed to configure SQLite cache directory: {}",
                err.message
            );
        }
        Ok(())
    })
}

/// Attaches RepoLens plugins, managed state, and IPC command handlers with an explicit cache directory.
pub fn configure_builder_with_cache_dir<R: tauri::Runtime>(
    builder: tauri::Builder<R>,
    cache_dir: Option<PathBuf>,
) -> tauri::Builder<R> {
    configure_common_builder(builder, AppState::with_cache_dir(cache_dir))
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
    use std::collections::HashSet;
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::Duration;

    use git2::{Oid, Repository, Signature, Time};
    use repolens_core::{
        CacheClearResult, CacheEntrySource, CommitDetail, CommitDiff, CommitGraph, CommitHistory,
        ContributorAnalytics, ErrorCode, OperationStage, ParentComparisonMode, ReferenceComparison,
        ReferencesSnapshot, RepositoryCacheStatus, RepositorySummary, CACHE_SCHEMA_VERSION,
    };
    use serde::Deserialize;
    use tauri::{http::HeaderMap, ipc::InvokeBody, Listener};
    use tempfile::TempDir;

    use super::*;
    use crate::commands::repository::{
        CancelOperationResult, OpenedSessionDto, OperationProgressEvent, OPERATION_PROGRESS_EVENT,
    };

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

    fn arm_operation_pause<R: tauri::Runtime>(
        app: &tauri::App<R>,
        target_operation_id: &'static str,
    ) -> (tauri::EventId, mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (entered_tx, entered_rx) = mpsc::channel::<()>();
        let (resume_tx, resume_rx) = mpsc::channel::<()>();
        let entered_tx = Arc::new(Mutex::new(Some(entered_tx)));
        let resume_rx = Arc::new(Mutex::new(resume_rx));

        let event_id = app.listen(OPERATION_PROGRESS_EVENT, move |event| {
            let parsed: OperationProgressEvent =
                serde_json::from_str(event.payload()).expect("deserialize progress");
            if parsed.operation_id == target_operation_id {
                if let Some(tx) = entered_tx.lock().expect("lock entered_tx").take() {
                    let _ = tx.send(());
                    let _ = resume_rx
                        .lock()
                        .expect("lock resume_rx")
                        .recv_timeout(Duration::from_secs(5));
                }
            }
        });

        (event_id, entered_rx, resume_tx)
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

    fn build_mock_app_with_cache_dir(
        cache_dir: Option<PathBuf>,
    ) -> (
        tauri::App<tauri::test::MockRuntime>,
        tauri::WebviewWindow<tauri::test::MockRuntime>,
    ) {
        let app = configure_builder_with_cache_dir(tauri::test::mock_builder(), cache_dir)
            .build(tauri::generate_context!())
            .expect("build mock app with real context and capabilities");

        let webview = app.get_webview_window("main").unwrap_or_else(|| {
            tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
                .build()
                .expect("create mock main webview")
        });

        (app, webview)
    }

    fn build_mock_app() -> (
        TempDir,
        tauri::App<tauri::test::MockRuntime>,
        tauri::WebviewWindow<tauri::test::MockRuntime>,
    ) {
        let cache_dir = TempDir::new().expect("temp cache dir");
        let (app, webview) = build_mock_app_with_cache_dir(Some(cache_dir.path().to_path_buf()));
        (cache_dir, app, webview)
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

        let (_cache_dir, _app, webview) = build_mock_app();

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

        let (_cache_dir, _app, webview) = build_mock_app();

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

        let (_cache_dir, _app, webview) = build_mock_app();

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

    #[test]
    fn tauri_ipc_roundtrip_cache_lifecycle_bypass_clear_and_auto_invalidation() {
        let dir_a = TempDir::new().expect("tempdir a");
        let repo_a = Repository::init(dir_a.path()).expect("init repo a");
        let c1 = commit_files(
            &repo_a,
            &[("README.md", b"# Repo A\n")],
            "Repo A commit 1",
            &[],
            "Alice",
            "alice@example.com",
            1_709_208_000,
        );
        let c2 = commit_files(
            &repo_a,
            &[("README.md", b"# Repo A\nline 2\n")],
            "Repo A commit 2",
            &[c1],
            "Alice",
            "alice@example.com",
            1_709_208_600,
        );
        repo_a
            .reference("refs/heads/main", c2, true, "main")
            .expect("main a");
        repo_a.set_head("refs/heads/main").expect("head a");

        let dir_b = TempDir::new().expect("tempdir b");
        let repo_b = Repository::init(dir_b.path()).expect("init repo b");
        let b1 = commit_files(
            &repo_b,
            &[("README.md", b"# Repo B\n")],
            "Repo B commit 1",
            &[],
            "Bob",
            "bob@example.com",
            1_709_209_000,
        );
        repo_b
            .reference("refs/heads/main", b1, true, "main")
            .expect("main b");
        repo_b.set_head("refs/heads/main").expect("head b");

        let (cache_dir, _app, webview) = build_mock_app();

        let opened_a: OpenedSessionPayload = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir_a.path().to_string_lossy() }),
            ),
        )
        .expect("open repo a")
        .deserialize()
        .expect("deserialize opened a");

        let opened_b: OpenedSessionPayload = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir_b.path().to_string_lossy() }),
            ),
        )
        .expect("open repo b")
        .deserialize()
        .expect("deserialize opened b");

        // Ensure SQLite DB file is placed inside the configured cache_dir, not inside Git repos.
        assert!(cache_dir.path().join("repolens-cache.sqlite3").exists());
        assert!(!dir_a.path().join("repolens-cache.sqlite3").exists());
        assert!(!dir_b.path().join("repolens-cache.sqlite3").exists());

        // 1. Custom limit misses on first call, then hits on second call.
        let miss_history: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened_a.session_id,
                    "options": { "limit": 50 }
                }),
            ),
        )
        .expect("first get_commit_history")
        .deserialize()
        .expect("deserialize miss history");
        assert_eq!(miss_history.cache_hit, Some(false));
        assert_eq!(miss_history.visible_commit_count, 2);

        let hit_history: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened_a.session_id,
                    "options": { "limit": 50 }
                }),
            ),
        )
        .expect("second get_commit_history")
        .deserialize()
        .expect("deserialize hit history");
        assert_eq!(hit_history.cache_hit, Some(true));
        assert_eq!(hit_history.commits, miss_history.commits);

        // 2. bypassCache refreshes cleanly (cacheHit == false), then subsequent read hits again.
        let bypass_history: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened_a.session_id,
                    "options": { "limit": 50, "bypassCache": true }
                }),
            ),
        )
        .expect("bypassCache get_commit_history")
        .deserialize()
        .expect("deserialize bypass history");
        assert_eq!(bypass_history.cache_hit, Some(false));

        let hit_after_bypass: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened_a.session_id,
                    "options": { "limit": 50 }
                }),
            ),
        )
        .expect("hit after bypass")
        .deserialize()
        .expect("deserialize hit after bypass");
        assert_eq!(hit_after_bypass.cache_hit, Some(true));

        // 3. get_cache_status reflects cached state without leaking raw OS paths.
        let status_a: RepositoryCacheStatus = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_cache_status",
                serde_json::json!({ "sessionId": opened_a.session_id }),
            ),
        )
        .expect("get_cache_status")
        .deserialize()
        .expect("deserialize status a");
        assert!(status_a.cache_available);
        assert_eq!(status_a.schema_version, CACHE_SCHEMA_VERSION);
        assert!(status_a.repository_cached);
        assert!(status_a.history_entry_count >= 1);
        assert!(status_a.repository_cache_bytes > 0);
        assert_eq!(
            status_a.last_history_source,
            Some(CacheEntrySource::SqliteCache)
        );
        let status_json = serde_json::to_string(&status_a).expect("serialize status");
        assert!(!status_json.contains(&cache_dir.path().to_string_lossy().to_string()));
        assert!(!status_json.contains("repolens-cache.sqlite3"));
        if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
            if !home.trim().is_empty() {
                assert!(!status_json.contains(home.trim()));
            }
        }

        // 4. clear_repository_cache per-repo clears only repo A while preserving repo B.
        let cleared_a: CacheClearResult = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "clear_repository_cache",
                serde_json::json!({
                    "sessionId": opened_a.session_id,
                    "clearAll": false
                }),
            ),
        )
        .expect("clear repo a cache")
        .deserialize()
        .expect("deserialize cleared a");
        assert!(cleared_a.cleared_history_entries >= 1);
        assert!(!cleared_a.status.repository_cached);
        assert_eq!(cleared_a.status.history_entry_count, 0);

        let status_b: RepositoryCacheStatus = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_cache_status",
                serde_json::json!({ "sessionId": opened_b.session_id }),
            ),
        )
        .expect("status b after clearing a")
        .deserialize()
        .expect("deserialize status b");
        assert!(status_b.repository_cached);
        assert!(status_b.history_entry_count >= 1);

        // 5. Validation errors for clear_repository_cache without sessionId or with invalid UUID.
        let missing_sid_err = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "clear_repository_cache",
                serde_json::json!({ "sessionId": null, "clearAll": false }),
            ),
        )
        .expect_err("missing sessionId returns InvalidRepository");
        let missing_sid_parsed: ErrorPayload =
            serde_json::from_value(missing_sid_err).expect("deserialize missing sid err");
        assert_eq!(missing_sid_parsed.code, ErrorCode::InvalidRepository);

        let bad_sid_all_err = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "clear_repository_cache",
                serde_json::json!({ "sessionId": "not-a-uuid", "clearAll": true }),
            ),
        )
        .expect_err("invalid sessionId with clearAll returns InvalidRepository");
        let bad_sid_all_parsed: ErrorPayload =
            serde_json::from_value(bad_sid_all_err).expect("deserialize bad sid err");
        assert_eq!(bad_sid_all_parsed.code, ErrorCode::InvalidRepository);

        // 6. clearAll: true clears all repositories' cached entries.
        let cleared_all: CacheClearResult = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "clear_repository_cache",
                serde_json::json!({ "sessionId": null, "clearAll": true }),
            ),
        )
        .expect("clear_all succeeds")
        .deserialize()
        .expect("deserialize clear all");
        assert!(cleared_all.cleared_history_entries >= 1);
        assert!(cleared_all.cleared_repositories >= 1);
        assert_eq!(cleared_all.status.total_cache_entries, 0);
        assert_eq!(cleared_all.status.total_cache_bytes, 0);

        // 7. Auto-invalidation after creating a new commit in repo A.
        let pre_commit_miss: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened_a.session_id,
                    "options": null
                }),
            ),
        )
        .expect("warm history before new commit")
        .deserialize()
        .expect("deserialize pre commit miss");
        assert_eq!(pre_commit_miss.cache_hit, Some(false));

        let pre_commit_hit: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened_a.session_id,
                    "options": null
                }),
            ),
        )
        .expect("hit history before new commit")
        .deserialize()
        .expect("deserialize pre commit hit");
        assert_eq!(pre_commit_hit.cache_hit, Some(true));

        let c3 = commit_files(
            &repo_a,
            &[("README.md", b"# Repo A\nline 2\nline 3\n")],
            "Repo A commit 3",
            &[c2],
            "Alice",
            "alice@example.com",
            1_709_209_600,
        );
        repo_a
            .reference("refs/heads/main", c3, true, "advance main")
            .expect("advance main");

        let post_commit_miss: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened_a.session_id,
                    "options": null
                }),
            ),
        )
        .expect("get_commit_history auto-invalidates after new commit")
        .deserialize()
        .expect("deserialize post commit miss");
        assert_eq!(post_commit_miss.cache_hit, Some(false));
        assert_eq!(post_commit_miss.visible_commit_count, 3);
        assert_eq!(post_commit_miss.commits[0].oid, c3.to_string());

        let post_commit_hit: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened_a.session_id,
                    "options": null
                }),
            ),
        )
        .expect("get_commit_history hits again after new commit")
        .deserialize()
        .expect("deserialize post commit hit");
        assert_eq!(post_commit_hit.cache_hit, Some(true));
        assert_eq!(post_commit_hit.visible_commit_count, 3);

        // 8. Cross-session persistence: a fresh mock app sharing the same cache_dir hits SQLite.
        let (_app_2, webview_2) =
            build_mock_app_with_cache_dir(Some(cache_dir.path().to_path_buf()));
        let reopened_a: OpenedSessionPayload = tauri::test::get_ipc_response(
            &webview_2,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir_a.path().to_string_lossy() }),
            ),
        )
        .expect("reopen repo a in session 2")
        .deserialize()
        .expect("deserialize reopened a");
        let cross_session_hit: CommitHistory = tauri::test::get_ipc_response(
            &webview_2,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": reopened_a.session_id,
                    "options": null
                }),
            ),
        )
        .expect("cross-session get_commit_history")
        .deserialize()
        .expect("deserialize cross-session hit");
        assert_eq!(cross_session_hit.cache_hit, Some(true));
        assert_eq!(cross_session_hit.visible_commit_count, 3);

        // 9. Closed session rejects get_cache_status with RepositoryNotFound.
        tauri::test::get_ipc_response(
            &webview_2,
            ipc_request(
                "close_repository",
                serde_json::json!({ "sessionId": reopened_a.session_id }),
            ),
        )
        .expect("close session 2");
        let closed_status_err = tauri::test::get_ipc_response(
            &webview_2,
            ipc_request(
                "get_cache_status",
                serde_json::json!({ "sessionId": reopened_a.session_id }),
            ),
        )
        .expect_err("closed session get_cache_status returns RepositoryNotFound");
        let closed_status_parsed: ErrorPayload =
            serde_json::from_value(closed_status_err).expect("deserialize closed status err");
        assert_eq!(closed_status_parsed.code, ErrorCode::RepositoryNotFound);
    }

    #[test]
    fn tauri_ipc_roundtrip_paginated_commit_history_and_graph() {
        let dir = TempDir::new().expect("tempdir");
        let repo = Repository::init(dir.path()).expect("init repo");

        let mut prev: Option<Oid> = None;
        let mut expected_oids = Vec::new();
        for i in 0..5 {
            let parents: Vec<Oid> = prev.into_iter().collect();
            let oid = commit_files(
                &repo,
                &[("file.txt", format!("step {i}\n").as_bytes())],
                &format!("Commit {i}"),
                &parents,
                "Waiz",
                "waiz@example.com",
                1_709_210_000 + (i as i64) * 60,
            );
            expected_oids.push(oid.to_string());
            prev = Some(oid);
        }
        let tip = prev.expect("tip commit");
        repo.reference("refs/heads/main", tip, true, "main")
            .expect("main");
        repo.set_head("refs/heads/main").expect("head");

        let (_cache_dir, _app, webview) = build_mock_app();
        let opened: OpenedSessionPayload = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir.path().to_string_lossy() }),
            ),
        )
        .expect("open_repository")
        .deserialize()
        .expect("deserialize opened");

        let page_1: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2, "offset": 0 }
                }),
            ),
        )
        .expect("page 1")
        .deserialize()
        .expect("deserialize page 1");
        assert_eq!(page_1.commits.len(), 2);
        assert_eq!(page_1.offset, 0);
        assert!(page_1.has_more);
        assert_eq!(page_1.next_offset, Some(2));
        assert_eq!(page_1.cache_hit, Some(false));

        let page_2: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2, "offset": 2 }
                }),
            ),
        )
        .expect("page 2")
        .deserialize()
        .expect("deserialize page 2");
        assert_eq!(page_2.commits.len(), 2);
        assert_eq!(page_2.offset, 2);
        assert!(page_2.has_more);
        assert_eq!(page_2.next_offset, Some(4));
        assert_eq!(page_2.cache_hit, Some(false));

        let page_3: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2, "offset": 4 }
                }),
            ),
        )
        .expect("page 3")
        .deserialize()
        .expect("deserialize page 3");
        assert_eq!(page_3.commits.len(), 1);
        assert_eq!(page_3.offset, 4);
        assert!(!page_3.has_more);
        assert_eq!(page_3.next_offset, None);

        let page_2_cached: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2, "offset": 2 }
                }),
            ),
        )
        .expect("page 2 cached")
        .deserialize()
        .expect("deserialize page 2 cached");
        assert_eq!(page_2_cached.cache_hit, Some(true));
        assert_eq!(page_2_cached.commits, page_2.commits);

        let mut seen = HashSet::new();
        for commit in page_1
            .commits
            .iter()
            .chain(page_2.commits.iter())
            .chain(page_3.commits.iter())
        {
            assert!(
                seen.insert(commit.oid.clone()),
                "duplicate OID across pages: {}",
                commit.oid
            );
        }
        let expected_set: HashSet<String> = expected_oids.into_iter().collect();
        assert_eq!(seen, expected_set);

        let partial_graph: CommitGraph = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_graph",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 4 }
                }),
            ),
        )
        .expect("partial graph")
        .deserialize()
        .expect("deserialize partial graph");
        assert_eq!(partial_graph.nodes.len(), 4);
        assert!(partial_graph.has_more);
    }

    #[test]
    fn tauri_ipc_roundtrip_contributor_analytics_cadence_hotspots_and_cache_hit() {
        let dir = TempDir::new().expect("tempdir");
        let repo = Repository::init(dir.path()).expect("init repo");

        // 2024-03-01 14:10:00 UTC (Friday, hour 14) and 2024-03-01 14:25:00 UTC
        let c1 = commit_files(
            &repo,
            &[
                ("README.md", b"# RepoLens\n"),
                ("lib.rs", b"pub fn a() {}\n"),
            ],
            "Initial commit",
            &[],
            "Alice",
            "alice@example.com",
            1_709_302_200,
        );
        let c2 = commit_files(
            &repo,
            &[
                ("README.md", b"# RepoLens\nupdated\n"),
                ("lib.rs", b"pub fn a() {}\npub fn b() {}\n"),
                ("main.rs", b"fn main() {}\n"),
            ],
            "Add main entrypoint",
            &[c1],
            "Bob",
            "bob@example.com",
            1_709_303_100,
        );
        repo.reference("refs/heads/main", c2, true, "main")
            .expect("main");
        repo.set_head("refs/heads/main").expect("head");

        let (_cache_dir, _app, webview) = build_mock_app();
        let opened: OpenedSessionPayload = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir.path().to_string_lossy() }),
            ),
        )
        .expect("open_repository")
        .deserialize()
        .expect("deserialize opened");

        let analytics_miss: ContributorAnalytics = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_contributor_analytics",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": null
                }),
            ),
        )
        .expect("first get_contributor_analytics")
        .deserialize()
        .expect("deserialize miss analytics");
        assert_eq!(analytics_miss.cache_hit, Some(false));
        assert_eq!(analytics_miss.cadence.by_weekday.len(), 7);
        assert_eq!(analytics_miss.cadence.by_hour.len(), 24);
        assert_eq!(analytics_miss.cadence.weekday_hour_matrix.len(), 7);
        assert_eq!(analytics_miss.cadence.peak_weekday.as_deref(), Some("Fri"));
        assert_eq!(analytics_miss.cadence.peak_hour_utc, Some(14));
        assert!(analytics_miss.hotspots.available);
        assert_eq!(analytics_miss.hotspots.commits_analyzed, 2);
        assert!(!analytics_miss.hotspots.files.is_empty());
        assert!(!analytics_miss.hotspots.extensions.is_empty());
        assert!(analytics_miss
            .hotspots
            .extensions
            .iter()
            .any(|ext| ext.extension == "rs"));

        let analytics_hit: ContributorAnalytics = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_contributor_analytics",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": null
                }),
            ),
        )
        .expect("second get_contributor_analytics")
        .deserialize()
        .expect("deserialize hit analytics");
        assert_eq!(analytics_hit.cache_hit, Some(true));
        assert_eq!(analytics_hit.cadence, analytics_miss.cadence);
        assert_eq!(analytics_hit.hotspots, analytics_miss.hotspots);

        let analytics_bypass: ContributorAnalytics = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_contributor_analytics",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "bypassCache": true }
                }),
            ),
        )
        .expect("bypassCache get_contributor_analytics")
        .deserialize()
        .expect("deserialize bypass analytics");
        assert_eq!(analytics_bypass.cache_hit, Some(false));
        assert_eq!(analytics_bypass.cadence, analytics_miss.cadence);
        assert_eq!(analytics_bypass.hotspots, analytics_miss.hotspots);

        let analytics_rehit: ContributorAnalytics = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_contributor_analytics",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": null
                }),
            ),
        )
        .expect("third get_contributor_analytics after bypass")
        .deserialize()
        .expect("deserialize rehit analytics");
        assert_eq!(analytics_rehit.cache_hit, Some(true));

        let status: RepositoryCacheStatus = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_cache_status",
                serde_json::json!({ "sessionId": opened.session_id }),
            ),
        )
        .expect("get_cache_status after analytics hit")
        .deserialize()
        .expect("deserialize status");
        assert!(status.repository_cached);
        assert_eq!(status.analytics_entry_count, 1);
        assert_eq!(
            status.last_analytics_source,
            Some(CacheEntrySource::SqliteCache)
        );
    }

    #[test]
    fn tauri_ipc_roundtrip_gracefully_falls_back_when_cache_dir_is_none() {
        let dir = TempDir::new().expect("tempdir");
        let repo = Repository::init(dir.path()).expect("init repo");
        let c1 = commit_files(
            &repo,
            &[("README.md", b"# No Cache\n")],
            "Initial commit",
            &[],
            "Waiz",
            "waiz@example.com",
            1_709_300_000,
        );
        repo.reference("refs/heads/main", c1, true, "main")
            .expect("main");
        repo.set_head("refs/heads/main").expect("head");

        let (_app, webview) = build_mock_app_with_cache_dir(None);

        let opened: OpenedSessionPayload = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir.path().to_string_lossy() }),
            ),
        )
        .expect("open_repository without cache succeeds")
        .deserialize()
        .expect("deserialize opened");
        assert_eq!(opened.summary.visible_commit_count, 1);

        let summary: RepositorySummary = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_repository_summary",
                serde_json::json!({ "sessionId": opened.session_id, "limit": null }),
            ),
        )
        .expect("summary without cache succeeds")
        .deserialize()
        .expect("deserialize summary");
        assert_eq!(summary.visible_commit_count, 1);

        let history: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({ "sessionId": opened.session_id, "options": null }),
            ),
        )
        .expect("history without cache succeeds")
        .deserialize()
        .expect("deserialize history");
        assert_eq!(history.visible_commit_count, 1);
        assert_eq!(history.cache_hit, None);

        let graph: CommitGraph = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_graph",
                serde_json::json!({ "sessionId": opened.session_id, "options": null }),
            ),
        )
        .expect("graph without cache succeeds")
        .deserialize()
        .expect("deserialize graph");
        assert_eq!(graph.visible_commit_count, 1);
        assert_eq!(graph.cache_hit, None);

        let analytics: ContributorAnalytics = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_contributor_analytics",
                serde_json::json!({ "sessionId": opened.session_id, "options": null }),
            ),
        )
        .expect("analytics without cache succeeds")
        .deserialize()
        .expect("deserialize analytics");
        assert_eq!(analytics.total_commits_analyzed, 1);
        assert_eq!(analytics.cache_hit, None);

        let status: RepositoryCacheStatus = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_cache_status",
                serde_json::json!({ "sessionId": opened.session_id }),
            ),
        )
        .expect("get_cache_status without cache succeeds")
        .deserialize()
        .expect("deserialize status");
        assert!(!status.cache_available);
        assert!(!status.repository_cached);
        assert_eq!(status.history_entry_count, 0);
        assert_eq!(status.analytics_entry_count, 0);
        assert_eq!(status.last_error, None);

        let cleared: CacheClearResult = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "clear_repository_cache",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "clearAll": false
                }),
            ),
        )
        .expect("clear_repository_cache without cache succeeds")
        .deserialize()
        .expect("deserialize cleared");
        assert_eq!(cleared.cleared_history_entries, 0);
        assert_eq!(cleared.cleared_analytics_entries, 0);
        assert_eq!(cleared.cleared_repositories, 0);
        assert!(!cleared.status.cache_available);

        let cleared_all: CacheClearResult = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "clear_repository_cache",
                serde_json::json!({
                    "sessionId": null,
                    "clearAll": true
                }),
            ),
        )
        .expect("clear_all without cache succeeds")
        .deserialize()
        .expect("deserialize cleared all");
        assert_eq!(cleared_all.cleared_repositories, 0);
        assert!(!cleared_all.status.cache_available);
    }

    #[test]
    fn tauri_ipc_roundtrip_cursor_pagination_history_and_graph() {
        let dir = TempDir::new().expect("tempdir");
        let repo = Repository::init(dir.path()).expect("init repo");

        let mut prev: Option<Oid> = None;
        let mut expected_oids = Vec::new();
        for i in 0..5 {
            let parents: Vec<Oid> = prev.into_iter().collect();
            let oid = commit_files(
                &repo,
                &[("file.txt", format!("cursor step {i}\n").as_bytes())],
                &format!("Cursor Commit {i}"),
                &parents,
                "Waiz",
                "waiz@example.com",
                1_709_310_000 + (i as i64) * 60,
            );
            expected_oids.push(oid.to_string());
            prev = Some(oid);
        }
        let tip = prev.expect("tip commit");
        repo.reference("refs/heads/main", tip, true, "main")
            .expect("main");
        repo.set_head("refs/heads/main").expect("head");

        let (_cache_dir, _app, webview) = build_mock_app();
        let opened: OpenedSessionPayload = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir.path().to_string_lossy() }),
            ),
        )
        .expect("open_repository")
        .deserialize()
        .expect("deserialize opened");

        // 1. Cursor pagination roundtrip on get_commit_history
        let page_1: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2 }
                }),
            ),
        )
        .expect("history page 1")
        .deserialize()
        .expect("deserialize history page 1");
        assert_eq!(page_1.commits.len(), 2);
        assert!(page_1.has_more);
        assert!(!page_1.cursor_stale);
        let cursor_1 = page_1
            .next_cursor
            .clone()
            .expect("page 1 returns nextCursor");
        assert!(cursor_1.starts_with("rlc1:"));

        let page_2: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2, "cursor": cursor_1 }
                }),
            ),
        )
        .expect("history page 2 via cursor")
        .deserialize()
        .expect("deserialize history page 2");
        assert_eq!(page_2.commits.len(), 2);
        assert_eq!(page_2.offset, 2);
        assert!(page_2.has_more);
        assert!(!page_2.cursor_stale);
        assert_eq!(page_2.cache_hit, Some(false));
        let cursor_2 = page_2
            .next_cursor
            .clone()
            .expect("page 2 returns nextCursor");

        let page_3: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2, "cursor": cursor_2 }
                }),
            ),
        )
        .expect("history page 3 via cursor")
        .deserialize()
        .expect("deserialize history page 3");
        assert_eq!(page_3.commits.len(), 1);
        assert_eq!(page_3.offset, 4);
        assert!(!page_3.has_more);
        assert!(!page_3.cursor_stale);
        assert_eq!(page_3.next_cursor, None);

        // Repeat page 2 cursor call hits SQLite cache
        let page_2_cached: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2, "cursor": cursor_1 }
                }),
            ),
        )
        .expect("history page 2 cached")
        .deserialize()
        .expect("deserialize history page 2 cached");
        assert_eq!(page_2_cached.cache_hit, Some(true));
        assert_eq!(page_2_cached.commits, page_2.commits);

        let mut seen_history = HashSet::new();
        for commit in page_1
            .commits
            .iter()
            .chain(page_2.commits.iter())
            .chain(page_3.commits.iter())
        {
            assert!(
                seen_history.insert(commit.oid.clone()),
                "duplicate history OID across cursor pages: {}",
                commit.oid
            );
        }
        let expected_set: HashSet<String> = expected_oids.into_iter().collect();
        assert_eq!(seen_history, expected_set);

        // 2. Cursor pagination roundtrip on get_commit_graph
        let graph_1: CommitGraph = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_graph",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2 }
                }),
            ),
        )
        .expect("graph page 1")
        .deserialize()
        .expect("deserialize graph page 1");
        assert_eq!(graph_1.nodes.len(), 2);
        assert!(graph_1.has_more);
        assert!(!graph_1.cursor_stale);
        let graph_cursor_1 = graph_1.next_cursor.clone().expect("graph page 1 cursor");

        let graph_2: CommitGraph = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_graph",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2, "cursor": graph_cursor_1 }
                }),
            ),
        )
        .expect("graph page 2")
        .deserialize()
        .expect("deserialize graph page 2");
        assert_eq!(graph_2.nodes.len(), 2);
        assert!(graph_2.has_more);
        assert!(!graph_2.cursor_stale);
        let graph_cursor_2 = graph_2.next_cursor.clone().expect("graph page 2 cursor");

        let graph_3: CommitGraph = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_graph",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2, "cursor": graph_cursor_2 }
                }),
            ),
        )
        .expect("graph page 3")
        .deserialize()
        .expect("deserialize graph page 3");
        assert_eq!(graph_3.nodes.len(), 1);
        assert!(!graph_3.has_more);
        assert!(!graph_3.cursor_stale);
        assert_eq!(graph_3.next_cursor, None);

        let mut seen_graph = HashSet::new();
        for node in graph_1
            .nodes
            .iter()
            .chain(graph_2.nodes.iter())
            .chain(graph_3.nodes.iter())
        {
            assert!(
                seen_graph.insert(node.oid.clone()),
                "duplicate graph node OID across cursor pages: {}",
                node.oid
            );
        }
        assert_eq!(seen_graph, expected_set);
    }

    #[test]
    fn tauri_ipc_roundtrip_stale_cursor_invalidation_resets_cleanly_to_offset_zero() {
        let dir = TempDir::new().expect("tempdir");
        let repo = Repository::init(dir.path()).expect("init repo");

        let mut prev: Option<Oid> = None;
        for i in 0..4 {
            let parents: Vec<Oid> = prev.into_iter().collect();
            let oid = commit_files(
                &repo,
                &[("file.txt", format!("base {i}\n").as_bytes())],
                &format!("Base {i}"),
                &parents,
                "Waiz",
                "waiz@example.com",
                1_709_320_000 + (i as i64) * 60,
            );
            prev = Some(oid);
        }
        let c4 = prev.expect("c4");
        repo.reference("refs/heads/main", c4, true, "main")
            .expect("main");
        repo.set_head("refs/heads/main").expect("head");

        let (_cache_dir, _app, webview) = build_mock_app();
        let opened: OpenedSessionPayload = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir.path().to_string_lossy() }),
            ),
        )
        .expect("open_repository")
        .deserialize()
        .expect("deserialize opened");

        let hist_p1: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2 }
                }),
            ),
        )
        .expect("history page 1")
        .deserialize()
        .expect("deserialize history page 1");
        let stale_hist_cursor = hist_p1.next_cursor.expect("history cursor");

        let graph_p1: CommitGraph = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_graph",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2 }
                }),
            ),
        )
        .expect("graph page 1")
        .deserialize()
        .expect("deserialize graph page 1");
        let stale_graph_cursor = graph_p1.next_cursor.expect("graph cursor");

        // Advance HEAD with a new commit so previous cursors become stale.
        let c5 = commit_files(
            &repo,
            &[("file.txt", b"new commit 5\n")],
            "New Commit 5",
            &[c4],
            "Waiz",
            "waiz@example.com",
            1_709_321_000,
        );
        repo.reference("refs/heads/main", c5, true, "advance main")
            .expect("advance main");

        let hist_stale: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2, "cursor": stale_hist_cursor }
                }),
            ),
        )
        .expect("stale cursor history")
        .deserialize()
        .expect("deserialize stale history");
        assert!(hist_stale.cursor_stale);
        assert_eq!(hist_stale.offset, 0);
        assert_eq!(hist_stale.commits.len(), 2);
        assert_eq!(hist_stale.commits[0].oid, c5.to_string());
        assert_eq!(hist_stale.commits[1].oid, c4.to_string());
        assert!(hist_stale.has_more);
        assert_eq!(hist_stale.cache_hit, Some(false));
        let fresh_cursor = hist_stale
            .next_cursor
            .expect("fresh cursor after stale reset");

        // Subsequent advance using the fresh cursor continues cleanly with cursorStale == false.
        let hist_next: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2, "cursor": fresh_cursor }
                }),
            ),
        )
        .expect("fresh cursor page 2")
        .deserialize()
        .expect("deserialize fresh page 2");
        assert!(!hist_next.cursor_stale);
        assert_eq!(hist_next.offset, 2);
        assert_eq!(hist_next.commits.len(), 2);

        let graph_stale: CommitGraph = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_graph",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 2, "cursor": stale_graph_cursor }
                }),
            ),
        )
        .expect("stale cursor graph")
        .deserialize()
        .expect("deserialize stale graph");
        assert!(graph_stale.cursor_stale);
        assert_eq!(graph_stale.nodes.len(), 2);
        assert_eq!(graph_stale.nodes[0].oid, c5.to_string());
        assert!(graph_stale.has_more);
        assert!(graph_stale.next_cursor.is_some());
    }

    #[test]
    fn tauri_ipc_roundtrip_progress_events_and_cancel_repository_operation() {
        let dir = TempDir::new().expect("tempdir");
        let repo = Repository::init(dir.path()).expect("init repo");

        let mut prev: Option<Oid> = None;
        for i in 0..8 {
            let parents: Vec<Oid> = prev.into_iter().collect();
            let oid = commit_files(
                &repo,
                &[("file.txt", format!("progress step {i}\n").as_bytes())],
                &format!("Progress Commit {i}"),
                &parents,
                "Waiz",
                "waiz@example.com",
                1_709_330_000 + (i as i64) * 60,
            );
            prev = Some(oid);
        }
        repo.reference("refs/heads/main", prev.expect("tip"), true, "main")
            .expect("main");
        repo.set_head("refs/heads/main").expect("head");

        let (_cache_dir, app, webview) = build_mock_app();
        let opened: OpenedSessionPayload = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir.path().to_string_lossy() }),
            ),
        )
        .expect("open_repository")
        .deserialize()
        .expect("deserialize opened");

        // 1. Validate cancel_repository_operation input validation & idle responses
        let missing_args_err = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "cancel_repository_operation",
                serde_json::json!({ "operationId": null, "sessionId": null }),
            ),
        )
        .expect_err("missing operationId and sessionId returns InvalidRepository");
        let missing_args_parsed: ErrorPayload =
            serde_json::from_value(missing_args_err).expect("deserialize missing args err");
        assert_eq!(missing_args_parsed.code, ErrorCode::InvalidRepository);

        let bad_session_err = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "cancel_repository_operation",
                serde_json::json!({ "operationId": "", "sessionId": "not-a-uuid" }),
            ),
        )
        .expect_err("invalid sessionId returns InvalidRepository");
        let bad_session_parsed: ErrorPayload =
            serde_json::from_value(bad_session_err).expect("deserialize bad session err");
        assert_eq!(bad_session_parsed.code, ErrorCode::InvalidRepository);

        let idle_cancel_op: CancelOperationResult = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "cancel_repository_operation",
                serde_json::json!({ "operationId": "nonexistent-op" }),
            ),
        )
        .expect("cancel nonexistent op returns false")
        .deserialize()
        .expect("deserialize idle cancel op");
        assert!(!idle_cancel_op.cancelled);
        assert_eq!(idle_cancel_op.cancelled_count, 0);

        let idle_cancel_session: CancelOperationResult = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "cancel_repository_operation",
                serde_json::json!({ "sessionId": opened.session_id }),
            ),
        )
        .expect("cancel idle session returns 0")
        .deserialize()
        .expect("deserialize idle cancel session");
        assert!(!idle_cancel_session.cancelled);
        assert_eq!(idle_cancel_session.cancelled_count, 0);

        // 2. Listen for live repolens://operation-progress events via MockRuntime app.listen
        let recorded_events = Arc::new(Mutex::new(Vec::<OperationProgressEvent>::new()));
        let recorded_clone = Arc::clone(&recorded_events);
        let progress_listener = app.listen(OPERATION_PROGRESS_EVENT, move |event| {
            let parsed: OperationProgressEvent =
                serde_json::from_str(event.payload()).expect("deserialize OperationProgressEvent");
            recorded_clone.lock().expect("lock events").push(parsed);
        });

        // Calling without operationId emits zero events
        let _no_event_hist: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 5, "bypassCache": true }
                }),
            ),
        )
        .expect("history without operationId")
        .deserialize()
        .expect("deserialize history without operationId");
        assert!(recorded_events.lock().expect("lock events").is_empty());

        // Calling each controlled command with operationId emits live progress events
        let _summary: RepositorySummary = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_repository_summary",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "limit": 8,
                    "operationId": "op-summary-1"
                }),
            ),
        )
        .expect("summary with operationId")
        .deserialize()
        .expect("deserialize summary");

        let _history: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 8, "bypassCache": true },
                    "operationId": "op-history-1"
                }),
            ),
        )
        .expect("history with operationId")
        .deserialize()
        .expect("deserialize history");

        let _graph: CommitGraph = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_graph",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 8, "bypassCache": true },
                    "operationId": "op-graph-1"
                }),
            ),
        )
        .expect("graph with operationId")
        .deserialize()
        .expect("deserialize graph");

        let _analytics: ContributorAnalytics = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_contributor_analytics",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "limit": 8, "bypassCache": true },
                    "operationId": "op-analytics-1"
                }),
            ),
        )
        .expect("analytics with operationId")
        .deserialize()
        .expect("deserialize analytics");

        {
            let events = recorded_events.lock().expect("lock events");
            assert!(
                events.iter().any(|e| {
                    e.session_id == opened.session_id
                        && e.operation_id == "op-summary-1"
                        && e.operation == "get_repository_summary"
                }),
                "expected summary progress event"
            );
            assert!(
                events.iter().any(|e| {
                    e.session_id == opened.session_id
                        && e.operation_id == "op-history-1"
                        && e.operation == "get_commit_history"
                        && e.stage == OperationStage::TraversingHistory
                }),
                "expected history TraversingHistory event"
            );
            assert!(
                events.iter().any(|e| {
                    e.session_id == opened.session_id
                        && e.operation_id == "op-graph-1"
                        && e.operation == "get_commit_graph"
                        && e.stage == OperationStage::BuildingGraph
                }),
                "expected graph BuildingGraph event"
            );
            assert!(
                events.iter().any(|e| {
                    e.session_id == opened.session_id
                        && e.operation_id == "op-analytics-1"
                        && e.operation == "get_contributor_analytics"
                        && (e.stage == OperationStage::DiffingCommits
                            || e.stage == OperationStage::ComputingAnalytics)
                }),
                "expected analytics progress event"
            );
        }
        app.unlisten(progress_listener);

        // 3. Failed controlled operation cleans up OperationRegistry via RAII guard
        let err_ref = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened.session_id,
                    "options": { "referenceFilter": "refs/heads/does-not-exist", "bypassCache": true },
                    "operationId": "op-error-cleanup"
                }),
            ),
        )
        .expect_err("nonexistent ref returns ReferenceNotFound");
        let err_ref_parsed: ErrorPayload =
            serde_json::from_value(err_ref).expect("deserialize ReferenceNotFound");
        assert_eq!(err_ref_parsed.code, ErrorCode::ReferenceNotFound);
        assert_eq!(app.state::<AppState>().operations.active_count(), 0);

        // 4. Deterministic cancellation via cancel_repository_operation by operationId
        let (cancel_listener, entered_rx, cancel_done_tx) =
            arm_operation_pause(&app, "op-cancel-by-id");

        let webview_worker = webview.clone();
        let session_for_cancel = opened.session_id.clone();
        let worker_handle = std::thread::spawn(move || {
            tauri::test::get_ipc_response(
                &webview_worker,
                ipc_request(
                    "get_commit_history",
                    serde_json::json!({
                        "sessionId": session_for_cancel,
                        "options": { "limit": 8, "bypassCache": true },
                        "operationId": "op-cancel-by-id"
                    }),
                ),
            )
        });

        entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("operation entered progress callback");

        let cancel_res: CancelOperationResult = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "cancel_repository_operation",
                serde_json::json!({ "operationId": "op-cancel-by-id" }),
            ),
        )
        .expect("cancel_repository_operation succeeds")
        .deserialize()
        .expect("deserialize CancelOperationResult");
        assert!(cancel_res.cancelled);
        assert_eq!(cancel_res.cancelled_count, 1);

        cancel_done_tx.send(()).expect("notify worker to resume");

        let cancelled_err = worker_handle
            .join()
            .expect("join worker")
            .expect_err("cancelled operation returns OperationCancelled");
        let cancelled_parsed: ErrorPayload =
            serde_json::from_value(cancelled_err).expect("deserialize cancelled AppError");
        assert_eq!(cancelled_parsed.code, ErrorCode::OperationCancelled);
        app.unlisten(cancel_listener);

        // 5. Shared logical operationId batch (like Promise.all refresh) cancels all concurrent tasks together
        let (batch_listener, batch_entered_rx, batch_resume_tx) =
            arm_operation_pause(&app, "op-shared-batch");
        let (batch_hist_res, batch_graph_res, batch_cancel_res) = std::thread::scope(|scope| {
            let wv_h = webview.clone();
            let sid_h = opened.session_id.clone();
            let h_handle = scope.spawn(move || {
                tauri::test::get_ipc_response(
                    &wv_h,
                    ipc_request(
                        "get_commit_history",
                        serde_json::json!({
                            "sessionId": sid_h,
                            "options": { "limit": 8, "bypassCache": true },
                            "operationId": "op-shared-batch"
                        }),
                    ),
                )
            });

            let wv_g = webview.clone();
            let sid_g = opened.session_id.clone();
            let g_handle = scope.spawn(move || {
                tauri::test::get_ipc_response(
                    &wv_g,
                    ipc_request(
                        "get_commit_graph",
                        serde_json::json!({
                            "sessionId": sid_g,
                            "options": { "limit": 8, "bypassCache": true },
                            "operationId": "op-shared-batch"
                        }),
                    ),
                )
            });

            batch_entered_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("shared batch entered progress callback");

            let cancel_batch: CancelOperationResult = tauri::test::get_ipc_response(
                &webview,
                ipc_request(
                    "cancel_repository_operation",
                    serde_json::json!({ "operationId": "op-shared-batch" }),
                ),
            )
            .expect("cancel shared batch succeeds")
            .deserialize()
            .expect("deserialize shared batch CancelOperationResult");

            batch_resume_tx.send(()).expect("resume shared batch");
            (
                h_handle.join().expect("join batch history"),
                g_handle.join().expect("join batch graph"),
                cancel_batch,
            )
        });
        assert!(batch_cancel_res.cancelled);
        assert_eq!(batch_cancel_res.cancelled_count, 1);
        let batch_h_err: ErrorPayload =
            serde_json::from_value(batch_hist_res.expect_err("shared batch history cancelled"))
                .expect("deserialize batch history error");
        assert_eq!(batch_h_err.code, ErrorCode::OperationCancelled);
        let batch_g_err: ErrorPayload =
            serde_json::from_value(batch_graph_res.expect_err("shared batch graph cancelled"))
                .expect("deserialize batch graph error");
        assert_eq!(batch_g_err.code, ErrorCode::OperationCancelled);
        app.unlisten(batch_listener);

        // 6. Deterministic cancellation via cancel_repository_operation by sessionId
        let (sess_listener, sess_entered_rx, sess_cancel_done_tx) =
            arm_operation_pause(&app, "op-cancel-by-session");

        let webview_sess = webview.clone();
        let session_for_sess_cancel = opened.session_id.clone();
        let sess_handle = std::thread::spawn(move || {
            tauri::test::get_ipc_response(
                &webview_sess,
                ipc_request(
                    "get_contributor_analytics",
                    serde_json::json!({
                        "sessionId": session_for_sess_cancel,
                        "options": { "limit": 8, "bypassCache": true },
                        "operationId": "op-cancel-by-session"
                    }),
                ),
            )
        });

        sess_entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("analytics entered progress callback");

        let sess_cancel_res: CancelOperationResult = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "cancel_repository_operation",
                serde_json::json!({ "sessionId": opened.session_id }),
            ),
        )
        .expect("cancel by sessionId succeeds")
        .deserialize()
        .expect("deserialize session CancelOperationResult");
        assert!(sess_cancel_res.cancelled);
        assert_eq!(sess_cancel_res.cancelled_count, 1);

        sess_cancel_done_tx.send(()).expect("resume analytics");
        let sess_cancelled_err = sess_handle
            .join()
            .expect("join analytics worker")
            .expect_err("analytics returns OperationCancelled");
        let sess_cancelled_parsed: ErrorPayload =
            serde_json::from_value(sess_cancelled_err).expect("deserialize analytics cancel error");
        assert_eq!(sess_cancelled_parsed.code, ErrorCode::OperationCancelled);
        app.unlisten(sess_listener);

        // 7. close_repository cancels active session operations cleanly
        let (close_listener, close_entered_rx, close_done_tx) =
            arm_operation_pause(&app, "op-cancel-on-close");

        let webview_close = webview.clone();
        let session_for_close = opened.session_id.clone();
        let close_handle = std::thread::spawn(move || {
            tauri::test::get_ipc_response(
                &webview_close,
                ipc_request(
                    "get_commit_graph",
                    serde_json::json!({
                        "sessionId": session_for_close,
                        "options": { "limit": 8, "bypassCache": true },
                        "operationId": "op-cancel-on-close"
                    }),
                ),
            )
        });

        close_entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("graph entered progress callback");

        tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "close_repository",
                serde_json::json!({ "sessionId": opened.session_id }),
            ),
        )
        .expect("close_repository succeeds while operation active");

        close_done_tx.send(()).expect("resume graph");
        let close_cancelled_err = close_handle
            .join()
            .expect("join graph worker")
            .expect_err("close_repository cancels active operation");
        let close_cancelled_parsed: ErrorPayload =
            serde_json::from_value(close_cancelled_err).expect("deserialize close cancel error");
        assert_eq!(close_cancelled_parsed.code, ErrorCode::OperationCancelled);
        app.unlisten(close_listener);

        assert_eq!(app.state::<AppState>().operations.active_count(), 0);
    }

    #[test]
    fn tauri_ipc_roundtrip_multi_session_concurrency_never_blocks() {
        let dir_a = TempDir::new().expect("tempdir a");
        let repo_a = Repository::init(dir_a.path()).expect("init a");
        let mut prev_a: Option<Oid> = None;
        for i in 0..6 {
            let parents: Vec<Oid> = prev_a.into_iter().collect();
            prev_a = Some(commit_files(
                &repo_a,
                &[("a.txt", format!("repo A {i}\n").as_bytes())],
                &format!("Repo A {i}"),
                &parents,
                "Alice",
                "alice@example.com",
                1_709_340_000 + (i as i64) * 60,
            ));
        }
        repo_a
            .reference("refs/heads/main", prev_a.expect("tip a"), true, "main")
            .expect("main a");
        repo_a.set_head("refs/heads/main").expect("head a");

        let dir_b = TempDir::new().expect("tempdir b");
        let repo_b = Repository::init(dir_b.path()).expect("init b");
        let mut prev_b: Option<Oid> = None;
        for i in 0..4 {
            let parents: Vec<Oid> = prev_b.into_iter().collect();
            prev_b = Some(commit_files(
                &repo_b,
                &[("b.txt", format!("repo B {i}\n").as_bytes())],
                &format!("Repo B {i}"),
                &parents,
                "Bob",
                "bob@example.com",
                1_709_341_000 + (i as i64) * 60,
            ));
        }
        repo_b
            .reference("refs/heads/main", prev_b.expect("tip b"), true, "main")
            .expect("main b");
        repo_b.set_head("refs/heads/main").expect("head b");

        let (_cache_dir, app, webview) = build_mock_app();

        let opened_a: OpenedSessionPayload = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir_a.path().to_string_lossy() }),
            ),
        )
        .expect("open A")
        .deserialize()
        .expect("deserialize A");

        let opened_b: OpenedSessionPayload = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir_b.path().to_string_lossy() }),
            ),
        )
        .expect("open B")
        .deserialize()
        .expect("deserialize B");

        // 1. Pause Session A mid-execution inside spawn_blocking and prove Session B finishes freely.
        let (listener, a_entered_rx, b_done_tx) = arm_operation_pause(&app, "op-session-a-hold");

        let webview_a = webview.clone();
        let session_a_id = opened_a.session_id.clone();
        let handle_a = std::thread::spawn(move || {
            tauri::test::get_ipc_response(
                &webview_a,
                ipc_request(
                    "get_commit_history",
                    serde_json::json!({
                        "sessionId": session_a_id,
                        "options": { "limit": 6, "bypassCache": true },
                        "operationId": "op-session-a-hold"
                    }),
                ),
            )
        });

        a_entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("Session A entered spawn_blocking");

        // Session B must complete history, graph, and analytics without blocking on Session A.
        let hist_b: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened_b.session_id,
                    "options": { "limit": 4, "bypassCache": true }
                }),
            ),
        )
        .expect("Session B history completes while A is paused")
        .deserialize()
        .expect("deserialize B history");
        assert_eq!(hist_b.visible_commit_count, 4);

        let graph_b: CommitGraph = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_graph",
                serde_json::json!({
                    "sessionId": opened_b.session_id,
                    "options": { "limit": 4, "bypassCache": true }
                }),
            ),
        )
        .expect("Session B graph completes while A is paused")
        .deserialize()
        .expect("deserialize B graph");
        assert_eq!(graph_b.nodes.len(), 4);

        let analytics_b: ContributorAnalytics = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_contributor_analytics",
                serde_json::json!({
                    "sessionId": opened_b.session_id,
                    "options": { "limit": 4, "bypassCache": true }
                }),
            ),
        )
        .expect("Session B analytics completes while A is paused")
        .deserialize()
        .expect("deserialize B analytics");
        assert_eq!(analytics_b.total_commits_analyzed, 4);

        b_done_tx.send(()).expect("release Session A");
        let hist_a: CommitHistory = handle_a
            .join()
            .expect("join Session A")
            .expect("Session A finishes cleanly")
            .deserialize()
            .expect("deserialize A history");
        assert_eq!(hist_a.visible_commit_count, 6);
        app.unlisten(listener);

        // 2. Concurrent execution across Session A & Session B with isolated progress events
        let parallel_events = Arc::new(Mutex::new(Vec::<OperationProgressEvent>::new()));
        let parallel_events_clone = Arc::clone(&parallel_events);
        let parallel_listener = app.listen(OPERATION_PROGRESS_EVENT, move |event| {
            let parsed: OperationProgressEvent =
                serde_json::from_str(event.payload()).expect("deserialize progress");
            parallel_events_clone
                .lock()
                .expect("lock parallel events")
                .push(parsed);
        });

        let (res_a, res_b) = std::thread::scope(|scope| {
            let wv_a = webview.clone();
            let sid_a = opened_a.session_id.clone();
            let t_a = scope.spawn(move || {
                tauri::test::get_ipc_response(
                    &wv_a,
                    ipc_request(
                        "get_contributor_analytics",
                        serde_json::json!({
                            "sessionId": sid_a,
                            "options": { "limit": 6, "bypassCache": true },
                            "operationId": "op-parallel-a"
                        }),
                    ),
                )
            });

            let wv_b = webview.clone();
            let sid_b = opened_b.session_id.clone();
            let t_b = scope.spawn(move || {
                tauri::test::get_ipc_response(
                    &wv_b,
                    ipc_request(
                        "get_contributor_analytics",
                        serde_json::json!({
                            "sessionId": sid_b,
                            "options": { "limit": 4, "bypassCache": true },
                            "operationId": "op-parallel-b"
                        }),
                    ),
                )
            });

            (
                t_a.join().expect("join parallel A"),
                t_b.join().expect("join parallel B"),
            )
        });

        let analytics_a_par: ContributorAnalytics = res_a
            .expect("parallel A succeeds")
            .deserialize()
            .expect("deserialize parallel A");
        let analytics_b_par: ContributorAnalytics = res_b
            .expect("parallel B succeeds")
            .deserialize()
            .expect("deserialize parallel B");
        assert_eq!(analytics_a_par.total_commits_analyzed, 6);
        assert_eq!(analytics_b_par.total_commits_analyzed, 4);

        {
            let events = parallel_events.lock().expect("lock parallel events");
            assert!(events.iter().any(|e| {
                e.session_id == opened_a.session_id && e.operation_id == "op-parallel-a"
            }));
            assert!(events.iter().any(|e| {
                e.session_id == opened_b.session_id && e.operation_id == "op-parallel-b"
            }));
            assert!(!events.iter().any(|e| {
                e.session_id == opened_a.session_id && e.operation_id == "op-parallel-b"
            }));
            assert!(!events.iter().any(|e| {
                e.session_id == opened_b.session_id && e.operation_id == "op-parallel-a"
            }));
        }
        app.unlisten(parallel_listener);

        assert_eq!(app.state::<AppState>().operations.active_count(), 0);
    }

    #[test]
    fn tauri_ipc_roundtrip_cancel_repository_operation_enforces_session_validation_and_isolation() {
        let dir_a = TempDir::new().expect("tempdir a");
        let repo_a = Repository::init(dir_a.path()).expect("init a");
        let mut prev_a: Option<Oid> = None;
        for i in 0..6 {
            let parents: Vec<Oid> = prev_a.into_iter().collect();
            prev_a = Some(commit_files(
                &repo_a,
                &[("a.txt", format!("repo A {i}\n").as_bytes())],
                &format!("Repo A {i}"),
                &parents,
                "Alice",
                "alice@example.com",
                1_709_350_000 + (i as i64) * 60,
            ));
        }
        repo_a
            .reference("refs/heads/main", prev_a.expect("tip a"), true, "main")
            .expect("main a");
        repo_a.set_head("refs/heads/main").expect("head a");

        let dir_b = TempDir::new().expect("tempdir b");
        let repo_b = Repository::init(dir_b.path()).expect("init b");
        let mut prev_b: Option<Oid> = None;
        for i in 0..4 {
            let parents: Vec<Oid> = prev_b.into_iter().collect();
            prev_b = Some(commit_files(
                &repo_b,
                &[("b.txt", format!("repo B {i}\n").as_bytes())],
                &format!("Repo B {i}"),
                &parents,
                "Bob",
                "bob@example.com",
                1_709_351_000 + (i as i64) * 60,
            ));
        }
        repo_b
            .reference("refs/heads/main", prev_b.expect("tip b"), true, "main")
            .expect("main b");
        repo_b.set_head("refs/heads/main").expect("head b");

        let (_cache_dir, app, webview) = build_mock_app();

        let opened_a: OpenedSessionPayload = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir_a.path().to_string_lossy() }),
            ),
        )
        .expect("open A")
        .deserialize()
        .expect("deserialize A");

        let opened_b: OpenedSessionPayload = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "open_repository",
                serde_json::json!({ "path": dir_b.path().to_string_lossy() }),
            ),
        )
        .expect("open B")
        .deserialize()
        .expect("deserialize B");

        // 1. Malformed or empty sessionId is rejected with InvalidRepository even when operationId is present.
        for bad_payload in [
            serde_json::json!({ "operationId": "some-op", "sessionId": "not-a-uuid" }),
            serde_json::json!({ "operationId": "some-op", "sessionId": "" }),
            serde_json::json!({ "operationId": null, "sessionId": "" }),
        ] {
            let err = tauri::test::get_ipc_response(
                &webview,
                ipc_request("cancel_repository_operation", bad_payload),
            )
            .expect_err("malformed sessionId returns InvalidRepository");
            let parsed: ErrorPayload =
                serde_json::from_value(err).expect("deserialize InvalidRepository error");
            assert_eq!(parsed.code, ErrorCode::InvalidRepository);
        }

        // 2. Cross-session cancel is blocked and Session A completes unaffected.
        let (pause_a_listener, a_entered_rx, a_resume_tx) =
            arm_operation_pause(&app, "op-session-a-owned");

        let wv_a = webview.clone();
        let sid_a = opened_a.session_id.clone();
        let handle_a = std::thread::spawn(move || {
            tauri::test::get_ipc_response(
                &wv_a,
                ipc_request(
                    "get_commit_history",
                    serde_json::json!({
                        "sessionId": sid_a,
                        "options": { "limit": 6, "bypassCache": true },
                        "operationId": "op-session-a-owned"
                    }),
                ),
            )
        });

        a_entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("Session A entered progress callback");
        assert_eq!(app.state::<AppState>().operations.active_count(), 1);

        let cross_cancel: CancelOperationResult = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "cancel_repository_operation",
                serde_json::json!({
                    "operationId": "op-session-a-owned",
                    "sessionId": opened_b.session_id
                }),
            ),
        )
        .expect("cross-session cancel returns Ok(false)")
        .deserialize()
        .expect("deserialize cross-session CancelOperationResult");
        assert!(!cross_cancel.cancelled);
        assert_eq!(cross_cancel.cancelled_count, 0);

        // Malformed sessionId while Session A is active still fails cleanly and leaves A running.
        let malformed_err = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "cancel_repository_operation",
                serde_json::json!({
                    "operationId": "op-session-a-owned",
                    "sessionId": "bad-session-id"
                }),
            ),
        )
        .expect_err("malformed sessionId returns InvalidRepository");
        let malformed_parsed: ErrorPayload =
            serde_json::from_value(malformed_err).expect("deserialize malformed error");
        assert_eq!(malformed_parsed.code, ErrorCode::InvalidRepository);

        a_resume_tx.send(()).expect("resume Session A");
        let hist_a: CommitHistory = handle_a
            .join()
            .expect("join Session A")
            .expect("Session A finishes unaffected by Session B cancel")
            .deserialize()
            .expect("deserialize Session A history");
        assert_eq!(hist_a.visible_commit_count, 6);
        app.unlisten(pause_a_listener);
        assert_eq!(app.state::<AppState>().operations.active_count(), 0);

        // 3. Session B running with identical operationId never evicts Session A's active entry.
        let (shared_entered_tx, shared_entered_rx) = mpsc::channel::<()>();
        let (shared_resume_tx, shared_resume_rx) = mpsc::channel::<()>();
        let shared_entered_tx = Arc::new(Mutex::new(Some(shared_entered_tx)));
        let shared_resume_rx = Arc::new(Mutex::new(shared_resume_rx));
        let session_a_for_listener = opened_a.session_id.clone();

        let shared_listener = app.listen(OPERATION_PROGRESS_EVENT, move |event| {
            let parsed: OperationProgressEvent =
                serde_json::from_str(event.payload()).expect("deserialize progress");
            if parsed.operation_id == "shared-ipc-op" && parsed.session_id == session_a_for_listener
            {
                if let Some(tx) = shared_entered_tx.lock().expect("lock entered_tx").take() {
                    let _ = tx.send(());
                    let _ = shared_resume_rx
                        .lock()
                        .expect("lock resume_rx")
                        .recv_timeout(Duration::from_secs(5));
                }
            }
        });

        let wv_shared_a = webview.clone();
        let sid_shared_a = opened_a.session_id.clone();
        let shared_handle_a = std::thread::spawn(move || {
            tauri::test::get_ipc_response(
                &wv_shared_a,
                ipc_request(
                    "get_commit_history",
                    serde_json::json!({
                        "sessionId": sid_shared_a,
                        "options": { "limit": 6, "bypassCache": true },
                        "operationId": "shared-ipc-op"
                    }),
                ),
            )
        });

        shared_entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("Session A entered shared-ipc-op");
        assert_eq!(app.state::<AppState>().operations.active_count(), 1);

        // Session B runs with the exact same operationId and finishes; A must remain registered.
        let hist_b: CommitHistory = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "get_commit_history",
                serde_json::json!({
                    "sessionId": opened_b.session_id,
                    "options": { "limit": 4, "bypassCache": true },
                    "operationId": "shared-ipc-op"
                }),
            ),
        )
        .expect("Session B completes with shared-ipc-op")
        .deserialize()
        .expect("deserialize Session B history");
        assert_eq!(hist_b.visible_commit_count, 4);
        assert_eq!(app.state::<AppState>().operations.active_count(), 1);

        // Session B still cannot cancel Session A; Session A can still cancel its own entry.
        let wrong_sess_cancel: CancelOperationResult = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "cancel_repository_operation",
                serde_json::json!({
                    "operationId": "shared-ipc-op",
                    "sessionId": opened_b.session_id
                }),
            ),
        )
        .expect("Session B cross-cancel returns false")
        .deserialize()
        .expect("deserialize wrong session cancel");
        assert!(!wrong_sess_cancel.cancelled);
        assert_eq!(wrong_sess_cancel.cancelled_count, 0);

        let own_sess_cancel: CancelOperationResult = tauri::test::get_ipc_response(
            &webview,
            ipc_request(
                "cancel_repository_operation",
                serde_json::json!({
                    "operationId": "shared-ipc-op",
                    "sessionId": opened_a.session_id
                }),
            ),
        )
        .expect("Session A own-cancel succeeds")
        .deserialize()
        .expect("deserialize own session cancel");
        assert!(own_sess_cancel.cancelled);
        assert_eq!(own_sess_cancel.cancelled_count, 1);

        shared_resume_tx
            .send(())
            .expect("resume Session A shared-ipc-op");
        let cancelled_a_err = shared_handle_a
            .join()
            .expect("join Session A shared-ipc-op")
            .expect_err("Session A returns OperationCancelled");
        let cancelled_a_parsed: ErrorPayload =
            serde_json::from_value(cancelled_a_err).expect("deserialize cancelled Session A err");
        assert_eq!(cancelled_a_parsed.code, ErrorCode::OperationCancelled);

        app.unlisten(shared_listener);
        assert_eq!(app.state::<AppState>().operations.active_count(), 0);
    }
}
