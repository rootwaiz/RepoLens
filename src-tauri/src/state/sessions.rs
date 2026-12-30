use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;

use repolens_core::ErrorCode;
use uuid::Uuid;

use crate::error::AppError;

/// Metadata stored per opened repository session.
#[derive(Debug, Clone)]
pub struct RepositorySessionEntry {
    pub id: Uuid,
    pub canonical_path: PathBuf,
    pub name: String,
}

/// Thread-safe registry mapping UUID session IDs to canonical repository paths.
#[derive(Default)]
pub struct RepositorySessionRegistry {
    sessions: RwLock<HashMap<Uuid, RepositorySessionEntry>>,
}

impl RepositorySessionRegistry {
    pub fn new() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
        }
    }

    /// Registers a canonical repository path or reuses an existing session for the same path.
    pub fn register(&self, canonical_path: PathBuf, name: String) -> Result<Uuid, AppError> {
        let mut guard = self
            .sessions
            .write()
            .map_err(|_| AppError::internal("Session registry write lock is unavailable."))?;

        if let Some(existing) = guard
            .values()
            .find(|entry| entry.canonical_path == canonical_path)
        {
            return Ok(existing.id);
        }

        let id = Uuid::new_v4();
        guard.insert(
            id,
            RepositorySessionEntry {
                id,
                canonical_path,
                name,
            },
        );
        Ok(id)
    }

    /// Resolves the canonical repository path for an active session ID.
    pub fn resolve_path(&self, session_id: Uuid) -> Result<PathBuf, AppError> {
        let guard = self
            .sessions
            .read()
            .map_err(|_| AppError::internal("Session registry read lock is unavailable."))?;

        guard
            .get(&session_id)
            .map(|entry| entry.canonical_path.clone())
            .ok_or_else(|| {
                AppError::new(
                    ErrorCode::RepositoryNotFound,
                    "Repository session was not found or has been closed.",
                )
            })
    }

    /// Removes a repository session from the registry.
    pub fn remove(&self, session_id: Uuid) -> Result<bool, AppError> {
        let mut guard = self
            .sessions
            .write()
            .map_err(|_| AppError::internal("Session registry write lock is unavailable."))?;

        Ok(guard.remove(&session_id).is_some())
    }

    /// Returns the number of active sessions.
    pub fn len(&self) -> Result<usize, AppError> {
        let guard = self
            .sessions
            .read()
            .map_err(|_| AppError::internal("Session registry read lock is unavailable."))?;
        Ok(guard.len())
    }

    /// Returns true if no sessions are currently registered.
    pub fn is_empty(&self) -> Result<bool, AppError> {
        Ok(self.len()? == 0)
    }
}

/// Top-level Tauri managed application state.
#[derive(Default)]
pub struct AppState {
    pub sessions: RepositorySessionRegistry,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            sessions: RepositorySessionRegistry::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_reuses_and_removes_sessions() {
        let registry = RepositorySessionRegistry::new();
        let path_a = PathBuf::from("repo-a");
        let path_b = PathBuf::from("repo-b");

        let id_a1 = registry
            .register(path_a.clone(), "repo-a".into())
            .expect("register a");
        let id_a2 = registry
            .register(path_a.clone(), "repo-a".into())
            .expect("reuse a");
        assert_eq!(id_a1, id_a2);

        let id_b = registry
            .register(path_b.clone(), "repo-b".into())
            .expect("register b");
        assert_ne!(id_a1, id_b);
        assert_eq!(registry.len().expect("len"), 2);

        assert_eq!(registry.resolve_path(id_a1).expect("resolve a"), path_a);
        assert!(registry.remove(id_a1).expect("remove a"));
        assert!(!registry.remove(id_a1).expect("remove again"));
        assert!(registry.resolve_path(id_a1).is_err());
    }
}
