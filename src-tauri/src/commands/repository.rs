use std::path::PathBuf;

use repolens_core::{
    build_commit_graph_cached_with_control, build_commit_graph_with_control, discover_references,
    open_repository_at, read_commit_history_cached_with_control, read_commit_history_with_control,
    summarize_repository, summarize_repository_cached, summarize_repository_cached_with_control,
    summarize_repository_with_control, CacheClearResult, CommitGraph, CommitHistory, ErrorCode,
    HistoryOptions, OperationStage, ReferencesSnapshot, RepositoryCacheStatus, RepositorySummary,
    SqliteCache,
};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::{parse_session_uuid, run_blocking, run_controlled_repository_task};
use crate::error::AppError;
use crate::state::AppState;

/// Event channel emitted when controlled repository operations report measurable progress.
pub const OPERATION_PROGRESS_EVENT: &str = "repolens://operation-progress";

/// Live progress event payload emitted during controlled repository operations.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationProgressEvent {
    pub session_id: String,
    pub operation_id: String,
    pub operation: String,
    pub stage: OperationStage,
    pub processed: usize,
    pub total: Option<usize>,
    pub elapsed_ms: u64,
}

/// Result returned after requesting cooperative cancellation of active operations.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelOperationResult {
    pub cancelled: bool,
    pub cancelled_count: usize,
}

/// Response returned after successfully opening a repository session.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedSessionDto {
    pub session_id: String,
    pub summary: RepositorySummary,
}

fn resolve_session_path(session_id: &str, state: &AppState) -> Result<PathBuf, AppError> {
    let uuid = parse_session_uuid(session_id)?;
    state.sessions.resolve_path(uuid)
}

fn resolve_session_with_cache(
    session_id: &str,
    state: &AppState,
) -> Result<(PathBuf, Option<SqliteCache>), AppError> {
    let canonical_path = resolve_session_path(session_id, state)?;
    let cache = state.cache()?;
    Ok((canonical_path, cache))
}

enum CacheClearScope {
    All(Option<PathBuf>),
    Repository(PathBuf),
}

/// Validates and opens a local Git repository, registering a UUID session.
#[tauri::command]
pub async fn open_repository(
    path: String,
    state: State<'_, AppState>,
) -> Result<OpenedSessionDto, AppError> {
    let trimmed = path.trim().to_string();
    if trimmed.is_empty() {
        return Err(AppError::new(
            ErrorCode::InvalidRepository,
            "Repository path cannot be empty.",
        ));
    }

    let cache = state.cache()?;

    let (canonical_path, summary) = run_blocking(move || {
        let opened = open_repository_at(&PathBuf::from(&trimmed)).map_err(AppError::from)?;
        let canonical = opened.canonical_root.clone();
        let summary = match cache.as_ref() {
            Some(sqlite_cache) => {
                summarize_repository_cached(&opened, &HistoryOptions::default(), sqlite_cache)
            }
            None => summarize_repository(&opened, &HistoryOptions::default()),
        }
        .map_err(AppError::from)?;
        Ok((canonical, summary))
    })
    .await?;

    let session_id = state
        .sessions
        .register(canonical_path, summary.name.clone())?;

    Ok(OpenedSessionDto {
        session_id: session_id.to_string(),
        summary,
    })
}

/// Closes an active repository session, cancels its in-flight operations, and frees its registry entry.
#[tauri::command]
pub async fn close_repository(
    session_id: String,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let uuid = parse_session_uuid(&session_id)?;
    state.sessions.remove(uuid)?;
    state.operations.cancel_session(uuid);
    Ok(())
}

