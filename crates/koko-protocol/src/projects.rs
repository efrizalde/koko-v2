//! M8 wire types: projects (multi-folder/group), sidebar
//! organization (settle/reopen, tags, snooze, side chats), history
//! search + find-in-thread, commit graph, schedules, notes, tasks.
//!
//! Shapes mirror koko main v0.3.2 (`b482d8f`): `methods.rs`
//! projects/threads/notes/tasks sections, `model.rs` `Project` /
//! `Thread` organization fields, and `schedule.rs`. Unknown fields
//! are ignored and unknown enum values decode as `Unknown` where
//! the wire allows it, so additive daemon changes never break an
//! older client. Timestamps stay RFC 3339 strings (the M1-M4
//! convention in [`crate::model`]); ids stay strings.
//!
//! Method names live here, not in [`crate::methods`], so each
//! milestone owns its registry slice without merge conflicts.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::composer::PermissionMode;
use crate::model::{ProviderInstance, ThreadSearchHit};

/// Method names for this milestone's surface.
pub mod methods {
    /// List projects (`refresh_git` optional).
    pub const PROJECTS_LIST: &str = "projects.list";
    /// Browse daemon-host directories for the add-project picker.
    pub const PROJECTS_BROWSE: &str = "projects.browse";
    /// Add a single or group project.
    pub const PROJECTS_ADD: &str = "projects.add";
    /// Update project fields / group members.
    pub const PROJECTS_UPDATE: &str = "projects.update";
    /// Remove a project (folders are never touched).
    pub const PROJECTS_REMOVE: &str = "projects.remove";
    /// Retry adding group members another machine added.
    pub const PROJECTS_MEMBERS_RETRY: &str = "projects.members.retry";
    /// Live group-member state.
    pub const PROJECTS_MEMBERS_STATUS: &str = "projects.members.status";
    /// Validate additional folders before they join (#997/#1011).
    pub const PROJECTS_ROOTS_PREVIEW: &str = "projects.roots.preview";
    /// Replace additional folders, revision-guarded.
    pub const PROJECTS_ROOTS_APPLY: &str = "projects.roots.apply";
    /// Scan a folder for group-member repositories.
    pub const PROJECTS_SCAN_REPOS: &str = "projects.scan_repos";
    /// Daemon-built project map.
    pub const PROJECTS_MAP: &str = "projects.map";
    /// Create shared instruction files in a group folder.
    pub const PROJECTS_INSTRUCTIONS_CREATE: &str = "projects.instructions.create";
    /// Plan adding this project to another machine.
    pub const PROJECTS_PROVISION_PLAN: &str = "projects.provision_plan";
    /// Add this project to another machine.
    pub const PROJECTS_PROVISION: &str = "projects.provision";
    /// Provisioning progress.
    pub const PROJECTS_PROVISION_STATUS: &str = "projects.provision.status";
    /// Full thread-history search with dates and paging (#703).
    pub const THREADS_SEARCH: &str = "threads.search";
    /// Find in one thread's whole persisted history.
    pub const THREADS_FIND: &str = "threads.find";
    /// Settle/reopen/tags/snooze and other thread fields.
    pub const THREADS_UPDATE: &str = "threads.update";
    /// Fork a thread; `side_chat: true` makes a side chat.
    pub const THREADS_FORK: &str = "threads.fork";
    /// Commit-history branch graph with search (#1018).
    pub const GIT_LOG: &str = "git.log";
    /// List schedules (optionally one project).
    pub const SCHEDULES_LIST: &str = "schedules.list";
    /// One schedule plus its runs.
    pub const SCHEDULES_GET: &str = "schedules.get";
    /// Create a schedule from a draft.
    pub const SCHEDULES_CREATE: &str = "schedules.create";
    /// Replace a schedule from a draft.
    pub const SCHEDULES_UPDATE: &str = "schedules.update";
    /// Pause/resume a schedule.
    pub const SCHEDULES_SET_ENABLED: &str = "schedules.set_enabled";
    /// Point a kept-thread schedule at a (moved) thread or none.
    pub const SCHEDULES_KEEP_THREAD: &str = "schedules.keep_thread";
    /// Delete a schedule, optionally its run sessions.
    pub const SCHEDULES_DELETE: &str = "schedules.delete";
    /// Run now; the next due time does not move.
    pub const SCHEDULES_RUN: &str = "schedules.run";
    /// Preview the next run times of a timing.
    pub const SCHEDULES_PREVIEW: &str = "schedules.preview";
    /// Hand a schedule to the machine it runs on.
    pub const SCHEDULES_MOVE: &str = "schedules.move";
    /// Approve a repository-shared schedule on this machine.
    pub const SCHEDULES_APPROVE: &str = "schedules.approve";
    /// Write a schedule into the repository file.
    pub const SCHEDULES_SHARE: &str = "schedules.share";
    /// Clear unseen failed-run count.
    pub const SCHEDULES_MARK_SEEN: &str = "schedules.mark_seen";
    /// List notes (optionally federated across machines).
    pub const NOTES_LIST: &str = "notes.list";
    /// One note by id or thread.
    pub const NOTES_GET: &str = "notes.get";
    /// Create a note.
    pub const NOTES_CREATE: &str = "notes.create";
    /// Update a note, revision-guarded.
    pub const NOTES_UPDATE: &str = "notes.update";
    /// Pin/unpin a note (pinned gallery).
    pub const NOTES_PIN: &str = "notes.pin";
    /// Move a note between scopes.
    pub const NOTES_MOVE: &str = "notes.move";
    /// Soft-delete a note (30 days in Recently deleted).
    pub const NOTES_DELETE: &str = "notes.delete";
    /// Restore a soft-deleted note.
    pub const NOTES_RESTORE: &str = "notes.restore";
    /// Permanently remove a deleted note.
    pub const NOTES_PURGE: &str = "notes.purge";
    /// Search notes (optionally federated).
    pub const NOTES_SEARCH: &str = "notes.search";
    /// Whether stale project notes should be tidied.
    pub const NOTES_TIDY_OFFER: &str = "notes.tidy_offer";
    /// Snooze the tidy offer for 7 days.
    pub const NOTES_TIDY_SNOOZE: &str = "notes.tidy_snooze";
    /// Ask the Coordinator to tidy stale notes.
    pub const NOTES_TIDY_START: &str = "notes.tidy_start";
    /// List user tasks (optionally federated).
    pub const TASKS_ITEMS_LIST: &str = "tasks.items.list";
    /// One task by id or key.
    pub const TASKS_ITEMS_GET: &str = "tasks.items.get";
    /// Create a task.
    pub const TASKS_ITEMS_CREATE: &str = "tasks.items.create";
    /// Update/reorder a task.
    pub const TASKS_ITEMS_UPDATE: &str = "tasks.items.update";
    /// Soft-delete a task (30 days).
    pub const TASKS_ITEMS_DELETE: &str = "tasks.items.delete";
    /// Restore a soft-deleted task.
    pub const TASKS_ITEMS_RESTORE: &str = "tasks.items.restore";
    /// Send a task to an agent thread.
    pub const TASKS_ITEMS_SEND: &str = "tasks.items.send";
    /// Send several tasks, separate or combined.
    pub const TASKS_ITEMS_SEND_BATCH: &str = "tasks.items.send_batch";
    /// Follow up on a task's run.
    pub const TASKS_ITEMS_FOLLOWUP: &str = "tasks.items.followup";
}

/// Notification names for this surface.
pub mod notifications {
    /// Projects changed; params carry the full list.
    pub const PROJECTS_CHANGED: &str = "projects.changed";
    /// A schedule or run changed.
    pub const SCHEDULES_CHANGED: &str = "schedules.changed";
    /// A note changed or was purged.
    pub const NOTES_CHANGED: &str = "notes.changed";
    /// A task changed or was deleted.
    pub const TASK_ITEMS_CHANGED: &str = "tasks.items.changed";
    /// Provisioning progress changed.
    pub const PROJECTS_PROVISION_CHANGED: &str = "projects.provision.changed";
}

/// Deserializes a present field (value or `null`) as `Some(..)`;
/// pair with `#[serde(default)]` so absent stays `None`. This is
/// how the daemon encodes "leave it" vs "clear it".
#[allow(
    clippy::option_option,
    reason = "absent vs explicitly null on the wire"
)] // absent vs null vs value is the wire contract
fn present_or_null<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// Empty result (`Empty` in the reference protocol).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Empty {}

// ---- projects ----

/// Whether a project is one folder or a group of repositories.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectKind {
    /// One folder.
    #[default]
    Single,
    /// A parent folder whose members are git repositories inside it.
    Group,
    /// A kind this client predates.
    #[serde(other)]
    Unknown,
}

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

