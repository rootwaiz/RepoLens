use std::collections::HashMap;

use git2::{BranchType, Oid, Reference, ReferenceType, Repository};

use crate::errors::CoreError;
use crate::models::{
    HeadState, ReferenceDecoration, ReferenceInfo, ReferenceKind, ReferencesSnapshot,
};
use crate::repository::resolve_head;

pub type DecorationMap = HashMap<Oid, Vec<ReferenceDecoration>>;

/// Discovers local branches, remote-tracking branches, tags, and HEAD state.
pub fn discover_references(
    repo: &Repository,
) -> Result<(ReferencesSnapshot, DecorationMap), CoreError> {
    let head = resolve_head(repo)?;
    let head_full_name = match &head {
        HeadState::Attached { full_name, .. } => Some(full_name.as_str()),
        _ => None,
    };

    let mut local_branches = Vec::new();
    let mut remote_branches = Vec::new();
    let mut tags = Vec::new();
    let mut decorations: DecorationMap = HashMap::new();

    // Local branches
    let local_iter = repo
        .branches(Some(BranchType::Local))
        .map_err(CoreError::from_git_operation)?;

    for item in local_iter {
        let (branch, _) = item.map_err(CoreError::from_git_operation)?;
        let reference = branch.get();
        if let Some((info, oid)) =
            build_branch_info(reference, ReferenceKind::LocalBranch, head_full_name)
        {
            push_decoration(&mut decorations, oid, &info);
            local_branches.push(info);
        }
    }

    // Remote-tracking branches (skip symbolic pointers such as origin/HEAD)
    let remote_iter = repo
        .branches(Some(BranchType::Remote))
        .map_err(CoreError::from_git_operation)?;

    for item in remote_iter {
        let (branch, _) = item.map_err(CoreError::from_git_operation)?;
        let reference = branch.get();
        if reference.kind() == Some(ReferenceType::Symbolic) {
            continue;
        }
        if let Some((info, oid)) = build_branch_info(reference, ReferenceKind::RemoteBranch, None) {
            push_decoration(&mut decorations, oid, &info);
            remote_branches.push(info);
        }
    }

    // Tags (lightweight and annotated)
    let tag_refs = repo
        .references_glob("refs/tags/*")
        .map_err(CoreError::from_git_operation)?;

    for tag_res in tag_refs {
        let reference = tag_res.map_err(CoreError::from_git_operation)?;
        if let Some((info, oid)) = build_tag_info(&reference) {
            push_decoration(&mut decorations, oid, &info);
            tags.push(info);
        }
    }

    local_branches.sort_by(|a, b| {
        b.is_head
            .cmp(&a.is_head)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.full_name.cmp(&b.full_name))
    });
    remote_branches.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.full_name.cmp(&b.full_name))
    });
    tags.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.full_name.cmp(&b.full_name))
    });

    for list in decorations.values_mut() {
        list.sort_by(|a, b| {
            decoration_rank(a)
                .cmp(&decoration_rank(b))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.full_name.cmp(&b.full_name))
        });
    }

    Ok((
        ReferencesSnapshot {
            head,
            local_branches,
            remote_branches,
            tags,
        },
        decorations,
    ))
}

fn decoration_rank(dec: &ReferenceDecoration) -> u8 {
    if dec.is_head {
        0
    } else {
        match dec.kind {
            ReferenceKind::LocalBranch => 1,
            ReferenceKind::RemoteBranch => 2,
            ReferenceKind::Tag => 3,
        }
    }
}

fn build_branch_info(
    reference: &Reference<'_>,
    kind: ReferenceKind,
    head_full_name: Option<&str>,
) -> Option<(ReferenceInfo, Oid)> {
    let full_name = String::from_utf8_lossy(reference.name_bytes()).into_owned();
    let prefix = match kind {
        ReferenceKind::LocalBranch => "refs/heads/",
        ReferenceKind::RemoteBranch => "refs/remotes/",
        ReferenceKind::Tag => "refs/tags/",
    };
    let name = full_name
        .strip_prefix(prefix)
        .unwrap_or(&full_name)
        .to_string();

    let commit = reference.peel_to_commit().ok()?;
    let oid = commit.id();
    let is_head = head_full_name == Some(full_name.as_str());

    Some((
        ReferenceInfo {
            full_name,
            name,
            kind,
            target_oid: oid.to_string(),
            is_head,
            is_annotated_tag: false,
            tag_message: None,
        },
        oid,
    ))
}

fn build_tag_info(reference: &Reference<'_>) -> Option<(ReferenceInfo, Oid)> {
    let full_name = String::from_utf8_lossy(reference.name_bytes()).into_owned();
    let name = full_name
        .strip_prefix("refs/tags/")
        .unwrap_or(&full_name)
        .to_string();

    let (is_annotated_tag, tag_message) = match reference.peel_to_tag() {
        Ok(tag) => {
            let msg = tag
                .message_bytes()
                .map(|bytes| String::from_utf8_lossy(bytes).trim().to_string())
                .filter(|s| !s.is_empty());
            (true, msg)
        }
        Err(_) => (false, None),
    };

    let commit = reference.peel_to_commit().ok()?;
    let oid = commit.id();

    Some((
        ReferenceInfo {
            full_name,
            name,
            kind: ReferenceKind::Tag,
            target_oid: oid.to_string(),
            is_head: false,
            is_annotated_tag,
            tag_message,
        },
        oid,
    ))
}

fn push_decoration(decorations: &mut DecorationMap, oid: Oid, info: &ReferenceInfo) {
    decorations
        .entry(oid)
        .or_default()
        .push(ReferenceDecoration {
            full_name: info.full_name.clone(),
            name: info.name.clone(),
            kind: info.kind,
            is_head: info.is_head,
        });
}
