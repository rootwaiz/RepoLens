use std::path::PathBuf;

use repolens_core::{
    build_commit_graph, build_commit_graph_cached, discover_references, open_repository_at,
    read_commit_history, read_commit_history_cached, summarize_repository,
    summarize_repository_cached, CacheClearResult, CommitGraph, CommitHistory, ErrorCode,
    HistoryOptions, ReferencesSnapshot, RepositoryCacheStatus, RepositorySummary, SqliteCache,
};
use serde::Serialize;
use tauri::State;
use uuid::Uuid;

use crate::error::AppError;
use crate::state::AppState;

/// Response returned after successfully opening a repository session.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedSessionDto {
    pub session_id: String,
    pub summary: RepositorySummary,
}

fn parse_session_uuid(raw: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(raw.trim()).map_err(|_| {
        AppError::new(
            ErrorCode::InvalidRepository,
            "Invalid repository session identifier.",
        )
    })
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

async fn run_blocking<T, F>(task: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|_| AppError::internal("Background repository task terminated unexpectedly."))?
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

/// Closes an active repository session and frees its registry entry.
#[tauri::command]
pub async fn close_repository(
    session_id: String,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let uuid = parse_session_uuid(&session_id)?;
    state.sessions.remove(uuid)?;
    Ok(())
}

/// Recomputes summary metadata for an open repository session.
#[tauri::command]
pub async fn get_repository_summary(
    session_id: String,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<RepositorySummary, AppError> {
    let (canonical_path, cache) = resolve_session_with_cache(&session_id, &state)?;

    run_blocking(move || {
        let opened = open_repository_at(&canonical_path).map_err(AppError::from)?;
        let options = HistoryOptions {
            limit,
            ..HistoryOptions::default()
        };
        match cache.as_ref() {
            Some(sqlite_cache) => summarize_repository_cached(&opened, &options, sqlite_cache),
            None => summarize_repository(&opened, &options),
        }
        .map_err(AppError::from)
    })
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
pub async fn get_commit_history(
    session_id: String,
    options: Option<HistoryOptions>,
    state: State<'_, AppState>,
) -> Result<CommitHistory, AppError> {
    let (canonical_path, cache) = resolve_session_with_cache(&session_id, &state)?;
    let opts = options.unwrap_or_default();

    run_blocking(move || {
        let opened = open_repository_at(&canonical_path).map_err(AppError::from)?;
        match cache.as_ref() {
            Some(sqlite_cache) => read_commit_history_cached(&opened, &opts, sqlite_cache),
            None => read_commit_history(&opened.repo, &opts),
        }
        .map_err(AppError::from)
    })
    .await
}

/// Computes the deterministic topological commit graph and lane layout for an open session.
#[tauri::command]
pub async fn get_commit_graph(
    session_id: String,
    options: Option<HistoryOptions>,
    state: State<'_, AppState>,
) -> Result<CommitGraph, AppError> {
    let (canonical_path, cache) = resolve_session_with_cache(&session_id, &state)?;
    let opts = options.unwrap_or_default();

    run_blocking(move || {
        let opened = open_repository_at(&canonical_path).map_err(AppError::from)?;
        match cache.as_ref() {
            Some(sqlite_cache) => build_commit_graph_cached(&opened, &opts, sqlite_cache),
            None => build_commit_graph(&opened.repo, &opts),
        }
        .map_err(AppError::from)
    })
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