/// Cooperatively cancels an active operation by ID or every active operation for a session.
#[tauri::command]
pub async fn cancel_repository_operation(
    operation_id: Option<String>,
    session_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<CancelOperationResult, AppError> {
    let parsed_session_id = match session_id.as_deref() {
        Some(raw) => Some(parse_session_uuid(raw)?),
        None => None,
    };

    if let Some(op_id) = operation_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let cancelled = state
            .operations
            .cancel_for_session(parsed_session_id, op_id);
        return Ok(CancelOperationResult {
            cancelled,
            cancelled_count: usize::from(cancelled),
        });
    }

    if let Some(uuid) = parsed_session_id {
        let cancelled_count = state.operations.cancel_session(uuid);
        return Ok(CancelOperationResult {
            cancelled: cancelled_count > 0,
            cancelled_count,
        });
    }

    Err(AppError::new(
        ErrorCode::InvalidRepository,
        "Either an operationId or sessionId must be provided to cancel an operation.",
    ))
}

/// Recomputes summary metadata for an open repository session.
#[tauri::command]
pub async fn get_repository_summary<R: tauri::Runtime>(
    session_id: String,
    limit: Option<usize>,
    operation_id: Option<String>,
    state: State<'_, AppState>,
    app: tauri::AppHandle<R>,
) -> Result<RepositorySummary, AppError> {
    run_controlled_repository_task(
        session_id,
        operation_id,
        "get_repository_summary",
        state,
        app,
        move |opened, cache, cancel, progress_cb| {
            let options = HistoryOptions {
                limit,
                ..HistoryOptions::default()
            };
            match cache {
                Some(sqlite_cache) => summarize_repository_cached_with_control(
                    opened,
                    &options,
                    sqlite_cache,
                    Some(cancel),
                    progress_cb,
                ),
                None => {
                    summarize_repository_with_control(opened, &options, Some(cancel), progress_cb)
                }
            }
        },
    )
    .await
}

/// Reads HEAD, local branches, remote-tracking branches, and tags for an open session.
#[tauri::command]
pub async fn get_references(
    session_id: String,
    state: State<'_, AppState>,
) -> Result<ReferencesSnapshot, AppError> {
    let canonical_path = resolve_session_path(&session_id, &state)?;

    run_blocking(move || {
        let opened = open_repository_at(&canonical_path).map_err(AppError::from)?;
        let (snapshot, _) = discover_references(&opened.repo).map_err(AppError::from)?;
        Ok(snapshot)
    })
    .await
}

/// Traverses commits reachable from references in topological order up to the configured limit.
#[tauri::command]
pub async fn get_commit_history<R: tauri::Runtime>(
    session_id: String,
    options: Option<HistoryOptions>,
    operation_id: Option<String>,
    state: State<'_, AppState>,
    app: tauri::AppHandle<R>,
) -> Result<CommitHistory, AppError> {
    let opts = options.unwrap_or_default();
    run_controlled_repository_task(
        session_id,
        operation_id,
        "get_commit_history",
        state,
        app,
        move |opened, cache, cancel, progress_cb| match cache {
            Some(sqlite_cache) => read_commit_history_cached_with_control(
                opened,
                &opts,
                sqlite_cache,
                Some(cancel),
                progress_cb,
            ),
            None => {
                read_commit_history_with_control(&opened.repo, &opts, Some(cancel), progress_cb)
            }
        },
    )
    .await
}

/// Computes the deterministic topological commit graph and lane layout for an open session.
#[tauri::command]
pub async fn get_commit_graph<R: tauri::Runtime>(
    session_id: String,
    options: Option<HistoryOptions>,
    operation_id: Option<String>,
    state: State<'_, AppState>,
    app: tauri::AppHandle<R>,
) -> Result<CommitGraph, AppError> {
    let opts = options.unwrap_or_default();
    run_controlled_repository_task(
        session_id,
        operation_id,
        "get_commit_graph",
        state,
        app,
        move |opened, cache, cancel, progress_cb| match cache {
            Some(sqlite_cache) => build_commit_graph_cached_with_control(
                opened,
                &opts,
                sqlite_cache,
                Some(cancel),
                progress_cb,
            ),
            None => build_commit_graph_with_control(&opened.repo, &opts, Some(cancel), progress_cb),
        },
    )
    .await
}

