use repolens_core::{
    compute_commit_diff, compute_contributor_analytics_cached_with_control,
    compute_contributor_analytics_with_control, inspect_commit_detail, open_repository_at,
    AnalyticsOptions, CommitDetail, CommitDiff, CompareOptions, ContributorAnalytics, CoreError,
    DiffOptions, OpenedRepository, ReferenceComparison,
};
use tauri::State;

use crate::commands::{parse_session_uuid, run_blocking, run_controlled_repository_task};
use crate::error::AppError;
use crate::state::AppState;

async fn with_open_repository<T, F>(
    session_id: String,
    state: State<'_, AppState>,
    task: F,
) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce(&OpenedRepository) -> Result<T, CoreError> + Send + 'static,
{
    let uuid = parse_session_uuid(&session_id)?;
    let canonical_path = state.sessions.resolve_path(uuid)?;

    run_blocking(move || {
        let opened = open_repository_at(&canonical_path).map_err(AppError::from)?;
        task(&opened).map_err(AppError::from)
    })
    .await
}

/// Inspects full commit metadata and bounded changed-file statistics for a commit OID or prefix.
#[tauri::command]
pub async fn get_commit_detail(
    session_id: String,
    commit_oid: String,
    options: Option<DiffOptions>,
    state: State<'_, AppState>,
) -> Result<CommitDetail, AppError> {
    with_open_repository(session_id, state, move |opened| {
        inspect_commit_detail(&opened.repo, &commit_oid, options.as_ref())
    })
    .await
}

/// Computes a bounded unified diff for a commit OID or prefix relative to its baseline tree.
#[tauri::command]
pub async fn get_commit_diff(
    session_id: String,
    commit_oid: String,
    options: Option<DiffOptions>,
    state: State<'_, AppState>,
) -> Result<CommitDiff, AppError> {
    with_open_repository(session_id, state, move |opened| {
        compute_commit_diff(&opened.repo, &commit_oid, options.as_ref())
    })
    .await
}

/// Compares a base reference against a target reference, returning ahead/behind commits and file changes.
#[tauri::command]
pub async fn compare_references(
    session_id: String,
    base_ref: String,
    target_ref: String,
    options: Option<CompareOptions>,
    state: State<'_, AppState>,
) -> Result<ReferenceComparison, AppError> {
    with_open_repository(session_id, state, move |opened| {
        repolens_core::compare_references(&opened.repo, &base_ref, &target_ref, options.as_ref())
    })
    .await
}

/// Computes repository overview metrics, contributor statistics, and UTC activity timelines.
#[tauri::command]
pub async fn get_contributor_analytics<R: tauri::Runtime>(
    session_id: String,
    options: Option<AnalyticsOptions>,
    operation_id: Option<String>,
    state: State<'_, AppState>,
    app: tauri::AppHandle<R>,
) -> Result<ContributorAnalytics, AppError> {
    run_controlled_repository_task(
        session_id,
        operation_id,
        "get_contributor_analytics",
        state,
        app,
        move |opened, cache, cancel, progress_cb| match cache {
            Some(sqlite_cache) => compute_contributor_analytics_cached_with_control(
                opened,
                options.as_ref(),
                sqlite_cache,
                Some(cancel),
                progress_cb,
            ),
            None => compute_contributor_analytics_with_control(
                opened,
                options.as_ref(),
                Some(cancel),
                progress_cb,
            ),
        },
    )
    .await
}