/// What an agent may do in an additional folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RootAccess {
    /// Read only (the default for new folders).
    #[default]
    ReadOnly,
    /// Read and write.
    ReadWrite,
    /// An access level this client predates; treat as read-only.
    #[serde(other)]
    Unknown,
}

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

/// Live state of a group member or additional folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    #[serde(other)]
    Unknown,
}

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
    #[serde(default = "default_true")]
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

fn default_true() -> bool {
    true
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
        deserialize_with = "present_or_null"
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
        deserialize_with = "present_or_null"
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
    #[serde(other)]
    Unknown,
}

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

/// Live state of one group member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberState {
    /// Member path relative to the group folder.
    pub path: String,
    /// Display name.
    pub name: String,
    /// Live state.
    pub status: MemberStatus,
    /// Current branch or short SHA when detached.
    #[serde(default)]
    pub branch: Option<String>,
    /// HEAD is detached.
    #[serde(default)]
    pub detached: bool,
    /// Uncommitted files.
    #[serde(default)]
    pub dirty_files: u32,
    /// `origin` URL without credentials.
    #[serde(default)]
    pub remote_url: Option<String>,
    /// Member instruction file relative to the group folder.
    #[serde(default)]
    pub instructions: Option<String>,
}

/// A group-folder entry that may go in `worktree_copy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyCandidate {
    /// Top-level entry name.
    pub name: String,
    /// It is a directory.
    pub is_dir: bool,
}

/// A repository another machine added to this group, still arriving.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PendingMember {
    /// Where it goes inside the group folder.
    pub path: String,
    /// Display name.
    pub name: String,
    /// `origin` this machine clones from, without credentials.
    #[serde(default)]
    pub remote_url: Option<String>,
    /// Why the last try failed (raw problem object).
    #[serde(default)]
    pub problem: Option<Value>,
}

/// Result of `projects.members.status`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProjectsMembersStatusResult {
    /// Members in project order.
    pub members: Vec<MemberState>,
    /// Group folder has `AGENTS.md`.
    #[serde(default)]
    pub agents_md: bool,
    /// Group folder has `CLAUDE.md`.
    #[serde(default)]
    pub claude_md: bool,
    /// Worktree-copy picker entries, sorted by name.
    #[serde(default)]
    pub copy_candidates: Vec<CopyCandidate>,
    /// Members still being added from another machine.
    #[serde(default)]
    pub pending: Vec<PendingMember>,
}

/// One repository as the project map saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMapRepo {
    /// Member path; `.` for single/group folder itself.
    pub path: String,
    /// Display name.
    pub name: String,
    /// Branch work lands on.
    #[serde(default)]
    pub default_branch: Option<String>,
    /// Branch checked out when built.
    #[serde(default)]
    pub branch: Option<String>,
    /// Full HEAD commit the map describes.
    pub head: String,
    /// Tracked files counted (at most 20 000).
    pub files: u32,
    /// More files exist than were counted.
    #[serde(default)]
    pub truncated: bool,
}

/// A directory (top two levels) with its tracked-file count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMapArea {
    /// Repository member path.
    pub repo: String,
    /// Directory relative to the repository; `.` is the root.
    pub path: String,
    /// Tracked files under it.
    pub files: u32,
    /// Manifest name (package/module/project).
    #[serde(default)]
    pub name: Option<String>,
    /// `cargo`, `npm`, `go`, or `python`.
    #[serde(default)]
    pub manifest: Option<String>,
}

/// A command the project itself documents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMapCommand {
    /// Repository member path.
    pub repo: String,
    /// Source file relative to the repository.
    pub source: String,
    /// Script/target name or heading text.
    pub name: String,
    /// What running it does.
    pub run: String,
}

/// Commits per directory over the last 30 days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMapBusy {
    /// Repository member path.
    pub repo: String,
    /// Directory relative to the repository.
    pub path: String,
    /// Commits touching it.
    pub commits: u32,
}

/// A file deleted or renamed in the last 14 days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMapChange {
    /// Repository member path.
    pub repo: String,
    /// `deleted` or `renamed`.
    pub kind: String,
    /// Gone path (deleted) or new path (renamed).
    pub path: String,
    /// Old path (renamed only).
    #[serde(default)]
    pub from: Option<String>,
    /// Commit id.
    pub commit: String,
    /// Commit date, ISO 8601.
    pub date: String,
    /// Commit subject.
    pub subject: String,
}

/// The daemon-built project map (git + manifests only, no model).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMap {
    /// RFC 3339 build timestamp.
    pub built_at: String,
    /// Repositories described.
    #[serde(default)]
    pub repos: Vec<ProjectMapRepo>,
    /// Directory layout.
    #[serde(default)]
    pub layout: Vec<ProjectMapArea>,
    /// Documented commands.
    #[serde(default)]
    pub commands: Vec<ProjectMapCommand>,
    /// Busy directories.
    #[serde(default)]
    pub busy: Vec<ProjectMapBusy>,
    /// Recently deleted/renamed files.
    #[serde(default)]
    pub removed: Vec<ProjectMapChange>,
    /// The part sessions receive (at most 6 KiB).
    #[serde(default)]
    pub header: String,
}

/// Result of `projects.map`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProjectsMapResult {
    /// The project.
    pub project_id: String,
    /// Its map.
    pub map: ProjectMap,
}

/// Result of `projects.instructions.create`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProjectsInstructionsCreateResult {
    /// Files written, e.g. `["AGENTS.md", "CLAUDE.md"]`.
    #[serde(default)]
    pub created: Vec<String>,
}

/// Params of the `projects.changed` notification.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProjectsChangedNotification {
    /// Every project after the change, in list order.
    #[serde(default)]
    pub projects: Vec<ProjectDetail>,
}

// ---- thread organization: settle, tags, snooze, side chats ----

/// Most tags one thread carries.
pub const MAX_THREAD_TAGS: usize = 8;
/// Longest tag, in characters.
pub const MAX_THREAD_TAG_CHARS: usize = 24;

/// A tag list as stored: trimmed, inner whitespace collapsed,
/// empties and case-insensitive duplicates dropped (first spelling
/// wins), each tag cut to [`MAX_THREAD_TAG_CHARS`] characters and
/// the list to [`MAX_THREAD_TAGS`]. Mirrors the daemon so the
/// client can show exactly what will be stored.
#[must_use]
pub fn normalize_thread_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        let cleaned: String = tag
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(MAX_THREAD_TAG_CHARS)
            .collect();
        let cleaned = cleaned.trim_end().to_string();
        if cleaned.is_empty() || out.iter().any(|kept| kept.eq_ignore_ascii_case(&cleaned)) {
            continue;
        }
        out.push(cleaned);
        if out.len() == MAX_THREAD_TAGS {
            break;
        }
    }
    out
}

/// Fork lineage subset that marks side chats.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkLineageSummary {
    /// Source thread id.
    #[serde(default)]
    pub thread_id: String,
    /// Source turn the history ends at.
    #[serde(default)]
    pub turn_id: String,
    /// Source title when the fork was made.
    #[serde(default)]
    pub title: String,
    /// `native` or `reconstructed`.
    #[serde(default)]
    pub conversation: String,
    /// `worktree` or `local`.
    #[serde(default)]
    pub environment: String,
    /// Created as a side chat; absent on older forks.
    #[serde(default)]
    pub side_chat: Option<bool>,
}

/// A group thread's record of one member, fixed at start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadMemberSummary {
    /// Member path relative to the project folder.
    pub path: String,
    /// Display name.
    pub name: String,
    /// Left-out members are read-only at `source_path`.
    #[serde(default)]
    pub included: bool,
    /// Absolute checkout path when the thread started.
    #[serde(default)]
    pub source_path: String,
    /// Branch forked from / checked out at start.
    #[serde(default)]
    pub base_branch: Option<String>,
    /// Member was missing/not a repository at start.
    #[serde(default)]
    pub missing: bool,
}

/// A thread's record of one additional folder, fixed at start and
/// never widened afterwards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadRootSummary {
    /// The project root id at start.
    pub root_id: String,
    /// Alias at start (kept after rename/removal).
    pub alias: String,
    /// Folder the project named at start.
    pub source_path: String,
    /// Where this thread works in it (worktree or source).
    pub effective_path: String,
    /// Access given, never wider than the project's at start.
    #[serde(default)]
    pub access: RootAccess,
    /// Inside a git work tree.
    #[serde(default)]
    pub is_git: bool,
    /// Branch forked from / checked out at start.
    #[serde(default)]
    pub base_branch: Option<String>,
}

