use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Empty result (`Empty` in the reference protocol).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Empty {}

// ---- projects ----

/// Whether a project is one folder or a group of repositories.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ProjectKind {
    /// One folder.
    #[default]
    Single,
    /// A parent folder whose members are git repositories inside it.
    Group,
    /// A kind this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(ProjectKind {
    "single" => Single,
    "group" => Group
});

impl ProjectKind {
    /// Wire string.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Single | Self::Unknown => "single",
            Self::Group => "group",
        }
    }
    /// Whether this is the default single kind (skip on the wire).
    #[must_use]
    pub fn is_single(&self) -> bool {
        *self == Self::Single
    }
}

impl Serialize for ProjectKind {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // `Unknown` reads as single, so it must never go back on the
        // wire as the literal "unknown" a derive would emit.
        serializer.serialize_str(self.as_str())
    }
}

/// What an agent may do in an additional folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum RootAccess {
    /// Read only (the default for new folders).
    #[default]
    ReadOnly,
    /// Read and write.
    ReadWrite,
    /// An access level this client predates; treat as read-only.
    Unknown,
}

crate::trimmed_wire_enum!(RootAccess {
    "read_only" => ReadOnly,
    "read_write" => ReadWrite
});

impl RootAccess {
    /// Wire string.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadWrite => "read_write",
            Self::ReadOnly | Self::Unknown => "read_only",
        }
    }
    /// The narrower of two grants: access can only be taken away.
    #[must_use]
    pub fn narrowest(self, other: Self) -> Self {
        if self == Self::ReadWrite && other == Self::ReadWrite {
            Self::ReadWrite
        } else {
            Self::ReadOnly
        }
    }
}

impl Serialize for RootAccess {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // `Unknown` is treated as read-only, so it must never go back
        // on the wire as the literal "unknown" a derive would emit
        // (roots.apply re-saves decoded access).
        serializer.serialize_str(self.as_str())
    }
}

/// Live state of a group member or additional folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberStatus {
    /// Present (and a repository, for members).
    #[default]
    Ok,
    /// The folder is gone (deleted or renamed).
    Missing,
    /// The folder exists but is no longer a git repository.
    NotGit,
    /// A status this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(MemberStatus {
    "ok" => Ok,
    "missing" => Missing,
    "not_git" => NotGit
});

/// One git repository of a group project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMember {
    /// `/`-separated, relative to the project path; `.` is the
    /// group folder itself.
    pub path: String,
    /// Display name (last component, disambiguated when needed).
    pub name: String,
    /// Live state.
    #[serde(default)]
    pub status: MemberStatus,
}

/// One additional folder of a project (#997): anywhere on the
/// daemon's machine, attached by logical membership.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRoot {
    /// Stable and opaque; re-adding a folder mints a fresh id.
    pub id: String,
    /// Unique within the project ignoring case; presentation only.
    pub alias: String,
    /// Canonical absolute folder selected.
    pub path: String,
    /// Inside a git work tree.
    #[serde(default)]
    pub is_git: bool,
    /// Git top level when it differs from `path`.
    #[serde(default)]
    pub git_top_level: Option<String>,
    /// Default access for new threads.
    #[serde(default)]
    pub access: RootAccess,
    /// `ok` or `missing` from the last probe.
    #[serde(default)]
    pub status: MemberStatus,
}

/// What identifies a repository across machines.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoIdentity {
    /// Smallest root-commit hash; absent for shallow clones.
    #[serde(default)]
    pub root_commit: Option<String>,
    /// Every root commit, sorted.
    #[serde(default)]
    pub root_commits: Vec<String>,
    /// `origin` normalized to `host/owner/repo`.
    #[serde(default)]
    pub remote: Option<String>,
}

/// The full project row (superset of
/// [`crate::model::ProjectSummary`], which M2 decodes). Decode this
/// from the same `projects.list` payload when the multi-folder /
/// group fields matter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct ProjectDetail {
    /// Project id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Absolute main folder on the daemon host.
    #[serde(default)]
    pub path: String,
    /// Whether the main folder is a git repository.
    #[serde(default)]
    pub is_git: bool,
    /// Per-project "new threads use a worktree" override.
    #[serde(default)]
    pub worktrees_default: Option<bool>,
    /// Task-key prefix, e.g. `ADE`.
    #[serde(default)]
    pub task_prefix: Option<String>,
    /// Brief + notes index in every new thread.
    #[serde(default)]
    pub brief_in_all_threads: bool,
    /// Coordinator overrides (raw; settings milestone owns shape).
    #[serde(default)]
    pub coordinator: Option<Value>,
    /// Owning space, when the daemon has spaces.
    #[serde(default)]
    pub space_id: Option<String>,
    /// Single or group.
    #[serde(default)]
    pub kind: ProjectKind,
    /// Group members, primary first; empty for single.
    #[serde(default)]
    pub members: Vec<ProjectMember>,
    /// Group-folder entries copied into new worktree containers.
    #[serde(default)]
    pub worktree_copy: Vec<String>,
    /// Seed worktrees with matching installed dependencies.
    #[serde(default = "super::default_true")]
    pub worktree_seed: bool,
    /// The shared-instructions offer was hidden.
    #[serde(default)]
    pub instructions_offer_dismissed: bool,
    /// Cross-machine repository identity (primary member's).
    #[serde(default)]
    pub repo: Option<RepoIdentity>,
    /// Group members' identities, sorted.
    #[serde(default)]
    pub repos: Vec<RepoIdentity>,
    /// Additional folders in display order; main folder excluded.
    #[serde(default)]
    pub roots: Vec<ProjectRoot>,
    /// Bumped by every `projects.roots.apply`; absent means 0.
    #[serde(default)]
    pub roots_revision: u64,
    /// RFC 3339 creation timestamp.
    #[serde(default)]
    pub created_at: String,
    /// RFC 3339 last-update timestamp.
    #[serde(default)]
    pub updated_at: String,
}

