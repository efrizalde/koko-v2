//! Multi-folder projects: folder derivation, group-from-scan
//! params, and root draft validation. Split from
//! `projects.rs` verbatim; public paths are re-exported by
//! the parent module.

use koko_protocol::projects::{
    MemberStatus, ProjectDetail, ProjectKind, ProjectsAddParams, ProjectsScanReposResult,
    RepoCandidate, RootAccess, RootDraft, RootProblem, RootProblemKind,
};
use std::collections::HashMap;

// ---- multi-folder projects ----

/// One folder a project reaches, for the folders editor and
/// per-folder Git scoping labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFolder {
    /// Display alias (project name for main, member path, root alias).
    pub alias: String,
    /// Absolute path when known (member paths are relative).
    pub path: String,
    /// Access new threads get here.
    pub access: RootAccess,
    /// Live state.
    pub status: MemberStatus,
    /// Main folder, group member, or additional root.
    pub kind: FolderKind,
}

/// Which kind of project folder a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderKind {
    /// The project's main folder (identity + default cwd).
    Main,
    /// A group member repository.
    Member,
    /// An additional folder (#997).
    Root,
}

/// Canonical spelling of an absolute folder path: padding
/// and trailing separators are not identity, so `"/docs/"`
/// and `"/docs"` name one folder (sessions read trailing
/// slashes the same way). The root keeps its one slash; a
/// blank path stays blank.
fn clean_folder_path(path: &str) -> String {
    let path = path.trim();
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() && path.starts_with('/') {
        "/".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Canonical spelling of a relative member/candidate path:
/// padding, leading `./` segments, and trailing separators
/// are not identity, so `"api"`, `"./api"`, `".//api"`,
/// `"api/"` and `" api "` name one member. The group folder
/// itself canonicalizes to `"."`; a blank path names
/// nothing. Absolute paths canonicalize as folder paths.
fn clean_member_path(path: &str) -> Option<String> {
    let mut member = path.trim();
    if member.is_empty() {
        return None;
    }
    if member.starts_with('/') {
        return Some(clean_folder_path(member));
    }
    while let Some(rest) = member.strip_prefix("./") {
        member = rest.trim_start_matches('/');
    }
    // Trailing "/." and "/" segments name the same folder:
    // "api/." and "api//" are "api".
    loop {
        let stripped = member.trim_end_matches('/');
        if let Some(rest) = stripped.strip_suffix("/.") {
            member = rest;
        } else {
            member = stripped;
            break;
        }
    }
    if member.is_empty() || member == "." {
        return Some(".".to_string());
    }
    Some(member.to_string())
}

/// Every folder of a project: main first, then group members,
/// then additional roots in display order.
#[must_use]
pub fn project_folders(project: &ProjectDetail) -> Vec<ProjectFolder> {
    let main_path = clean_folder_path(&project.path);
    let mut out = vec![ProjectFolder {
        alias: project.name.trim().to_string(),
        path: main_path.clone(),
        access: RootAccess::ReadWrite,
        status: MemberStatus::Ok,
        kind: FolderKind::Main,
    }];
    if project.kind == ProjectKind::Group {
        for m in &project.members {
            // Member paths are relative, but a malformed absolute
            // one (or an empty project path) must not be glued
            // into an invented nested path.
            let Some(member) = clean_member_path(&m.path) else {
                continue;
            };
            if member == "." {
                continue; // the group folder is the main row
            }
            let path = if member.starts_with('/') || main_path.is_empty() {
                member.clone()
            } else {
                format!("{}/{member}", main_path.trim_end_matches('/'))
            };
            // One folder listed twice (any spelling) is one
            // row; duplicates would inflate the folder count
            // and offer the same folder under two scopes.
            if out.iter().any(|folder| folder.path == path) {
                continue;
            }
            let alias = m.name.trim();
            out.push(ProjectFolder {
                alias: if alias.is_empty() {
                    member
                } else {
                    alias.to_string()
                },
                path,
                access: RootAccess::ReadWrite,
                status: m.status,
                kind: FolderKind::Member,
            });
        }
    }
    for r in &project.roots {
        // A blank root path names no folder, and a root
        // repeating an already-listed folder is that folder,
        // not a second row with its own access grant.
        let path = clean_folder_path(&r.path);
        if path.is_empty() || out.iter().any(|folder| folder.path == path) {
            continue;
        }
        let alias = r.alias.trim();
        out.push(ProjectFolder {
            alias: if alias.is_empty() {
                path.clone()
            } else {
                alias.to_string()
            },
            path,
            access: r.access,
            status: r.status,
            kind: FolderKind::Root,
        });
    }
    out
}

/// Whether a scan candidate can be a group member: a blank
/// path names no folder, the group folder itself ("." or
/// "./") is not a member of itself, and a blank
/// `submodule_of` names no parent (so it does not make the
/// candidate a submodule).
fn selectable(candidate: &RepoCandidate) -> bool {
    clean_member_path(&candidate.path).is_some_and(|path| path != ".")
        && candidate
            .submodule_of
            .as_deref()
            .is_none_or(|parent| parent.trim().is_empty())
}

/// Whether the scan folder already is a project (a blank id
/// names no project).
fn scan_is_existing(scan: &ProjectsScanReposResult) -> bool {
    scan.existing_project_id
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty())
}

/// Scan candidates the user selected as group members, in scan
/// order (primary first). Submodules are never selectable and
/// stale selections the scan did not list drop out.
#[must_use]
pub fn scan_group_members(scan: &ProjectsScanReposResult, selected: &[String]) -> Vec<String> {
    // A scan listing one path twice still names one member;
    // duplicates must not satisfy the two-member minimum.
    // Spellings canonicalize first: "./api" selected as
    // "api" (or listed twice under both) is one member,
    // and the canonical spelling is what goes on the wire.
    let selected: Vec<String> = selected
        .iter()
        .filter_map(|path| clean_member_path(path))
        .collect();
    let mut members: Vec<String> = Vec::new();
    for candidate in &scan.candidates {
        let Some(path) = clean_member_path(&candidate.path) else {
            continue;
        };
        if selectable(candidate) && selected.contains(&path) && !members.contains(&path) {
            members.push(path);
        }
    }
    members
}

/// Whether a scan can become a new group project: the folder is
/// not already a project and at least two member candidates
/// exist. Converting an existing single project is not offered:
/// `projects.update` has no kind field and replaces members for
/// groups only, so there is no wire call for it.
#[must_use]
pub fn scan_can_create_group(scan: &ProjectsScanReposResult) -> bool {
    let mut paths: Vec<String> = Vec::new();
    for candidate in &scan.candidates {
        if selectable(candidate)
            && let Some(path) = clean_member_path(&candidate.path)
            && !paths.contains(&path)
        {
            paths.push(path);
        }
    }
    !scan_is_existing(scan) && paths.len() >= 2
}

/// `projects.add {kind: group, members}` params for creating a
/// group project from a scan, or `None` when the folder is
/// already a project or fewer than two members are selected.
#[must_use]
pub fn group_add_params(
    scan: &ProjectsScanReposResult,
    selected: &[String],
) -> Option<ProjectsAddParams> {
    if scan_is_existing(scan) || scan.path.trim().is_empty() {
        return None;
    }
    let members = scan_group_members(scan, selected);
    if members.len() < 2 {
        return None;
    }
    Some(ProjectsAddParams {
        path: clean_folder_path(&scan.path),
        name: None,
        space_id: None,
        kind: Some(ProjectKind::Group),
        members: Some(members),
    })
}

/// Client-side checks the folders editor can do before asking
/// the daemon to preview: count, alias shape/uniqueness. Path
/// existence/overlap stay daemon checks (`roots.preview`).
#[must_use]
pub fn root_draft_problems(drafts: &[RootDraft]) -> Vec<(usize, RootProblem)> {
    let mut problems = Vec::new();
    let mut aliases: HashMap<String, usize> = HashMap::new();
    for (i, draft) in drafts.iter().enumerate() {
        if i >= koko_protocol::projects::PROJECT_ROOTS_MAX {
            problems.push((
                i,
                RootProblem {
                    kind: RootProblemKind::TooMany,
                    message: format!(
                        "A project can have at most {} additional folders.",
                        koko_protocol::projects::PROJECT_ROOTS_MAX
                    ),
                    conflict_path: None,
                },
            ));
        }
        if let Some(alias) = draft.alias.as_deref().map(str::trim) {
            if alias.is_empty() || alias.len() > 64 || alias.contains(['/', '\\']) {
                problems.push((
                    i,
                    RootProblem {
                        kind: RootProblemKind::AliasInvalid,
                        message: "Folder names cannot be empty or contain a path separator."
                            .to_string(),
                        conflict_path: None,
                    },
                ));
            } else if let Some(&first) = aliases.get(&alias.to_lowercase()) {
                problems.push((
                    i,
                    RootProblem {
                        kind: RootProblemKind::AliasTaken,
                        message: format!("\"{alias}\" is already used by another folder."),
                        conflict_path: Some(drafts[first].path.clone()),
                    },
                ));
            } else {
                aliases.insert(alias.to_lowercase(), i);
            }
        }
        // Absolute: POSIX root, a drive-letter root ("C:\\"),
        // or a UNC share ("\\\\server\\share"). A drive
        // pattern buried mid-path stays relative. Padding
        // around a picked path is not part of it.
        let path = draft.path.trim();
        let bytes = path.as_bytes();
        let drive_root = bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'\\' || bytes[2] == b'/');
        // A UNC path needs both a server and a share:
        // `\\server` alone names no folder.
        let unc_share = path.strip_prefix("\\\\").is_some_and(|rest| {
            let mut parts = rest.split('\\');
            matches!((parts.next(), parts.next()), (Some(server), Some(share)) if !server.trim().is_empty() && !share.trim().is_empty())
        });
        if !path.starts_with('/') && !drive_root && !unc_share {
            problems.push((
                i,
                RootProblem {
                    kind: RootProblemKind::NotAbsolute,
                    message: "Choose a folder with its full path.".to_string(),
                    conflict_path: None,
                },
            ));
        }
    }
    problems
}

/// Access a resumed thread effectively gets in a root: the
/// narrower of what it started with and the project's current
/// grant. A project edit can only narrow, never widen.
#[must_use]
pub fn effective_root_access(
    thread_access: RootAccess,
    project: &ProjectDetail,
    root_id: &str,
) -> RootAccess {
    // A blank root id names no root: it must not match a
    // malformed blank-id root and inherit its grant.
    let root_id = root_id.trim();
    match (!root_id.is_empty())
        .then(|| project.roots.iter().find(|r| r.id.trim() == root_id))
        .flatten()
    {
        Some(root) => thread_access.narrowest(root.access),
        // Root removed from the project: history keeps the alias,
        // access falls to read-only.
        None => RootAccess::ReadOnly,
    }
}