/// Organization fields of a thread row that
/// [`crate::model::ThreadSummary`] (M2) does not decode. Decode
/// this from the same thread JSON object; every field defaults,
/// so pre-M8 payloads parse as unorganized.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct ThreadOrg {
    /// Thread id (join key with the summary).
    #[serde(default)]
    pub id: String,
    /// Settled since (the Older/Settled group); see summary too.
    #[serde(default)]
    pub older_at: Option<String>,
    /// "Never auto-settle" exemption.
    #[serde(default)]
    pub keep_out_of_older: bool,
    /// Snoozed until this RFC 3339 deadline.
    #[serde(default)]
    pub snoozed_until: Option<String>,
    /// Snoozed with no deadline (never with `snoozed_until`).
    #[serde(default)]
    pub snoozed_indefinitely: bool,
    /// When the last timed snooze woke the thread.
    #[serde(default)]
    pub snooze_woke_at: Option<String>,
    /// Person's labels; never reach the agent.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Archived because this parent was archived (#457 cascade).
    #[serde(default)]
    pub archived_with: Option<String>,
    /// Read-only mirror (subagent); refuse sends.
    #[serde(default)]
    pub read_only: bool,
    /// Group members this thread started with.
    #[serde(default)]
    pub members: Vec<ThreadMemberSummary>,
    /// Additional folders this thread may use.
    #[serde(default)]
    pub roots: Vec<ThreadRootSummary>,
    /// Fork lineage; `side_chat` marks side chats.
    #[serde(default)]
    pub forked_from: Option<ForkLineageSummary>,
    /// Model-comparison sibling group, when set.
    #[serde(default)]
    pub comparison_group_id: Option<String>,
}

impl ThreadOrg {
    /// Whether this thread is a side chat under its source.
    #[must_use]
    pub fn is_side_chat(&self) -> bool {
        self.forked_from
            .as_ref()
            .is_some_and(|f| f.side_chat == Some(true))
    }
    /// Whether any snooze is in force (deadline checked by core,
    /// which owns the clock).
    #[must_use]
    pub fn has_snooze(&self) -> bool {
        self.snoozed_indefinitely || self.snoozed_until.is_some()
    }
}

/// Organization subset of `threads.update`. Absent fields are
/// left as they are. `snoozed_until: Some(None)` wakes the
/// thread; `Some(Some(t))` snoozes until `t` (and clears any
/// indefinite snooze). Setting a deadline and
/// `snooze_indefinitely: Some(true)` together is refused.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct ThreadsUpdateOrgParams {
    /// Thread to update.
    pub thread_id: String,
    /// New title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Pin/unpin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    /// Permission mode (promoting a side chat raises this from
    /// `supervised`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// "Never auto-settle"; setting it reopens a settled thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_out_of_older: Option<bool>,
    /// Settle now (refused for running/waiting/archived/
    /// Coordinator threads; clears the exemption).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settle: bool,
    /// Reopen a settled thread; ignored when not settled.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub move_out_of_older: bool,
    /// Tags replaced whole; empty clears. Daemon normalizes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// Snooze deadline; `Some(None)` wakes.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_or_null"
    )]
    pub snoozed_until: Option<Option<String>>,
    /// Snooze with no deadline, or clear an indefinite snooze.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snooze_indefinitely: Option<bool>,
}

impl ThreadsUpdateOrgParams {
    /// Params naming only the thread; set fields after.
    #[must_use]
    pub fn new(thread_id: impl Into<String>) -> Self {
        Self {
            thread_id: thread_id.into(),
            title: None,
            pinned: None,
            permission_mode: None,
            keep_out_of_older: None,
            settle: false,
            move_out_of_older: false,
            tags: None,
            snoozed_until: None,
            snooze_indefinitely: None,
        }
    }
}

/// Params of `threads.fork`. Side chats pass `side_chat: true`
/// and `permission_mode: supervised` so turns ask before
/// mutating until the person promotes the chat.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadsForkParams {
    /// Source thread.
    pub thread_id: String,
    /// Settled turn the history ends at; absent = last settled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// `worktree` or `local`.
    pub environment: String,
    /// Create a side chat under the source thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_chat: Option<bool>,
    /// Title; defaults to source title + " (fork)".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Permission mode; absent inherits the source's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// Idempotence key for repeated requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
}

// ---- history search, find, commit graph ----

/// Default `threads.search` page size on the daemon.
pub const THREAD_SEARCH_DEFAULT_LIMIT: u32 = 50;

/// Full `threads.search` params (superset of the M4 subset in
/// [`crate::model::ThreadsSearchParams`]): palette tabs, date
/// range, changed-files filter, and cursor paging (#703).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct HistorySearchParams {
    /// Scope to one project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Search every project.
    #[serde(default)]
    pub all_projects: bool,
    /// Search text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Include archived threads (All tab).
    #[serde(default)]
    pub include_archived: bool,
    /// Only archived threads (Archived tab).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived_only: bool,
    /// Only threads updated at/after this RFC 3339 time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_after: Option<String>,
    /// Only threads updated before this RFC 3339 time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_before: Option<String>,
    /// Only threads that changed files.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_changes: bool,
    /// Page cursor from a previous result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// Maximum hits.
    #[serde(default = "thread_search_default_limit")]
    pub limit: u32,
}

fn thread_search_default_limit() -> u32 {
    THREAD_SEARCH_DEFAULT_LIMIT
}

impl Default for HistorySearchParams {
    fn default() -> Self {
        Self {
            project_id: None,
            all_projects: false,
            query: None,
            include_archived: false,
            archived_only: false,
            updated_after: None,
            updated_before: None,
            has_changes: false,
            cursor: None,
            limit: THREAD_SEARCH_DEFAULT_LIMIT,
        }
    }
}

/// Result of `threads.search` with paging cursor.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct HistorySearchResult {
    /// Hits, best first.
    #[serde(default)]
    pub threads: Vec<ThreadSearchHit>,
    /// Cursor for the next page, when more exist.
    #[serde(default)]
    pub next_cursor: Option<String>,
}

/// Params of `threads.find` (find in thread, whole history).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadsFindParams {
    /// Thread to search.
    pub thread_id: String,
    /// Plain substring, at most 1000 chars, never crosses a line.
    /// Empty only with a date range.
    #[serde(default)]
    pub query: String,
    /// Case-insensitive unless true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_sensitive: Option<bool>,
    /// Most hits to return (1..=1000, default 500).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// Skip this many matches (paging; total still counted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u32>,
    /// Only rows at/after this RFC 3339 instant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_at: Option<String>,
    /// Only rows before this RFC 3339 instant (exclusive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_at: Option<String>,
}

/// Which side of the conversation a find hit came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadFindRole {
    /// The person.
    User,
    /// The agent.
    Assistant,
    /// A tool.
    Tool,
    /// A role this client predates.
    #[serde(other)]
    Unknown,
}

/// Which text of a transcript row a find hit is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadFindPart {
    /// Prompt or assistant message text.
    Message,
    /// Assistant reasoning.
    Reasoning,
    /// Tool call input text values.
    ToolInput,
    /// Tool call result text.
    ToolOutput,
    /// A part this client predates.
    #[serde(other)]
    Unknown,
}

/// One `threads.find` hit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadFindHit {
    /// Transcript row seq (a `threads.get` paging cursor).
    pub seq: i64,
    /// Turn the row belongs to.
    #[serde(default)]
    pub turn_id: Option<String>,
    /// Which text matched.
    pub part: ThreadFindPart,
    /// Message id or tool call id.
    pub item_id: String,
    /// Match start in UTF-16 code units.
    pub offset: u32,
    /// Match length in UTF-16 code units.
    pub length: u32,
    /// Match with surrounding text, one line.
    pub snippet: String,
    /// Who wrote the row; older daemons omit it.
    #[serde(default)]
    pub role: Option<ThreadFindRole>,
    /// When the row was written; older daemons omit it.
    #[serde(default)]
    pub at: Option<String>,
}

/// Result of `threads.find`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ThreadsFindResult {
    /// Hits in transcript order.
    #[serde(default)]
    pub hits: Vec<ThreadFindHit>,
    /// More matches exist beyond this page.
    #[serde(default)]
    pub truncated: bool,
    /// Every match in the searched history.
    #[serde(default)]
    pub total: Option<u32>,
    /// Event seq the search read through.
    #[serde(default)]
    pub through_seq: i64,
}

/// Params of `git.log` (commit graph with search).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitLogParams {
    /// Thread whose checkout is listed.
    pub thread_id: String,
    /// Most commits to return.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// Skip this many commits (paging).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u32>,
    /// All branches, not just the current one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_branches: bool,
    /// Search text (subject/author/hash on the daemon).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
}

