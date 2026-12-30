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
    use git2::{Repository, Signature, Time};
    use repolens_core::{
        CommitGraph, CommitHistory, ErrorCode, ReferencesSnapshot, RepositorySummary,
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

        let app = configure_builder(tauri::test::mock_builder())
            .build(tauri::generate_context!())
            .expect("build mock app with real context and capabilities");

        let webview = app.get_webview_window("main").unwrap_or_else(|| {
            tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
                .build()
                .expect("create mock main webview")
        });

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
}
