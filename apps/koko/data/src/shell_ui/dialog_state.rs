//! Toast, menu, rename/confirm, hand-off, worktree, and archived dialog state.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

/// What a toast's action button does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastAction {
    /// No button.
    None,
    /// Open the toast's thread (`Open thread`).
    OpenThread,
    /// Un-archive the thread (`Undo`).
    UndoArchive {
        /// Thread to un-archive.
        thread_id: String,
    },
    /// Move a project back to its previous space (`Undo`).
    UndoSpaceMove {
        /// Project to move back.
        project_id: String,
        /// Space it came from (`None` = default space).
        space_id: Option<String>,
    },
}

/// Toast families (drives icon, lifetime and gating).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    /// A turn finished.
    Done,
    /// A turn failed.
    Failed,
    /// An account wait ended.
    Resumed,
    /// An approval waits (sticky).
    Approval,
    /// A question waits (sticky).
    Question,
    /// A thread was archived (Undo).
    Archived,
    /// The agent was released (`/reconnect`).
    Released,
    /// A pull request opened.
    PullRequest,
    /// A project moved between spaces (Undo).
    SpaceMove,
    /// A settings save landed or failed (passthrough).
    Settings,
    /// A generic local notice.
    Notice,
}

impl ToastKind {
    /// Stable kind id for the Contract.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Resumed => "resumed",
            Self::Approval => "approval",
            Self::Question => "question",
            Self::Archived => "archived",
            Self::Released => "released",
            Self::PullRequest => "pull-request",
            Self::SpaceMove => "space-move",
            Self::Settings => "settings",
            Self::Notice => "notice",
        }
    }

    /// Agent toasts obey the daemon `notifications` gate and the
    /// focused-window suppression; local feedback toasts do not.
    #[must_use]
    pub fn is_agent(self) -> bool {
        matches!(
            self,
            Self::Done | Self::Failed | Self::Resumed | Self::Approval | Self::Question
        )
    }

    /// Sticky kinds stay until answered or the thread is viewed.
    #[must_use]
    pub fn is_sticky(self) -> bool {
        matches!(self, Self::Approval | Self::Question)
    }
}

/// One toast in the bottom-right stack.
#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    /// Client toast id.
    pub id: u64,
    /// Family.
    pub kind: ToastKind,
    /// Title line (thread title for agent toasts).
    pub title: String,
    /// Body line.
    pub body: String,
    /// Owning thread, when one applies.
    pub thread_id: Option<String>,
    /// Action button.
    pub action: ToastAction,
    /// Monotonic creation time (ms).
    pub created_ms: f64,
    /// Lifetime in ms; `None` = sticky.
    pub ttl_ms: Option<f64>,
    /// Post through the OS notification path too (window away).
    pub os_post: bool,
}

impl Toast {
    /// The action button label, when the toast has one.
    #[must_use]
    pub fn action_label(&self) -> &'static str {
        match self.action {
            ToastAction::None => "",
            ToastAction::OpenThread => "Open thread",
            ToastAction::UndoArchive { .. } | ToastAction::UndoSpaceMove { .. } => "Undo",
        }
    }
}

/// An OS notification the platform layer should post (the native
/// path is platform work; the shell only records the intent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsNotice {
    /// Grouping thread id.
    pub thread_id: String,
    /// Notification title.
    pub title: String,
    /// Notification body.
    pub body: String,
}

/// Which menu is open and what it anchors to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenMenu {
    /// Sidebar thread-row menu (`thread-menu`).
    Thread {
        /// Thread id.
        thread_id: String,
    },
    /// Titlebar thread-actions menu (`thread-actions`).
    Titlebar {
        /// Thread id.
        thread_id: String,
    },
    /// Project menu (`project-menu`).
    Project {
        /// Project id.
        project_id: String,
    },
    /// Child-row menu (`child-menu`).
    Child {
        /// Child thread id.
        child_id: String,
    },
    /// Bell menu (`bell-menu`).
    Bell,
    /// Machine filter menu (`machine-filter`).
    Machine,
    /// App menu (`app-menu`).
    App,
    /// Hand-off menu (`handoff-menu`).
    Handoff {
        /// Source thread id.
        thread_id: String,
    },
}

impl OpenMenu {
    /// The anchor id the Contract positions the menu against.
    #[must_use]
    pub fn anchor_id(&self) -> String {
        match self {
            Self::Thread { thread_id } => format!("thread-{thread_id}"),
            Self::Titlebar { thread_id } => format!("titlebar-{thread_id}"),
            Self::Project { project_id } => format!("project-{project_id}"),
            Self::Child { child_id } => format!("child-{child_id}"),
            Self::Bell => "sidebar-bell".to_string(),
            Self::Machine => "machine-row".to_string(),
            Self::App => "app-menu-button".to_string(),
            Self::Handoff { thread_id } => format!("handoff-{thread_id}"),
        }
    }
}