/// Params of `projects.list`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProjectsListParams {
    /// `Some(false)` returns the stored index without probing git.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_git: Option<bool>,
}

/// Result of `projects.list` with full project rows.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProjectsListDetailResult {
    /// All projects on this machine.
    pub projects: Vec<ProjectDetail>,
}

/// Params of `projects.browse`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProjectsBrowseParams {
    /// Absolute directory; omit for the daemon's home directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// One browsable directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectDirectory {
    /// Directory name.
    pub name: String,
    /// Absolute path.
    pub path: String,
}

/// Result of `projects.browse`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProjectsBrowseResult {
    /// Directory listed.
    pub path: String,
    /// Parent directory, when there is one.
    #[serde(default)]
    pub parent: Option<String>,
    /// Subdirectories.
    #[serde(default)]
    pub directories: Vec<ProjectDirectory>,
    /// More directories exist than were returned.
    #[serde(default)]
    pub has_more: bool,
}

/// Params of `projects.add`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectsAddParams {
    /// Absolute folder on the daemon host.
    pub path: String,
    /// Display name; defaults to the folder name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Space for a new project; an existing path is not moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_id: Option<String>,
    /// `group` requires `members`; absent means single.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ProjectKind>,
    /// Group member paths relative to `path` (at least 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub members: Option<Vec<String>>,
}

/// Params of `projects.update`. Absent fields are left as they
/// are; `worktrees_default: Some(None)` clears the override and
/// `coordinator: Some(None)` removes every override (both encode
/// as JSON `null`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct ProjectsUpdateParams {
    /// Project to update.
    pub project_id: String,
    /// New display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Worktree default override; `Some(None)` clears it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::present_or_null"
    )]
    pub worktrees_default: Option<Option<bool>>,
    /// New task-key prefix (2-5 letters, unique).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_prefix: Option<String>,
    /// Brief + notes index in every new thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief_in_all_threads: Option<bool>,
    /// Coordinator overrides, replaced whole (raw shape).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::present_or_null"
    )]
    pub coordinator: Option<Option<Value>>,
    /// Move the project to this space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_id: Option<String>,
    /// Group only: replace the member list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub members: Option<Vec<String>>,
    /// Group only: replace worktree-copy entries (empty clears).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_copy: Option<Vec<String>>,
    /// Seed new worktrees with matching dependencies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_seed: Option<bool>,
    /// Hide/show the shared-instructions offer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions_offer_dismissed: Option<bool>,
}

/// Params naming one project (`projects.remove`,
/// `projects.members.status`, `projects.map`,
/// `projects.instructions.create`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRefParams {
    /// The project.
    pub project_id: String,
}

/// Params of `projects.members.retry`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectsMembersRetryParams {
    /// The group project.
    pub project_id: String,
    /// Also copy over-size repositories from another machine.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub copy_large: bool,
}

/// Most additional folders a project may have (64 roots total).
pub const PROJECT_ROOTS_MAX: usize = 63;

/// Why a folder cannot join a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RootProblemKind {
    /// Not an absolute path.
    NotAbsolute,
    /// Nothing there, or unreadable.
    NotFound,
    /// A file, not a folder.
    NotDirectory,
    /// The project's main folder itself.
    IsMain,
    /// Inside the main folder (already covered).
    InsideMain,
    /// Contains the main folder (would widen access).
    ContainsMain,
    /// Already selected.
    Duplicate,
    /// Inside, or containing, another selected folder.
    Overlaps,
    /// More than [`PROJECT_ROOTS_MAX`] additional folders.
    TooMany,
    /// Two folders would share an alias ignoring case.
    AliasTaken,
    /// Alias empty, too long, or has a path separator.
    AliasInvalid,
    /// A root id that is not one of the project's folders.
    UnknownRoot,
    /// A problem kind this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(RootProblemKind {
    "not_absolute" => NotAbsolute,
    "not_found" => NotFound,
    "not_directory" => NotDirectory,
    "is_main" => IsMain,
    "inside_main" => InsideMain,
    "contains_main" => ContainsMain,
    "duplicate" => Duplicate,
    "overlaps" => Overlaps,
    "too_many" => TooMany,
    "alias_taken" => AliasTaken,
    "alias_invalid" => AliasInvalid,
    "unknown_root" => UnknownRoot
});