/// One commit in the branch graph. Lanes are daemon-assigned:
/// `incoming`/`through`/`outgoing` are the lanes crossing this
/// row, `lane` is the commit's own lane.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitLogEntry {
    /// Full commit hash.
    pub hash: String,
    /// Author name.
    #[serde(default)]
    pub author: String,
    /// Commit date as the daemon formats it.
    #[serde(default)]
    pub date: String,
    /// Subject line.
    #[serde(default)]
    pub subject: String,
    /// Parent hashes.
    #[serde(default)]
    pub parents: Vec<String>,
    /// Ref names pointing here.
    #[serde(default)]
    pub refs: Vec<String>,
    /// Full message.
    #[serde(default)]
    pub message: String,
    /// This commit's graph lane.
    #[serde(default)]
    pub lane: u32,
    /// Lanes entering this row from above.
    #[serde(default)]
    pub incoming: Vec<u32>,
    /// Lanes passing straight through.
    #[serde(default)]
    pub through: Vec<u32>,
    /// Lanes leaving this row downward.
    #[serde(default)]
    pub outgoing: Vec<u32>,
    /// Total lanes in the graph at this row.
    #[serde(default)]
    pub lane_count: u32,
    /// This commit is HEAD.
    #[serde(default)]
    pub is_head: bool,
}

/// Result of `git.log`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct GitLogResult {
    /// Commits, newest first.
    #[serde(default)]
    pub commits: Vec<GitLogEntry>,
    /// Current branch, when on one.
    #[serde(default)]
    pub branch: Option<String>,
    /// More commits exist beyond this page.
    #[serde(default)]
    pub has_more: bool,
}

// ---- schedules ----

/// Where a repository keeps shared schedules, relative to the
/// project folder.
pub const REPO_SCHEDULES_FILE: &str = ".koko/schedules.json";

/// When a schedule runs. Wall-clock rules are read in the
/// schedule's `time_zone`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScheduleTiming {
    /// One run at this RFC 3339 moment.
    Once {
        /// When.
        at: String,
    },
    /// Every `hours` elapsed hours counted from `from`.
    EveryHours {
        /// Interval hours.
        hours: u32,
        /// RFC 3339 anchor.
        from: String,
    },
    /// `minutes` after the previous run finishes.
    AfterFinish {
        /// Delay minutes.
        minutes: u32,
    },
    /// Every day at `time` (`HH:MM`).
    Daily {
        /// Wall-clock time.
        time: String,
    },
    /// On chosen weekdays (0 is Sunday) at `time`.
    Weekly {
        /// Weekdays, 0 = Sunday.
        days: Vec<u8>,
        /// Wall-clock time `HH:MM`.
        time: String,
    },
    /// Five-field cron line.
    Cron {
        /// Cron expression.
        expr: String,
    },
    /// A timing kind this client predates. Display-only: never
    /// send it back in a draft (the daemon would refuse it).
    #[serde(other)]
    Unknown,
}

/// Which machine a run starts on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScheduleMachine {
    /// The schedule's home machine.
    Home,
    /// Always this network member.
    Fixed {
        /// Machine id.
        machine_id: String,
        /// Machine name at pick time.
        name: String,
    },
    /// Any online machine with the project, home first.
    Any,
    /// A machine kind this client predates.
    #[serde(other)]
    Unknown,
}

/// Whether runs share one kept thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleThreadPolicy {
    /// Every run is a message in one kept thread.
    Continue,
    /// Every run starts its own thread.
    #[default]
    NewEach,
    /// Kept thread, fresh agent session per run.
    FreshSession,
    /// A policy this client predates.
    #[serde(other)]
    Unknown,
}

impl ScheduleThreadPolicy {
    /// Whether runs keep one thread.
    #[must_use]
    pub fn keeps_thread(self) -> bool {
        matches!(self, Self::Continue | Self::FreshSession)
    }
}

/// How a run reaches a busy kept thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleDelivery {
    /// Queue behind the running turn.
    #[default]
    Queue,
    /// Steer the running turn, or start when idle.
    SteerOrStart,
    /// A delivery this client predates.
    #[serde(other)]
    Unknown,
}

/// What happens to runs missed while the daemon was down.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleMissed {
    /// Run once on return, however many were missed.
    #[default]
    RunOnce,
    /// Skip missed runs.
    Skip,
    /// A policy this client predates.
    #[serde(other)]
    Unknown,
}

/// The editable schedule shape (`schedules.create` params, and
/// inside `schedules.update`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct ScheduleDraft {
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Prompt each run sends.
    #[serde(default)]
    pub prompt: String,
    /// Shell check run first; non-zero skips the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_run_check: Option<String>,
    /// Script-only run command (no thread).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// Owning project.
    pub project_id: String,
    /// Harness + account.
    pub provider: ProviderInstance,
    /// Model selector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Effort value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Permission mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// Machine selection.
    pub machine: ScheduleMachine,
    /// Timing rule.
    pub timing: ScheduleTiming,
    /// IANA time zone for wall-clock rules.
    #[serde(default)]
    pub time_zone: String,
    /// Kept-thread policy.
    #[serde(default)]
    pub thread_policy: ScheduleThreadPolicy,
    /// Delivery to a busy kept thread.
    #[serde(default, skip_serializing_if = "ScheduleDelivery::is_queue")]
    pub delivery: ScheduleDelivery,
    /// Missed-run policy.
    #[serde(default)]
    pub missed: ScheduleMissed,
    /// Enabled on create.
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl ScheduleDelivery {
    #[allow(
        clippy::trivially_copy_pass_by_ref,
        reason = "uniform handler signature"
    )] // serde skip_serializing_if signature
    fn is_queue(&self) -> bool {
        *self == Self::Queue
    }
}

/// A schedule proposed in chat, inert until approved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleProposal {
    /// Thread that proposed it.
    pub thread_id: String,
    /// RFC 3339 proposal time.
    pub proposed_at: String,
    /// Proposal revision.
    pub revision: u32,
    /// Content hash approval must name.
    pub content_hash: String,
    /// Hash the person approved, when approved.
    #[serde(default)]
    pub approved_hash: Option<String>,
}

impl ScheduleProposal {
    /// Whether the current content is approved.
    #[must_use]
    pub fn approved(&self) -> bool {
        !self.content_hash.is_empty()
            && self.approved_hash.as_deref() == Some(self.content_hash.as_str())
    }
}

/// Repository-shared schedule source (`.koko/schedules.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleRepoSource {
    /// Entry key in the file.
    pub key: String,
    /// Entry content hash.
    pub content_hash: String,
    /// Hash approved on this machine.
    #[serde(default)]
    pub approved_hash: Option<String>,
    /// Entry left the file; never runs again.
    #[serde(default)]
    pub retired_at: Option<String>,
    /// Why the entry is invalid, when it is.
    #[serde(default)]
    pub problem: Option<String>,
}

/// Approval state of a repository-shared schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleRepoState {
    /// Never approved here.
    Pending,
    /// Approved content is current.
    Approved,
    /// Approved before, content changed since.
    Changed,
    /// Entry does not parse.
    Invalid,
    /// Entry left the file.
    Retired,
}

impl ScheduleRepoSource {
    /// Whether it may run on this machine.
    #[must_use]
    pub fn approved(&self) -> bool {
        self.retired_at.is_none()
            && !self.content_hash.is_empty()
            && self.approved_hash.as_deref() == Some(self.content_hash.as_str())
    }
    /// Derived approval state.
    #[must_use]
    pub fn state(&self) -> ScheduleRepoState {
        if self.retired_at.is_some() {
            ScheduleRepoState::Retired
        } else if self.approved() {
            ScheduleRepoState::Approved
        } else if self.content_hash.is_empty() {
            ScheduleRepoState::Invalid
        } else if self.approved_hash.is_some() {
            ScheduleRepoState::Changed
        } else {
            ScheduleRepoState::Pending
        }
    }
}

/// Where a kept thread moved to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovedThreadTarget {
    /// Thread it became there.
    pub thread_id: String,
    /// Machine it moved to.
    #[serde(default)]
    pub machine_id: String,
    /// That machine's name when the move started.
    #[serde(default)]
    pub machine_name: String,
}

/// What started a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleRunTrigger {
    /// Due time reached.
    Scheduled,
    /// Missed-run catch-up.
    CatchUp,
    /// Run now.
    Manual,
    /// A trigger this client predates.
    #[serde(other)]
    Unknown,
}

/// How a run ended (or that it is still going).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleRunOutcome {
    /// Starting.
    Starting,
    /// Turn started.
    Started,
    /// Skipped (check, busy, moved...); `reason` says why.
    Skipped,
    /// Finished well.
    Succeeded,
    /// Finished badly.
    Failed,
    /// An outcome this client predates.
    #[serde(other)]
    Unknown,
}