/// Inline rename in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameState {
    /// `thread` or `project`.
    pub kind: &'static str,
    /// Renamed id.
    pub id: String,
    /// Editor text.
    pub text: String,
}

/// A confirmation dialog stands in front of an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirm {
    /// Remove a delegated child's worktree (dock Agents).
    RemoveChildWorktree {
        /// Child thread id.
        child_id: String,
        /// Child title for the copy.
        title: String,
    },
    /// Reset the Coordinator's project overrides.
    ResetCoordinator {
        /// Project id.
        project_id: String,
    },
    /// Redo the Coordinator setup interview.
    RedoSetup {
        /// Project id.
        project_id: String,
    },
    /// Merge a pull request (PR card / dock).
    MergePr {
        /// Project id.
        project_id: String,
        /// PR number.
        number: u64,
    },
}

impl Confirm {
    /// Dialog title.
    #[must_use]
    pub fn title(&self) -> &'static str {
        match self {
            Self::RemoveChildWorktree { .. } => "Remove this worktree?",
            Self::ResetCoordinator { .. } => "Reset Coordinator settings?",
            Self::RedoSetup { .. } => "Redo Coordinator setup?",
            Self::MergePr { .. } => "Merge pull request?",
        }
    }

    /// Dialog description.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            Self::RemoveChildWorktree { title, .. } => format!(
                "{title} left its worktree on disk because it has unmerged changes. Removing it deletes those files from this computer. The branch is deleted only if already merged."
            ),
            Self::ResetCoordinator { .. } => {
                "This project's Coordinator settings go back to the defaults.".to_string()
            }
            Self::RedoSetup { .. } => {
                "The Coordinator asks its setup questions again and proposes a new brief."
                    .to_string()
            }
            Self::MergePr { number, .. } => {
                format!("Pull request #{number} merges into its base branch.")
            }
        }
    }

    /// Confirm button label.
    #[must_use]
    pub fn confirm_label(&self) -> &'static str {
        match self {
            Self::RemoveChildWorktree { .. } => "Remove worktree",
            Self::ResetCoordinator { .. } => "Reset settings",
            Self::RedoSetup { .. } => "Redo setup",
            Self::MergePr { .. } => "Merge",
        }
    }

    /// Reference test id.
    #[must_use]
    pub fn test_id(&self) -> &'static str {
        match self {
            Self::RemoveChildWorktree { .. } => "dock-remove-worktree",
            Self::ResetCoordinator { .. } => "coordinator-reset-confirm",
            Self::RedoSetup { .. } => "coordinator-redo-confirm",
            Self::MergePr { .. } => "pr-merge-confirm",
        }
    }
}

/// The hand-off dialog (`handoff-dialog`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffUi {
    /// Source thread id.
    pub thread_id: String,
    /// A seeded create is in flight.
    pub sending: bool,
    /// Last failure line.
    pub error: String,
}

/// The new-space name entry (project menu → New space…).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSpaceUi {
    /// Project to move into the new space ("" = none).
    pub project_id: String,
    /// Typed name.
    pub name: String,
    /// A create is in flight.
    pub sending: bool,
    /// Space being renamed instead of created.
    pub rename_space_id: Option<String>,
}

/// `threads.worktree.inspect` result, decoded tolerantly.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorktreeInspection {
    /// Worktree path.
    pub path: String,
    /// Branch name.
    pub branch: String,
    /// The folder still exists.
    pub exists: bool,
    /// No tracked/untracked changes.
    pub clean: bool,
    /// The branch is merged into the project checkout.
    pub merged: bool,
    /// Ignored files left behind.
    pub ignored_files: u64,
    /// Removal blockers.
    pub blockers: Vec<String>,
    /// Eligible for automatic cleanup.
    pub eligible: bool,
}

impl WorktreeInspection {
    /// Decodes an inspect/remove result.
    #[must_use]
    pub fn from_json(result: &Json) -> Self {
        Self {
            // Path/branch render and compare verbatim; blank
            // or repeated blockers would disable removal with
            // reasons naming nothing, twice.
            path: json_str(result, "path").trim().to_string(),
            branch: json_str(result, "branch").trim().to_string(),
            exists: result
                .get("exists")
                .and_then(Json::as_bool)
                .unwrap_or(false),
            clean: result.get("clean").and_then(Json::as_bool).unwrap_or(false),
            merged: result
                .get("merged")
                .and_then(Json::as_bool)
                .unwrap_or(false),
            ignored_files: result
                .get("ignored_files")
                .and_then(Json::as_u64)
                .unwrap_or(0),
            // A present-but-unreadable blockers field names
            // blockers this build cannot read; defaulting
            // to none would enable removal past them.
            blockers: match result.get("blockers") {
                None => Vec::new(),
                Some(Json::Array(items)) => {
                    let mut seen = std::collections::HashSet::new();
                    items
                        .iter()
                        .filter_map(|item| item.as_str().and_then(crate::canonical_id))
                        .filter(|blocker| seen.insert(blocker.clone()))
                        .collect()
                }
                Some(_) => vec!["Removal blockers could not be read.".to_string()],
            },
            eligible: result
                .get("eligible")
                .and_then(Json::as_bool)
                .unwrap_or(false),
        }
    }