/// Returns persistent SQLite cache diagnostics and storage usage for an active repository session.
#[tauri::command]
pub async fn get_cache_status(
    session_id: String,
    state: State<'_, AppState>,
) -> Result<RepositoryCacheStatus, AppError> {
    let (canonical_path, cache) = resolve_session_with_cache(&session_id, &state)?;

    run_blocking(move || match cache {
        Some(sqlite_cache) => Ok(sqlite_cache.status_for_repository(&canonical_path)),
        None => Ok(RepositoryCacheStatus::default()),
    })
    .await
}

/// Clears cached SQLite entries for one repository session or across the entire cache database.
#[tauri::command]
pub async fn clear_repository_cache(
    session_id: Option<String>,
    clear_all: Option<bool>,
    state: State<'_, AppState>,
) -> Result<CacheClearResult, AppError> {
    let scope = if clear_all == Some(true) {
        let resolved = match session_id {
            Some(raw) => Some(resolve_session_path(&raw, &state)?),
            None => None,
        };
        CacheClearScope::All(resolved)
    } else {
        let raw = session_id.ok_or_else(|| {
            AppError::new(
                ErrorCode::InvalidRepository,
                "Repository session identifier is required.",
            )
        })?;
        CacheClearScope::Repository(resolve_session_path(&raw, &state)?)
    };

    let cache = state.cache()?;

    run_blocking(move || match cache {
        Some(sqlite_cache) => match scope {
            CacheClearScope::All(resolved_path) => {
                let mut cleared = sqlite_cache.clear_all().map_err(AppError::from)?;
                if let Some(path) = resolved_path {
                    cleared.status = sqlite_cache.status_for_repository(&path);
                }
                Ok(cleared)
            }
            CacheClearScope::Repository(path) => {
                sqlite_cache.clear_repository(&path).map_err(AppError::from)
            }
        },
        None => Ok(CacheClearResult {
            cleared_history_entries: 0,
            cleared_analytics_entries: 0,
            cleared_repositories: 0,
            status: RepositoryCacheStatus::default(),
        }),
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::{Repository, Signature, Time};
    use repolens_core::read_commit_history;
    use tempfile::TempDir;

    #[test]
    fn session_pipeline_opens_and_reopens_real_repository() {
        let dir = TempDir::new().expect("tempdir");
        let repo = Repository::init(dir.path()).expect("init repo");
        let sig =
            Signature::new("Waiz", "waiz@example.com", &Time::new(1_700_000_000, 0)).expect("sig");
        let blob = repo.blob(b"hello").expect("blob");
        let mut tb = repo.treebuilder(None).expect("tb");
        tb.insert("README.md", blob, 0o100644).expect("insert");
        let tree_oid = tb.write().expect("tree");
        let tree = repo.find_tree(tree_oid).expect("find tree");
        repo.commit(Some("HEAD"), &sig, &sig, "Initial", &tree, &[])
            .expect("commit");

        let state = AppState::new();
        let opened = open_repository_at(dir.path()).expect("open");
        let summary = summarize_repository(&opened, &HistoryOptions::default()).expect("summary");
        let session_id = state
            .sessions
            .register(opened.canonical_root.clone(), summary.name.clone())
            .expect("register");

        let resolved = state.sessions.resolve_path(session_id).expect("resolve");
        let reopened = open_repository_at(&resolved).expect("reopen");
        let history =
            read_commit_history(&reopened.repo, &HistoryOptions::default()).expect("history");
        assert_eq!(history.visible_commit_count, 1);
        assert_eq!(history.commits[0].summary, "Initial");

        assert!(parse_session_uuid("not-a-uuid").is_err());

        let err = AppError::from(repolens_core::CoreError::EmptyRepository);
        assert_eq!(err.code, ErrorCode::EmptyRepository);

        assert!(state.sessions.remove(session_id).expect("remove"));
        assert!(state.sessions.is_empty().expect("empty"));
        let missing = state.sessions.resolve_path(session_id).expect_err("closed");
        assert_eq!(missing.code, ErrorCode::RepositoryNotFound);
    }
}