/// One recorded schedule run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleRun {
    /// Run id.
    pub id: String,
    /// Owning schedule.
    pub schedule_id: String,
    /// Due time this run covers.
    #[serde(default)]
    pub due_at: Option<String>,
    /// Occurrences folded into this run.
    #[serde(default = "one_u32")]
    pub occurrences: u32,
    /// What started it.
    pub trigger: ScheduleRunTrigger,
    /// RFC 3339 start.
    pub started_at: String,
    /// Machine it ran on.
    #[serde(default)]
    pub machine_id: String,
    /// That machine's name.
    #[serde(default)]
    pub machine_name: String,
    /// Thread the run used.
    #[serde(default)]
    pub thread_id: Option<String>,
    /// Outcome.
    pub outcome: ScheduleRunOutcome,
    /// Queued behind a running turn.
    #[serde(default)]
    pub queued: bool,
    /// Why it skipped/failed, in words.
    #[serde(default)]
    pub reason: Option<String>,
    /// Late-run wording, when it ran late.
    #[serde(default)]
    pub late_note: Option<String>,
    /// It ran after the machine woke from sleep.
    #[serde(default)]
    pub after_sleep: bool,
    /// RFC 3339 end.
    #[serde(default)]
    pub ended_at: Option<String>,
    /// Bounded pre-run check output.
    #[serde(default)]
    pub check_output: Option<String>,
    /// Bounded script output.
    #[serde(default)]
    pub output: Option<String>,
}

fn one_u32() -> u32 {
    1
}

/// A schedule as listed/stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct Schedule {
    /// Schedule id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Prompt each run sends.
    pub prompt: String,
    /// Pre-run check command.
    #[serde(default)]
    pub pre_run_check: Option<String>,
    /// Script-only command.
    #[serde(default)]
    pub script: Option<String>,
    /// Owning project.
    pub project_id: String,
    /// Harness + account.
    pub provider: ProviderInstance,
    /// Model selector.
    #[serde(default)]
    pub model: Option<String>,
    /// Effort value.
    #[serde(default)]
    pub effort: Option<String>,
    /// Permission mode.
    #[serde(default)]
    pub permission_mode: Option<PermissionMode>,
    /// Machine selection.
    pub machine: ScheduleMachine,
    /// Timing rule.
    pub timing: ScheduleTiming,
    /// IANA time zone.
    #[serde(default)]
    pub time_zone: String,
    /// Kept-thread policy.
    #[serde(default)]
    pub thread_policy: ScheduleThreadPolicy,
    /// Delivery to a busy kept thread.
    #[serde(default)]
    pub delivery: ScheduleDelivery,
    /// Missed-run policy.
    #[serde(default)]
    pub missed: ScheduleMissed,
    /// Enabled (paused schedules keep `enabled` with a reason).
    pub enabled: bool,
    /// Next due time, when one is computed.
    #[serde(default)]
    pub next_run_at: Option<String>,
    /// Kept thread, when the policy keeps one.
    #[serde(default)]
    pub thread_id: Option<String>,
    /// Machine the kept thread lives on.
    #[serde(default)]
    pub thread_machine_id: String,
    /// Most recent run.
    #[serde(default)]
    pub last_run: Option<ScheduleRun>,
    /// RFC 3339 creation.
    #[serde(default)]
    pub created_at: String,
    /// RFC 3339 last update.
    #[serde(default)]
    pub updated_at: String,
    /// Machine whose daemon owns this schedule.
    #[serde(default)]
    pub home_machine_id: String,
    /// Auto-pause reason (e.g. repeated permission blocks).
    #[serde(default)]
    pub paused_reason: Option<String>,
    /// Why the next run is waiting.
    #[serde(default)]
    pub waiting_reason: Option<String>,
    /// Kept thread moved elsewhere.
    #[serde(default)]
    pub moved_thread: Option<MovedThreadTarget>,
    /// Repository-shared source, when shared.
    #[serde(default)]
    pub repo: Option<ScheduleRepoSource>,
    /// Chat proposal state, when proposed.
    #[serde(default)]
    pub proposal: Option<ScheduleProposal>,
    /// Failed runs nobody has seen yet.
    #[serde(default)]
    pub unseen_failed_runs: u32,
}

impl Schedule {
    /// The editable draft of this schedule (for update/move).
    #[must_use]
    pub fn draft(&self) -> ScheduleDraft {
        ScheduleDraft {
            name: self.name.clone(),
            prompt: self.prompt.clone(),
            pre_run_check: self.pre_run_check.clone(),
            script: self.script.clone(),
            project_id: self.project_id.clone(),
            provider: self.provider.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
            permission_mode: self.permission_mode,
            machine: self.machine.clone(),
            timing: self.timing.clone(),
            time_zone: self.time_zone.clone(),
            thread_policy: self.thread_policy,
            delivery: self.delivery,
            missed: self.missed,
            enabled: self.enabled,
        }
    }
}

/// Params of `schedules.list`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SchedulesListParams {
    /// Only this project's schedules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
}

/// A repository schedules file that could not be read whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoScheduleProblem {
    /// Project whose file it is.
    pub project_id: String,
    /// File path.
    pub file: String,
    /// What is wrong.
    pub message: String,
}

/// Result of `schedules.list`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct SchedulesListResult {
    /// Schedules visible to this session.
    #[serde(default)]
    pub schedules: Vec<Schedule>,
    /// Daemon's time zone (editor default).
    #[serde(default)]
    pub time_zone: String,
    /// Shared-schedule file problems.
    #[serde(default)]
    pub repo_problems: Vec<RepoScheduleProblem>,
}

/// Params naming one schedule (`schedules.run`,
/// `schedules.mark_seen`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleRef {
    /// Schedule id.
    pub id: String,
}

/// Params of `schedules.get`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulesGetParams {
    /// Schedule id.
    pub id: String,
    /// Most runs to return.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_limit: Option<u32>,
}

/// Result of `schedules.get`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ScheduleDetail {
    /// The schedule.
    pub schedule: Schedule,
    /// Its runs, newest first.
    #[serde(default)]
    pub runs: Vec<ScheduleRun>,
}

/// Params of `schedules.update`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulesUpdateParams {
    /// Schedule id.
    pub id: String,
    /// Replacement draft.
    pub draft: ScheduleDraft,
}

/// Params of `schedules.set_enabled`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchedulesSetEnabledParams {
    /// Schedule id.
    pub id: String,
    /// Pause (`false`) or resume (`true`).
    pub enabled: bool,
}

/// What deleting a schedule does with its run sessions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleSessionsOnDelete {
    /// Keep run threads.
    #[default]
    Keep,
    /// Archive run threads.
    Archive,
    /// Delete run threads.
    Delete,
    /// A choice this client predates.
    #[serde(other)]
    Unknown,
}

/// Params of `schedules.delete`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulesDeleteParams {
    /// Schedule id.
    pub id: String,
    /// Run-session handling.
    #[serde(default)]
    pub sessions: ScheduleSessionsOnDelete,
}

/// Result of `schedules.delete`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct SchedulesDeleteResult {
    /// Run sessions stopped.
    #[serde(default)]
    pub stopped: u32,
    /// Run sessions archived.
    #[serde(default)]
    pub archived: u32,
    /// Run sessions deleted.
    #[serde(default)]
    pub deleted: u32,
    /// Machines that could not be reached for cleanup.
    #[serde(default)]
    pub unreachable: Vec<String>,
}

/// Params of `schedules.keep_thread`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulesKeepThreadParams {
    /// Schedule id.
    pub id: String,
    /// Thread to keep; absent for a fresh kept thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// Machine that thread lives on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub machine_id: String,
}

/// Params of `schedules.move` (hand to the run machine).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulesMoveParams {
    /// Schedule id.
    pub id: String,
    /// Destination machine id.
    pub machine_id: String,
    /// Edited draft to move with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<ScheduleDraft>,
}

/// Params of `schedules.preview`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulesPreviewParams {
    /// Timing to preview.
    pub timing: ScheduleTiming,
    /// IANA time zone.
    #[serde(default)]
    pub time_zone: String,
    /// How many run times.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
}

/// Result of `schedules.preview`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct SchedulesPreviewResult {
    /// Next run times, RFC 3339.
    #[serde(default)]
    pub times: Vec<String>,
    /// Why the timing is invalid, when it is.
    #[serde(default)]
    pub error: Option<String>,
}

/// Params of `schedules.approve` (names the content hash).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchedulesApproveParams {
    /// Schedule id.
    pub id: String,
    /// Hash being approved; a change stops it again.
    pub content_hash: String,
}