    /// Removal needs the force checkbox (dirty or unmerged).
    #[must_use]
    pub fn unsafe_to_remove(&self) -> bool {
        self.exists && (!self.clean || !self.merged)
    }
}

/// Whether a project-space move announces itself with a toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveAnnouncement {
    /// Show the moved-to toast with Undo.
    Announce,
    /// Move silently (undo/restore paths).
    Silent,
}

/// Whether worktree removal overrides the unsafe-to-remove guard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemovalForce {
    /// Remove even when unclean or unmerged.
    Force,
    /// Respect the unsafe-to-remove guard.
    Guarded,
}

/// Whether a worktree removal is already in flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeBusy {
    /// A removal is running; the button disables.
    Busy,
    /// No removal in flight.
    Idle,
}

/// Whether the worktree dialog's remove button is enabled.
#[must_use]
pub fn worktree_remove_enabled(
    inspection: Option<&WorktreeInspection>,
    force: RemovalForce,
    busy: WorktreeBusy,
) -> bool {
    match inspection {
        Some(found) => {
            busy == WorktreeBusy::Idle
                && found.exists
                && found.blockers.is_empty()
                && (!found.unsafe_to_remove() || force == RemovalForce::Force)
        }
        None => false,
    }
}

/// The worktree cleanup dialog (`worktree-cleanup`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeUi {
    /// Thread whose worktree is inspected.
    pub thread_id: String,
    /// Latest inspection.
    pub inspection: Option<WorktreeInspection>,
    /// Last failure line.
    pub error: String,
    /// An inspect/remove call is in flight.
    pub busy: bool,
    /// "Remove the folder anyway" is checked.
    pub force: bool,
    /// "Delete the merged branch" is checked.
    pub delete_branch: bool,
}

pub(crate) fn json_str(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string()
}

pub(crate) fn json_opt_str(value: &Json, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .map(str::to_string)
        .filter(|text| !text.is_empty())
}

/// One archived-dialog row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedRow {
    /// Thread id.
    pub id: String,
    /// Thread title.
    pub title: String,
    /// Snippet, or `Title match`.
    pub detail: String,
    /// Owning project name (all-projects scope).
    pub project_name: String,
    /// RFC 3339 last update (relative label source).
    pub updated_at: String,
}

/// The archived dialog (`archived-dialog`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct ArchivedUi {
    /// The dialog is open.
    pub open: bool,
    /// Project the dialog opened from (scope anchor).
    pub project_id: Option<String>,
    /// Search text.
    pub query: String,
    /// All-projects scope (vs This project).
    pub scope_all: bool,
    /// Date range id: `all`, `7`, `30` or `90` (days).
    pub date_range: String,
    /// The Changed files switch.
    pub has_changes: bool,
    /// Filtered rows.
    pub rows: Vec<ArchivedRow>,
    /// Highlighted row index.
    pub selected: usize,
    /// A search is in flight.
    pub loading: bool,
    /// More pages exist.
    pub has_more: bool,
    /// Next-page cursor.
    pub cursor: Option<String>,
    /// Last failure line.
    pub error: String,
}

impl ArchivedUi {
    /// The result line (`3 results`, `Searching…`, `· more available`).
    #[must_use]
    pub fn result_line(&self) -> String {
        if self.loading && self.rows.is_empty() {
            return "Searching\u{2026}".to_string();
        }
        let count = self.rows.len();
        let noun = if count == 1 { "result" } else { "results" };
        let mut line = format!("{count} {noun}");
        if self.loading {
            line.push_str(" \u{b7} Searching\u{2026}");
        } else if self.has_more {
            line.push_str(" \u{b7} more available");
        }
        line
    }

    /// Empty-state title, when rows are empty and settled.
    #[must_use]
    pub fn empty_title(&self) -> Option<&'static str> {
        if self.loading || !self.rows.is_empty() {
            return None;
        }
        Some(
            if self.query.trim().is_empty() && self.date_range == "all" && !self.has_changes {
                "No archived threads"
            } else {
                "No archived threads match these filters"
            },
        )
    }
}

/// Keeps archived rows inside a date range (`all` keeps every row).
#[must_use]
pub fn archived_date_filter(
    rows: Vec<ArchivedRow>,
    range: &str,
    now_days: i64,
) -> Vec<ArchivedRow> {
    let Some(span) = range.parse::<i64>().ok().filter(|days| *days > 0) else {
        return rows;
    };
    rows.into_iter()
        .filter(|row| rfc3339_days(&row.updated_at).is_some_and(|days| now_days - days <= span))
        .collect()
}
