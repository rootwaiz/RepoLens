use std::path::{Path, PathBuf};

use git2::Repository;

use crate::errors::CoreError;
use crate::models::HeadState;

/// Represents a validated and opened Git repository with its canonical root path.
pub struct OpenedRepository {
    pub repo: Repository,
    pub canonical_root: PathBuf,
    pub name: String,
    pub is_bare: bool,
    pub is_shallow: bool,
}

impl std::fmt::Debug for OpenedRepository {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenedRepository")
            .field("canonical_root", &self.canonical_root)
            .field("name", &self.name)
            .field("is_bare", &self.is_bare)
            .field("is_shallow", &self.is_shallow)
            .finish()
    }
}

/// Canonicalizes a filesystem path and strips Windows verbatim prefixes (`\\?\`) for clean display.
pub fn canonicalize_clean_path(path: &Path) -> Result<PathBuf, CoreError> {
    let canonical = std::fs::canonicalize(path).map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => CoreError::RepositoryNotFound,
        std::io::ErrorKind::PermissionDenied => CoreError::RepositoryAccessDenied(
            "Permission denied accessing the selected directory.".to_string(),
        ),
        _ => CoreError::InvalidRepository(err.to_string()),
    })?;

    #[cfg(windows)]
    {
        let raw = canonical.to_string_lossy();
        if let Some(unc_tail) = raw.strip_prefix(r"\\?\UNC\") {
            return Ok(PathBuf::from(format!(r"\\{unc_tail}")));
        }
        if let Some(drive_tail) = raw.strip_prefix(r"\\?\") {
            return Ok(PathBuf::from(drive_tail));
        }
    }

    Ok(canonical)
}

/// Validates and opens a local Git repository at or above `path`, resolving its root directory.
pub fn open_repository_at(path: &Path) -> Result<OpenedRepository, CoreError> {
    let metadata = std::fs::metadata(path).map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => CoreError::RepositoryNotFound,
        std::io::ErrorKind::PermissionDenied => CoreError::RepositoryAccessDenied(
            "Permission denied reading the selected path.".to_string(),
        ),
        _ => CoreError::InvalidRepository(err.to_string()),
    })?;

    if !metadata.is_dir() {
        return Err(CoreError::InvalidRepository(
            "Selected path must be a directory.".to_string(),
        ));
    }

    let repo = Repository::discover(path).map_err(CoreError::from_git_open)?;
    let is_bare = repo.is_bare();
    let is_shallow = repo.is_shallow();

    let raw_root = match repo.workdir() {
        Some(workdir) => workdir,
        None => repo.path(),
    };

    let canonical_root = canonicalize_clean_path(raw_root)?;
    let name = canonical_root
        .file_name()
        .map(|os| os.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| canonical_root.to_string_lossy().into_owned());

    Ok(OpenedRepository {
        repo,
        canonical_root,
        name,
        is_bare,
        is_shallow,
    })
}

/// Resolves the current HEAD state (attached branch, detached OID, or unborn empty branch).
pub fn resolve_head(repo: &Repository) -> Result<HeadState, CoreError> {
    match repo.head() {
        Ok(head_ref) => {
            let oid = head_ref
                .peel_to_commit()
                .map(|c| c.id().to_string())
                .or_else(|_| {
                    head_ref.target().map(|id| id.to_string()).ok_or_else(|| {
                        CoreError::UnsupportedRepositoryState(
                            "HEAD has no target object.".to_string(),
                        )
                    })
                })?;

            if repo.head_detached().unwrap_or(false) {
                Ok(HeadState::Detached { oid })
            } else {
                let full_name = String::from_utf8_lossy(head_ref.name_bytes()).into_owned();
                let shorthand_raw =
                    String::from_utf8_lossy(head_ref.shorthand_bytes()).into_owned();
                let shorthand = if shorthand_raw.is_empty() {
                    full_name
                        .strip_prefix("refs/heads/")
                        .unwrap_or(&full_name)
                        .to_string()
                } else {
                    shorthand_raw
                };

                Ok(HeadState::Attached {
                    full_name,
                    shorthand,
                    oid,
                })
            }
        }
        Err(err) if err.code() == git2::ErrorCode::UnbornBranch => {
            let branch_name = repo
                .find_reference("HEAD")
                .ok()
                .and_then(|r| {
                    r.symbolic_target_bytes()
                        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
                })
                .map(|sym| sym.strip_prefix("refs/heads/").unwrap_or(&sym).to_string());

            Ok(HeadState::Unborn { branch_name })
        }
        Err(err) if err.code() == git2::ErrorCode::NotFound => {
            if repo.is_empty().unwrap_or(false) {
                Ok(HeadState::Unborn { branch_name: None })
            } else {
                Err(CoreError::UnsupportedRepositoryState(
                    "Repository HEAD reference is missing.".to_string(),
                ))
            }
        }
        Err(err) => Err(CoreError::from_git_operation(err)),
    }
}