/// Params of `schedules.share`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulesShareParams {
    /// Schedule id.
    pub id: String,
    /// Entry key in the repository file; empty picks one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
}

/// Params of the `schedules.changed` notification.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct SchedulesChangedNotification {
    /// The changed schedule (upsert).
    #[serde(default)]
    pub schedule: Option<Schedule>,
    /// Deleted schedule id.
    #[serde(default)]
    pub deleted_id: Option<String>,
    /// Attention wording (e.g. auto-pause), when raised.
    #[serde(default)]
    pub attention: Option<String>,
}

// ---- notes and tasks (federated: owning-machine routing) ----

/// The `machine` argument that reads every online machine.
pub const MACHINE_ALL: &str = "all";

/// Ids one machine contributed to a merged notes/tasks result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederationSection {
    /// Contributing machine id.
    pub machine_id: String,
    /// Its name.
    pub machine_name: String,
    /// This machine's own section.
    #[serde(default)]
    pub is_self: bool,
    /// Note/task ids it contributed, in its order.
    #[serde(default)]
    pub ids: Vec<String>,
}

/// Why a machine was skipped in a federated read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FederationSkipReason {
    /// Offline.
    Offline,
    /// Paused.
    Paused,
    /// No federated reads on that daemon.
    Unsupported,
    /// Machine tools not allowed for this machine.
    Refused,
    /// No answer within the budget.
    TimedOut,
    /// Answered with an error.
    Failed,
    /// A reason this client predates.
    #[serde(other)]
    Unknown,
}

/// One skipped machine in a federated read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederationSkipped {
    /// Machine id.
    pub machine_id: String,
    /// Its name.
    pub machine_name: String,
    /// Why it was skipped.
    pub reason: FederationSkipReason,
}

/// How a merged result was put together; absent single-machine.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Federation {
    /// This machine first, then others by name.
    #[serde(default)]
    pub sections: Vec<FederationSection>,
    /// Machines not included.
    #[serde(default)]
    pub skipped: Vec<FederationSkipped>,
    /// Ready-to-show footer, e.g. "x offline; its notes are not
    /// included".
    #[serde(default)]
    pub footer: Option<String>,
}

/// Where a note lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteScope {
    /// Everywhere.
    Global,
    /// One project.
    Project,
    /// One thread.
    Thread,
    /// A scope this client predates.
    #[serde(other)]
    Unknown,
}

/// Checklist progress inside a note body.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteChecklist {
    /// Checked items.
    #[serde(default)]
    pub done: u32,
    /// Total items.
    #[serde(default)]
    pub total: u32,
}

/// Special project-note roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectNoteRole {
    /// Project brief.
    Brief,
    /// Setup notes.
    Setup,
    /// A role this client predates.
    #[serde(other)]
    Unknown,
}

/// Note category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteCategory {
    /// A preference.
    Preference,
    /// A decision (history).
    Decision,
    /// A convention.
    Convention,
    /// A gotcha (history).
    Gotcha,
    /// A category this client predates.
    #[serde(other)]
    Unknown,
}

/// A note claim flagged stale against a path/commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaleInfo {
    /// Path the claim is about.
    pub path: String,
    /// Commit it was checked against.
    pub commit: String,
}

/// One note row (pinned galleries list these).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct NoteSummary {
    /// Note id.
    pub id: String,
    /// Scope.
    pub scope: NoteScope,
    /// Owning project (project/thread scope).
    #[serde(default)]
    pub project_id: Option<String>,
    /// Owning thread (thread scope).
    #[serde(default)]
    pub thread_id: Option<String>,
    /// Title.
    pub title: String,
    /// Body preview.
    #[serde(default)]
    pub preview: String,
    /// Checklist progress.
    #[serde(default)]
    pub checklist: NoteChecklist,
    /// Pinned (gallery).
    #[serde(default)]
    pub pinned: bool,
    /// Revision for guarded updates.
    #[serde(default)]
    pub revision: i64,
    /// RFC 3339 creation.
    #[serde(default)]
    pub created_at: String,
    /// RFC 3339 last update.
    #[serde(default)]
    pub updated_at: String,
    /// Soft-deleted since (Recently deleted, 30 days).
    #[serde(default)]
    pub deleted_at: Option<String>,
    /// Where it came from.
    #[serde(default)]
    pub origin: Option<String>,
    /// Thread that created it.
    #[serde(default)]
    pub created_by_thread: Option<String>,
    /// Brief/setup role for project notes.
    #[serde(default)]
    pub project_role: Option<ProjectNoteRole>,
    /// Category.
    #[serde(default)]
    pub category: Option<NoteCategory>,
    /// Stale-claim flag.
    #[serde(default)]
    pub stale: Option<StaleInfo>,
    /// No date could be derived.
    #[serde(default)]
    pub undated: bool,
}

/// A note with its body (summary flattened on the wire).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// Summary fields.
    #[serde(flatten)]
    pub summary: NoteSummary,
    /// Markdown body.
    #[serde(default)]
    pub body: String,
}

/// Params of `notes.list` / `tasks.items.list`: optional machine
/// (`"all"`, a name, or an id); absent is this machine only.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FederatedListParams {
    /// Machine selector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
}

/// Result of `notes.list`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct NotesListResult {
    /// Notes.
    #[serde(default)]
    pub notes: Vec<NoteSummary>,
    /// History notes reach back to this time.
    #[serde(default)]
    pub history_since: Option<String>,
    /// Federation provenance, when merged.
    #[serde(default)]
    pub federation: Option<Federation>,
}

/// Params of `notes.get` (by id or by thread).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NotesGetParams {
    /// Note id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Thread whose note to read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

/// Result of `notes.get`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct NotesGetResult {
    /// The note, when it exists.
    #[serde(default)]
    pub note: Option<Note>,
}

/// Params of `notes.create`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotesCreateParams {
    /// Scope.
    pub scope: NoteScope,
    /// Owning project (project scope).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Markdown body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Brief/setup role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_role: Option<ProjectNoteRole>,
    /// Category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<NoteCategory>,
}

/// Params of `notes.update` (revision-guarded).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotesUpdateParams {
    /// Note id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Thread whose note to update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// Revision the edit started from.
    pub expected_revision: i64,
    /// New title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// New body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// New category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<NoteCategory>,
    /// Clear the category.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clear_category: bool,
}

/// Params of `notes.pin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesPinParams {
    /// Note id.
    pub id: String,
    /// Pin or unpin.
    pub pinned: bool,
}

/// Params of `notes.move`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotesMoveParams {
    /// Note id.
    pub id: String,
    /// Destination scope.
    pub scope: NoteScope,
    /// Destination project (project scope).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
}

/// Params naming one note (`notes.delete`/`restore`/`purge`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesIdParams {
    /// Note id.
    pub id: String,
}

/// Params of `notes.search`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotesSearchParams {
    /// Search text.
    pub query: String,
    /// Most hits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// Machine selector (`"all"`/name/id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
}

/// One `notes.search` hit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSearchHit {
    /// Note id.
    pub id: String,
    /// Matching excerpt.
    pub snippet: String,
}

/// Result of `notes.search`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct NotesSearchResult {
    /// Hits.
    #[serde(default)]
    pub results: Vec<NoteSearchHit>,
    /// Federation provenance, when merged.
    #[serde(default)]
    pub federation: Option<Federation>,
}

/// Stale notes needed before the tidy offer shows.
pub const NOTES_TIDY_THRESHOLD: u32 = 5;
/// Days a tidy-offer snooze lasts.
pub const NOTES_TIDY_SNOOZE_DAYS: i64 = 7;

/// Params of the `notes.tidy_*` calls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesTidyParams {
    /// Project whose notes may be stale.
    pub project_id: String,
}

/// Result of `notes.tidy_offer` / `notes.tidy_snooze`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct TidyOffer {
    /// Stale note ids.
    #[serde(default)]
    pub stale: Vec<String>,
    /// Offer the tidy now.
    #[serde(default)]
    pub offer: bool,
    /// Offer snoozed until this RFC 3339 time.
    #[serde(default)]
    pub snoozed_until: Option<String>,
}

/// Result of `notes.tidy_start`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NotesTidyStartResult {
    /// Coordinator thread asked.
    pub thread_id: String,
    /// Notes handed over.
    pub notes: u32,
}

/// Params of the `notes.changed` notification.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct NotesChangedNotification {
    /// Changed note (upsert).
    #[serde(default)]
    pub note: Option<NoteSummary>,
    /// Purged note id.
    #[serde(default)]
    pub purged_id: Option<String>,
}

/// Where a task lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskScope {
    /// Everywhere.
    Global,
    /// One project.
    Project,
    /// A scope this client predates.
    #[serde(other)]
    Unknown,
}

