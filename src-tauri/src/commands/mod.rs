pub mod inspection;
pub mod repository;

use repolens_core::{
    open_repository_at, CancellationFlag, CoreError, ErrorCode, OpenedRepository,
    OperationProgress, SqliteCache,
};
use tauri::{Emitter, State};
use uuid::Uuid;

use crate::error::AppError;
use crate::state::{AppState, OperationGuard};

pub(crate) fn parse_session_uuid(raw: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(raw.trim()).map_err(|_| {
        AppError::new(
            ErrorCode::InvalidRepository,
            "Invalid repository session identifier.",
        )
    })
}

pub(crate) async fn run_blocking<T, F>(task: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|_| AppError::internal("Background repository task terminated unexpectedly."))?
}

pub(crate) async fn run_controlled_repository_task<R, T, F>(
    session_id: String,
    operation_id: Option<String>,
    operation_name: &'static str,
    state: State<'_, AppState>,
    app: tauri::AppHandle<R>,
    task: F,
) -> Result<T, AppError>
where
    R: tauri::Runtime,
    T: Send + 'static,
    F: FnOnce(
            &OpenedRepository,
            Option<&SqliteCache>,
            &CancellationFlag,
            Option<&(dyn Fn(OperationProgress) + Send + Sync)>,
        ) -> Result<T, CoreError>
        + Send
        + 'static,
{
    let uuid = parse_session_uuid(&session_id)?;
    let (effective_op_id, emit_progress) = match operation_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(id) => (id.to_string(), true),
        None => (Uuid::new_v4().to_string(), false),
    };

    let op_guard = OperationGuard::new(
        &state.operations,
        effective_op_id.clone(),
        Some(uuid),
        operation_name,
    );
    let cancel = op_guard.cancellation();

    let canonical_path = state.sessions.resolve_path(uuid)?;
    let cache = state.cache()?;
    let session_id_for_event = uuid.to_string();

    let result = run_blocking(move || {
        cancel.check().map_err(AppError::from)?;
        let opened = open_repository_at(&canonical_path).map_err(AppError::from)?;
        let progress_emitter = |progress: OperationProgress| {
            let _ = app.emit(
                repository::OPERATION_PROGRESS_EVENT,
                repository::OperationProgressEvent {
                    session_id: session_id_for_event.clone(),
                    operation_id: effective_op_id.clone(),
                    operation: operation_name.to_string(),
                    stage: progress.stage,
                    processed: progress.processed,
                    total: progress.total,
                    elapsed_ms: progress.elapsed_ms,
                },
            );
        };
        let progress_cb: Option<&(dyn Fn(OperationProgress) + Send + Sync)> = if emit_progress {
            Some(&progress_emitter)
        } else {
            None
        };
        task(&opened, cache.as_ref(), &cancel, progress_cb).map_err(AppError::from)
    })
    .await;

    drop(op_guard);
    result
}