/// A folder problem the user can act on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootProblem {
    /// Problem kind.
    pub kind: RootProblemKind,
    /// Sentence for the user.
    pub message: String,
    /// The selected folder this one conflicts with.
    #[serde(default)]
    pub conflict_path: Option<String>,
}

/// Params of `projects.roots.preview` (writes nothing).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectsRootsPreviewParams {
    /// The project.
    pub project_id: String,
    /// Absolute directories, in pick order.
    pub paths: Vec<String>,
    /// Folders already in the draft; absent means saved folders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<Vec<String>>,
}

/// One previewed folder candidate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RootCandidate {
    /// Path as sent.
    pub path: String,
    /// Canonical folder, when it resolves.
    #[serde(default)]
    pub canonical: Option<String>,
    /// Suggested unique alias.
    pub alias: String,
    /// Inside a git work tree.
    #[serde(default)]
    pub is_git: bool,
    /// Git top level when it differs from the folder.
    #[serde(default)]
    pub git_top_level: Option<String>,
    /// Current branch or short SHA when detached.
    #[serde(default)]
    pub branch: Option<String>,
    /// Suggested access (read-write for git, else read-only).
    #[serde(default)]
    pub access: RootAccess,
    /// The saved folder this path already is.
    #[serde(default)]
    pub existing_root_id: Option<String>,
    /// Why it cannot be added; absent when it can.
    #[serde(default)]
    pub problem: Option<RootProblem>,
}

/// Result of `projects.roots.preview`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProjectsRootsPreviewResult {
    /// One per sent path, same order.
    pub candidates: Vec<RootCandidate>,
    /// Current `roots_revision`, to send back with apply.
    pub revision: u64,
}

/// One folder in the list `projects.roots.apply` saves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootDraft {
    /// Saved folder id to keep; absent for a new folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Absolute folder (ignored for a kept folder).
    pub path: String,
    /// Alias; absent picks one from the folder name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    /// Access for new threads.
    #[serde(default)]
    pub access: RootAccess,
}

/// Params of `projects.roots.apply`: the complete replacement
/// list, saved only when `expected_revision` is still current
/// (otherwise `CONFLICT` with `data.revision`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectsRootsApplyParams {
    /// The project.
    pub project_id: String,
    /// Revision the edit started from.
    pub expected_revision: u64,
    /// Complete folder list; an omitted saved folder is removed.
    pub roots: Vec<RootDraft>,
}

/// One entry of a rejected apply's `data.problems`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootIssue {
    /// Index into the sent `roots`.
    pub index: usize,
    /// The saved folder involved, when there is one.
    #[serde(default)]
    pub root_id: Option<String>,
    /// The problem.
    pub problem: RootProblem,
}

/// A git repository found inside a folder (group-member offer).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoCandidate {
    /// Relative to the scanned folder; `.` is the folder itself.
    pub path: String,
    /// Display name.
    pub name: String,
    /// Current branch or short SHA when detached.
    #[serde(default)]
    pub branch: Option<String>,
    /// HEAD is detached.
    #[serde(default)]
    pub detached: bool,
    /// Submodule of this member path; listed, not selectable.
    #[serde(default)]
    pub submodule_of: Option<String>,
    /// Already a single project (informational).
    #[serde(default)]
    pub project_id: Option<String>,
    /// Came from `include`, not the scan.
    #[serde(default)]
    pub added: bool,
}

/// A folder that cannot be a member, with a user-facing reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RejectedFolder {
    /// The folder.
    pub path: String,
    /// Why it was rejected.
    pub reason: String,
}

/// Params of `projects.scan_repos`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectsScanReposParams {
    /// Absolute folder (`~` expanded by the daemon).
    pub path: String,
    /// Extra folders the user picked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include: Vec<String>,
    /// Levels below `path` to search (default 2, max 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<u8>,
}

/// Result of `projects.scan_repos`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProjectsScanReposResult {
    /// Canonical folder.
    pub path: String,
    /// Folder name (default project name).
    pub name: String,
    /// The folder itself is a repository.
    pub is_git: bool,
    /// Candidates, primary first.
    #[serde(default)]
    pub candidates: Vec<RepoCandidate>,
    /// Folders that cannot be members.
    #[serde(default)]
    pub rejected: Vec<RejectedFolder>,
    /// The folder is already this project.
    #[serde(default)]
    pub existing_project_id: Option<String>,
    /// The scan hit its candidate/folder cap.
    #[serde(default)]
    pub truncated: bool,
}