/// Task board status. `running`/`needs_review` are daemon-set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    /// Captured, not triaged.
    Inbox,
    /// Ready to send.
    Todo,
    /// A run is live.
    Running,
    /// A run finished and wants review.
    NeedsReview,
    /// Done.
    Done,
    /// Canceled.
    Canceled,
    /// A status this client predates.
    #[serde(other)]
    Unknown,
}

impl TaskStatus {
    /// Wire string.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Todo => "todo",
            Self::Running => "running",
            Self::NeedsReview => "needs_review",
            Self::Done => "done",
            Self::Canceled => "canceled",
            Self::Unknown => "unknown",
        }
    }
    /// Whether the person may set this status directly.
    #[must_use]
    pub fn is_user_settable(self) -> bool {
        matches!(self, Self::Inbox | Self::Todo | Self::Done | Self::Canceled)
    }
}

/// State of one task run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskRunState {
    /// Turn running.
    Running,
    /// Waiting on the person.
    Waiting,
    /// Finished well.
    Completed,
    /// Finished badly.
    Failed,
    /// Interrupted.
    Interrupted,
    /// A state this client predates.
    #[serde(other)]
    Unknown,
}

impl TaskRunState {
    /// Whether the run is still live.
    #[must_use]
    pub fn is_live(self) -> bool {
        matches!(self, Self::Running | Self::Waiting)
    }
}

/// Diff size of a task run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRunDiff {
    /// Lines added.
    #[serde(default)]
    pub added: u32,
    /// Lines removed.
    #[serde(default)]
    pub removed: u32,
    /// Files changed.
    #[serde(default)]
    pub files: u32,
}

/// A note a task run touched, at a revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRunNote {
    /// Note id.
    pub note_id: String,
    /// Revision after the run.
    pub revision: i64,
}

/// One run of a task in a thread.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskRun {
    /// Thread the run used.
    pub thread_id: String,
    /// Run number for this task.
    pub number: u32,
    /// Harness + account.
    pub provider: ProviderInstance,
    /// Model selector.
    #[serde(default)]
    pub model: Option<String>,
    /// RFC 3339 start.
    pub started_at: String,
    /// RFC 3339 end.
    #[serde(default)]
    pub ended_at: Option<String>,
    /// Run state.
    pub state: TaskRunState,
    /// Current activity wording.
    #[serde(default)]
    pub activity: Option<String>,
    /// Diff size, when finished.
    #[serde(default)]
    pub diff: Option<TaskRunDiff>,
    /// Notes touched.
    #[serde(default)]
    pub notes: Vec<TaskRunNote>,
}

/// One user task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskItem {
    /// Task id.
    pub id: String,
    /// Human key, e.g. `ADE-12`.
    pub key: String,
    /// Scope.
    pub scope: TaskScope,
    /// Owning project (project scope).
    #[serde(default)]
    pub project_id: Option<String>,
    /// Title.
    pub title: String,
    /// Body.
    #[serde(default)]
    pub body: String,
    /// Board status.
    pub status: TaskStatus,
    /// Priority (daemon-bounded byte).
    #[serde(default)]
    pub priority: u8,
    /// Board rank within its column.
    #[serde(default)]
    pub rank: f64,
    /// Attached notes.
    #[serde(default)]
    pub note_ids: Vec<String>,
    /// Note it was captured from.
    #[serde(default)]
    pub source_note_id: Option<String>,
    /// Follow-up waiting to send.
    #[serde(default)]
    pub pending_followup: Option<String>,
    /// Runs, oldest first.
    #[serde(default)]
    pub runs: Vec<TaskRun>,
    /// Revision for guarded updates.
    #[serde(default)]
    pub revision: i64,
    /// RFC 3339 creation.
    #[serde(default)]
    pub created_at: String,
    /// RFC 3339 last update.
    #[serde(default)]
    pub updated_at: String,
    /// RFC 3339 last status change.
    #[serde(default)]
    pub status_changed_at: String,
    /// Thread that created it.
    #[serde(default)]
    pub created_by_thread: Option<String>,
}

/// Result of `tasks.items.list`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct TaskItemsListResult {
    /// Tasks.
    #[serde(default)]
    pub tasks: Vec<TaskItem>,
    /// Federation provenance, when merged.
    #[serde(default)]
    pub federation: Option<Federation>,
}

/// Params of `tasks.items.get` (by id or key).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TaskItemsGetParams {
    /// Task id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Human key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// Result of `tasks.items.get`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct TaskItemsGetResult {
    /// The task, when it exists.
    #[serde(default)]
    pub task: Option<TaskItem>,
}

/// Note line a task was captured from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskItemSource {
    /// Source note id.
    pub note_id: String,
    /// The checklist line text.
    pub line_text: String,
}

/// Params of `tasks.items.create`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskItemsCreateParams {
    /// Scope.
    pub scope: TaskScope,
    /// Owning project (project scope).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Title.
    pub title: String,
    /// Body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Initial status (user-settable only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<TaskStatus>,
    /// Priority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<u8>,
    /// Attached notes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_ids: Option<Vec<String>>,
    /// Capture source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<TaskItemSource>,
}

/// Params of `tasks.items.update`. `before_id` reorders.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskItemsUpdateParams {
    /// Task id.
    pub id: String,
    /// Revision the edit started from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<i64>,
    /// New title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// New body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// New status (user-settable only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<TaskStatus>,
    /// New priority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<u8>,
    /// New scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<TaskScope>,
    /// New project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Attached notes, replaced whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_ids: Option<Vec<String>>,
    /// Pending follow-up text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_followup: Option<String>,
    /// Rank before this task (reorder).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_id: Option<String>,
}

/// Params naming one task (`tasks.items.delete`/`restore`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskItemsIdParams {
    /// Task id.
    pub id: String,
}

/// Params of `tasks.items.send`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskItemsSendParams {
    /// Task id.
    pub id: String,
    /// Harness + account.
    pub provider: ProviderInstance,
    /// Model selector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Effort value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Permission mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// Run in a worktree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_worktree: Option<bool>,
    /// Branch to start from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_branch: Option<String>,
    /// Project override (global tasks).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Prompt override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Attached notes override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_ids: Option<Vec<String>>,
    /// Existing thread to send into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// Client message id (idempotence).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
}

/// Result of `tasks.items.send`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TaskItemsSendResult {
    /// The task after sending.
    pub task: TaskItem,
    /// Thread the run started in.
    pub thread_id: String,
}

/// How a batch send groups tasks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskBatchMode {
    /// One thread per task.
    #[default]
    Separate,
    /// All tasks in one thread.
    Combined,
    /// A mode this client predates.
    #[serde(other)]
    Unknown,
}

/// Params of `tasks.items.send_batch`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskItemsSendBatchParams {
    /// Task ids.
    pub ids: Vec<String>,
    /// Grouping.
    #[serde(default)]
    pub mode: TaskBatchMode,
    /// Harness + account.
    pub provider: ProviderInstance,
    /// Model selector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Effort value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Permission mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// Run in worktrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_worktree: Option<bool>,
    /// Branch to start from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_branch: Option<String>,
    /// Project override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Prompt override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Attached notes override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_ids: Option<Vec<String>>,
}

/// One started task in a batch result.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TaskBatchStarted {
    /// The task.
    pub task: TaskItem,
    /// Thread it started in.
    pub thread_id: String,
}

/// One skipped task in a batch result.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TaskBatchSkipped {
    /// Task id.
    pub id: String,
    /// Why it was skipped.
    pub reason: String,
}

/// Result of `tasks.items.send_batch`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct TaskItemsSendBatchResult {
    /// Started tasks.
    #[serde(default)]
    pub started: Vec<TaskBatchStarted>,
    /// Skipped tasks with reasons.
    #[serde(default)]
    pub skipped: Vec<TaskBatchSkipped>,
}

/// Params of `tasks.items.followup`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskItemsFollowupParams {
    /// Task id.
    pub id: String,
    /// Follow-up text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// Result of `tasks.items.followup`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TaskItemsFollowupResult {
    /// The task after the follow-up.
    pub task: TaskItem,
    /// Thread it was sent to, when a run is live.
    #[serde(default)]
    pub sent_to: Option<String>,
}

/// Params of the `tasks.items.changed` notification.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct TaskItemsChangedNotification {
    /// Changed task (upsert).
    #[serde(default)]
    pub task: Option<TaskItem>,
    /// Deleted task id.
    #[serde(default)]
    pub deleted_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn project_detail_decodes_group_and_roots_and_defaults() {
        let p: ProjectDetail = serde_json::from_value(json!({
            "id": "p1", "name": "Group", "path": "/g", "is_git": false,
            "kind": "group",
            "members": [{"path": "api", "name": "api", "status": "ok"}],
            "roots": [{"id": "r1", "alias": "docs", "path": "/docs",
                       "is_git": true, "access": "read_write", "status": "ok"}],
            "roots_revision": 3, "future_field": {"x": 1}
        }))
        .unwrap();
        assert_eq!(p.kind, ProjectKind::Group);
        assert_eq!(p.members[0].status, MemberStatus::Ok);
        assert_eq!(p.roots[0].access, RootAccess::ReadWrite);
        assert_eq!(p.roots_revision, 3);
        assert!(p.worktree_seed, "seed defaults on like main");

        let old: ProjectDetail =
            serde_json::from_value(json!({"id": "p0", "name": "Old"})).unwrap();
        assert_eq!(old.kind, ProjectKind::Single);
        assert!(old.roots.is_empty() && old.members.is_empty());
    }

    #[test]
    #[allow(
        clippy::option_option,
        reason = "absent vs explicitly null on the wire"
    )] // absent vs null vs value is the wire contract
    fn present_or_null_distinguishes_absent_from_clear() {
        let absent: ProjectsUpdateParams =
            serde_json::from_value(json!({"project_id": "p1"})).unwrap();
        assert_eq!(absent.worktrees_default, None);
        let clear: ProjectsUpdateParams =
            serde_json::from_value(json!({"project_id": "p1", "worktrees_default": null})).unwrap();
        assert_eq!(clear.worktrees_default, Some(None));
        // And back: Some(None) encodes as explicit null, None omits.
        let wire = serde_json::to_value(&clear).unwrap();
        assert_eq!(wire["worktrees_default"], Value::Null);
        let wire = serde_json::to_value(&absent).unwrap();
        assert!(wire.get("worktrees_default").is_none());

        let mut wake = ThreadsUpdateOrgParams::new("t1");
        wake.snoozed_until = Some(None);
        let wire = serde_json::to_value(&wake).unwrap();
        assert_eq!(wire["snoozed_until"], Value::Null);
        assert!(wire.get("settle").is_none(), "false flags stay off wire");
    }

    #[test]
    fn thread_org_decodes_tags_snooze_side_chat() {
        let org: ThreadOrg = serde_json::from_value(json!({
            "id": "t1", "tags": ["urgent"], "snoozed_indefinitely": true,
            "forked_from": {"thread_id": "t0", "side_chat": true},
            "roots": [{"root_id": "r1", "alias": "docs",
                       "source_path": "/docs", "effective_path": "/wt/docs",
                       "access": "read_only"}]
        }))
        .unwrap();
        assert!(org.is_side_chat());
        assert!(org.has_snooze());
        assert_eq!(org.roots[0].access, RootAccess::ReadOnly);
        let plain: ThreadOrg = serde_json::from_value(json!({"id": "t2"})).unwrap();
        assert!(!plain.is_side_chat() && !plain.has_snooze());
    }

    #[test]
    fn tags_normalize_like_the_daemon() {
        let tags = vec![
            " urgent ".to_string(),
            "Urgent".to_string(),
            String::new(),
            "waiting  on review".to_string(),
        ];
        assert_eq!(
            normalize_thread_tags(&tags),
            ["urgent", "waiting on review"]
        );
        assert_eq!(
            normalize_thread_tags(&["x".repeat(40)]),
            ["x".repeat(MAX_THREAD_TAG_CHARS)]
        );
        let many: Vec<String> = (0..20).map(|i| format!("t{i}")).collect();
        assert_eq!(normalize_thread_tags(&many).len(), MAX_THREAD_TAGS);
    }

    #[test]
    fn schedule_timing_tagged_and_unknown_tolerated() {
        let daily: ScheduleTiming =
            serde_json::from_value(json!({"kind": "daily", "time": "09:00"})).unwrap();
        assert_eq!(
            daily,
            ScheduleTiming::Daily {
                time: "09:00".to_string()
            }
        );
        let weekly = ScheduleTiming::Weekly {
            days: vec![1, 3],
            time: "08:30".to_string(),
        };
        assert_eq!(
            serde_json::to_value(&weekly).unwrap(),
            json!({"kind": "weekly", "days": [1, 3], "time": "08:30"})
        );
        // A future timing kind must not break listing old clients.
        let future: ScheduleTiming =
            serde_json::from_value(json!({"kind": "moon_phase", "phase": "full"})).unwrap();
        assert_eq!(future, ScheduleTiming::Unknown);
        let machine: ScheduleMachine =
            serde_json::from_value(json!({"kind": "fixed", "machine_id": "m1", "name": "Desk"}))
                .unwrap();
        assert!(matches!(machine, ScheduleMachine::Fixed { .. }));
    }

    #[test]
    fn schedule_list_and_repo_states() {
        let list: SchedulesListResult = serde_json::from_value(json!({
            "schedules": [{
                "id": "s1", "name": "Nightly", "prompt": "check",
                "project_id": "p1",
                "provider": {"kind": "codex", "instance": "default"},
                "machine": {"kind": "home"},
                "timing": {"kind": "cron", "expr": "0 9 * * 1"},
                "time_zone": "Asia/Jakarta", "enabled": true,
                "repo": {"key": "nightly", "content_hash": "abc"}
            }],
            "time_zone": "Asia/Jakarta"
        }))
        .unwrap();
        let s = &list.schedules[0];
        assert_eq!(s.repo.as_ref().unwrap().state(), ScheduleRepoState::Pending);
        assert_eq!(s.draft().name, "Nightly");
        assert_eq!(s.thread_policy, ScheduleThreadPolicy::NewEach);
    }

    #[test]
    fn notes_tasks_and_federation_decode() {
        let notes: NotesListResult = serde_json::from_value(json!({
            "notes": [{"id": "n1", "scope": "project", "project_id": "p1",
                       "title": "Brief", "preview": "hi", "pinned": true,
                       "revision": 2, "checklist": {"done": 1, "total": 3}}],
            "federation": {"sections": [], "skipped": [
                {"machine_id": "m2", "machine_name": "Laptop", "reason": "offline"}],
                "footer": "Laptop offline"}
        }))
        .unwrap();
        assert!(notes.notes[0].pinned);
        assert_eq!(
            notes.federation.unwrap().skipped[0].reason,
            FederationSkipReason::Offline
        );

        let note: Note = serde_json::from_value(json!({
            "id": "n1", "scope": "global", "title": "T", "preview": "",
            "body": "# hi"
        }))
        .unwrap();
        assert_eq!(note.body, "# hi");
        assert_eq!(note.summary.title, "T");

        let tasks: TaskItemsListResult = serde_json::from_value(json!({
            "tasks": [{"id": "k1", "key": "ADE-1", "scope": "project",
                       "title": "Do", "status": "needs_review", "rank": 1.5,
                       "runs": []}]
        }))
        .unwrap();
        assert_eq!(tasks.tasks[0].status, TaskStatus::NeedsReview);
        assert!(!tasks.tasks[0].status.is_user_settable());
    }

    #[test]
    fn search_find_and_git_log_decode_with_defaults() {
        let params = HistorySearchParams {
            all_projects: true,
            archived_only: true,
            ..Default::default()
        };
        let wire = serde_json::to_value(&params).unwrap();
        assert_eq!(wire["limit"], THREAD_SEARCH_DEFAULT_LIMIT);
        assert_eq!(wire["archived_only"], true);

        let find: ThreadsFindResult = serde_json::from_value(json!({
            "hits": [{"seq": 7, "part": "tool_output", "item_id": "c1",
                      "offset": 3, "length": 4, "snippet": "..hit.."}],
            "truncated": true, "total": 900, "through_seq": 42
        }))
        .unwrap();
        assert_eq!(find.hits[0].part, ThreadFindPart::ToolOutput);
        assert_eq!(find.total, Some(900));

        let log: GitLogResult = serde_json::from_value(json!({
            "commits": [{"hash": "abc", "subject": "s", "lane": 1,
                         "incoming": [0, 1], "through": [0],
                         "outgoing": [1], "lane_count": 2, "is_head": true}],
            "branch": "main", "has_more": true
        }))
        .unwrap();
        assert_eq!(log.commits[0].lane_count, 2);
        assert!(log.has_more);
    }

    #[test]
    fn unknown_enum_values_decode_as_unknown() {
        let status: TaskStatus = serde_json::from_value(json!("blocked")).unwrap();
        assert_eq!(status, TaskStatus::Unknown);
        let access: RootAccess = serde_json::from_value(json!("admin")).unwrap();
        assert_eq!(access, RootAccess::Unknown);
        assert_eq!(
            access.narrowest(RootAccess::ReadWrite),
            RootAccess::ReadOnly
        );
    }
}
