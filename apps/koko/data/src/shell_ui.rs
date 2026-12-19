//! Shell surfaces state for the shell (M5): the bell and its
//! attention filter, toasts, context menus, rename/confirm/
//! hand-off dialogs, the archived bar and dialog, the command
//! palette, the Coordinator draft and project pane, the resume
//! sessions dialog, the right dock (panels, tabs, terminals,
//! usage), the environment overlay, in-thread find, spaces and
//! the machine row, the add-project browser, and the
//! fork/move-to-machine sheet.
//!
//! The parent adds one `shell: ShellUi` field to [`Koko`],
//! routes `LinkEvent::Surface` / `SurfaceFailed` with shell tags
//! into [`Koko::shell_on_surface`] /
//! [`Koko::shell_on_surface_failed`], folds daemon events into
//! [`Koko::shell_on_event`], calls [`Koko::shell_tick`] from the
//! frame tick, and routes unknown answer sources to
//! [`Koko::shell_answer`]. New Contract shapes are plain view
//! structs here with positional `Value::record` values; the
//! field order of each struct is the proposed shape order.
//!
//! Copy and test ids mirror the M5 surfaces inventory
//! (`m5-surfaces-inventory.md` sections C/D/E); menu models,
//! attention math, coordinator decisions, session merging and
//! find stepping come from `koko-core`.

use std::collections::{BTreeSet, HashMap, HashSet};

use exact_data_seam::{Answer, DataError, Store, Value};
use koko_core::composer::{
    DockPanel as CoreDockPanel, LocalCommand, LocalCommandAction, TERMINAL_COLS, TERMINAL_ROWS,
    provider_label,
};
use koko_core::coordinator::{
    BackgroundTasks, ContextRefresh, CoordinatorDraft, CoordinatorOverrides, CoordinatorRole,
    CoordinatorSendDecision, CoordinatorTarget, DraftContent, DraftPurpose, ProposalCard,
    ProposalKind, RoleDefault, TurnActivity, build_open_params, decide_after_open,
    decide_before_send, edits_not_blocked_chip, effective_settings, harness_switch_block,
    is_coordinator_thread, refresh_context_available, role_chip, thread_placeholder,
    validate_target,
};
use koko_core::find::{FindState, loaded_seq_range, needs_older_page};
use koko_core::handoff::{handoff_seed_for_thread, validate_handoff_target};
use koko_core::menus::{
    AppMenuInput, BellMenuInput, ChildMenuInput, HandoffProvider, MachineChoice, MachineMenuInput,
    MachineRowModel, MenuAction, MenuItem, MenuModel, ProjectMenuInput, SpaceChoice, StopRoute,
    ThreadMenuInput, TitlebarMenuInput, app_menu, bell_menu, child_menu, handoff_menu,
    handoff_model, machine_row, project_menu, thread_menu, titlebar_menu,
};
use koko_core::sessions::{
    RELEASE_TOAST, SESSION_PROVIDER_KINDS, SESSIONS_PAGE_SIZE, SessionScope, SessionsDialog,
    SessionsLoadState, filter_sessions, merge_sessions, resume_decision, scope_queries,
    session_imported, session_subtitle, session_title,
};
use koko_core::settings_model::{
    CoordinatorAutonomy, CoordinatorWorkspace, ZOOM_STEPS, nearest_zoom_index, zoom_label,
};
use koko_core::sidebar::{
    AttentionItem, attention_items, bell_kind, dismiss_attention_signals, mark_unread_signals,
    next_attention_thread_id,
};
use koko_core::transcript::{
    Block, RowContext, TranscriptState, build_rows as build_transcript_rows,
};
use koko_protocol::composer::{PermissionMode, ThreadsCreateParams, ThreadsUpdateParams};
use koko_protocol::methods;
use koko_protocol::model::{
    ProjectSummary, ProviderInstance, RawEvent, ThreadStatus, ThreadSummary, is_free_chat_project,
};
use koko_protocol::requests::ApprovalsRespondParams;
use koko_protocol::surfaces::{
    Checkpoint, CheckpointsResult, CoordinatorOpenResult, CoordinatorSwitchParams, DiffSource,
    GitLogEntry, GitLogResult, GitStatus, ProjectsAddParams, ProjectsBrowseResult,
    ProjectsUpdateParams, SavedSession, SessionsListResult, Space, SpacesListResult, TaskSummary,
    TerminalInfo, TerminalsCreateParams, ThreadsDiffParams, UsageBucket, UsageSummaryResult,
};
use koko_protocol::transcript::{
    ApprovalDecision, ContentPart, DiffFile, ThreadsDiffResult, UserMessage,
};
use serde_json::{Value as Json, json};

use crate::shapes::{self, ContractValue};
use crate::{Koko, arg_f64, arg_str};

/// Toast lifetime for done/failed/resumed agent toasts.
pub const TOAST_TTL_MS: f64 = 6_000.0;
/// Toast lifetime for the archive Undo toast.
pub const ARCHIVE_TOAST_TTL_MS: f64 = 5_000.0;
/// Default toast lifetime (settings-save passthrough, PR opened).
pub const DEFAULT_TOAST_TTL_MS: f64 = 4_000.0;
/// Most toasts on screen at once (bottom-right stack).
pub const MAX_VISIBLE_TOASTS: usize = 3;
/// Usage page footnote, verbatim.
pub const USAGE_FOOTNOTE: &str = "Turns recorded by this Koko daemon. Cost is each agent\u{2019}s own figure \u{2014} on a subscription (Claude, Codex) it\u{2019}s the pay-as-you-go equivalent, not your actual bill, and some agents report none. Cache tokens count toward cost but are listed separately.";
/// Palette empty-state copy.
pub const PALETTE_EMPTY: &str = "No matches. Try a thread title or a project name.";
/// Palette input placeholder.
pub const PALETTE_PLACEHOLDER: &str = "Search threads, notes, tasks, projects, and commands";
/// Dock default width in px.
pub const DOCK_DEFAULT_WIDTH: f64 = 538.0;
/// Dock minimum width in px.
pub const DOCK_MIN_WIDTH: f64 = 416.0;
/// Dock maximum width in px.
pub const DOCK_MAX_WIDTH: f64 = 1600.0;
/// Per-thread dock states kept.
pub const MAX_DOCK_THREAD_STATES: usize = 80;
/// Terminal output lines kept per terminal.
pub const MAX_TERMINAL_LINES: usize = 1000;
/// Find hit limit sent to `threads.find`.
pub const FIND_LIMIT: u32 = 500;
/// Archived dialog page size.
pub const ARCHIVED_PAGE_SIZE: u32 = 50;
/// Palette archived-search limit.
pub const PALETTE_SEARCH_LIMIT: u32 = 12;

fn text(value: &str) -> Value {
    Value::str(value)
}

fn num(value: f64) -> Value {
    Value::Number(value)
}

fn flag(value: bool) -> Value {
    Value::Bool(value)
}

/// Count to Contract number (counts stay far below 2^53).
#[allow(clippy::cast_precision_loss, reason = "display-only magnitude")]
fn usize_f64(value: usize) -> f64 {
    value as f64
}

/// Counter to Contract number.
#[allow(clippy::cast_precision_loss, reason = "display-only magnitude")]
fn u64_f64(value: u64) -> f64 {
    value as f64
}

/// Contract number to an index/id (values are small integers).
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "bounded by protocol ranges"
)]
fn f64_usize(value: f64) -> usize {
    value as usize
}

/// Contract number to a signed delta.
#[allow(
    clippy::cast_possible_truncation,
    reason = "bounded by protocol ranges"
)]
fn f64_i64(value: f64) -> i64 {
    value as i64
}

/// Index to a signed delta.
#[allow(clippy::cast_possible_wrap, reason = "bounded by protocol ranges")]
fn usize_i64(value: usize) -> i64 {
    value as i64
}

fn ok() -> Result<Answer, DataError> {
    Ok(Answer::Now(shapes::Reply { ok: true }.to_value()))
}

/// Days since the civil epoch (Howard Hinnant's algorithm).
#[must_use]
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = i64::from((month + 9) % 12);
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The day number of an RFC 3339 timestamp's date part.
#[must_use]
pub fn rfc3339_days(stamp: &str) -> Option<i64> {
    let bytes = stamp.as_bytes();
    if bytes.len() < 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i64 = stamp.get(0..4)?.parse().ok()?;
    let month: u32 = stamp.get(5..7)?.parse().ok()?;
    let day: u32 = stamp.get(8..10)?.parse().ok()?;
    Some(days_from_civil(year, month, day))
}

/// A short relative-time label for an RFC 3339 timestamp.
#[must_use]
pub fn relative_time_label(stamp: &str, now_ms: i64, utc_offset_min: i64) -> String {
    let Some(days) = rfc3339_days(stamp) else {
        return String::new();
    };
    let now_days = (now_ms + utc_offset_min * 60_000).div_euclid(86_400_000);
    match now_days - days {
        i64::MIN..=0 => "Today".to_string(),
        1 => "Yesterday".to_string(),
        n @ 2..=6 => format!("{n} days ago"),
        n @ 7..=29 => {
            let weeks = n / 7;
            if weeks == 1 {
                "1 week ago".to_string()
            } else {
                format!("{weeks} weeks ago")
            }
        }
        n => {
            let months = n / 30;
            if months <= 1 {
                "1 month ago".to_string()
            } else {
                format!("{months} months ago")
            }
        }
    }
}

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
            path: json_str(result, "path"),
            branch: json_str(result, "branch"),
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
            blockers: result
                .get("blockers")
                .and_then(Json::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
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

/// Whether the worktree dialog's remove button is enabled.
#[must_use]
pub fn worktree_remove_enabled(
    inspection: Option<&WorktreeInspection>,
    force: bool,
    busy: bool,
) -> bool {
    match inspection {
        Some(found) => {
            !busy
                && found.exists
                && found.blockers.is_empty()
                && (!found.unsafe_to_remove() || force)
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

fn json_str(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string()
}

fn json_opt_str(value: &Json, key: &str) -> Option<String> {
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

/// One command-palette row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteRow {
    /// Row id (`cmd:…`, `thread:…`, `project:…`, `space:…`).
    pub id: String,
    /// Group label (`Suggested`, `Threads`, `Projects`, `Spaces`).
    pub group: &'static str,
    /// Row title.
    pub title: String,
    /// Secondary text.
    pub detail: String,
    /// Icon name.
    pub icon: &'static str,
    /// Shortcut label (`Ctrl N`, `Alt ←`, …; "" = none).
    pub shortcut: &'static str,
    /// The thread is archived (chip).
    pub archived: bool,
}

/// The command palette (`palette`).
#[derive(Debug, Clone, Default)]
pub struct PaletteUi {
    /// The palette is open.
    pub open: bool,
    /// Search text.
    pub query: String,
    /// Highlighted row index over the flattened rows.
    pub selected: usize,
    /// Archived-inclusive search hits for the query.
    pub hits: Vec<koko_protocol::model::ThreadSearchHit>,
    /// The archived search is in flight.
    pub searching: bool,
}

/// Suggested palette commands: (id, label, icon, shortcut).
pub const PALETTE_COMMANDS: [(&str, &str, &str, &str); 14] = [
    ("resume-session", "Resume session", "symbol:history", ""),
    ("new-thread", "New thread", "symbol:compose", "Ctrl N"),
    (
        "toggle-dock",
        "Toggle right sidebar",
        "symbol:layers",
        "Ctrl J",
    ),
    ("split-right", "Split right", "symbol:layers", "Ctrl \\"),
    ("go-back", "Go back", "symbol:back", "Alt \u{2190}"),
    (
        "mark-unread",
        "Mark thread unread",
        "symbol:notifications",
        "Ctrl Shift U",
    ),
    (
        "next-attention",
        "Next thread needing attention",
        "symbol:notifications",
        "Ctrl Shift A",
    ),
    ("rename-space", "Rename space\u{2026}", "symbol:pencil", ""),
    ("new-space", "New space\u{2026}", "symbol:add", ""),
    (
        "rename-project",
        "Rename project\u{2026}",
        "symbol:pencil",
        "",
    ),
    (
        "add-secret",
        "Add a secret to this workspace",
        "symbol:lock",
        "",
    ),
    ("add-project", "Add project\u{2026}", "symbol:add", ""),
    ("close-pane", "Close pane", "symbol:close", ""),
    ("settings", "Settings", "symbol:settings", ""),
];

/// Builds palette rows from local lists plus search hits. Pure:
/// notes/tasks groups are omitted until the daemon grows those
/// surfaces in v2 (no `notes.*` / cross-thread task list yet).
#[must_use]
/// Palette command gating context.
#[derive(Debug, Clone, Copy, Default)]
pub struct PaletteContext {
    /// A thread is selected (mark-unread / rename-project).
    pub has_selected_thread: bool,
    /// A previous selection exists (go-back).
    pub has_prev_thread: bool,
    /// At least one space exists (rename-space).
    pub has_space: bool,
}

pub fn palette_rows_build(
    threads: &[ThreadSummary],
    projects: &[ProjectSummary],
    hits: &[koko_protocol::model::ThreadSearchHit],
    spaces: &[Space],
    query: &str,
    ctx: PaletteContext,
) -> Vec<PaletteRow> {
    let needle = query.trim().to_lowercase();
    let matches = |text: &str| needle.is_empty() || text.to_lowercase().contains(&needle);
    let mut rows: Vec<PaletteRow> = Vec::new();
    for (id, label, icon, shortcut) in PALETTE_COMMANDS {
        let gated = match id {
            "mark-unread" | "rename-project" => !ctx.has_selected_thread,
            "go-back" => !ctx.has_prev_thread,
            "rename-space" => !ctx.has_space,
            _ => false,
        };
        if gated {
            continue;
        }
        if matches(label) {
            rows.push(PaletteRow {
                id: format!("cmd:{id}"),
                group: "Suggested",
                title: label.to_string(),
                detail: String::new(),
                icon,
                shortcut,
                archived: false,
            });
        }
    }
    for space in spaces {
        let label = format!("Switch to {}", space.name);
        if matches(&label) {
            rows.push(PaletteRow {
                id: format!("space:{}", space.id),
                group: "Spaces",
                title: label,
                detail: String::new(),
                icon: "symbol:circle",
                shortcut: "",
                archived: false,
            });
        }
    }
    if needle.is_empty() {
        let mut recent: Vec<&ThreadSummary> = threads
            .iter()
            .filter(|thread| !thread.is_child() && thread.status != ThreadStatus::Archived)
            .collect();
        recent.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
        for thread in recent.into_iter().take(40) {
            rows.push(PaletteRow {
                id: format!("thread:{}", thread.id),
                group: "Threads",
                title: thread_title(thread),
                detail: project_name_of(projects, &thread.project_id),
                icon: "symbol:sparkles",
                shortcut: "",
                archived: false,
            });
        }
    } else {
        let mut seen: HashSet<&str> = HashSet::new();
        for hit in hits.iter().take(40) {
            if !seen.insert(hit.thread.id.as_str()) {
                continue;
            }
            rows.push(PaletteRow {
                id: format!("thread:{}", hit.thread.id),
                group: "Threads",
                title: thread_title(&hit.thread),
                detail: hit
                    .snippet
                    .clone()
                    .unwrap_or_else(|| project_name_of(projects, &hit.thread.project_id)),
                icon: "symbol:sparkles",
                shortcut: "",
                archived: hit.thread.status == ThreadStatus::Archived,
            });
        }
        for project in projects {
            if matches(&project.name) {
                rows.push(PaletteRow {
                    id: format!("project:{}", project.id),
                    group: "Projects",
                    title: project.name.clone(),
                    detail: project.path.clone(),
                    icon: "symbol:document",
                    shortcut: "",
                    archived: false,
                });
            }
        }
    }
    rows
}

/// Icon for a palette row at view build (M6): project rows are
/// folders, so they carry the selected pack's folder glyph
/// (filled here so a pack pick re-skins rows already listed).
/// Command/thread/space rows depict no file, so they keep their
/// `symbol:` role; search-palette hits are threads only and
/// likewise keep the provider-tinted symbol.
fn palette_row_icon(pack: &str, row: &PaletteRow) -> String {
    if row.id.starts_with("project:") {
        koko_core::icons::icon_data_url(pack, koko_core::icons::IconKind::Folder)
    } else {
        row.icon.to_string()
    }
}

fn thread_title(thread: &ThreadSummary) -> String {
    let title = thread.title.trim();
    if title.is_empty() {
        "Thread".to_string()
    } else {
        title.to_string()
    }
}

fn project_name_of(projects: &[ProjectSummary], project_id: &str) -> String {
    if is_free_chat_project(project_id) {
        return "Free chat".to_string();
    }
    projects
        .iter()
        .find(|project| project.id == project_id)
        .map(|project| project.name.clone())
        .unwrap_or_default()
}

/// A `coordinator.open` awaiting its result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoordPending {
    /// Project being coordinated.
    pub project_id: String,
    /// Client-chosen optimistic thread id.
    pub optimistic_id: String,
    /// Client message id for the opening message.
    pub message_id: String,
    /// The opening words (resent to a race winner).
    pub opening_text: String,
}

/// The resume-sessions dialog (`sessions-dialog`).
#[derive(Debug, Clone, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct SessionsUi {
    /// The dialog is open.
    pub open: bool,
    /// Core dialog state (rows are the current page).
    pub dialog: SessionsDialog,
    /// Agent filter kind (`None` = All agents).
    pub agent: Option<String>,
    /// Project filter (`None` = all projects).
    pub project: Option<String>,
    /// The dialog opened scoped to a project (project filter shows).
    pub scoped: bool,
    /// Full merged + filtered list behind the paging.
    pub all: Vec<SavedSession>,
    /// Page offset into `all`.
    pub page_offset: usize,
    /// Per-provider lists collected so far.
    pub partial: HashMap<String, Vec<SavedSession>>,
    /// Provider queries still outstanding.
    pub outstanding: usize,
    /// Per-provider failure lines (`{provider}: {error}`).
    pub errors: Vec<String>,
    /// Last resume failure line.
    pub error: String,
}

impl SessionsUi {
    /// The fetch scope for the current filters.
    #[must_use]
    pub fn scope(&self) -> SessionScope {
        match (&self.agent, &self.project) {
            (Some(provider), Some(project_id)) => SessionScope::ProviderInProject {
                provider: provider.clone(),
                project_id: project_id.clone(),
            },
            (Some(provider), None) => SessionScope::Provider(provider.clone()),
            (None, Some(project_id)) => SessionScope::Project {
                project_id: project_id.clone(),
            },
            (None, None) => SessionScope::AllAgents,
        }
    }

    /// Slices `all` into the dialog page at `offset`.
    pub fn page_to(&mut self, offset: usize) {
        self.page_offset = offset.min(self.all.len());
        let page: Vec<SavedSession> = self
            .all
            .iter()
            .skip(self.page_offset)
            .take(SESSIONS_PAGE_SIZE)
            .cloned()
            .collect();
        let next = if self.page_offset + SESSIONS_PAGE_SIZE < self.all.len() {
            Some((self.page_offset + SESSIONS_PAGE_SIZE).to_string())
        } else {
            None
        };
        self.dialog.set_rows(page, next);
    }
}

/// Finishes a sessions fetch: merges per-provider lists (dedupe
/// by `provider:id`, newest first) and applies the visible-
/// project + query filter. Pure.
#[must_use]
pub fn sessions_finish_fetch(
    partial: &HashMap<String, Vec<SavedSession>>,
    project_paths: &[String],
    query: &str,
) -> Vec<SavedSession> {
    let lists: Vec<Vec<SavedSession>> = SESSION_PROVIDER_KINDS
        .iter()
        .filter_map(|kind| partial.get(*kind).cloned())
        .collect();
    let merged = merge_sessions(&lists);
    filter_sessions(&merged, project_paths, query)
}

/// Right-dock panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShellPanel {
    /// Helper agents.
    Agents,
    /// Coordinator project pane.
    Project,
    /// Project/thread map.
    Map,
    /// Agents and background processes.
    Activity,
    /// Changed files / diff.
    Changes,
    /// Visuals and files the thread produced.
    Artifacts,
    /// Project file explorer.
    Explorer,
    /// Notes.
    Notes,
    /// Tasks.
    Tasks,
}

impl ShellPanel {
    /// All panels in add-menu order.
    pub const ALL: [Self; 9] = [
        Self::Agents,
        Self::Project,
        Self::Map,
        Self::Activity,
        Self::Changes,
        Self::Artifacts,
        Self::Explorer,
        Self::Notes,
        Self::Tasks,
    ];

    /// Stable panel id.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Agents => "agents",
            Self::Project => "project",
            Self::Map => "map",
            Self::Activity => "activity",
            Self::Changes => "changes",
            Self::Artifacts => "artifacts",
            Self::Explorer => "explorer",
            Self::Notes => "notes",
            Self::Tasks => "tasks",
        }
    }

    /// Panel label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Agents => "Agents",
            Self::Project => "Project",
            Self::Map => "Map",
            Self::Activity => "Activity",
            Self::Changes => "Changes",
            Self::Artifacts => "Artifacts",
            Self::Explorer => "Explorer",
            Self::Notes => "Notes",
            Self::Tasks => "Tasks",
        }
    }

    /// Parses a panel id.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|panel| panel.id() == id)
    }

    /// Maps a core slash-command dock panel.
    #[must_use]
    pub fn from_core(panel: CoreDockPanel) -> Self {
        match panel {
            CoreDockPanel::Activity => Self::Activity,
            CoreDockPanel::Agents => Self::Agents,
            CoreDockPanel::Changes => Self::Changes,
            CoreDockPanel::Explorer => Self::Explorer,
        }
    }
}

/// Viewer tab kinds in the dock tab strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TabKind {
    /// The thread chat (unclosable).
    Chat,
    /// A file viewer.
    File,
    /// A diff viewer.
    Diff,
    /// A terminal.
    Terminal,
    /// A web preview (one at a time).
    Preview,
    /// A review surface.
    Review,
    /// A pull request.
    Pr,
    /// A note.
    Note,
    /// A task.
    Task,
    /// An HTML visual.
    Visual,
    /// An artifact.
    Artifact,
    /// A mermaid diagram.
    Mermaid,
    /// An image.
    Image,
    /// A pinned child thread.
    Thread,
}

impl TabKind {
    /// Stable kind id.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::File => "file",
            Self::Diff => "diff",
            Self::Terminal => "terminal",
            Self::Preview => "preview",
            Self::Review => "review",
            Self::Pr => "pr",
            Self::Note => "note",
            Self::Task => "task",
            Self::Visual => "visual",
            Self::Artifact => "artifact",
            Self::Mermaid => "mermaid",
            Self::Image => "image",
            Self::Thread => "thread",
        }
    }

    /// Parses a kind id.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        [
            Self::Chat,
            Self::File,
            Self::Diff,
            Self::Terminal,
            Self::Preview,
            Self::Review,
            Self::Pr,
            Self::Note,
            Self::Task,
            Self::Visual,
            Self::Artifact,
            Self::Mermaid,
            Self::Image,
            Self::Thread,
        ]
        .into_iter()
        .find(|kind| kind.id() == id)
    }
}

/// One dock viewer tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockTab {
    /// Tab key (`{kind}:{ref}`).
    pub key: String,
    /// Tab kind.
    pub kind: TabKind,
    /// Tab title.
    pub title: String,
    /// Owning thread.
    pub thread_id: String,
    /// Referenced id (path, terminal id, PR number, …).
    pub ref_id: String,
}

impl DockTab {
    /// Builds a tab with its canonical key.
    #[must_use]
    pub fn new(kind: TabKind, title: String, thread_id: String, ref_id: String) -> Self {
        Self {
            key: format!("{}:{}", kind.id(), ref_id),
            kind,
            title,
            thread_id,
            ref_id,
        }
    }

    /// Chat tabs never close.
    #[must_use]
    pub fn closable(&self) -> bool {
        self.kind != TabKind::Chat
    }
}

/// Opens (or focuses) a tab: one tab per key; a preview tab
/// replaces the current preview tab. Pure.
pub fn dock_tab_open(tabs: &mut Vec<DockTab>, tab: DockTab) -> String {
    if tab.kind == TabKind::Preview {
        tabs.retain(|open| open.kind != TabKind::Preview);
    }
    if let Some(open) = tabs.iter_mut().find(|open| open.key == tab.key) {
        open.title = tab.title;
        return open.key.clone();
    }
    let key = tab.key.clone();
    tabs.push(tab);
    key
}

/// Per-thread dock memory.
#[derive(Debug, Clone, PartialEq)]
pub struct DockThreadState {
    /// The dock is open for this thread.
    pub open: bool,
    /// Open panels.
    pub panels: Vec<ShellPanel>,
    /// Active panel.
    pub active_panel: ShellPanel,
    /// Viewer tabs.
    pub tabs: Vec<DockTab>,
    /// Active tab key.
    pub active_tab: String,
}

impl Default for DockThreadState {
    fn default() -> Self {
        Self {
            open: false,
            panels: Vec::new(),
            active_panel: ShellPanel::Agents,
            tabs: Vec::new(),
            active_tab: String::new(),
        }
    }
}

/// The right dock (`right-dock`).
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct DockUi {
    /// The dock is open.
    pub open: bool,
    /// Dock width in px (clamped 416..=1600).
    pub width: f64,
    /// Open panels (panel tabs).
    pub panels: Vec<ShellPanel>,
    /// Active panel.
    pub active_panel: ShellPanel,
    /// Viewer tabs for the selected thread.
    pub tabs: Vec<DockTab>,
    /// Active tab key.
    pub active_tab: String,
    /// The environment overlay is open.
    pub env_open: bool,
    /// Per-thread memory (≤80 threads).
    pub per_thread: HashMap<String, DockThreadState>,
    /// Per-thread memory insertion order (eviction).
    pub per_thread_order: Vec<String>,
}

impl Default for DockUi {
    fn default() -> Self {
        Self {
            open: false,
            width: DOCK_DEFAULT_WIDTH,
            panels: Vec::new(),
            active_panel: ShellPanel::Agents,
            tabs: Vec::new(),
            active_tab: String::new(),
            env_open: false,
            per_thread: HashMap::new(),
            per_thread_order: Vec::new(),
        }
    }
}

impl DockUi {
    /// Opens the dock on a panel (appending it when absent).
    pub fn choose_panel(&mut self, panel: ShellPanel) {
        self.open = true;
        if !self.panels.contains(&panel) {
            self.panels.push(panel);
        }
        self.active_panel = panel;
    }

    /// Closes a panel tab (closing the dock when none remain).
    pub fn close_panel(&mut self, panel: ShellPanel) {
        self.panels.retain(|open| *open != panel);
        if self.panels.is_empty() {
            self.open = false;
        } else if self.active_panel == panel
            && let Some(last) = self.panels.last()
        {
            self.active_panel = *last;
        }
    }

    /// Saves the live dock state under a thread id.
    pub fn save_thread(&mut self, thread_id: &str) {
        if thread_id.is_empty() {
            return;
        }
        if !self.per_thread.contains_key(thread_id) {
            self.per_thread_order.push(thread_id.to_string());
            while self.per_thread_order.len() > MAX_DOCK_THREAD_STATES {
                let oldest = self.per_thread_order.remove(0);
                self.per_thread.remove(&oldest);
            }
        }
        self.per_thread.insert(
            thread_id.to_string(),
            DockThreadState {
                open: self.open,
                panels: self.panels.clone(),
                active_panel: self.active_panel,
                tabs: self.tabs.clone(),
                active_tab: self.active_tab.clone(),
            },
        );
    }

    /// Loads a thread's remembered dock state (or a fresh one).
    pub fn load_thread(&mut self, thread_id: &str) {
        let state = self.per_thread.get(thread_id).cloned().unwrap_or_default();
        self.open = state.open;
        self.panels = state.panels;
        self.active_panel = state.active_panel;
        self.tabs = state.tabs;
        self.active_tab = state.active_tab;
        if !thread_id.is_empty() {
            let chat = DockTab::new(
                TabKind::Chat,
                "Chat".to_string(),
                thread_id.to_string(),
                thread_id.to_string(),
            );
            let key = dock_tab_open(&mut self.tabs, chat);
            if self.active_tab.is_empty() {
                self.active_tab = key;
            }
        }
    }
}

/// One dock content row (agents/activity/changes/explorer/…).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockRow {
    /// Row id.
    pub id: String,
    /// Reference test id.
    pub test_id: String,
    /// Row title.
    pub title: String,
    /// Secondary text.
    pub detail: String,
    /// Badge text (phase, counts).
    pub badge: String,
    /// Row kind (`agent`, `task`, `file`, `project`, `setting`, …).
    pub kind: &'static str,
    /// Tree depth (map panel).
    pub depth: u32,
    /// Action id dispatched by `dockContentAction`.
    pub action: String,
    /// Control value for setting rows.
    pub value: String,
}

/// Diff scope of the Changes panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChangesScope {
    /// Everything since the thread started.
    #[default]
    Thread,
    /// One checkpointed turn.
    Turn,
    /// Working tree against HEAD.
    Uncommitted,
    /// Branch against its base.
    Branch,
    /// One commit against its parent.
    Commit,
}

impl ChangesScope {
    /// Stable scope id for the Contract.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Thread => "thread",
            Self::Turn => "turn",
            Self::Uncommitted => "uncommitted",
            Self::Branch => "branch",
            Self::Commit => "commit",
        }
    }

    /// Parses a scope id.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "thread" => Some(Self::Thread),
            "turn" => Some(Self::Turn),
            "uncommitted" => Some(Self::Uncommitted),
            "branch" => Some(Self::Branch),
            "commit" => Some(Self::Commit),
            _ => None,
        }
    }

    /// The `threads.diff` source for the current picker state
    /// (`None` while a turn/commit pick is still missing).
    #[must_use]
    pub fn source(self, turn_id: &str, commit: &str) -> Option<DiffSource> {
        match self {
            Self::Thread => Some(DiffSource::Thread),
            Self::Turn => {
                if turn_id.is_empty() {
                    None
                } else {
                    Some(DiffSource::Turn {
                        turn_id: turn_id.to_string(),
                    })
                }
            }
            Self::Uncommitted => Some(DiffSource::Uncommitted),
            Self::Branch => Some(DiffSource::Branch { base: None }),
            Self::Commit => {
                if commit.is_empty() {
                    None
                } else {
                    Some(DiffSource::Commit {
                        commit: commit.to_string(),
                    })
                }
            }
        }
    }
}

/// Changes (Diff) panel state for the selected thread.
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct DockChangesUi {
    /// Thread the state answers.
    pub thread_id: String,
    /// Active diff scope.
    pub scope: ChangesScope,
    /// Picked turn (Turn scope).
    pub turn_id: String,
    /// Picked commit hash (Commit scope).
    pub commit: String,
    /// Last `git.status` result.
    pub status: Option<GitStatus>,
    /// Files of the current diff.
    pub files: Vec<DiffFile>,
    /// Base ref of the current diff (`from`).
    pub diff_from: String,
    /// Turn checkpoints (oldest first).
    pub checkpoints: Vec<Checkpoint>,
    /// Recent commits (newest first).
    pub commits: Vec<GitLogEntry>,
    /// A diff fetch is in flight.
    pub loading: bool,
    /// A diff fetch has answered (success or failure).
    pub loaded: bool,
    /// Last `git.status` failure line.
    pub status_error: String,
    /// Last diff failure line.
    pub diff_error: String,
    /// File whose patch is expanded ("" = none).
    pub expanded_path: String,
    /// Expanded patch text.
    pub patch_text: String,
    /// Patch state: "", `loading`, `ready`, `binary`, `failed`.
    pub patch_state: &'static str,
    /// The expanded patch was truncated by the daemon.
    pub patch_truncated: bool,
    /// A `git.commit` is in flight.
    pub commit_busy: bool,
    /// A `github.pr.create` is in flight.
    pub pr_busy: bool,
}

impl Default for DockChangesUi {
    fn default() -> Self {
        Self {
            thread_id: String::new(),
            scope: ChangesScope::Thread,
            turn_id: String::new(),
            commit: String::new(),
            status: None,
            files: Vec::new(),
            diff_from: String::new(),
            checkpoints: Vec::new(),
            commits: Vec::new(),
            loading: false,
            loaded: false,
            status_error: String::new(),
            diff_error: String::new(),
            expanded_path: String::new(),
            patch_text: String::new(),
            patch_state: "",
            patch_truncated: false,
            commit_busy: false,
            pr_busy: false,
        }
    }
}

impl DockChangesUi {
    /// Resets per-thread data for a new thread (scope is kept).
    pub fn reset_for_thread(&mut self, thread_id: &str) {
        let scope = self.scope;
        *self = Self {
            thread_id: thread_id.to_string(),
            scope,
            ..Self::default()
        };
    }

    /// The current `threads.diff` source, when pickable.
    #[must_use]
    pub fn source(&self) -> Option<DiffSource> {
        self.scope.source(&self.turn_id, &self.commit)
    }

    /// Caption line under the scope control.
    #[must_use]
    pub fn caption(&self) -> String {
        changes_caption(
            self.scope,
            &self.checkpoints,
            &self.turn_id,
            &self.diff_from,
            &self.commits,
            &self.commit,
        )
    }

    /// Centered empty-state copy ("" while files show or a
    /// fetch/error owns the surface).
    #[must_use]
    pub fn empty_text(&self) -> String {
        if self.loaded && !self.loading && self.files.is_empty() && self.diff_error.is_empty() {
            changes_empty_text(self.scope, &self.caption())
        } else {
            String::new()
        }
    }

    /// Visible error line (diff failures win over status ones).
    #[must_use]
    pub fn error(&self) -> String {
        if self.diff_error.is_empty() {
            self.status_error.clone()
        } else {
            self.diff_error.clone()
        }
    }
}

/// Short commit hash (first 7 chars). Pure.
#[must_use]
pub fn hash7(hash: &str) -> String {
    hash.chars().take(7).collect()
}

/// Caption line for a Changes scope. Pure.
#[must_use]
pub fn changes_caption(
    scope: ChangesScope,
    checkpoints: &[Checkpoint],
    turn_id: &str,
    diff_from: &str,
    commits: &[GitLogEntry],
    commit: &str,
) -> String {
    match scope {
        ChangesScope::Thread => {
            "Thread changes \u{2014} everything since this thread started".to_string()
        }
        ChangesScope::Turn => {
            match checkpoints
                .iter()
                .position(|entry| entry.turn_id == turn_id)
            {
                Some(index) => format!("Turn {} \u{2014} only what that turn changed", index + 1),
                None => "One turn \u{2014} only what that turn changed".to_string(),
            }
        }
        ChangesScope::Uncommitted => {
            "Uncommitted \u{2014} working tree against HEAD, untracked files included".to_string()
        }
        ChangesScope::Branch => {
            let base = diff_from.trim();
            let base = if base.is_empty() {
                "the base branch"
            } else {
                base
            };
            format!("Branch against {base} \u{2014} merge-base to working tree")
        }
        ChangesScope::Commit => {
            if let Some(entry) = commits.iter().find(|entry| entry.hash == commit) {
                format!(
                    "{} {} \u{2014} that commit against its parent",
                    hash7(&entry.hash),
                    entry.subject
                )
            } else if commit.is_empty() {
                "One commit against its parent".to_string()
            } else {
                format!("{} \u{2014} that commit against its parent", hash7(commit))
            }
        }
    }
}

/// Empty-state copy for a Changes scope. Pure.
#[must_use]
pub fn changes_empty_text(scope: ChangesScope, caption: &str) -> String {
    match scope {
        ChangesScope::Thread => {
            "No changes yet. Files the agent edits in this thread show up here with their diff."
                .to_string()
        }
        _ => format!("No changes in this source. {caption}."),
    }
}

/// `threads.diff` params for the Changes panel. Pure.
#[must_use]
pub fn changes_diff_params(
    thread_id: &str,
    source: DiffSource,
    include_patch: bool,
    path: Option<&str>,
) -> Json {
    let params = ThreadsDiffParams {
        thread_id: thread_id.to_string(),
        turn_id: None,
        source: Some(source),
        include_patch: Some(include_patch),
        path: path.map(str::to_string),
    };
    serde_json::to_value(&params).unwrap_or(Json::Null)
}

/// Ahead/behind detail for the branch row (`\u{2191}2 \u{2193}1`). Pure.
#[must_use]
pub fn changes_branch_detail(status: &GitStatus) -> String {
    let mut parts: Vec<String> = Vec::new();
    if status.ahead != 0 {
        parts.push(format!("\u{2191}{}", status.ahead));
    }
    if status.behind != 0 {
        parts.push(format!("\u{2193}{}", status.behind));
    }
    parts.join(" ")
}

/// Commit message out of a `git.commit` result, tolerating the
/// plausible result shapes (`{message}`, `{commit:{message}}`,
/// `{notice: "Committed \u{b7} ..."}`). Pure.
#[must_use]
pub fn commit_message_from_json(result: &Json) -> String {
    fn pick(value: &Json) -> Option<String> {
        for key in ["message", "commit_message", "summary", "subject", "title"] {
            if let Some(text) = value.get(key).and_then(Json::as_str) {
                let text = text.trim();
                if !text.is_empty() {
                    return Some(text.to_string());
                }
            }
        }
        None
    }
    if let Some(message) = pick(result) {
        return message;
    }
    if let Some(commit) = result.get("commit")
        && let Some(message) = pick(commit)
    {
        return message;
    }
    if let Some(notice) = result.get("notice").and_then(Json::as_str) {
        let notice = notice.trim();
        if let Some(rest) = notice.strip_prefix("Committed \u{b7} ") {
            return rest.trim().to_string();
        }
        if !notice.is_empty() && notice != "Committed" {
            return notice.to_string();
        }
    }
    String::new()
}

/// Pull-request number out of a create/status payload. Pure.
#[must_use]
pub fn pr_number_from_json(result: &Json) -> Option<u64> {
    result
        .get("number")
        .and_then(Json::as_u64)
        .or_else(|| {
            result
                .get("pull_request")
                .and_then(|pr| pr.get("number"))
                .and_then(Json::as_u64)
        })
        .or_else(|| {
            result
                .get("pr")
                .and_then(|pr| pr.get("number"))
                .and_then(Json::as_u64)
        })
}

/// One terminal in the dock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalUi {
    /// Terminal id.
    pub id: String,
    /// Owning thread.
    pub thread_id: String,
    /// Tab title.
    pub title: String,
    /// Output lines (capped).
    pub lines: Vec<String>,
    /// Partial last line (no newline yet).
    pub partial: String,
    /// The process is alive.
    pub running: bool,
    /// Input line text.
    pub input: String,
}

/// Appends terminal output text to the line buffer. Pure.
pub fn terminal_append(lines: &mut Vec<String>, partial: &mut String, text: &str) {
    let mut rest = text;
    while let Some(at) = rest.find('\n') {
        let (head, tail) = rest.split_at(at);
        partial.push_str(head.strip_suffix('\r').unwrap_or(head));
        lines.push(std::mem::take(partial));
        rest = &tail[1..];
    }
    partial.push_str(rest);
    if lines.len() > MAX_TERMINAL_LINES {
        let drop = lines.len() - MAX_TERMINAL_LINES;
        lines.drain(..drop);
    }
}

/// The usage page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsageUi {
    /// Period id: `7d`, `30d` or `all`.
    pub period: String,
    /// Summary buckets.
    pub buckets: Vec<UsageBucket>,
    /// Raw `usage.limits` result.
    pub limits: Json,
    /// A fetch is in flight.
    pub loading: bool,
    /// Last failure line.
    pub error: String,
}

/// Usage totals over buckets. Pure.
#[must_use]
pub fn usage_totals(buckets: &[UsageBucket]) -> (u64, u64, u64, u64, f64) {
    buckets.iter().fold((0, 0, 0, 0, 0.0), |acc, bucket| {
        (
            acc.0 + bucket.turns,
            acc.1 + bucket.input_tokens,
            acc.2 + bucket.output_tokens,
            acc.3 + bucket.cache_tokens,
            acc.4 + bucket.cost_usd,
        )
    })
}

/// Flattens a raw limits payload into label/value rows. Pure.
#[must_use]
pub fn limits_rows(limits: &Json) -> Vec<(String, String)> {
    fn render(value: &Json) -> Option<String> {
        match value {
            Json::String(text) => Some(text.clone()),
            Json::Bool(flag) => Some(if *flag { "On" } else { "Off" }.to_string()),
            Json::Number(number) => Some(number.to_string()),
            _ => None,
        }
    }
    fn entry_row(entry: &serde_json::Map<String, Json>) -> Option<(String, String)> {
        let label = entry.get("label").and_then(Json::as_str)?;
        let value = render(entry.get("value")?)?;
        Some((label.to_string(), value))
    }
    let mut rows: Vec<(String, String)> = Vec::new();
    match limits {
        Json::Object(map) => {
            for (key, value) in map {
                match value {
                    Json::Object(inner) => {
                        for (inner_key, inner_value) in inner {
                            if let Some(rendered) = render(inner_value) {
                                rows.push((format!("{key} \u{b7} {inner_key}"), rendered));
                            }
                        }
                    }
                    Json::Array(items) => {
                        for item in items {
                            if let Json::Object(entry) = item
                                && let Some(row) = entry_row(entry)
                            {
                                rows.push(row);
                            }
                        }
                    }
                    other => {
                        if let Some(rendered) = render(other) {
                            rows.push((key.clone(), rendered));
                        }
                    }
                }
            }
        }
        Json::Array(items) => {
            for item in items {
                if let Json::Object(entry) = item
                    && let Some(row) = entry_row(entry)
                {
                    rows.push(row);
                }
            }
        }
        _ => {}
    }
    rows
}

/// In-thread find (`threads.find`).
#[derive(Debug, Clone, Default)]
pub struct FindUi {
    /// The find bar is open.
    pub open: bool,
    /// Core find state.
    pub state: FindState,
    /// Thread the state answers.
    pub thread_id: String,
    /// Row key (or block-id prefix) to scroll to.
    pub jump_key: String,
    /// Bumps on every jump (Contract scroll trigger).
    pub jump_rev: u64,
    /// A jump waits for an older page.
    pub pending_jump: bool,
    /// Bumps when the bar should take focus.
    pub focus_rev: u64,
    /// Reading position `(seq, offset)` captured when the
    /// search started: the first hit at/after it becomes
    /// current.
    pub reading: Option<(i64, u32)>,
}

/// The jump target for a hit: the holding block's id (row keys
/// are the block id or `{block id}:{index}` for prose rows, so
/// the Contract scrolls to the first row whose key equals or
/// starts with this). Pure.
#[must_use]
pub fn find_jump_key(hit: &koko_protocol::surfaces::ThreadFindHit, blocks: &[Block]) -> String {
    if let Some(block) = blocks.iter().find(|block| block.seq() == hit.seq) {
        return block.id();
    }
    match hit.part.as_str() {
        "input" | "output" => format!("tool:{}", hit.item_id),
        "message" => format!("user:{}", hit.item_id),
        _ => hit.item_id.clone(),
    }
}

/// The concrete row key holding a hit: walks the hit block's
/// text rows (matched by seq, so settled-answer `answer:`
/// rows count) with the same char cursor the highlight
/// segments use and returns the row whose span covers the
/// hit offset. Falls back to the block's first row, then the
/// block key itself. Pure.
#[must_use]
pub fn find_jump_row_key(
    rows: &[koko_core::transcript::TranscriptRow],
    hit: &koko_protocol::surfaces::ThreadFindHit,
    blocks: &[Block],
) -> String {
    let offset = hit.offset as usize;
    let mut first: Option<String> = None;
    let mut cursor = 0usize;
    for r in rows {
        if find_row_seq(r, blocks) != Some(hit.seq) {
            continue;
        }
        if first.is_none() {
            first = Some(r.key.clone());
        }
        if matches!(r.kind, "prose" | "user" | "thinking") {
            let len = r.text.chars().count();
            if offset < cursor + len {
                return r.key.clone();
            }
            cursor += len;
        }
    }
    first.unwrap_or_else(|| find_jump_key(hit, blocks))
}

/// The seq a rendered row belongs to, for find's reading
/// position: the longest block id the row key extends, else
/// the turn a turn-keyed row names. Pure.
#[must_use]
pub fn find_row_seq(row: &koko_core::transcript::TranscriptRow, blocks: &[Block]) -> Option<i64> {
    let turn_seq = |turn: &str, last: bool| {
        let seqs = blocks
            .iter()
            .filter(|block| block.turn_id() == turn)
            .map(|block| block.seq());
        if last { seqs.max() } else { seqs.min() }
    };
    if let Some(rest) = row.key.strip_prefix("answer:") {
        let message_id = rest.split(':').next().unwrap_or(rest);
        if let Some(block) = blocks.iter().find(|block| match block {
            Block::Assistant { id, .. } => id == message_id,
            _ => false,
        }) {
            return Some(block.seq());
        }
    }
    if let Some(message_id) = row.key.strip_prefix("thinking:")
        && let Some(block) = blocks.iter().find(|block| match block {
            Block::Assistant { id, .. } => id == message_id,
            _ => false,
        })
    {
        return Some(block.seq());
    }
    match row.kind {
        "work" | "thinking" if row.key.starts_with("thinking-live:") => {
            return turn_seq(row.key.trim_start_matches("thinking-live:"), false);
        }
        "work" => return turn_seq(row.key.trim_start_matches("work:"), false),
        "failure" => return turn_seq(row.key.trim_start_matches("failure:"), true),
        "stopped" => return turn_seq(row.key.trim_start_matches("stopped:"), true),
        "footer" => return turn_seq(row.key.trim_start_matches("footer:"), true),
        "files" => return turn_seq(row.key.trim_start_matches("files:"), true),
        "file" => {
            let rest = row.key.trim_start_matches("file:");
            let turn = rest.rsplit_once(':').map_or(rest, |(turn, _)| turn);
            return turn_seq(turn, true);
        }
        "result" | "diffrun" => {
            let rest = row.key.trim_start_matches("result:");
            let call = rest.split('r').next().unwrap_or(rest);
            if let Some(block) = blocks
                .iter()
                .find(|block| block.id() == format!("tool:{call}"))
            {
                return Some(block.seq());
            }
        }
        _ => {}
    }
    let mut best: Option<(usize, i64)> = None;
    for block in blocks {
        let id = block.id();
        if row.key == id {
            return Some(block.seq());
        }
        let extends = row.key.strip_prefix(&id).is_some_and(|rest| {
            rest.starts_with(':')
                || rest.starts_with('p')
                || rest.starts_with('t')
                || rest.starts_with('c')
                || rest.starts_with('i')
                || rest.starts_with('r')
                || rest.starts_with('l')
        });
        if extends && best.is_none_or(|(len, _)| id.len() > len) {
            best = Option::from((id.len(), block.seq()));
        }
    }
    best.map(|(_, seq)| seq)
}

/// Wrapped line count estimate for `text` at `chars_per_line`.
#[must_use]
pub fn find_wrapped_lines(text: &str, chars_per_line: usize) -> usize {
    let mut lines = 0usize;
    for part in text.split('\n') {
        let len = part.chars().count();
        lines += len.div_ceil(chars_per_line.max(1)).max(1);
    }
    lines.max(1)
}

/// Estimated rendered height (CSS px) of a transcript row,
/// for find's reading-position centre. Pure.
#[must_use]
pub fn find_row_height(row: &koko_core::transcript::TranscriptRow) -> f64 {
    let lines = |text: &str, cpl: usize| find_wrapped_lines(text, cpl) as f64;
    match row.kind {
        "spacer" => 196.0,
        "earlier" => 48.0,
        "date" => 49.0,
        "empty" => 60.0,
        "user" => 32.0 + lines(&row.text, 78) * 20.0,
        "userfooter" => 28.0,
        "userimage" => 74.0,
        "prompttoggle" => 24.0,
        "prose" => 8.0 + lines(&row.text, 92) * 20.0,
        "thinking" => {
            if row.expanded {
                6.0 + lines(&row.text, 92) * 20.0
            } else {
                28.0
            }
        }
        "code" => 24.0 + lines(&row.text, 88) * 18.0,
        "diff" => 16.0 + lines(&row.detail_text, 88) * 18.0,
        "tablerow" | "caption" => 28.0,
        "work" => 36.0,
        "tool" | "run" | "launchgroup" | "launchmember" => 30.0,
        "result" | "diffrun" => {
            if row.expanded {
                12.0 + lines(&row.detail_text, 88) * 18.0
            } else {
                28.0
            }
        }
        "failure" => 96.0 + lines(&row.detail, 88) * 18.0,
        "stopped" | "footer" | "waiting" | "sendfailed" => 28.0,
        "files" => 36.0,
        "file" => 28.0,
        "image" => 190.0,
        "visual" => 260.0,
        "approval" => 64.0,
        "task" | "marker" | "notice" | "system" | "pr" => 40.0,
        _ => 28.0,
    }
}

/// The add-project folder browser.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct AddProjectUi {
    /// The browser is open.
    pub open: bool,
    /// Folder being listed.
    pub path: String,
    /// Parent folder, when one exists.
    pub parent: Option<String>,
    /// Subfolders.
    pub directories: Vec<koko_protocol::surfaces::BrowseEntry>,
    /// More folders exist than returned.
    pub has_more: bool,
    /// A browse/add call is in flight.
    pub loading: bool,
    /// Last failure line.
    pub error: String,
}

/// The fork / move-to-machine sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct ForkUi {
    /// `fork` or `move`.
    pub mode: &'static str,
    /// Source thread id.
    pub thread_id: String,
    /// Chosen target machine.
    pub machine_id: Option<String>,
    /// Chosen harness kind.
    pub provider_kind: String,
    /// Hand-off note for the receiving agent.
    pub note: String,
    /// The note fetch is in flight.
    pub note_loading: bool,
    /// Push the branch to origin first.
    pub push_origin: bool,
    /// Provision the project on the target (move).
    pub provision: bool,
    /// A confirm call is in flight.
    pub sending: bool,
    /// Last failure line.
    pub error: String,
}

/// All shell-surface state (the parent adds one field to `Koko`).
#[derive(Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct ShellUi {
    /// Toast stack (newest last).
    pub toasts: Vec<Toast>,
    /// Next toast id.
    pub toast_seq: u64,
    /// Agent-toast dedupe keys (`{thread}:{seq}:{kind}`).
    pub announced: BTreeSet<String>,
    /// The daemon `notifications` gate for agent toasts.
    pub notifications_enabled: bool,
    /// The app window is focused (toast suppression + OS path).
    pub window_focused: bool,
    /// OS notification awaiting the platform layer.
    pub os_notice: Option<OsNotice>,
    /// Open menu, when one is open.
    pub menu: Option<OpenMenu>,
    /// Inline rename in progress.
    pub rename: Option<RenameState>,
    /// Open confirmation dialog.
    pub confirm: Option<Confirm>,
    /// Open hand-off dialog.
    pub handoff: Option<HandoffUi>,
    /// Open new-space entry.
    pub new_space: Option<NewSpaceUi>,
    /// Open worktree cleanup dialog.
    pub worktree: Option<WorktreeUi>,
    /// Group repositories dialog project (stub: no members data).
    pub repositories_project: Option<String>,
    /// Archived dialog state.
    pub archived: ArchivedUi,
    /// The selected archived thread's snapshot (bar + read-only page).
    pub archived_selected: Option<ThreadSummary>,
    /// Command palette state.
    pub palette: PaletteUi,
    /// Previously selected thread (`Go back` target).
    pub prev_selected_id: Option<String>,
    /// Draft purpose (thread vs coordinator) + picked project.
    pub draft: CoordinatorDraft,
    /// A `coordinator.open` in flight.
    pub coord_pending: Option<CoordPending>,
    /// A context refresh is in flight.
    pub coord_refreshing: bool,
    /// Tokens the coordinator's context has used.
    pub coord_context_tokens: Option<u64>,
    /// Local coordinator overrides by project id.
    pub coord_overrides: HashMap<String, CoordinatorOverrides>,
    /// Last coordinator failure line.
    pub coord_error: String,
    /// Sessions dialog state.
    pub sessions: SessionsUi,
    /// Right dock state.
    pub dock: DockUi,
    /// Dock terminals.
    pub terminals: Vec<TerminalUi>,
    /// Dock tasks for `tasks_thread`.
    pub tasks: Vec<TaskSummary>,
    /// Thread the task list answers.
    pub tasks_thread: String,
    /// A tasks fetch is in flight.
    pub tasks_loading: bool,
    /// Changes (Diff) panel state.
    pub changes: DockChangesUi,
    /// Explorer search results.
    pub explorer_files: Vec<String>,
    /// Explorer query the results answer.
    pub explorer_query: String,
    /// An explorer search is in flight.
    pub explorer_loading: bool,
    /// Usage page state.
    pub usage: UsageUi,
    /// Find state.
    pub find: FindUi,
    /// Spaces from `spaces.list`.
    pub spaces: Vec<Space>,
    /// `spaces.list` has answered.
    pub spaces_loaded: bool,
    /// Active space filter (`None` = all spaces).
    pub active_space: Option<String>,
    /// Machines from `network.status` (empty = single machine).
    pub machines: Vec<MachineChoice>,
    /// Machine filter (`None` = all machines).
    pub machine_filter: Option<String>,
    /// Split panes (thread ids; empty = single pane).
    pub panes: Vec<String>,
    /// Active pane index.
    pub active_pane: usize,
    /// Split direction (`right` / `down`).
    pub split_dir: &'static str,
    /// Rail page (`home`, `notes`, `tasks`, `schedules`, `pulls`, `usage`).
    pub rail_page: String,
    /// Interface zoom (runtime mirror of the local pref).
    pub zoom: f64,
    /// Bumps when zoom changes (parent persists + applies).
    pub zoom_rev: u64,
    /// Agent providers are being re-checked.
    pub agents_checking: bool,
    /// Add-project browser state.
    pub add_project: AddProjectUi,
    /// Open fork/move sheet.
    pub fork: Option<ForkUi>,
    /// Hand-off create awaiting its thread event.
    pub pending_handoff_thread: Option<String>,
    /// A `threads.release` awaits its toast.
    pub pending_release: bool,
    /// UI state changed; the parent should persist.
    pub persist_dirty: bool,
}

impl Default for ShellUi {
    fn default() -> Self {
        Self {
            toasts: Vec::new(),
            toast_seq: 0,
            announced: BTreeSet::new(),
            notifications_enabled: true,
            window_focused: true,
            os_notice: None,
            menu: None,
            rename: None,
            confirm: None,
            handoff: None,
            new_space: None,
            worktree: None,
            repositories_project: None,
            archived: ArchivedUi {
                date_range: "all".to_string(),
                ..ArchivedUi::default()
            },
            archived_selected: None,
            palette: PaletteUi::default(),
            prev_selected_id: None,
            draft: CoordinatorDraft {
                purpose: DraftPurpose::Thread,
                project_id: None,
                project_name: None,
            },
            coord_pending: None,
            coord_refreshing: false,
            coord_context_tokens: None,
            coord_overrides: HashMap::new(),
            coord_error: String::new(),
            sessions: SessionsUi::default(),
            dock: DockUi::default(),
            changes: DockChangesUi::default(),
            terminals: Vec::new(),
            tasks: Vec::new(),
            tasks_thread: String::new(),
            tasks_loading: false,
            explorer_files: Vec::new(),
            explorer_query: String::new(),
            explorer_loading: false,
            usage: UsageUi {
                period: "30d".to_string(),
                ..UsageUi::default()
            },
            find: FindUi::default(),
            spaces: Vec::new(),
            spaces_loaded: false,
            active_space: None,
            machines: Vec::new(),
            machine_filter: None,
            panes: Vec::new(),
            active_pane: 0,
            split_dir: "right",
            rail_page: "home".to_string(),
            zoom: 1.0,
            zoom_rev: 0,
            agents_checking: false,
            add_project: AddProjectUi::default(),
            fork: None,
            pending_handoff_thread: None,
            pending_release: false,
            persist_dirty: false,
        }
    }
}

/// Proposed Contract shape `BellState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BellView {
    /// Dot kind: `blocked`, `failed`, `done` or empty.
    pub dot: String,
    /// Threads needing attention.
    pub count: f64,
    /// The attention filter is on.
    pub filter_on: bool,
}

impl BellView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![text(&self.dot), num(self.count), flag(self.filter_on)])
    }
}

/// Proposed Contract shape `ToastRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToastView {
    /// Toast id.
    pub id: f64,
    /// Kind id.
    pub kind: String,
    /// Title line.
    pub title: String,
    /// Body line.
    pub body: String,
    /// Owning thread id (empty when none).
    pub thread_id: String,
    /// Action button label (empty = no button).
    pub action_label: String,
    /// The toast is sticky.
    pub sticky: bool,
}

impl ToastView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            num(self.id),
            text(&self.kind),
            text(&self.title),
            text(&self.body),
            text(&self.thread_id),
            text(&self.action_label),
            flag(self.sticky),
        ])
    }
}

/// Proposed Contract shape `MenuState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MenuView {
    /// A menu is open.
    pub open: bool,
    /// Menu test id.
    pub test_id: String,
    /// Menu width in px (0 = auto).
    pub width: f64,
    /// Anchor test id to position against.
    pub anchor_id: String,
}

impl MenuView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.test_id),
            num(self.width),
            text(&self.anchor_id),
        ])
    }
}

/// Proposed Contract shape `MenuRow` (submenus flattened by depth).
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct MenuRowView {
    /// Item id (menu-local; submenu items are `{parent}/{id}`).
    pub id: String,
    /// Reference test id.
    pub test_id: String,
    /// Label.
    pub label: String,
    /// Secondary text.
    pub detail: String,
    /// Shortcut text.
    pub shortcut: String,
    /// Icon name.
    pub icon: String,
    /// The item cannot be chosen.
    pub disabled: bool,
    /// Destructive styling.
    pub destructive: bool,
    /// Check state: -1 none, 0 unchecked, 1 checked.
    pub checked: f64,
    /// Separator row.
    pub separator: bool,
    /// The item opens a submenu (rows follow at depth+1).
    pub submenu: bool,
    /// Nesting depth.
    pub depth: f64,
}

impl MenuRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.test_id),
            text(&self.label),
            text(&self.detail),
            text(&self.shortcut),
            text(&self.icon),
            flag(self.disabled),
            flag(self.destructive),
            num(self.checked),
            flag(self.separator),
            flag(self.submenu),
            num(self.depth),
        ])
    }
}

/// Flattens a menu model into rows (submenu rows follow their
/// parent at depth 1, ids prefixed `{parent}/`). Pure.
#[must_use]
pub fn menu_rows_flatten(model: &MenuModel) -> Vec<MenuRowView> {
    fn push(items: &[MenuItem], prefix: &str, depth: f64, rows: &mut Vec<MenuRowView>) {
        for item in items {
            let id = if prefix.is_empty() {
                item.id.clone()
            } else {
                format!("{prefix}/{}", item.id)
            };
            rows.push(MenuRowView {
                id: id.clone(),
                test_id: item.test_id.clone(),
                label: item.label.clone(),
                detail: item.detail.clone(),
                shortcut: item.shortcut.clone(),
                icon: item.icon.to_string(),
                disabled: item.disabled,
                destructive: item.destructive,
                checked: match item.checked {
                    None => -1.0,
                    Some(false) => 0.0,
                    Some(true) => 1.0,
                },
                separator: item.separator,
                submenu: !item.submenu.is_empty(),
                depth,
            });
            if !item.submenu.is_empty() {
                push(&item.submenu, &id, depth + 1.0, rows);
            }
        }
    }
    let mut rows = Vec::new();
    push(&model.items, "", 0.0, &mut rows);
    rows
}

/// Finds a menu item by flattened row id. Pure.
#[must_use]
pub fn menu_item_find<'a>(model: &'a MenuModel, row_id: &str) -> Option<&'a MenuItem> {
    let mut parts = row_id.splitn(2, '/');
    let head = parts.next()?;
    let item = model.items.iter().find(|item| item.id == head)?;
    match parts.next() {
        None => Some(item),
        Some(rest) => {
            let mut current = item;
            for part in rest.split('/') {
                current = current.submenu.iter().find(|item| item.id == part)?;
            }
            Some(current)
        }
    }
}

/// Proposed Contract shape `RenameState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RenameView {
    /// A rename is active.
    pub active: bool,
    /// `thread` or `project`.
    pub kind: String,
    /// Renamed id.
    pub id: String,
    /// Editor text.
    pub text: String,
    /// Editor test id (`rename-{id}`).
    pub test_id: String,
}

impl RenameView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.active),
            text(&self.kind),
            text(&self.id),
            text(&self.text),
            text(&self.test_id),
        ])
    }
}

/// Proposed Contract shape `ConfirmState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConfirmView {
    /// The dialog is open.
    pub open: bool,
    /// Dialog test id.
    pub test_id: String,
    /// Title.
    pub title: String,
    /// Description.
    pub detail: String,
    /// Confirm button label.
    pub confirm_label: String,
    /// Destructive confirm styling.
    pub destructive: bool,
}

impl ConfirmView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.test_id),
            text(&self.title),
            text(&self.detail),
            text(&self.confirm_label),
            flag(self.destructive),
        ])
    }
}

/// Proposed Contract shape `HandoffState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HandoffView {
    /// The dialog is open.
    pub open: bool,
    /// Dialog title.
    pub title: String,
    /// Dialog description.
    pub description: String,
    /// Empty-state copy (shown when no rows).
    pub empty_text: String,
    /// A create is in flight.
    pub sending: bool,
    /// Failure line.
    pub error: String,
}

impl HandoffView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.title),
            text(&self.description),
            text(&self.empty_text),
            flag(self.sending),
            text(&self.error),
        ])
    }
}

/// Proposed Contract shape `WorktreeState`.
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct WorktreeView {
    /// The dialog is open.
    pub open: bool,
    /// Dialog title.
    pub title: String,
    /// Dialog description.
    pub description: String,
    /// Worktree path (mono line).
    pub path: String,
    /// Branch line (`Branch: …`).
    pub branch_line: String,
    /// Clean/merged status line.
    pub status_line: String,
    /// Blocker lines (red).
    pub blockers: Vec<String>,
    /// Show the force checkbox row.
    pub show_force: bool,
    /// Force checkbox state.
    pub force: bool,
    /// Delete-branch checkbox state.
    pub delete_branch: bool,
    /// Delete-branch checkbox enabled (merged only).
    pub delete_branch_enabled: bool,
    /// Ignored-files line (empty when none).
    pub ignored_line: String,
    /// Loading line while inspecting.
    pub loading_line: String,
    /// Failure line.
    pub error: String,
    /// Remove button label.
    pub remove_label: String,
    /// Remove button enabled.
    pub remove_enabled: bool,
    /// The worktree is gone (Done button instead).
    pub removed: bool,
    /// A call is in flight.
    pub busy: bool,
}

impl WorktreeView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.title),
            text(&self.description),
            text(&self.path),
            text(&self.branch_line),
            text(&self.status_line),
            Value::list(self.blockers.iter().map(|line| text(line)).collect()),
            flag(self.show_force),
            flag(self.force),
            flag(self.delete_branch),
            flag(self.delete_branch_enabled),
            text(&self.ignored_line),
            text(&self.loading_line),
            text(&self.error),
            text(&self.remove_label),
            flag(self.remove_enabled),
            flag(self.removed),
            flag(self.busy),
        ])
    }
}

/// Proposed Contract shape `ArchivedBar`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArchivedBarView {
    /// The bar shows (selected thread is archived).
    pub visible: bool,
    /// Archived thread id.
    pub thread_id: String,
}

impl ArchivedBarView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![flag(self.visible), text(&self.thread_id)])
    }
}

/// Proposed Contract shape `ArchivedDialog`.
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct ArchivedView {
    /// The dialog is open.
    pub open: bool,
    /// Dialog title (`Archived`).
    pub title: String,
    /// Dialog description (project name).
    pub description: String,
    /// Search text.
    pub query: String,
    /// All-projects scope.
    pub scope_all: bool,
    /// Date range id.
    pub date_range: String,
    /// Changed-files switch.
    pub has_changes: bool,
    /// Result line.
    pub result_line: String,
    /// Empty-state title.
    pub empty_title: String,
    /// Failure line.
    pub error: String,
    /// A search is in flight.
    pub loading: bool,
    /// More pages exist (Load more).
    pub has_more: bool,
}

impl ArchivedView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.title),
            text(&self.description),
            text(&self.query),
            flag(self.scope_all),
            text(&self.date_range),
            flag(self.has_changes),
            text(&self.result_line),
            text(&self.empty_title),
            text(&self.error),
            flag(self.loading),
            flag(self.has_more),
        ])
    }
}

/// Proposed Contract shape `ArchivedRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArchivedRowView {
    /// Thread id.
    pub id: String,
    /// Row test id (`archived-thread-{id}`).
    pub test_id: String,
    /// Title.
    pub title: String,
    /// Snippet or `Title match`.
    pub detail: String,
    /// Project name (all-projects scope).
    pub project_name: String,
    /// Relative time label.
    pub time_label: String,
    /// Highlighted row.
    pub selected: bool,
}

impl ArchivedRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.test_id),
            text(&self.title),
            text(&self.detail),
            text(&self.project_name),
            text(&self.time_label),
            flag(self.selected),
        ])
    }
}

/// Proposed Contract shape `PaletteState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PaletteView {
    /// The palette is open.
    pub open: bool,
    /// Search text.
    pub query: String,
    /// Input placeholder.
    pub placeholder: String,
    /// Empty-state copy (shown when no rows).
    pub empty_text: String,
    /// Highlighted row index.
    pub selected: f64,
}

impl PaletteView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.query),
            text(&self.placeholder),
            text(&self.empty_text),
            num(self.selected),
        ])
    }
}

/// Proposed Contract shape `PaletteRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PaletteRowView {
    /// Row id.
    pub id: String,
    /// Row test id (`palette-item-{id}`).
    pub test_id: String,
    /// Group label.
    pub group: String,
    /// Title.
    pub title: String,
    /// Secondary text.
    pub detail: String,
    /// Icon name.
    pub icon: String,
    /// Archived chip shows.
    pub archived: bool,
    /// Highlighted row.
    pub selected: bool,
    /// Shortcut label ("" = none).
    pub shortcut: String,
    /// Group header row (not selectable).
    pub header: bool,
}

impl PaletteRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.test_id),
            text(&self.group),
            text(&self.title),
            text(&self.detail),
            text(&self.icon),
            flag(self.archived),
            flag(self.selected),
            text(&self.shortcut),
            flag(self.header),
        ])
    }
}

/// Proposed Contract shape `CoordinatorState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CoordinatorView {
    /// Draft purpose (`thread` / `coordinator`).
    pub purpose: String,
    /// Draft eyebrow line.
    pub eyebrow: String,
    /// Draft hint line.
    pub hint: String,
    /// Composer placeholder for the draft/thread.
    pub placeholder: String,
    /// Draft project id.
    pub project_id: String,
    /// Draft project name.
    pub project_name: String,
    /// Send refusal reason (empty = send allowed).
    pub send_reason: String,
    /// The selected thread is a Coordinator.
    pub is_coordinator: bool,
    /// Titlebar label (`Project coordinator`).
    pub titlebar_label: String,
    /// Edits-not-blocked chip (empty when enforced).
    pub chip: String,
    /// Refresh-context button label.
    pub refresh_label: String,
    /// Refresh-context enabled.
    pub refresh_enabled: bool,
    /// A create/refresh is in flight.
    pub busy: bool,
    /// Failure line.
    pub error: String,
}

impl CoordinatorView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.purpose),
            text(&self.eyebrow),
            text(&self.hint),
            text(&self.placeholder),
            text(&self.project_id),
            text(&self.project_name),
            text(&self.send_reason),
            flag(self.is_coordinator),
            text(&self.titlebar_label),
            text(&self.chip),
            text(&self.refresh_label),
            flag(self.refresh_enabled),
            flag(self.busy),
            text(&self.error),
        ])
    }
}

/// Proposed Contract shape `SessionsState`.
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct SessionsView {
    /// The dialog is open.
    pub open: bool,
    /// Dialog title.
    pub title: String,
    /// Dialog description.
    pub description: String,
    /// Search text.
    pub query: String,
    /// Search placeholder.
    pub search_placeholder: String,
    /// Agent filter label.
    pub agent_label: String,
    /// Project filter label.
    pub project_label: String,
    /// The project filter shows (scoped open).
    pub show_project_filter: bool,
    /// Primary button label.
    pub primary_label: String,
    /// Primary button enabled.
    pub primary_enabled: bool,
    /// Footer line.
    pub footer_line: String,
    /// Empty-state title.
    pub empty_title: String,
    /// Empty-state body / failure line.
    pub empty_body: String,
    /// Empty-state action label ("" = none).
    pub empty_action: String,
    /// Per-provider failure lines.
    pub errors: Vec<String>,
    /// First load is in flight.
    pub loading: bool,
    /// A resume is in flight.
    pub opening: bool,
    /// Previous button shows.
    pub show_previous: bool,
    /// Next button shows.
    pub show_next: bool,
    /// Load-more button shows.
    pub show_load_more: bool,
}

impl SessionsView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.title),
            text(&self.description),
            text(&self.query),
            text(&self.search_placeholder),
            text(&self.agent_label),
            text(&self.project_label),
            flag(self.show_project_filter),
            text(&self.primary_label),
            flag(self.primary_enabled),
            text(&self.footer_line),
            text(&self.empty_title),
            text(&self.empty_body),
            text(&self.empty_action),
            Value::list(self.errors.iter().map(|line| text(line)).collect()),
            flag(self.loading),
            flag(self.opening),
            flag(self.show_previous),
            flag(self.show_next),
            flag(self.show_load_more),
        ])
    }
}

/// Proposed Contract shape `SessionRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionRowView {
    /// Row id (`{provider}:{id}`).
    pub id: String,
    /// Provider kind.
    pub provider: String,
    /// Session title.
    pub title: String,
    /// Provider · folder subtitle.
    pub subtitle: String,
    /// Relative time label.
    pub time_label: String,
    /// `In Koko` badge shows.
    pub in_koko: bool,
    /// Highlighted row.
    pub selected: bool,
}

impl SessionRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.provider),
            text(&self.title),
            text(&self.subtitle),
            text(&self.time_label),
            flag(self.in_koko),
            flag(self.selected),
        ])
    }
}

/// Proposed Contract shape `SessionFilterRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionFilterView {
    /// Filter id (kind / project id; empty = all).
    pub id: String,
    /// Label.
    pub label: String,
    /// Detail (`Not installed`).
    pub detail: String,
    /// Chosen filter.
    pub selected: bool,
}

impl SessionFilterView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.label),
            text(&self.detail),
            flag(self.selected),
        ])
    }
}

/// Proposed Contract shape `DockState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DockView {
    /// The dock is open.
    pub open: bool,
    /// Dock width in px.
    pub width: f64,
    /// Active panel id.
    pub active_panel: String,
    /// Active tab key.
    pub active_tab: String,
    /// The environment overlay is open.
    pub environment_open: bool,
    /// Explorer search text.
    pub explorer_query: String,
    /// Empty-state copy when no panel is open.
    pub empty_text: String,
}

impl DockView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            num(self.width),
            text(&self.active_panel),
            text(&self.active_tab),
            flag(self.environment_open),
            text(&self.explorer_query),
            text(&self.empty_text),
        ])
    }
}

/// Proposed Contract shape `DockPanelRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DockPanelView {
    /// Panel id.
    pub id: String,
    /// Panel label.
    pub label: String,
    /// The panel is open (has a tab).
    pub open: bool,
    /// The panel is active.
    pub active: bool,
}

impl DockPanelView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.label),
            flag(self.open),
            flag(self.active),
        ])
    }
}

/// Proposed Contract shape `DockTabRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DockTabView {
    /// Tab key.
    pub key: String,
    /// Tab test id (`dock-tab-{key}`).
    pub test_id: String,
    /// Tab kind id.
    pub kind: String,
    /// Tab title.
    pub title: String,
    /// Active tab.
    pub active: bool,
    /// The tab can close.
    pub closable: bool,
}

impl DockTabView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.key),
            text(&self.test_id),
            text(&self.kind),
            text(&self.title),
            flag(self.active),
            flag(self.closable),
        ])
    }
}

/// Proposed Contract shape `DockContentRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DockRowView {
    /// Row id.
    pub id: String,
    /// Row test id.
    pub test_id: String,
    /// Title.
    pub title: String,
    /// Secondary text.
    pub detail: String,
    /// Badge text.
    pub badge: String,
    /// Row kind.
    pub kind: String,
    /// Tree depth.
    pub depth: f64,
    /// Action id for `dockContentAction`.
    pub action: String,
    /// Control value (setting rows).
    pub value: String,
}

impl DockRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.test_id),
            text(&self.title),
            text(&self.detail),
            text(&self.badge),
            text(&self.kind),
            num(self.depth),
            text(&self.action),
            text(&self.value),
        ])
    }
}

/// Proposed Contract shape `ChangesState`.
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct ChangesView {
    /// Active scope id.
    pub scope: String,
    /// Caption line under the scope control.
    pub caption: String,
    /// Centered empty-state copy ("" = hidden).
    pub empty_text: String,
    /// A diff fetch is in flight.
    pub loading: bool,
    /// Visible error line ("" = none).
    pub error: String,
    /// Selected thread's project name.
    pub project_name: String,
    /// `Local`, `Worktree`, or the remote machine name.
    pub running_in: String,
    /// Current branch.
    pub branch: String,
    /// Ahead/behind detail ("" = in sync).
    pub branch_detail: String,
    /// Dirty-file count for the commit badge.
    pub commit_count: f64,
    /// The commit row can fire.
    pub commit_enabled: bool,
    /// The workspace is a git repository.
    pub is_git: bool,
    /// Why git state is unavailable ("" = none).
    pub issue: String,
    /// `#n title` of the branch PR ("" = none).
    pub pr_label: String,
    /// Branch PR number (0 = none).
    pub pr_number: f64,
    /// Picked turn id ("" = none).
    pub turn_id: String,
    /// Picked commit hash ("" = none).
    pub commit: String,
    /// File whose patch is expanded ("" = none).
    pub expanded_path: String,
    /// Expanded patch text.
    pub patch_text: String,
    /// Patch state: "", `loading`, `ready`, `binary`, `failed`.
    pub patch_state: String,
    /// The expanded patch was truncated.
    pub patch_truncated: bool,
    /// Changed-file count of the current diff.
    pub file_count: f64,
    /// A `git.commit` is in flight.
    pub commit_busy: bool,
    /// A `github.pr.create` is in flight.
    pub pr_busy: bool,
}

impl ChangesView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.scope),
            text(&self.caption),
            text(&self.empty_text),
            flag(self.loading),
            text(&self.error),
            text(&self.project_name),
            text(&self.running_in),
            text(&self.branch),
            text(&self.branch_detail),
            num(self.commit_count),
            flag(self.commit_enabled),
            flag(self.is_git),
            text(&self.issue),
            text(&self.pr_label),
            num(self.pr_number),
            text(&self.turn_id),
            text(&self.commit),
            text(&self.expanded_path),
            text(&self.patch_text),
            text(&self.patch_state),
            flag(self.patch_truncated),
            num(self.file_count),
            flag(self.commit_busy),
            flag(self.pr_busy),
        ])
    }
}

/// Proposed Contract shape `TerminalState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TerminalView {
    /// Active terminal id.
    pub active_id: String,
    /// Output text (lines joined).
    pub output: String,
    /// Input line text.
    pub input: String,
    /// The active process is alive.
    pub running: bool,
    /// Empty-state copy when no terminal exists.
    pub empty_text: String,
}

impl TerminalView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.active_id),
            text(&self.output),
            text(&self.input),
            flag(self.running),
            text(&self.empty_text),
        ])
    }
}

/// Proposed Contract shape `TerminalRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TerminalRowView {
    /// Terminal id.
    pub id: String,
    /// Tab title.
    pub title: String,
    /// The process is alive.
    pub running: bool,
    /// Active terminal.
    pub active: bool,
}

impl TerminalRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.title),
            flag(self.running),
            flag(self.active),
        ])
    }
}

/// Proposed Contract shape `UsageState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsageView {
    /// Period id.
    pub period: String,
    /// A fetch is in flight.
    pub loading: bool,
    /// Failure line.
    pub error: String,
    /// Verbatim footnote.
    pub footnote: String,
    /// Totals line.
    pub total_line: String,
}

impl UsageView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.period),
            flag(self.loading),
            text(&self.error),
            text(&self.footnote),
            text(&self.total_line),
        ])
    }
}

/// Proposed Contract shape `UsageRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsageRowView {
    /// Bucket key.
    pub key: String,
    /// Row label.
    pub label: String,
    /// Turns.
    pub turns: f64,
    /// Input tokens.
    pub input_tokens: f64,
    /// Output tokens.
    pub output_tokens: f64,
    /// Cache tokens.
    pub cache_tokens: f64,
    /// Cost label (`$1.23`).
    pub cost_label: String,
}

impl UsageRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.key),
            text(&self.label),
            num(self.turns),
            num(self.input_tokens),
            num(self.output_tokens),
            num(self.cache_tokens),
            text(&self.cost_label),
        ])
    }
}

/// Proposed Contract shape `FindState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FindView {
    /// The find bar is open.
    pub open: bool,
    /// Query text.
    pub query: String,
    /// Count label (`3 of 12`, `No results`).
    pub count_label: String,
    /// Failure line.
    pub error: String,
    /// Case-sensitive matching.
    pub case_sensitive: bool,
    /// Jump target row key/prefix.
    pub jump_key: String,
    /// Jump revision (scroll trigger).
    pub jump_rev: f64,
    /// Focus revision.
    pub focus_rev: f64,
    /// A search is in flight.
    pub loading: bool,
    /// More matches exist beyond the loaded pages and no
    /// page is in flight (load-more affordance gate).
    pub has_more: bool,
}

impl FindView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.query),
            text(&self.count_label),
            text(&self.error),
            flag(self.case_sensitive),
            text(&self.jump_key),
            num(self.jump_rev),
            num(self.focus_rev),
            flag(self.loading),
            flag(self.has_more),
        ])
    }
}

/// Proposed Contract shape `MachineState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MachineView {
    /// Row label (machine name or `All machines`).
    pub label: String,
    /// The local machine is connected.
    pub connected: bool,
    /// Warn dot (a machine is offline/link-down).
    pub warn: bool,
    /// Several machines exist (filter menu, not a shortcut).
    pub multi: bool,
    /// Footer line (`4 machines · 1 offline`).
    pub footer: String,
}

impl MachineView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.label),
            flag(self.connected),
            flag(self.warn),
            flag(self.multi),
            text(&self.footer),
        ])
    }
}

/// Proposed Contract shape `EnvironmentState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EnvironmentView {
    /// The overlay is open.
    pub open: bool,
    /// Current branch.
    pub branch: String,
    /// Base branch.
    pub base_branch: String,
    /// The thread runs in a worktree.
    pub use_worktree: bool,
    /// Worktree branch, when in one.
    pub worktree_branch: String,
    /// Provider label.
    pub provider_label: String,
    /// Model label.
    pub model: String,
    /// Permission mode label.
    pub permission_mode: String,
    /// Working directory.
    pub cwd: String,
}

impl EnvironmentView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.branch),
            text(&self.base_branch),
            flag(self.use_worktree),
            text(&self.worktree_branch),
            text(&self.provider_label),
            text(&self.model),
            text(&self.permission_mode),
            text(&self.cwd),
        ])
    }
}

/// Proposed Contract shape `AddProjectState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AddProjectView {
    /// The browser is open.
    pub open: bool,
    /// Folder being listed.
    pub path: String,
    /// Parent folder (empty at the root).
    pub parent: String,
    /// Folder names (parallel to `paths`).
    pub names: Vec<String>,
    /// Folder paths.
    pub paths: Vec<String>,
    /// More folders exist.
    pub has_more: bool,
    /// A call is in flight.
    pub loading: bool,
    /// Failure line.
    pub error: String,
}

impl AddProjectView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.path),
            text(&self.parent),
            Value::list(self.names.iter().map(|name| text(name)).collect()),
            Value::list(self.paths.iter().map(|path| text(path)).collect()),
            flag(self.has_more),
            flag(self.loading),
            text(&self.error),
        ])
    }
}

/// Proposed Contract shape `ForkState`.
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct ForkView {
    /// The sheet is open.
    pub open: bool,
    /// `fork` or `move`.
    pub mode: String,
    /// Sheet title.
    pub title: String,
    /// Chosen machine id.
    pub machine_id: String,
    /// Chosen harness kind.
    pub provider_kind: String,
    /// Hand-off note.
    pub note: String,
    /// The note fetch is in flight.
    pub note_loading: bool,
    /// Push-origin switch.
    pub push_origin: bool,
    /// Provision switch (move).
    pub provision: bool,
    /// Confirm enabled.
    pub confirm_enabled: bool,
    /// Confirm label.
    pub confirm_label: String,
    /// A confirm is in flight.
    pub sending: bool,
    /// Failure line.
    pub error: String,
    /// Target machines.
    pub machines: Vec<ForkMachineView>,
    /// Harness kinds offered.
    pub agents: Vec<String>,
}

impl ForkView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.mode),
            text(&self.title),
            text(&self.machine_id),
            text(&self.provider_kind),
            text(&self.note),
            flag(self.note_loading),
            flag(self.push_origin),
            flag(self.provision),
            flag(self.confirm_enabled),
            text(&self.confirm_label),
            flag(self.sending),
            text(&self.error),
            Value::list(
                self.machines
                    .iter()
                    .map(ForkMachineView::to_value)
                    .collect(),
            ),
            Value::list(self.agents.iter().map(|kind| text(kind)).collect()),
        ])
    }
}

/// Proposed Contract shape `ForkMachineRow`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ForkMachineView {
    /// Machine id.
    pub id: String,
    /// Machine name.
    pub name: String,
}

impl ForkMachineView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![text(&self.id), text(&self.name)])
    }
}

/// Proposed Contract shape `SpaceRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpaceRowView {
    /// Space id (empty = all spaces).
    pub id: String,
    /// Space name.
    pub name: String,
    /// Accent color.
    pub color: String,
    /// The active space.
    pub active: bool,
}

impl SpaceRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.name),
            text(&self.color),
            flag(self.active),
        ])
    }
}

/// Proposed Contract shape `ShellState` (rail, panes, zoom).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShellView {
    /// Rail page id.
    pub rail_page: String,
    /// Split direction (`right` / `down`; empty = no split).
    pub split_dir: String,
    /// Pane thread ids.
    pub panes: Vec<String>,
    /// Active pane index.
    pub active_pane: f64,
    /// Interface zoom factor.
    pub zoom: f64,
    /// Zoom label (`125%`).
    pub zoom_label: String,
    /// Zoom revision.
    pub zoom_rev: f64,
    /// Agent providers are being re-checked.
    pub agents_checking: bool,
    /// Caught-up copy for the attention-filtered sidebar.
    pub caught_up_text: String,
    /// The new-space name entry is open.
    pub new_space_open: bool,
    /// Typed new-space name.
    pub new_space_name: String,
    /// A space create is in flight.
    pub new_space_sending: bool,
    /// The entry renames an existing space.
    pub new_space_rename: bool,
}

impl ShellView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.rail_page),
            text(&self.split_dir),
            Value::list(self.panes.iter().map(|pane| text(pane)).collect()),
            num(self.active_pane),
            num(self.zoom),
            text(&self.zoom_label),
            num(self.zoom_rev),
            flag(self.agents_checking),
            text(&self.caught_up_text),
            flag(self.new_space_open),
            text(&self.new_space_name),
            flag(self.new_space_sending),
            flag(self.new_space_rename),
        ])
    }
}

impl Koko {
    /// Finds a thread by id (live list, then the archived snapshot).
    fn shell_thread(&self, thread_id: &str) -> Option<&ThreadSummary> {
        self.threads
            .iter()
            .find(|thread| thread.id == thread_id)
            .or_else(|| {
                self.shell
                    .archived_selected
                    .as_ref()
                    .filter(|thread| thread.id == thread_id)
            })
    }

    /// The top-level root of a (possibly delegated) thread.
    fn shell_root_thread<'a>(&'a self, thread: &'a ThreadSummary) -> &'a ThreadSummary {
        let mut current = thread;
        for _ in 0..16 {
            match &current.parent_thread_id {
                Some(parent) => match self.shell_thread(parent) {
                    Some(next) => current = next,
                    None => break,
                },
                None => break,
            }
        }
        current
    }

    /// Current attention items (core math over live signals).
    #[must_use]
    pub fn shell_attention_items(&self) -> Vec<AttentionItem> {
        attention_items(
            &self.threads,
            &self.activity,
            &self.unread,
            &self.attention_dismissals,
        )
    }

    /// Selects a thread: clears unread, withdraws its sticky
    /// toasts, swaps dock memory, opens the transcript.
    pub fn shell_select_thread(&mut self, thread_id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        if let Some(previous) = self.selected_id.clone()
            && previous != thread_id
        {
            self.shell.prev_selected_id = Some(previous.clone());
            self.shell.dock.save_thread(&previous);
        }
        self.unread.remove(thread_id);
        self.shell.toasts.retain(|toast| {
            !(toast.kind.is_sticky() && toast.thread_id.as_deref() == Some(thread_id))
        });
        if self
            .shell
            .archived_selected
            .as_ref()
            .is_some_and(|thread| thread.id != thread_id)
        {
            self.shell.archived_selected = None;
        }
        self.selected_id = Some(thread_id.to_string());
        self.draft_project_id = None;
        self.draft_chosen = true;
        self.shell.draft = CoordinatorDraft {
            purpose: DraftPurpose::Thread,
            project_id: None,
            project_name: None,
        };
        self.transcript = Some(TranscriptState::new(thread_id));
        self.transcript_dirty = false;
        self.shell.dock.load_thread(thread_id);
        if self.shell.find.thread_id != thread_id {
            self.shell.find = FindUi {
                open: self.shell.find.open,
                thread_id: thread_id.to_string(),
                ..FindUi::default()
            };
        }
        if self.shell.changes.thread_id != thread_id {
            self.shell.changes.reset_for_thread(thread_id);
        }
        if self.shell.dock.open && self.shell.dock.active_panel == ShellPanel::Changes {
            frames.extend(self.shell_changes_refresh());
            frames.extend(self.git_graph_fetch());
        }
        if self.link.is_live() {
            frames.extend(self.link.open_thread(thread_id).send);
        }
        frames.extend(self.on_surface_changed());
        frames
    }

    /// Opens a draft surface (thread or coordinator purpose).
    pub fn shell_open_draft(
        &mut self,
        project_id: Option<String>,
        purpose: DraftPurpose,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        if let Some(previous) = self.selected_id.clone() {
            self.shell.dock.save_thread(&previous);
        }
        self.selected_id = None;
        self.draft_chosen = true;
        self.transcript = None;
        self.shell.archived_selected = None;
        let project_name = project_id
            .as_deref()
            .and_then(|id| self.projects.iter().find(|project| project.id == id))
            .map(|project| project.name.clone());
        self.shell.draft = CoordinatorDraft {
            purpose,
            project_id: project_id.clone(),
            project_name,
        };
        self.draft_project_id = project_id;
        if self.link.is_live() {
            frames.extend(self.link.close_thread().send);
        }
        frames.extend(self.on_surface_changed());
        frames
    }

    /// The composer draft key for a coordinator draft, when one
    /// is active (the parent's `composer_key` checks this first).
    #[must_use]
    pub fn shell_coordinator_draft_key(&self) -> Option<String> {
        if self.selected_id.is_none() && self.shell.draft.purpose == DraftPurpose::Coordinator {
            Some(self.shell.draft.draft_key())
        } else {
            None
        }
    }

    /// Pushes a toast, capping the visible stack at three
    /// (oldest non-sticky evicted first). Returns the toast id.
    #[allow(clippy::too_many_arguments, reason = "mirrors wire params")]
    pub fn shell_push_toast(
        &mut self,
        store: &Store,
        kind: ToastKind,
        title: String,
        body: String,
        thread_id: Option<String>,
        action: ToastAction,
        ttl_ms: Option<f64>,
    ) -> u64 {
        self.shell.toast_seq += 1;
        let id = self.shell.toast_seq;
        let os_post = kind.is_agent() && !self.shell.window_focused;
        if os_post && let Some(thread_id) = &thread_id {
            self.shell.os_notice = Some(OsNotice {
                thread_id: thread_id.clone(),
                title: title.clone(),
                body: body.clone(),
            });
        }
        self.shell.toasts.push(Toast {
            id,
            kind,
            title,
            body,
            thread_id,
            action,
            created_ms: crate::host::monotonic_ms(store),
            ttl_ms,
            os_post,
        });
        while self.shell.toasts.len() > MAX_VISIBLE_TOASTS {
            let evict = self
                .shell
                .toasts
                .iter()
                .position(|toast| !toast.kind.is_sticky())
                .unwrap_or(0);
            self.shell.toasts.remove(evict);
        }
        id
    }

    /// Settings-save toast passthrough (the settings module's
    /// own queue renders in-page; this mirrors saves into the
    /// shell stack when the parent prefers one stack).
    pub fn shell_settings_toast(&mut self, store: &Store, title: &str, detail: &str) {
        self.shell_push_toast(
            store,
            ToastKind::Settings,
            title.to_string(),
            detail.to_string(),
            None,
            ToastAction::None,
            Some(DEFAULT_TOAST_TTL_MS),
        );
    }

    /// Expires toasts by the monotonic clock; true when the
    /// stack changed (the parent announces).
    pub fn shell_tick(&mut self, store: &Store) -> bool {
        let now = crate::host::monotonic_ms(store);
        let before = self.shell.toasts.len();
        self.shell
            .toasts
            .retain(|toast| toast.ttl_ms.is_none_or(|ttl| now - toast.created_ms < ttl));
        self.shell.toasts.len() != before
    }

    /// Whether an agent toast may show for a thread right now.
    fn shell_agent_toast_allowed(&self, root_id: &str) -> bool {
        if !self.shell.notifications_enabled {
            return false;
        }
        !(self.shell.window_focused && self.selected_id.as_deref() == Some(root_id))
    }

    /// Agent-toast title/body context: delegated children
    /// announce on their root thread.
    fn shell_toast_context(&self, thread: &ThreadSummary) -> (String, String, String) {
        let root = self.shell_root_thread(thread);
        let agent = provider_label(&thread.provider.kind);
        if root.id == thread.id {
            (root.id.clone(), thread_title(root), agent)
        } else {
            (
                root.id.clone(),
                format!(
                    "{} \u{b7} {} needs your input",
                    thread_title(root),
                    thread_title(thread)
                ),
                agent,
            )
        }
    }

    /// Folds one daemon event into toasts + unread. The parent
    /// calls this from its event fold (after `upsert_thread`).
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub fn shell_on_event(&mut self, store: &Store, event: &RawEvent) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(thread_id) = event.thread_id.clone() else {
            return frames;
        };
        let kind = event.kind.as_deref().unwrap_or_default();
        if matches!(kind, "turn_completed" | "turn_failed")
            && self.selected_id.as_deref() == Some(thread_id.as_str())
            && self.shell.dock.open
            && self.shell.dock.active_panel == ShellPanel::Changes
        {
            frames.extend(self.shell_changes_refresh());
        }
        let dedupe = format!("{thread_id}:{}:{kind}", event.seq);
        match kind {
            "turn_completed" => {
                let completed =
                    event.body.get("stop_reason").and_then(Json::as_str) == Some("completed");
                if !completed {
                    return frames;
                }
                let Some(thread) = self.shell_thread(&thread_id).cloned() else {
                    return frames;
                };
                if !thread.is_child() && self.selected_id.as_deref() != Some(&thread_id) {
                    self.unread.insert(thread_id.clone());
                    self.shell.persist_dirty = true;
                }
                let (root_id, title, _agent) = self.shell_toast_context(&thread);
                if self.shell_agent_toast_allowed(&root_id) && self.shell.announced.insert(dedupe) {
                    self.shell_push_toast(
                        store,
                        ToastKind::Done,
                        title,
                        "Finished working".to_string(),
                        Some(root_id),
                        ToastAction::OpenThread,
                        Some(TOAST_TTL_MS),
                    );
                }
            }
            "turn_failed" => {
                let Some(thread) = self.shell_thread(&thread_id).cloned() else {
                    return frames;
                };
                let body = event
                    .body
                    .get("problem")
                    .and_then(|problem| problem.get("title"))
                    .and_then(Json::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        let error = event
                            .body
                            .get("error")
                            .and_then(Json::as_str)
                            .unwrap_or("The turn failed.");
                        format!("Failed: {error}")
                    });
                let (root_id, title, _agent) = self.shell_toast_context(&thread);
                if self.shell_agent_toast_allowed(&root_id) && self.shell.announced.insert(dedupe) {
                    self.shell_push_toast(
                        store,
                        ToastKind::Failed,
                        title,
                        body,
                        Some(root_id),
                        ToastAction::OpenThread,
                        Some(TOAST_TTL_MS),
                    );
                }
            }
            "approval_requested" | "user_input_requested" => {
                let Some(thread) = self.shell_thread(&thread_id).cloned() else {
                    return frames;
                };
                let (root_id, title, agent) = self.shell_toast_context(&thread);
                if !self.shell_agent_toast_allowed(&root_id) || !self.shell.announced.insert(dedupe)
                {
                    return frames;
                }
                let (toast_kind, body) = approval_toast_body(&event.body, &agent, &title);
                self.shell_push_toast(
                    store,
                    toast_kind,
                    title,
                    body,
                    Some(root_id),
                    ToastAction::OpenThread,
                    None,
                );
            }
            "approval_resolved" => {
                self.shell.toasts.retain(|toast| {
                    !(toast.kind.is_sticky()
                        && toast.thread_id.as_deref() == Some(thread_id.as_str()))
                });
            }
            "account_wait_ended" => {
                if event.body.get("cancelled").and_then(Json::as_bool) == Some(true) {
                    return frames;
                }
                let Some(thread) = self.shell_thread(&thread_id).cloned() else {
                    return frames;
                };
                let body = event
                    .body
                    .get("text")
                    .and_then(Json::as_str)
                    .unwrap_or_default()
                    .to_string();
                if body.is_empty() {
                    return frames;
                }
                let (root_id, title, _agent) = self.shell_toast_context(&thread);
                if self.shell_agent_toast_allowed(&root_id) && self.shell.announced.insert(dedupe) {
                    self.shell_push_toast(
                        store,
                        ToastKind::Resumed,
                        title,
                        body,
                        Some(root_id),
                        ToastAction::OpenThread,
                        Some(TOAST_TTL_MS),
                    );
                }
            }
            "thread_created"
                if self.shell.pending_handoff_thread.as_deref() == Some(&thread_id) =>
            {
                self.shell.pending_handoff_thread = None;
                return self.shell_select_thread(&thread_id);
            }
            _ => {}
        }
        if self.shell.announced.len() > 8192 {
            let keep: Vec<String> = self.shell.announced.iter().skip(4096).cloned().collect();
            self.shell.announced = keep.into_iter().collect();
        }
        frames
    }

    /// Folds a settings document change (notifications gate).
    pub fn shell_on_settings_changed(&mut self, settings: &Json) {
        if let Some(enabled) = settings.get("notifications").and_then(Json::as_bool) {
            self.shell.notifications_enabled = enabled;
        }
    }

    /// Bell press: toggles the attention filter.
    pub fn shell_bell_toggle(&mut self) {
        self.filter.attention = !self.filter.attention;
        self.shell.persist_dirty = true;
    }

    /// Dismiss-all: records each item's `last_seq`, clears unread.
    pub fn shell_dismiss_all_attention(&mut self) {
        let items = self.shell_attention_items();
        let (unread, dismissals) = dismiss_attention_signals(&items, &self.attention_dismissals);
        self.unread = unread;
        self.attention_dismissals = dismissals;
        self.shell.persist_dirty = true;
    }

    /// Marks a thread unread (core signal update).
    pub fn shell_mark_unread(&mut self, thread_id: &str) {
        let (unread, dismissals) =
            mark_unread_signals(&self.unread, &self.attention_dismissals, thread_id);
        self.unread = unread;
        self.attention_dismissals = dismissals;
        self.shell.persist_dirty = true;
    }

    /// ⌘⇧A: cycles to the next attention thread and selects it.
    pub fn shell_next_attention(&mut self) -> Vec<String> {
        let items = self.shell_attention_items();
        match next_attention_thread_id(&items, self.selected_id.as_deref()) {
            Some(thread_id) => {
                let thread_id = thread_id.to_string();
                self.shell_select_thread(&thread_id)
            }
            None => Vec::new(),
        }
    }

    /// Archives a thread (Undo toast; the open thread stays on
    /// screen read-only behind the archived bar).
    pub fn shell_archive_thread(&mut self, store: &Store, thread_id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(thread) = self.shell_thread(thread_id).cloned() else {
            return frames;
        };
        frames.extend(
            self.link
                .surface_call(
                    "threads.archive",
                    methods::threads::ARCHIVE,
                    json!({ "thread_id": thread_id }),
                )
                .send,
        );
        if self.selected_id.as_deref() == Some(thread_id) {
            let mut snapshot = thread.clone();
            snapshot.status = ThreadStatus::Archived;
            self.shell.archived_selected = Some(snapshot);
        }
        self.threads.retain(|candidate| candidate.id != thread_id);
        *self
            .archived_counts
            .entry(thread.project_id.clone())
            .or_insert(0) += 1;
        self.unread.remove(thread_id);
        self.shell_push_toast(
            store,
            ToastKind::Archived,
            "Thread archived".to_string(),
            thread_title(&thread),
            Some(thread_id.to_string()),
            ToastAction::UndoArchive {
                thread_id: thread_id.to_string(),
            },
            Some(ARCHIVE_TOAST_TTL_MS),
        );
        frames
    }

    /// Un-archives a thread.
    pub fn shell_unarchive_thread(&mut self, thread_id: &str) -> Vec<String> {
        let frames = self
            .link
            .surface_call(
                "threads.unarchive",
                methods::threads::UNARCHIVE,
                json!({ "thread_id": thread_id }),
            )
            .send;
        if self
            .shell
            .archived_selected
            .as_ref()
            .is_some_and(|thread| thread.id == thread_id)
        {
            self.shell.archived_selected = None;
        }
        self.shell.archived.rows.retain(|row| row.id != thread_id);
        frames
    }

    /// Runs a toast's action button.
    pub fn shell_toast_action(&mut self, store: &Store, toast_id: u64) -> Vec<String> {
        let Some(position) = self
            .shell
            .toasts
            .iter()
            .position(|toast| toast.id == toast_id)
        else {
            return Vec::new();
        };
        let toast = self.shell.toasts.remove(position);
        match toast.action {
            ToastAction::None => Vec::new(),
            ToastAction::OpenThread => match toast.thread_id {
                Some(thread_id) => self.shell_select_thread(&thread_id),
                None => Vec::new(),
            },
            ToastAction::UndoArchive { thread_id } => self.shell_unarchive_thread(&thread_id),
            ToastAction::UndoSpaceMove {
                project_id,
                space_id,
            } => self.shell_move_project_space(store, &project_id, space_id, false),
        }
    }
}

/// Approval/question toast kind + body from an event body. Pure.
#[must_use]
pub fn approval_toast_body(body: &Json, agent: &str, _title: &str) -> (ToastKind, String) {
    let approval = body.get("approval").unwrap_or(body);
    let tool_name = approval
        .get("tool_name")
        .and_then(Json::as_str)
        .unwrap_or_default();
    let questions = approval
        .get("questions")
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    let question_text = questions
        .first()
        .and_then(|question| question.get("question"))
        .and_then(Json::as_str)
        .unwrap_or_default();
    let is_question = !questions.is_empty()
        || matches!(tool_name, "AskUserQuestion" | "koko_ask_user")
        || body.get("questions").is_some();
    if is_question {
        let body = if questions.len() > 1 || question_text.is_empty() {
            format!("{agent} is waiting for your answers")
        } else {
            format!("{agent} is waiting for your answer: {question_text}")
        };
        return (ToastKind::Question, body);
    }
    let summary = approval
        .get("summary")
        .and_then(Json::as_str)
        .unwrap_or_default();
    let body = match tool_name {
        "koko_request_pick" => {
            let label = approval
                .get("input")
                .and_then(|input| input.get("title"))
                .and_then(Json::as_str)
                .unwrap_or(summary);
            format!("{agent} is waiting for your choice in \u{201c}{label}\u{201d}")
        }
        "koko_request_login" => {
            let service = approval
                .get("input")
                .and_then(|input| input.get("service"))
                .and_then(Json::as_str)
                .unwrap_or("the service");
            format!("{agent} is waiting for you to sign in to {service}")
        }
        "koko_request_secret" => {
            let label = approval
                .get("input")
                .and_then(|input| input.get("label"))
                .and_then(Json::as_str)
                .unwrap_or("a secret");
            format!("{agent} is waiting for {label}")
        }
        _ if !summary.is_empty() => format!("Needs approval: {summary}"),
        _ => format!("{agent} is waiting for your approval"),
    };
    (ToastKind::Approval, body)
}

impl Koko {
    /// Fork/move targets for a thread (other machines). Zero on
    /// a single-machine daemon, which hides the menu items.
    fn shell_fork_targets(&self, thread: &ThreadSummary) -> usize {
        if thread.is_child() || self.shell.machines.len() < 2 {
            0
        } else {
            self.shell.machines.len() - 1
        }
    }

    fn shell_worktree_branch(thread: &ThreadSummary) -> Option<String> {
        thread
            .worktree
            .as_ref()
            .and_then(|worktree| worktree.get("branch"))
            .and_then(Json::as_str)
            .map(str::to_string)
            .filter(|branch| !branch.is_empty())
    }

    /// Builds the open menu's model from live state.
    #[must_use]
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub fn shell_menu_model(&self) -> Option<MenuModel> {
        match self.shell.menu.clone()? {
            OpenMenu::Thread { thread_id } => {
                let thread = self.shell_thread(&thread_id)?;
                Some(thread_menu(&ThreadMenuInput {
                    thread_id: thread_id.clone(),
                    pinned: thread.pinned,
                    unread: self.unread.contains(&thread_id),
                    in_older: thread.older_at.is_some(),
                    keep_out_of_older: thread.keep_out_of_older,
                    coordinator: is_coordinator_thread(thread),
                    fork_targets: self.shell_fork_targets(thread),
                    moved: false,
                    can_open_right: true,
                    can_open_below: true,
                    worktree_branch: Self::shell_worktree_branch(thread),
                }))
            }
            OpenMenu::Titlebar { thread_id } => {
                let thread = self.shell_thread(&thread_id)?;
                let running = matches!(
                    thread.status,
                    ThreadStatus::Running | ThreadStatus::AwaitingApproval
                );
                Some(titlebar_menu(&TitlebarMenuInput {
                    in_split: self.shell.panes.len() > 1,
                    can_split_right: self.shell.panes.len() <= 1,
                    can_split_down: self.shell.panes.len() <= 1,
                    is_subagent: thread.subagent.is_some(),
                    can_stop_subagent: running,
                    worktree: thread.worktree.is_some(),
                    coordinator: is_coordinator_thread(thread),
                    refreshing_context: self.shell.coord_refreshing,
                    context_busy: running || self.shell.coord_refreshing,
                    context_used_tokens: self.shell.coord_context_tokens,
                    pinned: thread.pinned,
                    fork_targets: self.shell_fork_targets(thread),
                    moved: false,
                }))
            }
            OpenMenu::Project { project_id } => {
                let project = self
                    .projects
                    .iter()
                    .find(|project| project.id == project_id)?;
                let order = self.shell_project_order();
                let at = order.iter().position(|id| id == &project_id).unwrap_or(0);
                Some(project_menu(&ProjectMenuInput {
                    project_id: project_id.clone(),
                    is_group: false,
                    can_move_up: at > 0,
                    can_move_down: at + 1 < order.len(),
                    spaces_supported: self.shell.spaces_loaded,
                    spaces: self
                        .shell
                        .spaces
                        .iter()
                        .map(|space| SpaceChoice {
                            id: space.id.clone(),
                            name: space.name.clone(),
                            current: project.space_id.as_deref() == Some(space.id.as_str()),
                        })
                        .collect(),
                    can_provision: self.shell.machines.len() > 1,
                }))
            }
            OpenMenu::Child { child_id } => {
                let child = self.shell_thread(&child_id)?;
                let working = matches!(
                    child.status,
                    ThreadStatus::Running | ThreadStatus::AwaitingApproval
                );
                Some(child_menu(&ChildMenuInput {
                    child_id: child_id.clone(),
                    parent_id: child.parent_thread_id.clone(),
                    delegated: child.delegation.is_some(),
                    working,
                    can_stop: working,
                }))
            }
            OpenMenu::Bell => Some(bell_menu(&BellMenuInput {
                attention_filter: self.filter.attention,
                attention_count: self.shell_attention_items().len(),
            })),
            OpenMenu::Machine => match machine_row(&self.shell_machine_input()) {
                MachineRowModel::FilterMenu { menu, .. } => Some(menu),
                MachineRowModel::SettingsShortcut { .. } => None,
            },
            OpenMenu::App => Some(app_menu(&AppMenuInput {
                is_mac: cfg!(target_os = "macos"),
                agents_checking: self.shell.agents_checking,
                agents_ready: Some(
                    self.composer
                        .providers
                        .iter()
                        .filter(|provider| provider.available)
                        .count(),
                ),
                version: env!("CARGO_PKG_VERSION").to_string(),
            })),
            OpenMenu::Handoff { thread_id } => {
                let thread = self.shell_thread(&thread_id)?;
                Some(handoff_menu(
                    &self.shell_handoff_providers(),
                    &thread.provider.kind,
                ))
            }
        }
    }

    /// Project ids in sidebar order (persisted order, then new).
    fn shell_project_order(&self) -> Vec<String> {
        let mut order: Vec<String> = self
            .project_order
            .iter()
            .filter(|id| self.projects.iter().any(|project| &project.id == *id))
            .cloned()
            .collect();
        for project in &self.projects {
            if !order.contains(&project.id) {
                order.push(project.id.clone());
            }
        }
        order
    }

    fn shell_machine_input(&self) -> MachineMenuInput {
        MachineMenuInput {
            machines: self.shell.machines.clone(),
            selected: self.shell.machine_filter.clone(),
            connected: self.link.is_live(),
            local_name: self.machine_name.clone(),
        }
    }

    fn shell_handoff_providers(&self) -> Vec<HandoffProvider> {
        self.composer
            .providers
            .iter()
            .map(|provider| HandoffProvider {
                kind: provider.kind.clone(),
                available: provider.available,
                default_model: koko_core::composer::default_model(provider)
                    .map(|model| model.display_name.clone()),
            })
            .collect()
    }

    /// Opens a menu (kind + anchor ids from the Contract).
    pub fn shell_menu_open(&mut self, kind: &str, id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        self.shell.menu = match kind {
            "thread" => Some(OpenMenu::Thread {
                thread_id: id.to_string(),
            }),
            "titlebar" => Some(OpenMenu::Titlebar {
                thread_id: id.to_string(),
            }),
            "project" => {
                frames.extend(self.shell_refresh_spaces());
                Some(OpenMenu::Project {
                    project_id: id.to_string(),
                })
            }
            "child" => Some(OpenMenu::Child {
                child_id: id.to_string(),
            }),
            "bell" => Some(OpenMenu::Bell),
            "machine" => match machine_row(&self.shell_machine_input()) {
                MachineRowModel::FilterMenu { .. } => Some(OpenMenu::Machine),
                MachineRowModel::SettingsShortcut { .. } => None,
            },
            "app" => Some(OpenMenu::App),
            "handoff" => Some(OpenMenu::Handoff {
                thread_id: id.to_string(),
            }),
            _ => None,
        };
        frames
    }

    /// Picks a menu row by flattened row id.
    pub fn shell_menu_pick(&mut self, store: &mut Store, row_id: &str) -> Vec<String> {
        let Some(model) = self.shell_menu_model() else {
            self.shell.menu = None;
            return Vec::new();
        };
        let Some(item) = menu_item_find(&model, row_id) else {
            return Vec::new();
        };
        if item.disabled || item.separator || !item.submenu.is_empty() {
            return Vec::new();
        }
        let action = item.action.clone();
        let menu = self.shell.menu.take();
        self.shell_dispatch_menu_action(store, menu, action)
    }

    /// Dispatches one menu action.
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub fn shell_dispatch_menu_action(
        &mut self,
        store: &mut Store,
        menu: Option<OpenMenu>,
        action: MenuAction,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        let thread_id = match &menu {
            Some(OpenMenu::Thread { thread_id })
            | Some(OpenMenu::Titlebar { thread_id })
            | Some(OpenMenu::Handoff { thread_id }) => Some(thread_id.clone()),
            Some(OpenMenu::Child { child_id }) => Some(child_id.clone()),
            _ => self.selected_id.clone(),
        };
        let project_id = match &menu {
            Some(OpenMenu::Project { project_id }) => Some(project_id.clone()),
            _ => thread_id
                .as_deref()
                .and_then(|id| self.shell_thread(id))
                .map(|thread| thread.project_id.clone())
                .filter(|id| !is_free_chat_project(id)),
        };
        match action {
            MenuAction::None => {}
            MenuAction::RenameThread => {
                if let Some(id) = thread_id {
                    let title = self
                        .shell_thread(&id)
                        .map(|thread| thread.title.clone())
                        .unwrap_or_default();
                    self.shell.rename = Some(RenameState {
                        kind: "thread",
                        id,
                        text: title,
                    });
                }
            }
            MenuAction::TogglePin => {
                if let Some(id) = thread_id {
                    let pinned = self
                        .shell_thread(&id)
                        .map(|thread| !thread.pinned)
                        .unwrap_or(true);
                    if let Some(thread) = self.threads.iter_mut().find(|t| t.id == id) {
                        thread.pinned = pinned;
                    }
                    frames.extend(
                        self.link
                            .update_thread(&ThreadsUpdateParams {
                                thread_id: id,
                                title: None,
                                pinned: Some(pinned),
                                permission_mode: None,
                                keep_out_of_older: None,
                                move_out_of_older: false,
                            })
                            .send,
                    );
                }
            }
            MenuAction::MarkUnread => {
                if let Some(id) = thread_id {
                    self.shell_mark_unread(&id);
                }
            }
            MenuAction::MoveOutOfOlder => {
                if let Some(id) = thread_id {
                    if let Some(thread) = self.threads.iter_mut().find(|t| t.id == id) {
                        thread.older_at = None;
                    }
                    frames.extend(
                        self.link
                            .update_thread(&ThreadsUpdateParams {
                                thread_id: id,
                                title: None,
                                pinned: None,
                                permission_mode: None,
                                keep_out_of_older: None,
                                move_out_of_older: true,
                            })
                            .send,
                    );
                }
            }
            MenuAction::ToggleKeepOutOfOlder => {
                if let Some(id) = thread_id {
                    let keep = self
                        .shell_thread(&id)
                        .map(|thread| !thread.keep_out_of_older)
                        .unwrap_or(true);
                    if let Some(thread) = self.threads.iter_mut().find(|t| t.id == id) {
                        thread.keep_out_of_older = keep;
                    }
                    frames.extend(
                        self.link
                            .update_thread(&ThreadsUpdateParams {
                                thread_id: id,
                                title: None,
                                pinned: None,
                                permission_mode: None,
                                keep_out_of_older: Some(keep),
                                move_out_of_older: false,
                            })
                            .send,
                    );
                }
            }
            MenuAction::OpenHandoff { target } => {
                if let Some(id) = thread_id {
                    match target {
                        Some(kind) => frames.extend(self.shell_start_handoff(store, &id, &kind)),
                        None => {
                            self.shell.handoff = Some(HandoffUi {
                                thread_id: id,
                                sending: false,
                                error: String::new(),
                            });
                        }
                    }
                }
            }
            MenuAction::ForkToMachine => {
                if let Some(id) = thread_id {
                    self.shell_open_fork("fork", &id);
                }
            }
            MenuAction::MoveToMachine => {
                if let Some(id) = thread_id {
                    self.shell_open_fork("move", &id);
                }
            }
            MenuAction::OpenRight => {
                if let Some(id) = thread_id {
                    frames.extend(self.shell_open_in_split(&id, "right"));
                }
            }
            MenuAction::OpenBelow => {
                if let Some(id) = thread_id {
                    frames.extend(self.shell_open_in_split(&id, "down"));
                }
            }
            MenuAction::SplitRight => frames.extend(self.shell_split_pane("right")),
            MenuAction::SplitDown => frames.extend(self.shell_split_pane("down")),
            MenuAction::ExpandPane => {
                if let Some(id) = self
                    .shell
                    .panes
                    .get(self.shell.active_pane)
                    .cloned()
                    .or_else(|| self.selected_id.clone())
                {
                    self.shell.panes = vec![id.clone()];
                    self.shell.active_pane = 0;
                    frames.extend(self.shell_select_thread(&id));
                }
            }
            MenuAction::ClosePane => frames.extend(self.shell_close_pane()),
            MenuAction::OpenParent => {
                if let Some(parent) = thread_id
                    .as_deref()
                    .and_then(|id| self.shell_thread(id))
                    .and_then(|thread| thread.parent_thread_id.clone())
                {
                    frames.extend(self.shell_select_thread(&parent));
                }
            }
            MenuAction::OpenChild => {
                if let Some(id) = thread_id {
                    frames.extend(self.shell_select_thread(&id));
                }
            }
            MenuAction::DismissChild => {
                if let Some(id) = thread_id {
                    self.dismissed_children.insert(id);
                    self.shell.persist_dirty = true;
                }
            }
            MenuAction::StopChild { route } => {
                if let Some(id) = thread_id {
                    frames.extend(self.shell_stop_child(&id, route));
                }
            }
            MenuAction::RemoveWorktree => {
                if let Some(id) = thread_id {
                    frames.extend(self.shell_open_worktree(&id));
                }
            }
            MenuAction::ArchiveThread => {
                if let Some(id) = thread_id {
                    frames.extend(self.shell_archive_thread(store, &id));
                }
            }
            MenuAction::RefreshContext => frames.extend(self.shell_coordinator_refresh()),
            MenuAction::NewThread => {
                frames.extend(self.shell_open_draft(project_id, DraftPurpose::Thread));
            }
            MenuAction::ResumeSession => frames.extend(self.shell_sessions_open(project_id)),
            MenuAction::RenameProject => {
                if let Some(id) = project_id {
                    let name = self
                        .projects
                        .iter()
                        .find(|project| project.id == id)
                        .map(|project| project.name.clone())
                        .unwrap_or_default();
                    self.shell.rename = Some(RenameState {
                        kind: "project",
                        id,
                        text: name,
                    });
                }
            }
            MenuAction::Repositories => {
                self.shell.repositories_project = project_id;
            }
            MenuAction::MoveProjectUp => {
                if let Some(id) = project_id {
                    self.shell_move_project(&id, -1);
                }
            }
            MenuAction::MoveProjectDown => {
                if let Some(id) = project_id {
                    self.shell_move_project(&id, 1);
                }
            }
            MenuAction::MoveToSpace { space_id } => {
                if let Some(id) = project_id {
                    match space_id {
                        Some(space) => {
                            frames.extend(self.shell_move_project_space(
                                store,
                                &id,
                                Some(space),
                                true,
                            ));
                        }
                        None => {
                            self.shell.new_space = Some(NewSpaceUi {
                                project_id: id,
                                name: String::new(),
                                sending: false,
                                rename_space_id: None,
                            });
                        }
                    }
                }
            }
            MenuAction::ProvisionProject => {
                self.shell_push_toast(
                    store,
                    ToastKind::Notice,
                    "Not available yet".to_string(),
                    "Adding a project to another machine needs the multi-machine daemon surfaces."
                        .to_string(),
                    None,
                    ToastAction::None,
                    Some(DEFAULT_TOAST_TTL_MS),
                );
            }
            MenuAction::RemoveProject => {
                if let Some(id) = project_id {
                    frames.extend(self.shell_remove_project(&id));
                }
            }
            MenuAction::ToggleAttentionFilter => self.shell_bell_toggle(),
            MenuAction::DismissAllAttention => self.shell_dismiss_all_attention(),
            MenuAction::OpenSettings { section } => {
                self.settings_open(store, section, section);
            }
            MenuAction::FilterMachine { machine_id } => {
                self.shell.machine_filter = machine_id;
                self.shell.persist_dirty = true;
            }
            MenuAction::AddProject => frames.extend(self.shell_add_project_open(store)),
            MenuAction::CommandsAndShortcuts => frames.extend(self.shell_palette_open()),
            MenuAction::ZoomIn => self.shell_zoom_step(1),
            MenuAction::ZoomOut => self.shell_zoom_step(-1),
            MenuAction::ZoomActualSize => self.shell_set_zoom(1.0),
            MenuAction::ReloadAgents => {
                self.shell.agents_checking = true;
                frames.extend(
                    self.link
                        .providers_list(
                            self.composer_project().as_deref(),
                            koko_client::link::ProviderRefresh::Forced,
                        )
                        .send,
                );
            }
            MenuAction::AgentSettings => {
                self.settings_open(store, "agents", "agents");
            }
            MenuAction::About => {
                self.settings_open(store, "about", "about");
            }
        }
        frames
    }

    /// Commits the inline rename.
    pub fn shell_rename_commit(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(rename) = self.shell.rename.take() else {
            return frames;
        };
        let title = rename.text.trim().to_string();
        if title.is_empty() {
            return frames;
        }
        match rename.kind {
            "thread" => {
                if let Some(thread) = self.threads.iter_mut().find(|t| t.id == rename.id) {
                    thread.title = title.clone();
                }
                frames.extend(
                    self.link
                        .update_thread(&ThreadsUpdateParams {
                            thread_id: rename.id,
                            title: Some(title),
                            pinned: None,
                            permission_mode: None,
                            keep_out_of_older: None,
                            move_out_of_older: false,
                        })
                        .send,
                );
            }
            _ => {
                if let Some(project) = self.projects.iter_mut().find(|p| p.id == rename.id) {
                    project.name = title.clone();
                }
                frames.extend(self.shell_projects_update(&ProjectsUpdateParams {
                    project_id: rename.id,
                    name: Some(title),
                    space_id: None,
                    coordinator: None,
                }));
            }
        }
        frames
    }

    /// Sends a `projects.update` surface call.
    fn shell_projects_update(&mut self, params: &ProjectsUpdateParams) -> Vec<String> {
        let value = serde_json::to_value(params).unwrap_or(Json::Null);
        self.link
            .surface_call("projects.update", methods::projects::UPDATE, value)
            .send
    }

    /// Moves a project within the sidebar order.
    fn shell_move_project(&mut self, project_id: &str, delta: i64) {
        let mut order = self.shell_project_order();
        let Some(at) = order.iter().position(|id| id == project_id) else {
            return;
        };
        let next = usize_i64(at) + delta;
        if next < 0 || usize::try_from(next).unwrap_or(usize::MAX) >= order.len() {
            return;
        }
        order.swap(at, usize::try_from(next).unwrap_or(at));
        self.project_order = order;
        self.shell.persist_dirty = true;
    }

    /// Moves a project to a space (Undo toast when `announce`).
    pub fn shell_move_project_space(
        &mut self,
        store: &Store,
        project_id: &str,
        space_id: Option<String>,
        announce: bool,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        let previous = self
            .projects
            .iter()
            .find(|project| project.id == project_id)
            .and_then(|project| project.space_id.clone());
        let project_name = self
            .projects
            .iter()
            .find(|project| project.id == project_id)
            .map(|project| project.name.clone())
            .unwrap_or_default();
        if let Some(project) = self.projects.iter_mut().find(|p| p.id == project_id) {
            project.space_id = space_id.clone();
        }
        frames.extend(self.shell_projects_update(&ProjectsUpdateParams {
            project_id: project_id.to_string(),
            name: None,
            space_id: space_id.clone(),
            coordinator: None,
        }));
        if announce {
            let space_name = space_id
                .as_deref()
                .and_then(|id| self.shell.spaces.iter().find(|space| space.id == id))
                .map(|space| space.name.clone())
                .unwrap_or_else(|| "the default space".to_string());
            self.shell_push_toast(
                store,
                ToastKind::SpaceMove,
                format!("Moved {project_name} to {space_name}"),
                String::new(),
                None,
                ToastAction::UndoSpaceMove {
                    project_id: project_id.to_string(),
                    space_id: previous,
                },
                Some(DEFAULT_TOAST_TTL_MS),
            );
        }
        frames
    }

    /// Removes a project immediately (folder stays).
    fn shell_remove_project(&mut self, project_id: &str) -> Vec<String> {
        let frames = self
            .link
            .surface_call(
                "projects.remove",
                methods::projects::REMOVE,
                json!({ "project_id": project_id }),
            )
            .send;
        let selected_in_project = self
            .selected_thread()
            .is_some_and(|thread| thread.project_id == project_id);
        self.projects.retain(|project| project.id != project_id);
        self.threads
            .retain(|thread| thread.project_id != project_id);
        self.project_order.retain(|id| id != project_id);
        if selected_in_project {
            self.selected_id = None;
            self.transcript = None;
        }
        self.shell.persist_dirty = true;
        frames
    }

    /// Stops a child thread by its route.
    fn shell_stop_child(&mut self, child_id: &str, route: StopRoute) -> Vec<String> {
        match route {
            StopRoute::TasksStop => {
                self.link
                    .surface_call(
                        "tasks.stop",
                        methods::tasks::STOP,
                        json!({ "thread_id": child_id }),
                    )
                    .send
            }
            StopRoute::ThreadsInterrupt => self.link.interrupt(child_id).send,
        }
    }

    /// Opens a thread in a split pane (and as a dock thread tab).
    fn shell_open_in_split(&mut self, thread_id: &str, direction: &'static str) -> Vec<String> {
        let current = self.selected_id.clone();
        self.shell.split_dir = direction;
        self.shell.panes = match current {
            Some(current) if current != thread_id => vec![current, thread_id.to_string()],
            _ => vec![thread_id.to_string()],
        };
        self.shell.active_pane = self.shell.panes.len() - 1;
        let title = self
            .shell_thread(thread_id)
            .map(thread_title)
            .unwrap_or_else(|| "Thread".to_string());
        let key = dock_tab_open(
            &mut self.shell.dock.tabs,
            DockTab::new(
                TabKind::Thread,
                title,
                thread_id.to_string(),
                thread_id.to_string(),
            ),
        );
        self.shell.dock.active_tab = key;
        self.shell_select_thread(thread_id)
    }

    /// Splits the current pane (second pane mirrors the thread
    /// until the reader picks another from the sidebar).
    fn shell_split_pane(&mut self, direction: &'static str) -> Vec<String> {
        let Some(current) = self.selected_id.clone() else {
            return Vec::new();
        };
        self.shell.split_dir = direction;
        if self.shell.panes.is_empty() {
            self.shell.panes = vec![current.clone()];
        }
        self.shell.panes.push(current);
        self.shell.active_pane = self.shell.panes.len() - 1;
        Vec::new()
    }

    /// Closes the active split pane.
    fn shell_close_pane(&mut self) -> Vec<String> {
        if self.shell.panes.len() <= 1 {
            return Vec::new();
        }
        let at = self.shell.active_pane.min(self.shell.panes.len() - 1);
        self.shell.panes.remove(at);
        self.shell.active_pane = at.min(self.shell.panes.len() - 1);
        match self.shell.panes.get(self.shell.active_pane).cloned() {
            Some(thread_id) => self.shell_select_thread(&thread_id),
            None => Vec::new(),
        }
    }

    /// Starts a hand-off: seeds a new thread from the source
    /// transcript and selects it when its event lands.
    pub fn shell_start_handoff(
        &mut self,
        store: &Store,
        thread_id: &str,
        target_kind: &str,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(thread) = self.shell_thread(thread_id).cloned() else {
            return frames;
        };
        let available: Vec<&str> = self
            .composer
            .providers
            .iter()
            .filter(|provider| provider.available)
            .map(|provider| provider.kind.as_str())
            .collect();
        if validate_handoff_target(target_kind, &thread.provider.kind, &available).is_err() {
            if let Some(handoff) = &mut self.shell.handoff {
                handoff.error = "That agent is not available in this environment.".to_string();
            }
            return frames;
        }
        let seed = match &self.transcript {
            Some(state) if state.thread_id == thread_id => handoff_seed_for_thread(state),
            _ => {
                // The source transcript is not loaded; open it and
                // let the reader retry once it lands.
                if let Some(handoff) = &mut self.shell.handoff {
                    handoff.error =
                        "Open the thread first so its conversation can be handed off.".to_string();
                }
                return self.shell_select_thread(thread_id);
            }
        };
        let new_thread_id = self.next_id(store);
        let message_id = self.next_id(store);
        let model = self
            .composer
            .providers
            .iter()
            .find(|provider| provider.kind == target_kind)
            .and_then(|provider| koko_core::composer::default_model(provider))
            .map(|model| model.id.clone());
        let params = ThreadsCreateParams {
            pin_account: false,
            project_id: if is_free_chat_project(&thread.project_id) {
                None
            } else {
                Some(thread.project_id.clone())
            },
            provider: ProviderInstance {
                kind: target_kind.to_string(),
                instance: "default".to_string(),
            },
            model,
            effort: None,
            permission_mode: Some(thread.permission_mode),
            use_worktree: None,
            base_branch: None,
            title: None,
            message: Some(UserMessage {
                parts: vec![ContentPart::Text { text: seed }],
            }),
            thread_id: Some(new_thread_id.clone()),
            message_id: Some(message_id),
            members: None,
            base_branches: None,
        };
        frames.extend(self.link.create_thread(&params).send);
        self.shell.pending_handoff_thread = Some(new_thread_id);
        if let Some(handoff) = &mut self.shell.handoff {
            handoff.sending = true;
            handoff.error.clear();
        }
        frames
    }

    /// Opens the worktree cleanup dialog and inspects.
    fn shell_open_worktree(&mut self, thread_id: &str) -> Vec<String> {
        self.shell.worktree = Some(WorktreeUi {
            thread_id: thread_id.to_string(),
            inspection: None,
            error: String::new(),
            busy: true,
            force: false,
            delete_branch: false,
        });
        self.link
            .surface_call(
                "worktree.inspect",
                "threads.worktree.inspect",
                json!({ "thread_id": thread_id }),
            )
            .send
    }

    /// Confirms the open confirmation dialog.
    pub fn shell_confirm_accept(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        match self.shell.confirm.take() {
            Some(Confirm::RemoveChildWorktree { child_id, .. }) => {
                frames.extend(
                    self.link
                        .surface_call(
                            "delegations.worktree_remove",
                            "delegations.worktree_remove",
                            json!({ "thread_id": child_id, "force": true }),
                        )
                        .send,
                );
            }
            Some(Confirm::ResetCoordinator { project_id }) => {
                self.shell.coord_overrides.remove(&project_id);
                frames.extend(
                    self.link
                        .surface_call(
                            "projects.update",
                            methods::projects::UPDATE,
                            json!({ "project_id": project_id, "coordinator": null }),
                        )
                        .send,
                );
            }
            Some(Confirm::RedoSetup { project_id }) => {
                let running = self
                    .threads
                    .iter()
                    .find(|thread| thread.is_coordinator_of(&project_id))
                    .is_some_and(|thread| {
                        matches!(
                            thread.status,
                            ThreadStatus::Running | ThreadStatus::AwaitingApproval
                        )
                    });
                if running {
                    self.shell.coord_error =
                        "Wait for the Coordinator to finish, then try again.".to_string();
                } else {
                    frames.extend(
                        self.link
                            .surface_call(
                                "coordinator.setup",
                                methods::coordinator::SETUP,
                                json!({ "project_id": project_id }),
                            )
                            .send,
                    );
                }
            }
            Some(Confirm::MergePr { project_id, number }) => {
                frames.extend(
                    self.link
                        .surface_call(
                            "github.pr.action",
                            "github.pr.action",
                            json!({
                                "project_id": project_id,
                                "number": number,
                                "action": "merge",
                            }),
                        )
                        .send,
                );
            }
            None => {}
        }
        frames
    }

    /// Steps the interface zoom through the core steps.
    pub fn shell_zoom_step(&mut self, delta: i64) {
        let at = usize_i64(nearest_zoom_index(self.shell.zoom));
        let next =
            usize::try_from((at + delta).clamp(0, usize_i64(ZOOM_STEPS.len()) - 1)).unwrap_or(0);
        self.shell_set_zoom(ZOOM_STEPS[next]);
    }

    /// Sets the interface zoom (parent persists + applies).
    pub fn shell_set_zoom(&mut self, zoom: f64) {
        self.shell.zoom = zoom;
        self.shell.zoom_rev += 1;
        self.shell.persist_dirty = true;
        // Keep the settings prefs copy in sync (app.json persistence).
        if (self.settings_page.prefs.ui_zoom - zoom).abs() > f64::EPSILON {
            self.settings_page.prefs.ui_zoom = zoom;
            self.settings_page.dirty.app = true;
        }
    }
}

impl Koko {
    /// Opens the archived dialog for a project.
    pub fn shell_archived_open(&mut self, project_id: Option<String>) -> Vec<String> {
        self.shell.archived.open = true;
        self.shell.archived.project_id = project_id;
        self.shell.archived.scope_all = self.shell.archived.project_id.is_none();
        self.shell.archived.query.clear();
        self.shell.archived.cursor = None;
        self.shell_archived_fetch()
    }

    /// Fetches archived rows via `threads.search` (archived,
    /// non-child hits; date filter applied client-side).
    pub fn shell_archived_fetch(&mut self) -> Vec<String> {
        self.shell.archived.loading = true;
        self.shell.archived.error.clear();
        let scope_all = self.shell.archived.scope_all;
        let project_id = self.shell.archived.project_id.clone();
        let query = self.shell.archived.query.trim().to_string();
        let has_changes = self.shell.archived.has_changes;
        let cursor = self.shell.archived.cursor.clone();
        let mut params = json!({
            "all_projects": scope_all,
            "include_archived": true,
            "limit": ARCHIVED_PAGE_SIZE,
        });
        if !scope_all && let Some(project_id) = &project_id {
            params["project_id"] = json!(project_id);
        }
        if !query.is_empty() {
            params["query"] = json!(query);
        }
        if has_changes {
            params["has_changes"] = json!(true);
        }
        if let Some(cursor) = &cursor {
            params["cursor"] = json!(cursor);
        }
        self.link
            .surface_call("archived.search", "threads.search", params)
            .send
    }

    /// Opens an archived row without un-archiving it.
    pub fn shell_archived_open_thread(&mut self, thread_id: &str) -> Vec<String> {
        if let Some(hit) = self
            .shell
            .archived
            .rows
            .iter()
            .find(|row| row.id == thread_id)
            .cloned()
        {
            let snapshot = self.shell_thread(thread_id).cloned().or_else(|| {
                serde_json::from_value(json!({
                    "id": hit.id,
                    "project_id": self.shell.archived.project_id.clone().unwrap_or_default(),
                    "title": hit.title,
                    "status": "archived",
                    "updated_at": hit.updated_at,
                }))
                .ok()
            });
            if let Some(mut snapshot) = snapshot {
                snapshot.status = ThreadStatus::Archived;
                self.shell.archived_selected = Some(snapshot);
            }
        }
        self.shell.archived.open = false;
        self.shell_select_thread(thread_id)
    }

    /// Opens the command palette.
    pub fn shell_palette_open(&mut self) -> Vec<String> {
        self.shell.palette.open = true;
        self.shell.palette.query.clear();
        self.shell.palette.selected = 0;
        self.shell.palette.hits.clear();
        self.shell_refresh_spaces()
    }

    /// Palette query edit: local rows rebuild instantly; the
    /// archived-inclusive search follows (parent debounces).
    pub fn shell_palette_edit(&mut self, query: String) -> Vec<String> {
        self.shell.palette.query = query;
        self.shell.palette.selected = 0;
        if self.shell.palette.query.trim().is_empty() {
            self.shell.palette.hits.clear();
            self.shell.palette.searching = false;
            return Vec::new();
        }
        self.shell.palette.searching = true;
        self.link
            .surface_call(
                "palette.search",
                "threads.search",
                json!({
                    "all_projects": true,
                    "query": self.shell.palette.query.trim(),
                    "include_archived": true,
                    "limit": PALETTE_SEARCH_LIMIT,
                }),
            )
            .send
    }

    /// Current palette rows.
    #[must_use]
    pub fn shell_palette_rows(&self) -> Vec<PaletteRow> {
        palette_rows_build(
            &self.threads,
            &self.projects,
            &self.shell.palette.hits,
            &self.shell.spaces,
            &self.shell.palette.query,
            PaletteContext {
                has_selected_thread: self.selected_id.is_some(),
                has_prev_thread: self.shell.prev_selected_id.is_some(),
                has_space: !self.shell.spaces.is_empty(),
            },
        )
    }

    /// Picks a palette row.
    pub fn shell_palette_pick(&mut self, store: &mut Store, row_id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        self.shell.palette.open = false;
        if let Some(thread_id) = row_id.strip_prefix("thread:") {
            let thread_id = thread_id.to_string();
            let archived = self
                .shell
                .palette
                .hits
                .iter()
                .find(|hit| hit.thread.id == thread_id)
                .map(|hit| hit.thread.clone())
                .filter(|thread| thread.status == ThreadStatus::Archived);
            if let Some(snapshot) = archived {
                self.shell.archived_selected = Some(snapshot);
            }
            return self.shell_select_thread(&thread_id);
        }
        if let Some(project_id) = row_id.strip_prefix("project:") {
            let project_id = project_id.to_string();
            return self.shell_open_draft(Some(project_id), DraftPurpose::Thread);
        }
        if let Some(space_id) = row_id.strip_prefix("space:") {
            self.shell.active_space = Some(space_id.to_string());
            self.shell.persist_dirty = true;
            return frames;
        }
        match row_id.strip_prefix("cmd:").unwrap_or(row_id) {
            "resume-session" => frames.extend(self.shell_sessions_open(self.composer_project())),
            "new-thread" => {
                frames.extend(self.shell_open_draft(self.composer_project(), DraftPurpose::Thread));
            }
            "toggle-dock" => {
                self.shell.dock.open = !self.shell.dock.open;
                if self.shell.dock.open && self.shell.dock.panels.is_empty() {
                    let panel = self.shell.dock.active_panel;
                    frames.extend(self.shell_dock_choose_panel(panel));
                }
            }
            "split-right" => frames.extend(self.shell_split_pane("right")),
            "close-pane" => frames.extend(self.shell_close_pane()),
            "go-back" => {
                if let Some(previous) = self.shell.prev_selected_id.clone() {
                    frames.extend(self.shell_select_thread(&previous));
                }
            }
            "new-space" => self.shell_new_space_open(String::new(), None),
            "rename-space" => {
                let space = self
                    .shell
                    .active_space
                    .as_ref()
                    .and_then(|id| self.shell.spaces.iter().find(|s| &s.id == id))
                    .or_else(|| self.shell.spaces.first());
                if let Some(space) = space {
                    let rename = (space.id.clone(), space.name.clone());
                    self.shell_new_space_open(String::new(), Some(rename));
                }
            }
            "rename-project" => {
                if let Some(thread) = self.selected_thread().cloned() {
                    let name = self
                        .projects
                        .iter()
                        .find(|project| project.id == thread.project_id)
                        .map(|project| project.name.clone())
                        .unwrap_or_default();
                    self.shell.rename = Some(RenameState {
                        kind: "project",
                        id: thread.project_id.clone(),
                        text: name,
                    });
                }
            }
            "add-secret" => self.secret_manual_open(),
            "mark-unread" => {
                if let Some(id) = self.selected_id.clone() {
                    self.shell_mark_unread(&id);
                }
            }
            "next-attention" => frames.extend(self.shell_next_attention()),
            "add-project" => frames.extend(self.shell_add_project_open(store)),
            "settings" => self.settings_open(store, "", ""),
            _ => {}
        }
        frames
    }

    /// `Create coordinator` row / action: selects the existing
    /// coordinator, or opens a coordinator draft.
    pub fn shell_create_coordinator(&mut self, project_id: &str) -> Vec<String> {
        if let Some(existing) = self
            .threads
            .iter()
            .find(|thread| thread.is_coordinator_of(project_id))
            .map(|thread| thread.id.clone())
        {
            return self.shell_select_thread(&existing);
        }
        self.shell_open_draft(Some(project_id.to_string()), DraftPurpose::Coordinator)
    }

    /// Picks the coordinator draft's project.
    pub fn shell_coordinator_pick_project(&mut self, project_id: &str) -> Vec<String> {
        let name = self
            .projects
            .iter()
            .find(|project| project.id == project_id)
            .map(|project| project.name.clone())
            .unwrap_or_default();
        self.shell.draft.pick_project(project_id.to_string(), name);
        self.draft_project_id = Some(project_id.to_string());
        self.on_surface_changed()
    }

    /// Sends from a coordinator draft (parent composer path
    /// calls this instead of the normal send).
    ///
    /// # Errors
    ///
    /// Returns the verbatim refusal copy when the draft cannot
    /// send (no project, image-only, unusable harness).
    pub fn shell_coordinator_send(
        &mut self,
        store: &Store,
        text: &str,
        image_only: bool,
    ) -> Result<Vec<String>, String> {
        let mut frames = Vec::new();
        self.shell
            .draft
            .validate_send(
                text,
                if image_only {
                    DraftContent::ImageOnly
                } else {
                    DraftContent::Text
                },
            )
            .map_err(str::to_string)?;
        let project_id = self
            .shell
            .draft
            .project_id
            .clone()
            .ok_or_else(|| "Choose a project for the Coordinator.".to_string())?;
        let target = CoordinatorTarget {
            provider: self.composer.draft_target.provider.clone(),
            model: self.composer.draft_target.model.clone(),
            effort: self.composer.draft_target.effort.clone(),
            permission_mode: Some(self.composer.draft_target.mode),
        };
        let target = validate_target(&target, &self.composer.providers).map_err(str::to_string)?;
        let existing = self
            .threads
            .iter()
            .find(|thread| thread.is_coordinator_of(&project_id))
            .map(|thread| thread.id.clone());
        let thread_id = self.next_id(store);
        let message_id = self.next_id(store);
        let params = build_open_params(
            &project_id,
            &target,
            Some(text),
            Some(&thread_id),
            Some(&message_id),
        );
        match decide_before_send(existing.as_deref(), params) {
            CoordinatorSendDecision::SendNormal { thread_id: winner } => {
                frames.extend(self.shell_select_thread(&winner));
                let message = UserMessage {
                    parts: vec![ContentPart::Text {
                        text: text.to_string(),
                    }],
                };
                frames.extend(self.link.send_message(&winner, &message, &message_id).send);
            }
            CoordinatorSendDecision::Open { params } => {
                self.shell.coord_pending = Some(CoordPending {
                    project_id: project_id.clone(),
                    optimistic_id: thread_id,
                    message_id,
                    opening_text: text.to_string(),
                });
                let value = serde_json::to_value(&params).unwrap_or(Json::Null);
                frames.extend(
                    self.link
                        .surface_call("coordinator.open", methods::coordinator::OPEN, value)
                        .send,
                );
            }
            _ => {}
        }
        let key = self.shell.draft.draft_key();
        self.composer.drafts.entry(key).or_default().text.clear();
        self.restore_editor(String::new(), 0);
        self.shell.coord_error.clear();
        Ok(frames)
    }

    /// Switches the selected coordinator's harness (guarded).
    pub fn shell_coordinator_switch(
        &mut self,
        kind: &str,
        model: Option<String>,
        effort: Option<String>,
        mode: Option<PermissionMode>,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(thread) = self.selected_thread().cloned() else {
            return frames;
        };
        let Some(project_id) = thread.coordinator_project_id.clone() else {
            return frames;
        };
        let running = matches!(
            thread.status,
            ThreadStatus::Running | ThreadStatus::AwaitingApproval
        );
        let background = self
            .activity
            .get(&thread.id)
            .is_some_and(|activity| activity.active_processes > 0 || activity.active_monitors > 0);
        if let Some(block) = harness_switch_block(
            if running {
                TurnActivity::Running
            } else {
                TurnActivity::Idle
            },
            if self.shell.coord_refreshing {
                ContextRefresh::Rotating
            } else {
                ContextRefresh::Idle
            },
            if background {
                BackgroundTasks::Active
            } else {
                BackgroundTasks::Inactive
            },
        ) {
            self.shell.coord_error = block.message().to_string();
            return frames;
        }
        let params = CoordinatorSwitchParams {
            project_id,
            provider: ProviderInstance {
                kind: kind.to_string(),
                instance: "default".to_string(),
            },
            model,
            effort,
            permission_mode: mode,
        };
        let value = serde_json::to_value(&params).unwrap_or(Json::Null);
        frames.extend(
            self.link
                .surface_call(
                    "coordinator.switch",
                    methods::coordinator::SWITCH_HARNESS,
                    value,
                )
                .send,
        );
        frames
    }

    /// Refreshes the selected coordinator's context.
    pub fn shell_coordinator_refresh(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(thread) = self.selected_thread().cloned() else {
            return frames;
        };
        let Some(project_id) = thread.coordinator_project_id.clone() else {
            return frames;
        };
        let running = matches!(
            thread.status,
            ThreadStatus::Running | ThreadStatus::AwaitingApproval
        );
        if !refresh_context_available(
            if running {
                TurnActivity::Running
            } else {
                TurnActivity::Idle
            },
            if self.shell.coord_refreshing {
                ContextRefresh::Rotating
            } else {
                ContextRefresh::Idle
            },
        ) {
            return frames;
        }
        self.shell.coord_refreshing = true;
        frames.extend(
            self.link
                .surface_call(
                    "coordinator.refresh",
                    methods::coordinator::REFRESH_CONTEXT,
                    json!({ "project_id": project_id }),
                )
                .send,
        );
        frames
    }

    /// Applies one coordinator project-pane override write.
    pub fn shell_coordinator_override(
        &mut self,
        project_id: &str,
        field: &str,
        value: &str,
    ) -> Vec<String> {
        let overrides = self
            .shell
            .coord_overrides
            .entry(project_id.to_string())
            .or_default();
        match field {
            "autonomy" => {
                overrides.lead_autonomy = match value {
                    "act" => Some(CoordinatorAutonomy::Act),
                    "propose-large" => Some(CoordinatorAutonomy::ProposeLarge),
                    "propose-all" => Some(CoordinatorAutonomy::ProposeAll),
                    _ => None,
                };
            }
            "workspace" => {
                overrides.lead_workspace = match value {
                    "worktree" => Some(CoordinatorWorkspace::Worktree),
                    "checkout" => Some(CoordinatorWorkspace::Shared),
                    _ => None,
                };
            }
            "rotation" => {
                overrides.rotation_budget_tokens = match value {
                    "default" => None,
                    "off" => Some(0),
                    other => other.parse::<u64>().ok(),
                };
            }
            "push" => {
                overrides.lead_push_without_asking = match value {
                    "on" => Some(true),
                    "off" => Some(false),
                    _ => None,
                };
            }
            _ => {
                if let Some(role_id) = field.strip_prefix("role:") {
                    let role = match role_id {
                        "research" => Some(CoordinatorRole::Research),
                        "implementation" => Some(CoordinatorRole::Implementation),
                        "review" => Some(CoordinatorRole::Review),
                        "design" => Some(CoordinatorRole::Design),
                        "test" => Some(CoordinatorRole::Test),
                        _ => None,
                    };
                    if let Some(role) = role {
                        let next = if value.is_empty() || value == "default" {
                            None
                        } else {
                            let mut parts = value.splitn(2, ':');
                            let kind = parts.next().unwrap_or_default().to_string();
                            let model = parts.next().map(str::to_string);
                            Some(RoleDefault {
                                provider: Some(ProviderInstance {
                                    kind,
                                    instance: "default".to_string(),
                                }),
                                model,
                                effort: None,
                            })
                        };
                        *overrides = overrides.with_role(role, next);
                    }
                }
            }
        }
        let params = overrides.to_update_params(project_id);
        self.shell_projects_update(&params)
    }

    /// Builds the `approvals.respond` params for a coordinator
    /// proposal card (the request stack owns the card; this is
    /// the shell-side dispatch builder).
    #[must_use]
    pub fn shell_proposal_respond_params(
        approval_id: &str,
        card: &ProposalCard,
        accept: bool,
    ) -> ApprovalsRespondParams {
        let decision = if !accept {
            ApprovalDecision::Deny { reason: None }
        } else {
            match card.kind {
                ProposalKind::Brief => ApprovalDecision::Submit {
                    response: json!({ "text": card.brief_text.clone().unwrap_or_default() }),
                },
                ProposalKind::Settings | ProposalKind::Notes => ApprovalDecision::Submit {
                    response: json!({ "accepted": card.accepted_paths() }),
                },
                ProposalKind::Git => ApprovalDecision::AllowOnce,
            }
        };
        ApprovalsRespondParams {
            approval_id: approval_id.to_string(),
            decision,
        }
    }

    /// Dispatches a coordinator proposal accept/decline.
    pub fn shell_proposal_respond(
        &mut self,
        approval_id: &str,
        card: &ProposalCard,
        accept: bool,
    ) -> Vec<String> {
        let params = Self::shell_proposal_respond_params(approval_id, card, accept);
        self.link.approval_respond(&params).send
    }

    /// Opens the resume-sessions dialog.
    pub fn shell_sessions_open(&mut self, project_id: Option<String>) -> Vec<String> {
        self.shell.sessions.open = true;
        self.shell.sessions.scoped = project_id.is_some();
        self.shell.sessions.project = project_id;
        self.shell.sessions.agent = None;
        self.shell.sessions.dialog = SessionsDialog {
            scoped: self.shell.sessions.scoped,
            ..SessionsDialog::default()
        };
        self.shell.sessions.error.clear();
        self.shell_sessions_fetch()
    }

    /// Fetches sessions per provider kind and merges.
    pub fn shell_sessions_fetch(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        let queries = scope_queries(
            &self.shell.sessions.scope(),
            &self.composer.providers,
            &self.shell.sessions.dialog.query,
            None,
        );
        self.shell.sessions.partial.clear();
        self.shell.sessions.errors.clear();
        self.shell.sessions.outstanding = queries.len();
        self.shell.sessions.dialog.load = SessionsLoadState::Loading;
        if queries.is_empty() {
            self.shell.sessions.all.clear();
            self.shell.sessions.page_to(0);
            return frames;
        }
        for query in queries {
            let mut params = json!({ "provider": query.provider });
            if let Some(text) = &query.query {
                params["query"] = json!(text);
            }
            if let Some(project_id) = &query.project_id {
                params["project_id"] = json!(project_id);
            }
            frames.extend(
                self.link
                    .surface_call(
                        &format!("sessions.list:{}", query.provider),
                        methods::sessions::LIST,
                        params,
                    )
                    .send,
            );
        }
        frames
    }

    /// Resumes (or opens) the selected session.
    pub fn shell_sessions_resume(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(session) = self.shell.sessions.dialog.selected_session().cloned() else {
            return frames;
        };
        match resume_decision(&session, self.shell.sessions.project.as_deref()) {
            koko_core::sessions::ResumeDecision::OpenThread { thread_id } => {
                self.shell.sessions.open = false;
                frames.extend(self.shell_select_thread(&thread_id));
            }
            koko_core::sessions::ResumeDecision::Resume {
                provider,
                session_id,
                project_id,
            } => {
                self.shell.sessions.dialog.opening = true;
                self.shell.sessions.error.clear();
                let mut params = json!({ "provider": provider, "session_id": session_id });
                if let Some(project_id) = project_id {
                    params["project_id"] = json!(project_id);
                }
                frames.extend(
                    self.link
                        .surface_call("sessions.resume", methods::sessions::RESUME, params)
                        .send,
                );
            }
        }
        frames
    }
}

impl Koko {
    /// Chooses a dock panel and fetches its data.
    pub fn shell_dock_choose_panel(&mut self, panel: ShellPanel) -> Vec<String> {
        let mut frames = Vec::new();
        self.shell.dock.choose_panel(panel);
        match panel {
            ShellPanel::Agents | ShellPanel::Activity | ShellPanel::Tasks => {
                frames.extend(self.shell_tasks_fetch());
            }
            ShellPanel::Explorer => {
                frames.extend(self.shell_explorer_search(String::new()));
            }
            ShellPanel::Project => {
                frames.extend(self.shell_refresh_spaces());
            }
            ShellPanel::Changes => {
                frames.extend(self.shell_changes_refresh());
                frames.extend(self.git_graph_fetch());
            }
            _ => {}
        }
        frames
    }

    /// Opens a dock viewer tab.
    pub fn shell_dock_open_tab(
        &mut self,
        kind: TabKind,
        title: String,
        ref_id: String,
    ) -> Vec<String> {
        let thread_id = self.selected_id.clone().unwrap_or_default();
        let key = dock_tab_open(
            &mut self.shell.dock.tabs,
            DockTab::new(kind, title, thread_id, ref_id),
        );
        self.shell.dock.active_tab = key;
        self.shell.dock.open = true;
        Vec::new()
    }

    /// Fetches the selected thread's tasks.
    pub fn shell_tasks_fetch(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        self.shell.tasks_loading = true;
        self.shell.tasks_thread = thread_id.clone();
        self.link
            .surface_call(
                "tasks.list",
                methods::tasks::LIST,
                json!({ "thread_id": thread_id }),
            )
            .send
    }

    /// Searches project files for the explorer panel.
    pub fn shell_explorer_search(&mut self, query: String) -> Vec<String> {
        let Some(project_id) = self.composer_project() else {
            return Vec::new();
        };
        self.shell.explorer_query = query;
        self.shell.explorer_loading = true;
        self.link
            .surface_call(
                "explorer.search",
                "files.search",
                json!({ "project_id": project_id, "query": self.shell.explorer_query, "limit": 50 }),
            )
            .send
    }

    /// Refreshes the Changes panel: git status, checkpoints,
    /// recent commits, and the scoped diff.
    pub fn shell_changes_refresh(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        if self.shell.changes.thread_id != thread_id {
            self.shell.changes.reset_for_thread(&thread_id);
        }
        self.shell.changes.loading = true;
        let mut frames = Vec::new();
        frames.extend(
            self.link
                .surface_call(
                    "dock.gitstatus",
                    methods::git::STATUS,
                    json!({ "thread_id": thread_id }),
                )
                .send,
        );
        frames.extend(
            self.link
                .surface_call(
                    "dock.checkpoints",
                    methods::threads::CHECKPOINTS,
                    json!({ "thread_id": thread_id }),
                )
                .send,
        );
        frames.extend(
            self.link
                .surface_call(
                    "dock.gitlog",
                    methods::git::LOG,
                    json!({ "thread_id": thread_id, "limit": 30 }),
                )
                .send,
        );
        frames.extend(self.shell_changes_fetch_diff());
        frames
    }

    /// Fetches the scoped diff (file list, no patches).
    pub fn shell_changes_fetch_diff(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        let Some(source) = self.shell.changes.source() else {
            // Turn/Commit scope without a pick yet: the
            // checkpoints/log answer triggers the diff. When
            // they already answered empty, settle on the
            // empty state instead of spinning.
            if !self.shell.changes.checkpoints.is_empty()
                || !self.shell.changes.commits.is_empty()
                || self.shell.changes.loaded
            {
                self.shell.changes.loading = false;
                self.shell.changes.loaded = true;
            }
            return Vec::new();
        };
        self.shell.changes.loading = true;
        self.shell.changes.diff_error.clear();
        self.link
            .surface_call(
                "dock.diff",
                methods::threads::DIFF,
                changes_diff_params(&thread_id, source, false, None),
            )
            .send
    }

    /// Fetches one file's patch for the current scope.
    pub fn shell_changes_fetch_patch(&mut self, path: &str) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        let Some(source) = self.shell.changes.source() else {
            self.shell.changes.patch_state = "failed";
            return Vec::new();
        };
        self.shell.changes.patch_state = "loading";
        self.shell.changes.patch_text.clear();
        self.shell.changes.patch_truncated = false;
        self.link
            .surface_call(
                "dock.patch",
                methods::threads::DIFF,
                changes_diff_params(&thread_id, source, true, Some(path)),
            )
            .send
    }

    /// Switches the Changes scope and refetches.
    pub fn shell_changes_scope(&mut self, scope_id: &str) -> Vec<String> {
        let Some(scope) = ChangesScope::from_id(scope_id) else {
            return Vec::new();
        };
        self.shell.changes.scope = scope;
        self.shell.changes.expanded_path.clear();
        self.shell.changes.patch_text.clear();
        self.shell.changes.patch_state = "";
        self.shell.changes.patch_truncated = false;
        self.shell_changes_refresh()
    }

    /// Picks a checkpoint turn (Turn scope).
    pub fn shell_changes_pick_turn(&mut self, turn_id: &str) -> Vec<String> {
        self.shell.changes.turn_id = turn_id.to_string();
        self.shell.changes.expanded_path.clear();
        self.shell.changes.patch_state = "";
        self.shell_changes_fetch_diff()
    }

    /// Picks a commit (Commit scope).
    pub fn shell_changes_pick_commit(&mut self, commit: &str) -> Vec<String> {
        self.shell.changes.commit = commit.to_string();
        self.shell.changes.expanded_path.clear();
        self.shell.changes.patch_state = "";
        self.shell_changes_fetch_diff()
    }

    /// Expands/collapses one file's inline patch.
    pub fn shell_changes_file(&mut self, path: &str) -> Vec<String> {
        if self.shell.changes.expanded_path == path {
            self.shell.changes.expanded_path.clear();
            self.shell.changes.patch_text.clear();
            self.shell.changes.patch_state = "";
            self.shell.changes.patch_truncated = false;
            return Vec::new();
        }
        self.shell.changes.expanded_path = path.to_string();
        let binary = self
            .shell
            .changes
            .files
            .iter()
            .any(|file| file.path == path && file.binary);
        if binary {
            self.shell.changes.patch_state = "binary";
            self.shell.changes.patch_text.clear();
            self.shell.changes.patch_truncated = false;
            return Vec::new();
        }
        self.shell_changes_fetch_patch(path)
    }

    /// Commits and pushes the working tree (`git.commit`).
    pub fn shell_changes_commit(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        let ready = self
            .shell
            .changes
            .status
            .as_ref()
            .is_some_and(|status| status.is_git && status.dirty_files > 0);
        if !ready || self.shell.changes.commit_busy {
            return Vec::new();
        }
        self.shell.changes.commit_busy = true;
        self.link
            .surface_call(
                "dock.commit",
                methods::git::COMMIT,
                json!({ "thread_id": thread_id }),
            )
            .send
    }

    /// Opens the branch PR tab, or creates the PR when none
    /// exists yet (`github.pr.create`).
    pub fn shell_changes_pr(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        if let Some(number) = self
            .shell
            .changes
            .status
            .as_ref()
            .and_then(|status| status.pull_request.as_ref())
            .map(|pr| pr.number)
            .filter(|number| *number > 0)
        {
            return self.shell_dock_open_tab(
                TabKind::Pr,
                format!("PR #{number}"),
                number.to_string(),
            );
        }
        if self.shell.changes.pr_busy {
            return Vec::new();
        }
        self.shell.changes.pr_busy = true;
        self.link
            .surface_call(
                "github.pr.create",
                methods::github::PR_CREATE,
                json!({ "thread_id": thread_id }),
            )
            .send
    }

    /// Creates a terminal in the selected thread (100×24).
    pub fn shell_terminal_create(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        let params = TerminalsCreateParams {
            thread_id,
            cols: TERMINAL_COLS,
            rows: TERMINAL_ROWS,
        };
        let value = serde_json::to_value(&params).unwrap_or(Json::Null);
        self.link
            .surface_call("terminals.create", methods::terminals::CREATE, value)
            .send
    }

    /// Lists the selected thread's terminals.
    pub fn shell_terminals_list(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        self.link
            .surface_call(
                "terminals.list",
                methods::terminals::LIST,
                json!({ "thread_id": thread_id }),
            )
            .send
    }

    /// Sends the active terminal's input line.
    pub fn shell_terminal_send(&mut self) -> Vec<String> {
        let active = self.shell_terminal_active_id();
        let Some(terminal) = self
            .shell
            .terminals
            .iter_mut()
            .find(|terminal| terminal.id == active)
        else {
            return Vec::new();
        };
        let text = format!("{}\r", terminal.input);
        terminal.input.clear();
        self.link
            .surface_call(
                "terminals.input",
                methods::terminals::INPUT,
                json!({ "terminal_id": active, "text": text }),
            )
            .send
    }

    /// Closes a terminal.
    pub fn shell_terminal_close(&mut self, terminal_id: &str) -> Vec<String> {
        let frames = self
            .link
            .surface_call(
                "terminals.close",
                methods::terminals::CLOSE,
                json!({ "terminal_id": terminal_id }),
            )
            .send;
        self.shell
            .terminals
            .retain(|terminal| terminal.id != terminal_id);
        self.shell
            .dock
            .tabs
            .retain(|tab| !(tab.kind == TabKind::Terminal && tab.ref_id == terminal_id));
        frames
    }

    /// The active terminal id (dock tab, else the first).
    #[must_use]
    pub fn shell_terminal_active_id(&self) -> String {
        if let Some(tab) = self
            .shell
            .dock
            .tabs
            .iter()
            .find(|tab| tab.key == self.shell.dock.active_tab && tab.kind == TabKind::Terminal)
        {
            return tab.ref_id.clone();
        }
        self.shell
            .terminals
            .first()
            .map(|terminal| terminal.id.clone())
            .unwrap_or_default()
    }

    /// Folds `TerminalOutput` events into the line buffer.
    pub fn shell_on_terminal_output(&mut self, terminal_id: &str, text: &str) {
        if let Some(terminal) = self
            .shell
            .terminals
            .iter_mut()
            .find(|terminal| terminal.id == terminal_id)
        {
            terminal_append(&mut terminal.lines, &mut terminal.partial, text);
        }
    }

    /// Opens the usage page and fetches summary + limits.
    pub fn shell_usage_open(&mut self) -> Vec<String> {
        self.shell.rail_page = "usage".to_string();
        self.shell_usage_fetch()
    }

    /// Fetches usage for the current period. Period params are
    /// untyped in v2 protocol; `{days}` is the documented
    /// assumption (empty = all time).
    pub fn shell_usage_fetch(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        self.shell.usage.loading = true;
        self.shell.usage.error.clear();
        let params = match self.shell.usage.period.as_str() {
            "7d" => json!({ "days": 7 }),
            "30d" => json!({ "days": 30 }),
            _ => json!({}),
        };
        frames.extend(
            self.link
                .surface_call("usage.summary", methods::usage::SUMMARY, params)
                .send,
        );
        frames.extend(
            self.link
                .surface_call("usage.limits", methods::usage::LIMITS, json!({}))
                .send,
        );
        frames
    }

    /// Opens the find bar.
    pub fn shell_find_open(&mut self) -> Vec<String> {
        self.shell.find.open = true;
        self.shell.find.focus_rev += 1;
        self.shell.find.thread_id = self.selected_id.clone().unwrap_or_default();
        if !self.shell.find.state.query.is_empty() {
            // Re-issue as a fresh search: loading blocks the
            // load-more affordance until the first page folds,
            // so a page of the previous search cannot append.
            let query = self.shell.find.state.query.clone();
            self.shell.find.state.begin_search(&query);
            return self.shell_find_search();
        }
        Vec::new()
    }

    /// Find query edit.
    pub fn shell_find_edit(&mut self, query: &str) -> Vec<String> {
        self.shell.find.state.begin_search(query);
        self.shell.find.jump_key.clear();
        self.shell.find.pending_jump = false;
        if query.is_empty() {
            return Vec::new();
        }
        self.shell_find_search()
    }

    /// Issues `threads.find` through the typed M8 link: the
    /// first page answers `ThreadFind`, later pages
    /// `ThreadFindPage`, failures `M8CallFailed` — and a
    /// restarted search stale-drops the previous search's
    /// pages and errors in the link.
    fn shell_find_search(&mut self) -> Vec<String> {
        self.shell_find_page(None)
    }

    /// Issues one `threads.find` page (`None` offset = first
    /// page) for the current query/case settings.
    fn shell_find_page(&mut self, offset: Option<u32>) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            self.shell.find.state.fail("Open a thread to search it.");
            return Vec::new();
        };
        if !self.link.is_live() {
            self.shell.find.state.fail("Not connected yet.");
            return Vec::new();
        }
        self.shell.find.thread_id = thread_id.clone();
        if offset.is_none() {
            self.shell.find.reading = self.find_reading_position();
        }
        let params = koko_protocol::projects::ThreadsFindParams {
            thread_id,
            query: self.shell.find.state.query.clone(),
            case_sensitive: if self.shell.find.state.case_sensitive {
                Some(true)
            } else {
                None
            },
            limit: Some(FIND_LIMIT),
            offset,
            from_at: None,
            to_at: None,
        };
        let value = serde_json::to_value(&params).unwrap_or(Json::Null);
        self.link
            .call_m8(koko_protocol::projects::methods::THREADS_FIND, value)
            .send
    }

    /// Load-more affordance: fetches the next `threads.find`
    /// page when the daemon truncated, no page is in flight,
    /// and the bar still searches the selected thread. The
    /// answer appends via `ThreadFindPage`; a failure keeps
    /// the offset, so pressing again retries the same page.
    pub fn shell_find_load_more(&mut self) -> Vec<String> {
        if !self.link.is_live()
            || self.selected_id.as_deref() != Some(self.shell.find.thread_id.as_str())
        {
            return Vec::new();
        }
        match self.shell.find.state.begin_next_page() {
            Some(offset) => self.shell_find_page(Some(offset)),
            None => Vec::new(),
        }
    }

    /// The reading position for a new find search: the row at
    /// the viewport centre, as `(seq, char offset in its
    /// block)`, located from the list's first-visible row
    /// (scroll event) plus estimated row heights. Falls back
    /// to a whole-transcript centre estimate from scroll
    /// metrics when no first-visible key is known. `None` when
    /// neither is available (the first hit then becomes
    /// current).
    fn find_reading_position(&self) -> Option<(i64, u32)> {
        let state = self.transcript.as_ref()?;
        let provider_label = self.selected_thread().map_or_else(String::new, |t| {
            koko_core::sidebar::provider_label(&t.provider.kind).to_string()
        });
        let thread_is_subagent = self
            .selected_thread()
            .is_some_and(|t| t.subagent.is_some() || t.parent_thread_id.is_some());
        let pending = self
            .pending_sends
            .for_thread(&state.thread_id)
            .into_iter()
            .cloned()
            .collect::<Vec<_>>();
        let ctx = RowContext {
            now_ms: self.last_now_ms,
            utc_offset_min: self.utc_offset_min,
            provider_label,
            machine: None,
            pending,
            thread_is_subagent,
            selected_thread_id: state.thread_id.clone(),
        };
        let rows = build_transcript_rows(state, &ctx);
        if rows.is_empty() {
            return None;
        }
        if !self.transcript_first_key.is_empty()
            && self.transcript_client_height > 0.0
            && let Some(first) = rows
                .iter()
                .position(|row| row.key == self.transcript_first_key)
        {
            // The reading position is the row at the viewport
            // centre: walk estimated row heights from the
            // first visible row (exact) to the centre. The
            // composer floats over the port's bottom ~124px
            // (plus any request-card extra), so the visible
            // centre sits above the port centre.
            let visible_height =
                self.transcript_client_height - 124.0 - self.composer_overlay_extra();
            let mut remaining = self.transcript_first_offset + visible_height.max(0.0) / 2.0;
            let mut centre = first;
            for (index, row) in rows.iter().enumerate().skip(first) {
                let height = find_row_height(row);
                if remaining < height {
                    centre = index;
                    break;
                }
                remaining -= height;
                centre = index;
            }
            if let Some(seq) = find_row_seq(&rows[centre], &state.blocks) {
                let offset: u32 = rows[..centre]
                    .iter()
                    .filter(|row| {
                        matches!(row.kind, "prose" | "user" | "thinking")
                            && find_row_seq(row, &state.blocks) == Some(seq)
                    })
                    .map(|row| row.text.chars().count() as u32)
                    .sum();
                let _ = remaining;
                return Some((seq, offset));
            }
        }
        if self.transcript_scroll_height <= 0.0 || self.transcript_client_height <= 0.0 {
            return None;
        }
        let heights: Vec<f64> = rows.iter().map(find_row_height).collect();
        let total: f64 = heights.iter().sum();
        if total <= 0.0 {
            return None;
        }
        let centre = self.transcript_scroll_top + self.transcript_client_height / 2.0;
        let target = total * (centre / self.transcript_scroll_height).clamp(0.0, 1.0);
        let mut last_seq = loaded_seq_range(&state.blocks).map(|(min, _)| min);
        let mut acc = 0.0;
        for (row, height) in rows.iter().zip(heights.iter()) {
            if let Some(seq) = find_row_seq(row, &state.blocks) {
                last_seq = Some(seq);
            }
            acc += height;
            if acc >= target {
                return last_seq.map(|seq| (seq, 0));
            }
        }
        last_seq.map(|seq| (seq, 0))
    }

    /// Steps to the next/previous hit (wrapping).
    pub fn shell_find_step(&mut self, delta: i64) -> Vec<String> {
        if delta >= 0 {
            self.shell.find.state.next_hit();
        } else {
            self.shell.find.state.prev_hit();
        }
        self.shell_find_jump()
    }

    /// Jumps to the current hit, loading older pages when the
    /// hit sits before the loaded window.
    pub fn shell_find_jump(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(hit) = self.shell.find.state.current().cloned() else {
            return frames;
        };
        let loaded_min = self
            .transcript
            .as_ref()
            .and_then(|state| loaded_seq_range(&state.blocks))
            .map(|(min, _)| min);
        if needs_older_page(&hit, loaded_min) {
            self.shell.find.pending_jump = true;
            if let Some(state) = &mut self.transcript {
                if let Some(cursor) = state.next_before_seq {
                    if state.page_in_flight.is_none() {
                        let thread_id = state.thread_id.clone();
                        let through = state.through_seq;
                        state.note_page_started(cursor);
                        frames.extend(self.link.load_older(&thread_id, cursor, through).send);
                    }
                } else {
                    self.shell.find.pending_jump = false;
                }
            }
            return frames;
        }
        self.shell.find.pending_jump = false;
        let provider_label = self.selected_thread().map_or_else(String::new, |t| {
            koko_core::sidebar::provider_label(&t.provider.kind).to_string()
        });
        let thread_is_subagent = self
            .selected_thread()
            .is_some_and(|t| t.subagent.is_some() || t.parent_thread_id.is_some());
        let pending = self
            .transcript
            .as_ref()
            .map(|state| {
                self.pending_sends
                    .for_thread(&state.thread_id)
                    .into_iter()
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if let Some(state) = &mut self.transcript {
            if let Some(block) = state.blocks.iter().find(|block| block.seq() == hit.seq) {
                let turn = block.turn_id().to_string();
                state.disclosures.insert(format!("work:{turn}"), true);
                if hit.part == "output" {
                    state
                        .disclosures
                        .insert(format!("tool:{}", hit.item_id), true);
                }
            }
            // Scroll target must be a real row key: prose rows are
            // `{block}:p{i}s{seg}`, so resolve the row holding the
            // hit offset (same cursor walk as the highlights).
            let ctx = RowContext {
                now_ms: self.last_now_ms,
                utc_offset_min: self.utc_offset_min,
                provider_label,
                machine: None,
                pending,
                thread_is_subagent,
                selected_thread_id: state.thread_id.clone(),
            };
            let rows = build_transcript_rows(state, &ctx);
            self.shell.find.jump_key = find_jump_row_key(&rows, &hit, &state.blocks);
        }
        self.shell.find.jump_rev += 1;
        frames
    }

    /// Called after a transcript page lands: completes a
    /// pending find jump (loading further pages as needed).
    pub fn shell_on_transcript_page(&mut self) -> Vec<String> {
        if self.shell.find.pending_jump {
            return self.shell_find_jump();
        }
        Vec::new()
    }

    /// Routes a core local-command action to shell handlers.
    pub fn shell_run_local_command(&mut self, store: &mut Store, cmd: LocalCommand) -> Vec<String> {
        let mut frames = Vec::new();
        let thread_id = self.selected_id.clone();
        match cmd.surface_action() {
            LocalCommandAction::OpenSessionsDialog => {
                frames.extend(self.shell_sessions_open(self.composer_project()));
            }
            LocalCommandAction::CompactContext => {
                if let Some(id) = thread_id {
                    frames.extend(self.link.compact(&id).send);
                }
            }
            LocalCommandAction::ClearSession => {
                if let Some(id) = thread_id {
                    frames.extend(self.link.session_clear(&id).send);
                }
            }
            LocalCommandAction::NewDraft => {
                frames.extend(self.shell_open_draft(self.composer_project(), DraftPurpose::Thread));
            }
            LocalCommandAction::ReleaseAgent => {
                if let Some(id) = thread_id {
                    self.shell.pending_release = true;
                    frames.extend(
                        self.link
                            .surface_call(
                                "threads.release",
                                methods::threads::RELEASE,
                                json!({ "thread_id": id }),
                            )
                            .send,
                    );
                }
            }
            LocalCommandAction::StopTurn => {
                if let Some(id) = thread_id {
                    frames.extend(self.link.interrupt(&id).send);
                }
            }
            LocalCommandAction::OpenDock(panel) => {
                frames.extend(self.shell_dock_choose_panel(ShellPanel::from_core(panel)));
            }
            LocalCommandAction::AttachFiles => {
                self.composer.attach_rev += 1;
            }
            LocalCommandAction::CreateTerminal => {
                frames.extend(self.shell_terminal_create());
            }
            LocalCommandAction::CreatePullRequest => {
                if let Some(id) = thread_id {
                    frames.extend(
                        self.link
                            .surface_call(
                                "github.pr.create",
                                methods::github::PR_CREATE,
                                json!({ "thread_id": id }),
                            )
                            .send,
                    );
                }
            }
            LocalCommandAction::ArchiveThread => {
                if let Some(id) = thread_id {
                    frames.extend(self.shell_archive_thread(store, &id));
                }
            }
            LocalCommandAction::OpenSettings => {
                self.settings_open(store, "", "");
            }
            LocalCommandAction::OpenUsage => {
                frames.extend(self.shell_usage_open());
            }
        }
        frames
    }

    /// Refreshes the spaces list.
    pub fn shell_refresh_spaces(&mut self) -> Vec<String> {
        self.link
            .surface_call("spaces.list", methods::spaces::LIST, json!({}))
            .send
    }

    /// Opens the space name entry (create or rename).
    pub fn shell_new_space_open(&mut self, project_id: String, rename: Option<(String, String)>) {
        self.shell.new_space = Some(NewSpaceUi {
            project_id,
            name: rename
                .as_ref()
                .map(|(_, name)| name.clone())
                .unwrap_or_default(),
            sending: false,
            rename_space_id: rename.map(|(id, _)| id),
        });
    }

    /// Commits the new-space entry: creates the space, then
    /// moves the project into it; a rename updates in place.
    pub fn shell_new_space_commit(&mut self) -> Vec<String> {
        let Some(entry) = &mut self.shell.new_space else {
            return Vec::new();
        };
        let name = entry.name.trim().to_string();
        if name.is_empty() {
            return Vec::new();
        }
        entry.sending = true;
        if let Some(space_id) = entry.rename_space_id.clone() {
            return self
                .link
                .surface_call(
                    "spaces.update",
                    "spaces.update",
                    json!({ "space_id": space_id, "name": name }),
                )
                .send;
        }
        self.link
            .surface_call(
                "spaces.create",
                methods::spaces::CREATE,
                json!({ "name": name }),
            )
            .send
    }

    /// On-connect shell fetches (spaces + machines).
    pub fn shell_on_connected(&mut self) -> Vec<String> {
        let mut frames = self.shell_refresh_spaces();
        frames.extend(
            self.link
                .surface_call("network.status", methods::network::STATUS, json!({}))
                .send,
        );
        frames
    }

    /// Machine row press: filter menu on several machines,
    /// Settings → Machines on one.
    pub fn shell_machine_row_press(&mut self, store: &mut Store) -> Vec<String> {
        match machine_row(&self.shell_machine_input()) {
            MachineRowModel::SettingsShortcut { .. } => {
                self.settings_open(store, "machines", "machines");
                Vec::new()
            }
            MachineRowModel::FilterMenu { .. } => {
                self.shell.menu = Some(OpenMenu::Machine);
                Vec::new()
            }
        }
    }

    /// Opens the add-project browser (onboarding owns the picker).
    pub fn shell_add_project_open(&mut self, store: &mut Store) -> Vec<String> {
        self.open_add_project(store, crate::onboarding_ui::AddProjectPurpose::Shell, false);
        Vec::new()
    }

    /// Browses a folder in the add-project dialog.
    pub fn shell_add_project_browse(&mut self, path: Option<String>) -> Vec<String> {
        self.shell.add_project.loading = true;
        let params = match path {
            Some(path) => json!({ "path": path }),
            None => json!({}),
        };
        self.link
            .surface_call("projects.browse", methods::projects::BROWSE, params)
            .send
    }

    /// Adds the browsed folder as a project.
    pub fn shell_add_project_add(&mut self) -> Vec<String> {
        let path = self.shell.add_project.path.clone();
        if path.is_empty() {
            return Vec::new();
        }
        self.shell.add_project.loading = true;
        let params = ProjectsAddParams {
            path,
            name: None,
            space_id: self.shell.active_space.clone(),
        };
        let value = serde_json::to_value(&params).unwrap_or(Json::Null);
        self.link
            .surface_call("projects.add", methods::projects::ADD, value)
            .send
    }

    /// Opens the fork/move sheet for a thread.
    fn shell_open_fork(&mut self, mode: &'static str, thread_id: &str) {
        let kind = self
            .shell_thread(thread_id)
            .map(|thread| thread.provider.kind.clone())
            .unwrap_or_else(|| "claude-code".to_string());
        self.shell.fork = Some(ForkUi {
            mode,
            thread_id: thread_id.to_string(),
            machine_id: None,
            provider_kind: kind,
            note: String::new(),
            note_loading: false,
            push_origin: false,
            provision: false,
            sending: false,
            error: String::new(),
        });
    }

    /// Picks a fork/move target machine (fetches the note).
    pub fn shell_fork_pick_machine(&mut self, machine_id: &str) -> Vec<String> {
        let Some(fork) = &mut self.shell.fork else {
            return Vec::new();
        };
        fork.machine_id = Some(machine_id.to_string());
        fork.note_loading = true;
        let thread_id = fork.thread_id.clone();
        self.link
            .surface_call(
                "fork.note",
                "threads.fork_note",
                json!({ "thread_id": thread_id, "machine_id": machine_id }),
            )
            .send
    }

    /// Confirms the fork/move sheet.
    pub fn shell_fork_confirm(&mut self) -> Vec<String> {
        let Some(fork) = &mut self.shell.fork else {
            return Vec::new();
        };
        let Some(machine_id) = fork.machine_id.clone() else {
            return Vec::new();
        };
        fork.sending = true;
        fork.error.clear();
        let method = if fork.mode == "move" {
            "threads.move_to_machine"
        } else {
            "threads.fork_to_machine"
        };
        let params = json!({
            "thread_id": fork.thread_id,
            "machine_id": machine_id,
            "provider": { "kind": fork.provider_kind, "instance": "default" },
            "note": fork.note,
            "push_origin": fork.push_origin,
            "provision": fork.provision,
        });
        self.link.surface_call("fork.confirm", method, params).send
    }
}

impl Koko {
    /// Folds a surface-call result for shell tags.
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub fn shell_on_surface(&mut self, store: &Store, tag: &str, result: &Json) -> Vec<String> {
        let mut frames = Vec::new();
        match tag {
            "threads.archive" => {
                if let Ok(thread) = serde_json::from_value::<ThreadSummary>(result.clone())
                    && self.selected_id.as_deref() == Some(thread.id.as_str())
                {
                    self.shell.archived_selected = Some(thread);
                }
            }
            "threads.unarchive" => {
                if let Ok(thread) = serde_json::from_value::<ThreadSummary>(result.clone()) {
                    let id = thread.id.clone();
                    frames.extend(self.upsert_thread(thread, false));
                    if self.selected_id.as_deref() == Some(id.as_str()) {
                        frames.extend(self.shell_select_thread(&id));
                    }
                }
            }
            "threads.release" => {
                if self.shell.pending_release {
                    self.shell.pending_release = false;
                    self.shell_push_toast(
                        store,
                        ToastKind::Released,
                        RELEASE_TOAST.0.to_string(),
                        RELEASE_TOAST.1.to_string(),
                        self.selected_id.clone(),
                        ToastAction::None,
                        Some(DEFAULT_TOAST_TTL_MS),
                    );
                }
            }
            "archived.search" => {
                self.shell.archived.loading = false;
                if let Ok(found) = serde_json::from_value::<koko_protocol::model::ThreadsSearchResult>(
                    result.clone(),
                ) {
                    let now_days =
                        (self.last_now_ms + self.utc_offset_min * 60_000).div_euclid(86_400_000);
                    let appending = self.shell.archived.cursor.is_some();
                    let mut rows: Vec<ArchivedRow> = found
                        .threads
                        .into_iter()
                        .filter(|hit| {
                            hit.thread.status == ThreadStatus::Archived && !hit.thread.is_child()
                        })
                        .map(|hit| ArchivedRow {
                            id: hit.thread.id.clone(),
                            title: thread_title(&hit.thread),
                            detail: hit
                                .snippet
                                .clone()
                                .unwrap_or_else(|| "Title match".to_string()),
                            project_name: project_name_of(&self.projects, &hit.thread.project_id),
                            updated_at: hit.thread.updated_at.clone(),
                        })
                        .collect();
                    rows = archived_date_filter(rows, &self.shell.archived.date_range, now_days);
                    if appending {
                        self.shell.archived.rows.extend(rows);
                    } else {
                        self.shell.archived.rows = rows;
                        self.shell.archived.selected = 0;
                    }
                    self.shell.archived.cursor = result
                        .get("next_cursor")
                        .and_then(Json::as_str)
                        .map(str::to_string);
                    self.shell.archived.has_more = self.shell.archived.cursor.is_some();
                }
            }
            "palette.search" => {
                self.shell.palette.searching = false;
                if let Ok(found) = serde_json::from_value::<koko_protocol::model::ThreadsSearchResult>(
                    result.clone(),
                ) {
                    self.shell.palette.hits = found.threads;
                }
            }
            "coordinator.open" => {
                if let Ok(opened) = serde_json::from_value::<CoordinatorOpenResult>(result.clone())
                {
                    let pending = self.shell.coord_pending.take();
                    let optimistic = pending
                        .as_ref()
                        .map(|pending| pending.optimistic_id.clone())
                        .unwrap_or_default();
                    frames.extend(self.upsert_thread(opened.thread.clone(), false));
                    match decide_after_open(&optimistic, &opened) {
                        CoordinatorSendDecision::Opened { thread_id, .. } => {
                            frames.extend(self.shell_select_thread(&thread_id));
                        }
                        CoordinatorSendDecision::ResendToWinner { thread_id } => {
                            frames.extend(self.shell_select_thread(&thread_id));
                            if let Some(pending) = pending {
                                let message = UserMessage {
                                    parts: vec![ContentPart::Text {
                                        text: pending.opening_text,
                                    }],
                                };
                                let message_id = self.next_id(store);
                                frames.extend(
                                    self.link
                                        .send_message(&thread_id, &message, &message_id)
                                        .send,
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
            "coordinator.switch" | "coordinator.setup" => {
                if let Ok(thread) = serde_json::from_value::<ThreadSummary>(result.clone()) {
                    let id = thread.id.clone();
                    frames.extend(self.upsert_thread(thread, false));
                    if tag == "coordinator.setup" {
                        frames.extend(self.shell_select_thread(&id));
                    }
                }
            }
            "coordinator.refresh" => {
                self.shell.coord_refreshing = false;
                self.shell.coord_context_tokens = result
                    .get("context_used_tokens")
                    .or_else(|| result.get("tokens"))
                    .or_else(|| result.get("used_tokens"))
                    .and_then(Json::as_u64);
            }
            "sessions.resume" => {
                self.shell.sessions.dialog.opening = false;
                let thread = serde_json::from_value::<ThreadSummary>(result.clone())
                    .ok()
                    .or_else(|| {
                        result.get("thread").and_then(|thread| {
                            serde_json::from_value::<ThreadSummary>(thread.clone()).ok()
                        })
                    });
                if let Some(thread) = thread {
                    let id = thread.id.clone();
                    frames.extend(self.upsert_thread(thread, false));
                    self.shell.sessions.open = false;
                    frames.extend(self.shell_select_thread(&id));
                }
            }
            "projects.update" => {
                if let Ok(project) = serde_json::from_value::<ProjectSummary>(result.clone())
                    && let Some(existing) = self.projects.iter_mut().find(|p| p.id == project.id)
                {
                    *existing = project;
                }
            }
            "projects.remove" => {
                frames.extend(self.link.refresh_projects().send);
            }
            "projects.browse" => {
                self.shell.add_project.loading = false;
                if let Ok(browse) = serde_json::from_value::<ProjectsBrowseResult>(result.clone()) {
                    self.shell.add_project.path = browse.path;
                    self.shell.add_project.parent = browse.parent;
                    self.shell.add_project.directories = browse.directories;
                    self.shell.add_project.has_more = browse.has_more;
                }
            }
            "projects.add" => {
                self.shell.add_project.loading = false;
                self.shell.add_project.open = false;
                frames.extend(self.link.refresh_projects().send);
                if let Ok(project) = serde_json::from_value::<ProjectSummary>(result.clone()) {
                    let id = project.id.clone();
                    if !self.projects.iter().any(|p| p.id == id) {
                        self.projects.push(project);
                    }
                    frames.extend(self.shell_open_draft(Some(id), DraftPurpose::Thread));
                }
            }
            "spaces.list" => {
                self.shell.spaces_loaded = true;
                if let Ok(list) = serde_json::from_value::<SpacesListResult>(result.clone()) {
                    let mut spaces = list.spaces;
                    spaces.sort_by_key(|space| space.position);
                    self.shell.spaces = spaces;
                }
            }
            "spaces.create" => {
                let created = serde_json::from_value::<Space>(result.clone()).ok();
                if let Some(entry) = self.shell.new_space.take() {
                    frames.extend(self.shell_refresh_spaces());
                    if let Some(space) = created
                        && !entry.project_id.is_empty()
                    {
                        frames.extend(self.shell_move_project_space(
                            store,
                            &entry.project_id,
                            Some(space.id),
                            true,
                        ));
                    }
                }
            }
            "spaces.update" => {
                self.shell.new_space = None;
                frames.extend(self.shell_refresh_spaces());
            }
            "worktree.inspect" | "worktree.remove" => {
                if let Some(worktree) = &mut self.shell.worktree {
                    worktree.busy = false;
                    worktree.error.clear();
                    worktree.inspection = Some(WorktreeInspection::from_json(result));
                    worktree.force = false;
                    let thread_id = worktree.thread_id.clone();
                    let exists = worktree
                        .inspection
                        .as_ref()
                        .is_some_and(|inspection| inspection.exists);
                    if !exists
                        && let Some(thread) = self.threads.iter_mut().find(|t| t.id == thread_id)
                    {
                        thread.worktree = None;
                    }
                }
            }
            "delegations.worktree_remove" => {
                if let Ok(thread) = serde_json::from_value::<ThreadSummary>(result.clone()) {
                    frames.extend(self.upsert_thread(thread, false));
                }
            }
            "terminals.create" => {
                if let Ok(info) = serde_json::from_value::<TerminalInfo>(result.clone()) {
                    let title = if info.command.is_empty() {
                        "Terminal".to_string()
                    } else {
                        info.command.clone()
                    };
                    self.shell.terminals.push(TerminalUi {
                        id: info.id.clone(),
                        thread_id: info.thread_id.clone(),
                        title: title.clone(),
                        lines: Vec::new(),
                        partial: String::new(),
                        running: info.running,
                        input: String::new(),
                    });
                    frames.extend(
                        self.link
                            .surface_call(
                                "terminals.subscribe",
                                methods::terminals::SUBSCRIBE,
                                json!({ "terminal_id": info.id }),
                            )
                            .send,
                    );
                    self.shell.dock.choose_panel(ShellPanel::Activity);
                    let key = dock_tab_open(
                        &mut self.shell.dock.tabs,
                        DockTab::new(
                            TabKind::Terminal,
                            title,
                            info.thread_id.clone(),
                            info.id.clone(),
                        ),
                    );
                    self.shell.dock.active_tab = key;
                }
            }
            "terminals.list" => {
                if let Some(items) = result.get("terminals").and_then(Json::as_array) {
                    for item in items {
                        if let Ok(info) = serde_json::from_value::<TerminalInfo>(item.clone())
                            && !self.shell.terminals.iter().any(|t| t.id == info.id)
                        {
                            self.shell.terminals.push(TerminalUi {
                                id: info.id.clone(),
                                thread_id: info.thread_id.clone(),
                                title: if info.command.is_empty() {
                                    "Terminal".to_string()
                                } else {
                                    info.command.clone()
                                },
                                lines: Vec::new(),
                                partial: String::new(),
                                running: info.running,
                                input: String::new(),
                            });
                        }
                    }
                }
            }
            "tasks.list" => {
                self.shell.tasks_loading = false;
                if let Some(items) = result.get("tasks").and_then(Json::as_array) {
                    self.shell.tasks = items
                        .iter()
                        .filter_map(|item| serde_json::from_value::<TaskSummary>(item.clone()).ok())
                        .collect();
                }
            }
            "tasks.stop" => {
                frames.extend(self.shell_tasks_fetch());
            }
            "usage.summary" => {
                self.shell.usage.loading = false;
                if let Ok(summary) = serde_json::from_value::<UsageSummaryResult>(result.clone()) {
                    self.shell.usage.buckets = summary.buckets;
                }
            }
            "usage.limits" | "usage.limits.changed" => {
                self.shell.usage.limits = result.clone();
            }
            "github.pr.create" => {
                self.shell.changes.pr_busy = false;
                let (title, body) = LocalCommand::PullRequest
                    .completion_toast()
                    .unwrap_or(("Pull request opened", "It is linked in the transcript."));
                self.shell_push_toast(
                    store,
                    ToastKind::PullRequest,
                    title.to_string(),
                    body.to_string(),
                    self.selected_id.clone(),
                    ToastAction::None,
                    Some(DEFAULT_TOAST_TTL_MS),
                );
                if let Some(number) = pr_number_from_json(result) {
                    let key = dock_tab_open(
                        &mut self.shell.dock.tabs,
                        DockTab::new(
                            TabKind::Pr,
                            format!("PR #{number}"),
                            self.selected_id.clone().unwrap_or_default(),
                            number.to_string(),
                        ),
                    );
                    self.shell.dock.active_tab = key;
                    self.shell.dock.open = true;
                }
                if self.shell.dock.open && self.shell.dock.active_panel == ShellPanel::Changes {
                    frames.extend(self.shell_changes_refresh());
                }
            }
            "dock.gitstatus" => {
                if self.selected_id.as_deref() == Some(self.shell.changes.thread_id.as_str()) {
                    match serde_json::from_value::<GitStatus>(result.clone()) {
                        Ok(status) => {
                            self.shell.changes.status = Some(status);
                            self.shell.changes.status_error.clear();
                        }
                        Err(_) => {
                            self.shell.changes.status_error =
                                "Unable to load git status.".to_string();
                        }
                    }
                }
            }
            "dock.checkpoints" => {
                if self.selected_id.as_deref() == Some(self.shell.changes.thread_id.as_str())
                    && let Ok(found) = serde_json::from_value::<CheckpointsResult>(result.clone())
                {
                    self.shell.changes.checkpoints = found.checkpoints;
                    let known = self
                        .shell
                        .changes
                        .checkpoints
                        .iter()
                        .any(|entry| entry.turn_id == self.shell.changes.turn_id);
                    if !known {
                        self.shell.changes.turn_id = self
                            .shell
                            .changes
                            .checkpoints
                            .last()
                            .map(|entry| entry.turn_id.clone())
                            .unwrap_or_default();
                    }
                    if self.shell.changes.scope == ChangesScope::Turn {
                        if self.shell.changes.turn_id.is_empty() {
                            self.shell.changes.loading = false;
                            self.shell.changes.loaded = true;
                        } else {
                            frames.extend(self.shell_changes_fetch_diff());
                        }
                    }
                }
            }
            "dock.gitlog" => {
                if self.selected_id.as_deref() == Some(self.shell.changes.thread_id.as_str())
                    && let Ok(found) = serde_json::from_value::<GitLogResult>(result.clone())
                {
                    self.shell.changes.commits = found.commits;
                    let known = self
                        .shell
                        .changes
                        .commits
                        .iter()
                        .any(|entry| entry.hash == self.shell.changes.commit);
                    if !known {
                        self.shell.changes.commit = self
                            .shell
                            .changes
                            .commits
                            .first()
                            .map(|entry| entry.hash.clone())
                            .unwrap_or_default();
                    }
                    if self.shell.changes.scope == ChangesScope::Commit {
                        if self.shell.changes.commit.is_empty() {
                            self.shell.changes.loading = false;
                            self.shell.changes.loaded = true;
                        } else {
                            frames.extend(self.shell_changes_fetch_diff());
                        }
                    }
                }
            }
            "dock.diff" => {
                if self.selected_id.as_deref() == Some(self.shell.changes.thread_id.as_str()) {
                    self.shell.changes.loading = false;
                    self.shell.changes.loaded = true;
                    match serde_json::from_value::<ThreadsDiffResult>(result.clone()) {
                        Ok(diff) => {
                            self.shell.changes.diff_error.clear();
                            self.shell.changes.diff_from = if diff.from.is_empty() {
                                result
                                    .get("base")
                                    .and_then(Json::as_str)
                                    .unwrap_or_default()
                                    .to_string()
                            } else {
                                diff.from.clone()
                            };
                            self.shell.changes.files = diff.files;
                            let expanded = self.shell.changes.expanded_path.clone();
                            if !expanded.is_empty() {
                                if self
                                    .shell
                                    .changes
                                    .files
                                    .iter()
                                    .any(|file| file.path == expanded)
                                {
                                    frames.extend(self.shell_changes_fetch_patch(&expanded));
                                } else {
                                    self.shell.changes.expanded_path.clear();
                                    self.shell.changes.patch_state = "";
                                }
                            }
                        }
                        Err(_) => {
                            self.shell.changes.diff_error = "Unable to load changes.".to_string();
                        }
                    }
                }
            }
            "dock.patch" => {
                if self.selected_id.as_deref() == Some(self.shell.changes.thread_id.as_str()) {
                    match serde_json::from_value::<ThreadsDiffResult>(result.clone()) {
                        Ok(diff) => {
                            let expanded = self.shell.changes.expanded_path.clone();
                            let binary = diff
                                .files
                                .iter()
                                .any(|file| file.path == expanded && file.binary);
                            self.shell.changes.patch_truncated = diff.patch_truncated;
                            if binary {
                                self.shell.changes.patch_state = "binary";
                                self.shell.changes.patch_text.clear();
                            } else if diff.patch.is_empty() {
                                self.shell.changes.patch_state = "failed";
                                self.shell.changes.patch_text.clear();
                            } else {
                                self.shell.changes.patch_state = "ready";
                                self.shell.changes.patch_text = diff.patch;
                            }
                        }
                        Err(_) => {
                            self.shell.changes.patch_state = "failed";
                            self.shell.changes.patch_text.clear();
                        }
                    }
                }
            }
            "dock.commit" => {
                self.shell.changes.commit_busy = false;
                let message = commit_message_from_json(result);
                self.shell_push_toast(
                    store,
                    ToastKind::Notice,
                    "Committed".to_string(),
                    if message.is_empty() {
                        "Your changes are committed.".to_string()
                    } else {
                        message
                    },
                    self.selected_id.clone(),
                    ToastAction::None,
                    Some(DEFAULT_TOAST_TTL_MS),
                );
                frames.extend(self.shell_changes_refresh());
            }
            "explorer.search" => {
                self.shell.explorer_loading = false;
                self.shell.explorer_files = result
                    .get("files")
                    .and_then(Json::as_array)
                    .map(|files| {
                        files
                            .iter()
                            .filter_map(|file| file.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
            }
            "network.status" => {
                self.shell.machines = machines_from_json(result, &self.machine_name);
            }
            "fork.note" => {
                if let Some(fork) = &mut self.shell.fork {
                    fork.note_loading = false;
                    fork.note = result
                        .get("note")
                        .and_then(Json::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| result.as_str().unwrap_or_default().to_string());
                }
            }
            "fork.confirm" => {
                if let Some(fork) = &mut self.shell.fork {
                    fork.sending = false;
                }
                if let Ok(thread) = serde_json::from_value::<ThreadSummary>(result.clone()) {
                    let id = thread.id.clone();
                    frames.extend(self.upsert_thread(thread, false));
                    self.shell.fork = None;
                    frames.extend(self.shell_select_thread(&id));
                }
            }
            _ => {
                if let Some(provider) = tag.strip_prefix("sessions.list:") {
                    let provider = provider.to_string();
                    let sessions = serde_json::from_value::<SessionsListResult>(result.clone())
                        .map(|list| list.sessions)
                        .unwrap_or_default();
                    self.shell.sessions.partial.insert(provider, sessions);
                    self.shell.sessions.outstanding =
                        self.shell.sessions.outstanding.saturating_sub(1);
                    if self.shell.sessions.outstanding == 0 {
                        self.shell_sessions_finish();
                    }
                }
            }
        }
        frames
    }

    /// Finishes a sessions fetch once every provider answered.
    fn shell_sessions_finish(&mut self) {
        let paths: Vec<String> = self
            .projects
            .iter()
            .map(|project| project.path.clone())
            .collect();
        let query = self.shell.sessions.dialog.query.clone();
        self.shell.sessions.all =
            sessions_finish_fetch(&self.shell.sessions.partial, &paths, &query);
        if self.shell.sessions.all.is_empty() && !self.shell.sessions.errors.is_empty() {
            let problem = self.shell.sessions.errors.join("\n");
            self.shell.sessions.dialog.set_failed(problem);
            return;
        }
        self.shell.sessions.page_to(0);
    }

    /// Folds a surface-call failure for shell tags.
    pub fn shell_on_surface_failed(&mut self, tag: &str, message: &str) -> Vec<String> {
        let frames = Vec::new();
        match tag {
            "archived.search" => {
                self.shell.archived.loading = false;
                self.shell.archived.error = message.to_string();
            }
            "palette.search" => {
                self.shell.palette.searching = false;
            }
            "coordinator.open" => {
                self.shell.coord_pending = None;
                self.shell.coord_error = message.to_string();
            }
            "coordinator.switch" | "coordinator.setup" => {
                self.shell.coord_error = message.to_string();
            }
            "coordinator.refresh" => {
                self.shell.coord_refreshing = false;
                self.shell.coord_error = message.to_string();
            }
            "sessions.resume" => {
                self.shell.sessions.dialog.opening = false;
                self.shell.sessions.error = message.to_string();
            }
            "worktree.inspect" | "worktree.remove" => {
                if let Some(worktree) = &mut self.shell.worktree {
                    worktree.busy = false;
                    worktree.error = message.to_string();
                }
            }
            "projects.browse" | "projects.add" => {
                self.shell.add_project.loading = false;
                self.shell.add_project.error = message.to_string();
            }
            "spaces.create" | "spaces.update" => {
                if let Some(entry) = &mut self.shell.new_space {
                    entry.sending = false;
                }
            }
            "usage.summary" | "usage.limits" => {
                self.shell.usage.loading = false;
                self.shell.usage.error = message.to_string();
            }
            "tasks.list" => {
                self.shell.tasks_loading = false;
            }
            "explorer.search" => {
                self.shell.explorer_loading = false;
            }
            "dock.gitstatus" => {
                self.shell.changes.status_error = message.to_string();
            }
            "dock.diff" => {
                self.shell.changes.loading = false;
                self.shell.changes.loaded = true;
                if message.contains("no checkpoints") {
                    // A thread with no checkpoints has no diff
                    // yet: the panel's empty state, not an error.
                    self.shell.changes.files.clear();
                    self.shell.changes.diff_error.clear();
                } else {
                    self.shell.changes.diff_error = message.to_string();
                }
            }
            "dock.checkpoints" => {
                if self.shell.changes.scope == ChangesScope::Turn {
                    self.shell.changes.loading = false;
                    self.shell.changes.loaded = true;
                    self.shell.changes.diff_error = message.to_string();
                }
            }
            "dock.gitlog" => {
                // No commit list (older daemon, empty repo):
                // the Commit scope settles on its empty state.
                self.shell.changes.commits.clear();
                self.shell.changes.commit.clear();
                if self.shell.changes.scope == ChangesScope::Commit {
                    self.shell.changes.loading = false;
                    self.shell.changes.loaded = true;
                }
            }
            "dock.patch" => {
                self.shell.changes.patch_state = "failed";
                self.shell.changes.patch_text.clear();
            }
            "dock.commit" => {
                self.shell.changes.commit_busy = false;
                self.shell.changes.status_error = format!("Unable to commit: {message}");
            }
            "github.pr.create" => {
                if self.shell.changes.pr_busy {
                    self.shell.changes.pr_busy = false;
                    self.shell.changes.status_error =
                        format!("Unable to open pull request: {message}");
                }
            }
            "threads.release" => {
                self.shell.pending_release = false;
            }
            "fork.note" => {
                if let Some(fork) = &mut self.shell.fork {
                    fork.note_loading = false;
                }
            }
            "fork.confirm" => {
                if let Some(fork) = &mut self.shell.fork {
                    fork.sending = false;
                    fork.error = message.to_string();
                }
            }
            _ => {
                if let Some(provider) = tag.strip_prefix("sessions.list:") {
                    self.shell
                        .sessions
                        .errors
                        .push(format!("{}: {message}", provider_label(provider)));
                    self.shell.sessions.outstanding =
                        self.shell.sessions.outstanding.saturating_sub(1);
                    if self.shell.sessions.outstanding == 0 {
                        self.shell_sessions_finish();
                    }
                }
            }
        }
        frames
    }

    /// Dock content rows for the active panel.
    #[must_use]
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub fn shell_dock_rows(&self) -> Vec<DockRow> {
        let mut rows: Vec<DockRow> = Vec::new();
        if self.shell.dock.panels.is_empty() {
            return rows;
        }
        let Some(selected) = self.selected_id.clone() else {
            return rows;
        };
        match self.shell.dock.active_panel {
            ShellPanel::Agents => {
                for child in self
                    .threads
                    .iter()
                    .filter(|thread| thread.parent_thread_id.as_deref() == Some(&selected))
                {
                    let working = matches!(
                        child.status,
                        ThreadStatus::Running | ThreadStatus::AwaitingApproval
                    );
                    let badge = self
                        .activity
                        .get(&child.id)
                        .and_then(|activity| activity.pending_request.clone())
                        .unwrap_or_else(|| {
                            if working {
                                "Working".to_string()
                            } else {
                                "Done".to_string()
                            }
                        });
                    rows.push(DockRow {
                        id: child.id.clone(),
                        test_id: format!("dock-agent-{}", child.id),
                        title: thread_title(child),
                        detail: provider_label(&child.provider.kind),
                        badge,
                        kind: "agent",
                        depth: 0,
                        action: "open".to_string(),
                        value: String::new(),
                    });
                    if working {
                        rows.push(DockRow {
                            id: format!("stop:{}", child.id),
                            test_id: format!("dock-agent-stop-{}", child.id),
                            title: "Stop".to_string(),
                            detail: String::new(),
                            badge: String::new(),
                            kind: "agent-action",
                            depth: 1,
                            action: "stop".to_string(),
                            value: child.id.clone(),
                        });
                    }
                    if child.worktree.is_some() {
                        rows.push(DockRow {
                            id: format!("worktree:{}", child.id),
                            test_id: format!("dock-agent-worktree-{}", child.id),
                            title: "Remove worktree".to_string(),
                            detail: Self::shell_worktree_branch(child).unwrap_or_default(),
                            badge: String::new(),
                            kind: "agent-action",
                            depth: 1,
                            action: "remove-worktree".to_string(),
                            value: child.id.clone(),
                        });
                    }
                }
            }
            ShellPanel::Activity | ShellPanel::Tasks => {
                if let Some(activity) = self.activity.get(&selected) {
                    rows.push(DockRow {
                        id: "activity-summary".to_string(),
                        test_id: "dock-activity-summary".to_string(),
                        title: format!(
                            "{} agents \u{b7} {} processes \u{b7} {} monitors",
                            activity.active_agents,
                            activity.active_processes,
                            activity.active_monitors
                        ),
                        detail: activity.state.clone().unwrap_or_default(),
                        badge: String::new(),
                        kind: "summary",
                        depth: 0,
                        action: String::new(),
                        value: String::new(),
                    });
                }
                for task in &self.shell.tasks {
                    rows.push(DockRow {
                        id: task.id.clone(),
                        test_id: format!("dock-task-{}", task.id),
                        title: if task.title.is_empty() {
                            task.id.clone()
                        } else {
                            task.title.clone()
                        },
                        detail: task.kind.clone(),
                        badge: task.status.clone(),
                        kind: "task",
                        depth: 0,
                        action: "open".to_string(),
                        value: String::new(),
                    });
                }
            }
            ShellPanel::Changes => {
                let changes = &self.shell.changes;
                match changes.scope {
                    ChangesScope::Turn => {
                        for (index, entry) in changes.checkpoints.iter().enumerate() {
                            rows.push(DockRow {
                                id: entry.turn_id.clone(),
                                test_id: format!("changes-turn-{}", entry.turn_id),
                                title: format!("Turn {}", index + 1),
                                detail: entry.created_at.clone(),
                                badge: String::new(),
                                kind: "turn",
                                depth: 0,
                                action: "pick-turn".to_string(),
                                value: entry.turn_id.clone(),
                            });
                        }
                    }
                    ChangesScope::Commit => {
                        for entry in &changes.commits {
                            rows.push(DockRow {
                                id: entry.hash.clone(),
                                test_id: format!("changes-commit-{}", hash7(&entry.hash)),
                                title: format!("{} {}", hash7(&entry.hash), entry.subject),
                                detail: format!("{} \u{b7} {}", entry.author, entry.date),
                                badge: String::new(),
                                kind: "commit",
                                depth: 0,
                                action: "pick-commit".to_string(),
                                value: entry.hash.clone(),
                            });
                        }
                    }
                    _ => {}
                }
                for file in &changes.files {
                    rows.push(DockRow {
                        id: file.path.clone(),
                        test_id: format!("dock-change-{}", file.path),
                        title: file.path.clone(),
                        detail: format!("+{} \u{2212}{}", file.additions, file.deletions),
                        badge: file.status.clone(),
                        kind: "file",
                        depth: 0,
                        action: "file".to_string(),
                        value: file.path.clone(),
                    });
                }
            }
            ShellPanel::Explorer => {
                for path in &self.shell.explorer_files {
                    rows.push(DockRow {
                        id: path.clone(),
                        test_id: format!("dock-file-{path}"),
                        title: path.clone(),
                        detail: String::new(),
                        badge: String::new(),
                        kind: "file",
                        depth: 0,
                        action: "open".to_string(),
                        value: String::new(),
                    });
                }
            }
            ShellPanel::Artifacts => {
                if let Some(state) = &self.transcript {
                    for block in &state.blocks {
                        let (kind, title) = match block {
                            Block::Visual { visual, .. } => {
                                ("visual", format!("Visual {}", visual.id))
                            }
                            Block::Image { id, .. } => ("image", format!("Image {id}")),
                            _ => continue,
                        };
                        rows.push(DockRow {
                            id: block.id(),
                            test_id: format!("dock-artifact-{}", block.id()),
                            title,
                            detail: kind.to_string(),
                            badge: String::new(),
                            kind: "artifact",
                            depth: 0,
                            action: "open".to_string(),
                            value: kind.to_string(),
                        });
                    }
                }
            }
            ShellPanel::Map => {
                for project in &self.projects {
                    rows.push(DockRow {
                        id: project.id.clone(),
                        test_id: format!("dock-map-project-{}", project.id),
                        title: project.name.clone(),
                        detail: project.path.clone(),
                        badge: String::new(),
                        kind: "project",
                        depth: 0,
                        action: "open".to_string(),
                        value: String::new(),
                    });
                    for thread in self
                        .threads
                        .iter()
                        .filter(|thread| thread.project_id == project.id && !thread.is_child())
                    {
                        rows.push(DockRow {
                            id: thread.id.clone(),
                            test_id: format!("dock-map-thread-{}", thread.id),
                            title: thread_title(thread),
                            detail: provider_label(&thread.provider.kind),
                            badge: String::new(),
                            kind: "thread",
                            depth: 1,
                            action: "open".to_string(),
                            value: String::new(),
                        });
                        for child in self.threads.iter().filter(|candidate| {
                            candidate.parent_thread_id.as_deref() == Some(thread.id.as_str())
                        }) {
                            rows.push(DockRow {
                                id: child.id.clone(),
                                test_id: format!("dock-map-thread-{}", child.id),
                                title: thread_title(child),
                                detail: provider_label(&child.provider.kind),
                                badge: String::new(),
                                kind: "thread",
                                depth: 2,
                                action: "open".to_string(),
                                value: String::new(),
                            });
                        }
                    }
                }
            }
            ShellPanel::Notes => {}
            ShellPanel::Project => {
                rows.extend(self.shell_project_panel_rows());
            }
        }
        rows
    }

    /// Coordinator project-pane rows (Project dock panel).
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    fn shell_project_panel_rows(&self) -> Vec<DockRow> {
        let mut rows = Vec::new();
        let Some(thread) = self.selected_thread() else {
            return rows;
        };
        let Some(project_id) = thread.coordinator_project_id.clone() else {
            return rows;
        };
        let project_name = project_name_of(&self.projects, &project_id);
        let overrides = self.shell.coord_overrides.get(&project_id);
        let defaults = koko_core::coordinator::CoordinatorDefaults::default();
        let effective = effective_settings(&defaults, overrides);
        let setting =
            |id: &str, test_id: &str, title: &str, detail: &str, value: String| -> DockRow {
                DockRow {
                    id: id.to_string(),
                    test_id: test_id.to_string(),
                    title: title.to_string(),
                    detail: detail.to_string(),
                    badge: String::new(),
                    kind: "setting",
                    depth: 0,
                    action: "set".to_string(),
                    value,
                }
            };
        rows.push(DockRow {
            id: "brief".to_string(),
            test_id: "dock-project-brief".to_string(),
            title: format!("{project_name} brief"),
            detail: "Saved in the project notes.".to_string(),
            badge: String::new(),
            kind: "note",
            depth: 0,
            action: "open".to_string(),
            value: String::new(),
        });
        rows.push(setting(
            "autonomy",
            "dock-project-autonomy",
            "Autonomy",
            "How much the Coordinator does without asking.",
            match effective.lead_autonomy {
                CoordinatorAutonomy::Act => "act".to_string(),
                CoordinatorAutonomy::ProposeLarge => "propose-large".to_string(),
                CoordinatorAutonomy::ProposeAll => "propose-all".to_string(),
            },
        ));
        rows.push(setting(
            "workspace",
            "dock-project-workspace",
            "Workspace",
            "Where the Coordinator's agents work.",
            match effective.lead_workspace {
                CoordinatorWorkspace::Worktree => "worktree".to_string(),
                CoordinatorWorkspace::Shared => "checkout".to_string(),
            },
        ));
        rows.push(setting(
            "rotation",
            "dock-project-rotation-budget",
            "Context rotation",
            "Start a fresh context past this many tokens.",
            match overrides.and_then(|overrides| overrides.rotation_budget_tokens) {
                None => "default".to_string(),
                Some(0) => "off".to_string(),
                Some(tokens) => tokens.to_string(),
            },
        ));
        rows.push(setting(
            "push",
            "dock-project-push",
            "Push without asking",
            "Let the Coordinator push finished work.",
            if effective.lead_push_without_asking {
                "on".to_string()
            } else {
                "off".to_string()
            },
        ));
        for role in [
            CoordinatorRole::Research,
            CoordinatorRole::Implementation,
            CoordinatorRole::Review,
            CoordinatorRole::Design,
            CoordinatorRole::Test,
        ] {
            let chip = role_chip(role, &defaults, overrides, &self.composer.providers);
            let (label, value) = match chip {
                koko_core::coordinator::RoleChip::Set { label } => (label, "set".to_string()),
                koko_core::coordinator::RoleChip::Inherited { label } => {
                    (label, "default".to_string())
                }
                koko_core::coordinator::RoleChip::Coordinator { label } => {
                    (label, "default".to_string())
                }
            };
            rows.push(setting(
                &format!("role:{}", role.wire()),
                &format!("dock-project-role-{}", role.wire()),
                role.label(),
                &label,
                value,
            ));
        }
        rows.push(DockRow {
            id: "redo-setup".to_string(),
            test_id: "dock-project-redo".to_string(),
            title: "Redo setup".to_string(),
            detail: "Answer the setup questions again.".to_string(),
            badge: String::new(),
            kind: "action",
            depth: 0,
            action: "redo".to_string(),
            value: String::new(),
        });
        rows.push(DockRow {
            id: "reset".to_string(),
            test_id: "dock-project-reset".to_string(),
            title: "Reset settings".to_string(),
            detail: "Back to the Coordinator defaults.".to_string(),
            badge: String::new(),
            kind: "action",
            depth: 0,
            action: "reset".to_string(),
            value: String::new(),
        });
        rows
    }

    /// Dispatches a dock content-row action.
    pub fn shell_dock_content_action(
        &mut self,
        store: &mut Store,
        row_id: &str,
        action: &str,
        value: &str,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        match (self.shell.dock.active_panel, action) {
            (ShellPanel::Agents, "open") => {
                frames.extend(self.shell_select_thread(row_id));
            }
            (ShellPanel::Agents, "stop") => {
                let route = self
                    .shell_thread(value)
                    .map(|child| {
                        if child.delegation.is_some() {
                            StopRoute::ThreadsInterrupt
                        } else {
                            StopRoute::TasksStop
                        }
                    })
                    .unwrap_or(StopRoute::ThreadsInterrupt);
                frames.extend(self.shell_stop_child(value, route));
            }
            (ShellPanel::Agents, "remove-worktree") => {
                let title = self
                    .shell_thread(value)
                    .map(thread_title)
                    .unwrap_or_else(|| "This agent".to_string());
                self.shell.confirm = Some(Confirm::RemoveChildWorktree {
                    child_id: value.to_string(),
                    title,
                });
            }
            (ShellPanel::Changes, "review") => {
                frames.extend(self.shell_dock_open_tab(
                    TabKind::Diff,
                    row_id.to_string(),
                    row_id.to_string(),
                ));
            }
            (ShellPanel::Changes, "pick-turn") => {
                frames.extend(self.shell_changes_pick_turn(value));
            }
            (ShellPanel::Changes, "pick-commit") => {
                frames.extend(self.shell_changes_pick_commit(value));
            }
            (ShellPanel::Changes, "file") => {
                frames.extend(self.shell_changes_file(value));
            }
            (ShellPanel::Explorer, "open") => {
                frames.extend(self.shell_dock_open_tab(
                    TabKind::File,
                    row_id.to_string(),
                    row_id.to_string(),
                ));
            }
            (ShellPanel::Artifacts, "open") => {
                let kind = if value == "image" {
                    TabKind::Image
                } else {
                    TabKind::Visual
                };
                frames.extend(self.shell_dock_open_tab(
                    kind,
                    row_id.to_string(),
                    row_id.to_string(),
                ));
            }
            (ShellPanel::Map, "open") => {
                if self.projects.iter().any(|project| project.id == row_id) {
                    frames.extend(
                        self.shell_open_draft(Some(row_id.to_string()), DraftPurpose::Thread),
                    );
                } else {
                    frames.extend(self.shell_select_thread(row_id));
                }
            }
            (ShellPanel::Activity | ShellPanel::Tasks, "open") => {
                frames.extend(self.shell_dock_open_tab(
                    TabKind::Task,
                    row_id.to_string(),
                    row_id.to_string(),
                ));
            }
            (ShellPanel::Project, "set") => {
                if let Some(project_id) = self
                    .selected_thread()
                    .and_then(|thread| thread.coordinator_project_id.clone())
                {
                    frames.extend(self.shell_coordinator_override(&project_id, row_id, value));
                }
            }
            (ShellPanel::Project, "redo") => {
                if let Some(project_id) = self
                    .selected_thread()
                    .and_then(|thread| thread.coordinator_project_id.clone())
                {
                    self.shell.confirm = Some(Confirm::RedoSetup { project_id });
                }
            }
            (ShellPanel::Project, "reset") => {
                if let Some(project_id) = self
                    .selected_thread()
                    .and_then(|thread| thread.coordinator_project_id.clone())
                {
                    self.shell.confirm = Some(Confirm::ResetCoordinator { project_id });
                }
            }
            _ => {}
        }
        let _ = store;
        frames
    }
}

/// Decodes machines from a `network.status` result (tolerant:
/// the v2 protocol has no typed network payload yet). Pure.
#[must_use]
pub fn machines_from_json(result: &Json, local_name: &str) -> Vec<MachineChoice> {
    let Some(items) = result.get("machines").and_then(Json::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| {
            let local = item.get("local").and_then(Json::as_bool).unwrap_or(false);
            let status = item
                .get("status")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_lowercase();
            let status_detail = if status.contains("offline") || status.contains("away") {
                "Offline".to_string()
            } else if status.contains("paused") {
                "Paused".to_string()
            } else if status.contains("link") {
                "Link down".to_string()
            } else {
                "Online".to_string()
            };
            MachineChoice {
                id: json_str(item, "id"),
                name: {
                    let name = json_str(item, "name");
                    if name.is_empty() && local {
                        local_name.to_string()
                    } else {
                        name
                    }
                },
                local,
                status_detail,
            }
        })
        .filter(|machine| !machine.id.is_empty())
        .collect()
}

impl Koko {
    /// Resource `bellState`.
    #[must_use]
    pub fn shell_bell_value(&self) -> Value {
        let items = self.shell_attention_items();
        BellView {
            dot: bell_kind(&items)
                .map(|kind| kind.as_str().to_string())
                .unwrap_or_default(),
            count: usize_f64(items.len()),
            filter_on: self.filter.attention,
        }
        .to_value()
    }

    /// Resource `toastRows`.
    #[must_use]
    pub fn shell_toasts_value(&self) -> Value {
        Value::list(
            self.shell
                .toasts
                .iter()
                .map(|toast| {
                    ToastView {
                        id: u64_f64(toast.id),
                        kind: toast.kind.as_str().to_string(),
                        title: toast.title.clone(),
                        body: toast.body.clone(),
                        thread_id: toast.thread_id.clone().unwrap_or_default(),
                        action_label: toast.action_label().to_string(),
                        sticky: toast.ttl_ms.is_none(),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `menuState`.
    #[must_use]
    pub fn shell_menu_value(&self) -> Value {
        match (&self.shell.menu, self.shell_menu_model()) {
            (Some(menu), Some(model)) => MenuView {
                open: true,
                test_id: model.test_id.to_string(),
                width: model.width.map(f64::from).unwrap_or(0.0),
                anchor_id: menu.anchor_id(),
            }
            .to_value(),
            _ => MenuView::default().to_value(),
        }
    }

    /// Resource `menuRows`.
    #[must_use]
    pub fn shell_menu_rows_value(&self) -> Value {
        match self.shell_menu_model() {
            Some(model) => Value::list(
                menu_rows_flatten(&model)
                    .iter()
                    .map(MenuRowView::to_value)
                    .collect(),
            ),
            None => Value::list(vec![]),
        }
    }

    /// Resource `renameState`.
    #[must_use]
    pub fn shell_rename_value(&self) -> Value {
        match &self.shell.rename {
            Some(rename) => RenameView {
                active: true,
                kind: rename.kind.to_string(),
                id: rename.id.clone(),
                text: rename.text.clone(),
                test_id: format!("rename-{}", rename.id),
            }
            .to_value(),
            None => RenameView::default().to_value(),
        }
    }

    /// Resource `confirmState`.
    #[must_use]
    pub fn shell_confirm_value(&self) -> Value {
        match &self.shell.confirm {
            Some(confirm) => ConfirmView {
                open: true,
                test_id: confirm.test_id().to_string(),
                title: confirm.title().to_string(),
                detail: confirm.detail(),
                confirm_label: confirm.confirm_label().to_string(),
                destructive: matches!(confirm, Confirm::RemoveChildWorktree { .. }),
            }
            .to_value(),
            None => ConfirmView::default().to_value(),
        }
    }

    /// Resource `handoffState` (+ `handoffRows` via menu rows).
    #[must_use]
    pub fn shell_handoff_value(&self) -> Value {
        match &self.shell.handoff {
            Some(handoff) => {
                let current = self
                    .shell_thread(&handoff.thread_id)
                    .map(|thread| thread.provider.kind.clone())
                    .unwrap_or_default();
                let model = handoff_model(&self.shell_handoff_providers(), &current);
                HandoffView {
                    open: true,
                    title: model.title.to_string(),
                    description: model.description.to_string(),
                    empty_text: if model.items.is_empty() {
                        model.empty_text.to_string()
                    } else {
                        String::new()
                    },
                    sending: handoff.sending,
                    error: handoff.error.clone(),
                }
                .to_value()
            }
            None => HandoffView::default().to_value(),
        }
    }

    /// Resource `handoffRows`.
    #[must_use]
    pub fn shell_handoff_rows_value(&self) -> Value {
        let Some(handoff) = &self.shell.handoff else {
            return Value::list(vec![]);
        };
        let current = self
            .shell_thread(&handoff.thread_id)
            .map(|thread| thread.provider.kind.clone())
            .unwrap_or_default();
        let model = handoff_model(&self.shell_handoff_providers(), &current);
        Value::list(
            model
                .items
                .iter()
                .map(|item| {
                    MenuRowView {
                        id: item.id.clone(),
                        test_id: item.test_id.clone(),
                        label: item.label.clone(),
                        detail: item.detail.clone(),
                        shortcut: String::new(),
                        icon: item.icon.to_string(),
                        disabled: item.disabled,
                        destructive: false,
                        checked: -1.0,
                        separator: false,
                        submenu: false,
                        depth: 0.0,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `worktreeState`.
    #[must_use]
    pub fn shell_worktree_value(&self) -> Value {
        let Some(worktree) = &self.shell.worktree else {
            return WorktreeView::default().to_value();
        };
        let title = self
            .shell_thread(&worktree.thread_id)
            .map(thread_title)
            .unwrap_or_else(|| "This thread".to_string());
        let lead = if title.ends_with(['.', '!', '?', '\u{2026}']) {
            title.clone()
        } else {
            format!("{title}.")
        };
        let inspection = worktree.inspection.as_ref();
        let removed = inspection.is_some_and(|found| !found.exists);
        WorktreeView {
            open: true,
            title: if removed {
                "Worktree removed".to_string()
            } else {
                "Remove this worktree?".to_string()
            },
            description: format!(
                "{lead} Keep this conversation and saved source. Continuing recreates its worktree."
            ),
            path: inspection.map(|found| found.path.clone()).unwrap_or_default(),
            branch_line: inspection
                .map(|found| format!("Branch: {}", found.branch))
                .unwrap_or_default(),
            status_line: inspection
                .filter(|found| found.exists)
                .map(|found| {
                    format!(
                        "{} {}",
                        if found.clean {
                            "Source is clean."
                        } else {
                            "Source has changes."
                        },
                        if found.merged {
                            "The branch is merged into the project checkout."
                        } else {
                            "The branch has commits that are not merged into the project checkout."
                        }
                    )
                })
                .unwrap_or_else(|| {
                    if removed {
                        "The folder is removed. Your conversation and source recovery ref remain available."
                            .to_string()
                    } else {
                        String::new()
                    }
                }),
            blockers: inspection
                .map(|found| found.blockers.clone())
                .unwrap_or_default(),
            show_force: inspection.is_some_and(WorktreeInspection::unsafe_to_remove),
            force: worktree.force,
            delete_branch: worktree.delete_branch,
            delete_branch_enabled: inspection.is_some_and(|found| found.merged),
            ignored_line: inspection
                .filter(|found| found.ignored_files > 0)
                .map(|found| {
                    format!(
                        "{} ignored files remain. Move deliverables or remove build output before continuing.",
                        found.ignored_files
                    )
                })
                .unwrap_or_default(),
            loading_line: if inspection.is_none() && worktree.error.is_empty() {
                "Checking worktree owners and source\u{2026}".to_string()
            } else {
                String::new()
            },
            error: worktree.error.clone(),
            remove_label: if worktree.busy {
                "Removing\u{2026}".to_string()
            } else if worktree.force {
                "Remove worktree anyway".to_string()
            } else {
                "Remove worktree".to_string()
            },
            remove_enabled: worktree_remove_enabled(inspection, worktree.force, worktree.busy),
            removed,
            busy: worktree.busy,
        }
        .to_value()
    }

    /// Resource `archivedBar`.
    #[must_use]
    pub fn shell_archived_bar_value(&self) -> Value {
        let archived = self
            .shell
            .archived_selected
            .as_ref()
            .filter(|thread| self.selected_id.as_deref() == Some(thread.id.as_str()));
        ArchivedBarView {
            visible: archived.is_some(),
            thread_id: archived.map(|thread| thread.id.clone()).unwrap_or_default(),
        }
        .to_value()
    }

    /// Resource `archivedDialog`.
    #[must_use]
    pub fn shell_archived_value(&self) -> Value {
        let archived = &self.shell.archived;
        ArchivedView {
            open: archived.open,
            title: "Archived".to_string(),
            description: archived
                .project_id
                .as_deref()
                .map(|id| project_name_of(&self.projects, id))
                .unwrap_or_default(),
            query: archived.query.clone(),
            scope_all: archived.scope_all,
            date_range: archived.date_range.clone(),
            has_changes: archived.has_changes,
            result_line: archived.result_line(),
            empty_title: archived.empty_title().unwrap_or_default().to_string(),
            error: archived.error.clone(),
            loading: archived.loading,
            has_more: archived.has_more,
        }
        .to_value()
    }

    /// Resource `archivedRows`.
    #[must_use]
    pub fn shell_archived_rows_value(&self) -> Value {
        Value::list(
            self.shell
                .archived
                .rows
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    ArchivedRowView {
                        id: row.id.clone(),
                        test_id: format!("archived-thread-{}", row.id),
                        title: row.title.clone(),
                        detail: row.detail.clone(),
                        project_name: if self.shell.archived.scope_all {
                            row.project_name.clone()
                        } else {
                            String::new()
                        },
                        time_label: relative_time_label(
                            &row.updated_at,
                            self.last_now_ms,
                            self.utc_offset_min,
                        ),
                        selected: index == self.shell.archived.selected,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `paletteState`.
    #[must_use]
    pub fn shell_palette_value(&self) -> Value {
        PaletteView {
            open: self.shell.palette.open,
            query: self.shell.palette.query.clone(),
            placeholder: PALETTE_PLACEHOLDER.to_string(),
            empty_text: PALETTE_EMPTY.to_string(),
            selected: usize_f64(self.shell.palette.selected),
        }
        .to_value()
    }

    /// Resource `paletteRows`.
    #[must_use]
    pub fn shell_palette_rows_value(&self) -> Value {
        let mut views: Vec<Value> = Vec::new();
        let mut last_group = "";
        for (index, row) in self.shell_palette_rows().iter().enumerate() {
            if row.group != last_group {
                last_group = row.group;
                views.push(
                    PaletteRowView {
                        id: format!("header:{}", row.group),
                        test_id: format!("palette-group-{}", row.group),
                        group: row.group.to_string(),
                        title: row.group.to_string(),
                        header: true,
                        ..PaletteRowView::default()
                    }
                    .to_value(),
                );
            }
            views.push(
                PaletteRowView {
                    id: row.id.clone(),
                    test_id: format!("palette-item-{}", row.id),
                    group: row.group.to_string(),
                    title: row.title.clone(),
                    detail: row.detail.clone(),
                    icon: palette_row_icon(self.settings_panel.icons.selected(), row),
                    archived: row.archived,
                    selected: index == self.shell.palette.selected,
                    shortcut: row.shortcut.to_string(),
                    header: false,
                }
                .to_value(),
            );
        }
        Value::list(views)
    }

    /// Resource `coordinatorState`.
    #[must_use]
    pub fn shell_coordinator_value(&self) -> Value {
        let selected = self.selected_thread();
        let is_coordinator = selected.is_some_and(is_coordinator_thread);
        let placeholder = if is_coordinator {
            let project = selected
                .and_then(|thread| thread.coordinator_project_id.as_deref())
                .map(|id| project_name_of(&self.projects, id))
                .unwrap_or_else(|| "this project".to_string());
            thread_placeholder(&project)
        } else {
            self.shell.draft.placeholder()
        };
        let send_reason = if self.shell.draft.purpose == DraftPurpose::Coordinator
            && self.selected_id.is_none()
        {
            let key = self.shell.draft.draft_key();
            let text = self
                .composer
                .drafts
                .get(&key)
                .map(|draft| draft.text.clone())
                .unwrap_or_default();
            self.shell
                .draft
                .validate_send(&text, DraftContent::Text)
                .err()
                .unwrap_or_default()
                .to_string()
        } else {
            String::new()
        };
        let running = selected.is_some_and(|thread| {
            matches!(
                thread.status,
                ThreadStatus::Running | ThreadStatus::AwaitingApproval
            )
        });
        CoordinatorView {
            purpose: match self.shell.draft.purpose {
                DraftPurpose::Coordinator => "coordinator".to_string(),
                DraftPurpose::Thread => "thread".to_string(),
            },
            eyebrow: self.shell.draft.eyebrow().to_string(),
            hint: self.shell.draft.hint().unwrap_or_default().to_string(),
            placeholder,
            project_id: self.shell.draft.project_id.clone().unwrap_or_default(),
            project_name: self.shell.draft.project_name.clone().unwrap_or_default(),
            send_reason,
            is_coordinator,
            titlebar_label: if is_coordinator {
                "Project coordinator".to_string()
            } else {
                String::new()
            },
            chip: if is_coordinator {
                selected
                    .and_then(|thread| edits_not_blocked_chip(&thread.provider.kind))
                    .unwrap_or_default()
            } else {
                String::new()
            },
            refresh_label: if is_coordinator {
                "Refresh context".to_string()
            } else {
                String::new()
            },
            refresh_enabled: is_coordinator
                && refresh_context_available(
                    if running {
                        TurnActivity::Running
                    } else {
                        TurnActivity::Idle
                    },
                    if self.shell.coord_refreshing {
                        ContextRefresh::Rotating
                    } else {
                        ContextRefresh::Idle
                    },
                ),
            busy: self.shell.coord_pending.is_some() || self.shell.coord_refreshing,
            error: self.shell.coord_error.clone(),
        }
        .to_value()
    }

    /// Resource `sessionsState`.
    #[must_use]
    pub fn shell_sessions_value(&self) -> Value {
        let sessions = &self.shell.sessions;
        let dialog = &sessions.dialog;
        let buttons = dialog.footer_buttons();
        SessionsView {
            open: sessions.open,
            title: koko_core::sessions::DIALOG_TITLE.to_string(),
            description: koko_core::sessions::DIALOG_DESCRIPTION.to_string(),
            query: dialog.query.clone(),
            search_placeholder: koko_core::sessions::SEARCH_PLACEHOLDER.to_string(),
            agent_label: sessions
                .agent
                .as_deref()
                .map(provider_label)
                .unwrap_or_else(|| "All agents".to_string()),
            project_label: sessions
                .project
                .as_deref()
                .map(|id| project_name_of(&self.projects, id))
                .unwrap_or_else(|| "All projects".to_string()),
            show_project_filter: sessions.scoped,
            primary_label: dialog.primary_label().to_string(),
            primary_enabled: dialog.primary_enabled(),
            footer_line: dialog.footer_line().to_string(),
            empty_title: dialog.empty_title().unwrap_or_default().to_string(),
            empty_body: if sessions.error.is_empty() {
                dialog.empty_body().unwrap_or_default()
            } else {
                sessions.error.clone()
            },
            empty_action: dialog.empty_action().unwrap_or_default().to_string(),
            errors: sessions.errors.clone(),
            loading: matches!(dialog.load, SessionsLoadState::Loading),
            opening: dialog.opening,
            show_previous: buttons.contains(&koko_core::sessions::PREVIOUS_LABEL),
            show_next: buttons.contains(&koko_core::sessions::NEXT_LABEL),
            show_load_more: buttons.contains(&koko_core::sessions::LOAD_MORE_LABEL),
        }
        .to_value()
    }

    /// Resource `sessionRows`.
    #[must_use]
    pub fn shell_session_rows_value(&self) -> Value {
        Value::list(
            self.shell
                .sessions
                .dialog
                .rows
                .iter()
                .enumerate()
                .map(|(index, session)| {
                    SessionRowView {
                        id: format!("{}:{}", session.provider, session.id),
                        provider: session.provider.clone(),
                        title: session_title(session),
                        subtitle: session_subtitle(session),
                        time_label: relative_time_label(
                            &session.updated_at,
                            self.last_now_ms,
                            self.utc_offset_min,
                        ),
                        in_koko: session_imported(session),
                        selected: index == self.shell.sessions.dialog.selected,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `sessionAgentRows`.
    #[must_use]
    pub fn shell_session_agent_rows_value(&self) -> Value {
        let mut rows = vec![
            SessionFilterView {
                id: String::new(),
                label: "All agents".to_string(),
                detail: String::new(),
                selected: self.shell.sessions.agent.is_none(),
            }
            .to_value(),
        ];
        for kind in SESSION_PROVIDER_KINDS {
            let installed = self
                .composer
                .providers
                .iter()
                .any(|provider| provider.kind == kind && provider.available);
            rows.push(
                SessionFilterView {
                    id: kind.to_string(),
                    label: provider_label(kind),
                    detail: if installed {
                        String::new()
                    } else {
                        "Not installed".to_string()
                    },
                    selected: self.shell.sessions.agent.as_deref() == Some(kind),
                }
                .to_value(),
            );
        }
        Value::list(rows)
    }

    /// Resource `sessionProjectRows`.
    #[must_use]
    pub fn shell_session_project_rows_value(&self) -> Value {
        let mut rows = vec![
            SessionFilterView {
                id: String::new(),
                label: "All projects".to_string(),
                detail: String::new(),
                selected: self.shell.sessions.project.is_none(),
            }
            .to_value(),
        ];
        for project in &self.projects {
            rows.push(
                SessionFilterView {
                    id: project.id.clone(),
                    label: project.name.clone(),
                    detail: String::new(),
                    selected: self.shell.sessions.project.as_deref() == Some(project.id.as_str()),
                }
                .to_value(),
            );
        }
        Value::list(rows)
    }

    /// Resource `dockState`.
    #[must_use]
    pub fn shell_dock_value(&self) -> Value {
        DockView {
            open: self.shell.dock.open,
            width: self.shell.dock.width,
            active_panel: self.shell.dock.active_panel.id().to_string(),
            active_tab: self.shell.dock.active_tab.clone(),
            environment_open: self.shell.dock.env_open,
            explorer_query: self.shell.explorer_query.clone(),
            empty_text: if self.shell.dock.panels.is_empty() {
                "Open a panel to get started.".to_string()
            } else {
                String::new()
            },
        }
        .to_value()
    }

    /// Resource `dockPanels` (add-menu rows; `open` = has tab).
    #[must_use]
    pub fn shell_dock_panels_value(&self) -> Value {
        Value::list(
            ShellPanel::ALL
                .iter()
                .map(|panel| {
                    DockPanelView {
                        id: panel.id().to_string(),
                        label: panel.label().to_string(),
                        open: self.shell.dock.panels.contains(panel),
                        active: self.shell.dock.active_panel == *panel,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `dockTabs`.
    #[must_use]
    pub fn shell_dock_tabs_value(&self) -> Value {
        Value::list(
            self.shell
                .dock
                .tabs
                .iter()
                .map(|tab| {
                    DockTabView {
                        key: tab.key.clone(),
                        test_id: format!("dock-tab-{}", tab.key),
                        kind: tab.kind.id().to_string(),
                        title: tab.title.clone(),
                        active: tab.key == self.shell.dock.active_tab,
                        closable: tab.closable(),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `dockRows`.
    #[must_use]
    pub fn shell_dock_rows_value(&self) -> Value {
        Value::list(
            self.shell_dock_rows()
                .iter()
                .map(|row| {
                    DockRowView {
                        id: row.id.clone(),
                        test_id: row.test_id.clone(),
                        title: row.title.clone(),
                        detail: row.detail.clone(),
                        badge: row.badge.clone(),
                        kind: row.kind.to_string(),
                        depth: f64::from(row.depth),
                        action: row.action.clone(),
                        value: row.value.clone(),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `shellChanges` (Changes panel header state).
    #[must_use]
    pub fn shell_changes_value(&self) -> Value {
        let changes = &self.shell.changes;
        let thread = self.selected_thread();
        let status = changes.status.as_ref();
        let is_git = status.is_some_and(|status| status.is_git);
        let (pr_number, pr_label) = match status.and_then(|status| status.pull_request.as_ref()) {
            Some(pr) if pr.number > 0 => (
                pr.number,
                format!("#{} {}", pr.number, pr.title).trim().to_string(),
            ),
            _ => (0, String::new()),
        };
        let running_in = if thread.is_some_and(|thread| thread.worktree.is_some())
            || self.composer.use_worktree
        {
            "Worktree".to_string()
        } else if let Some(machine_id) = &self.shell.machine_filter {
            self.shell
                .machines
                .iter()
                .find(|machine| &machine.id == machine_id)
                .map(|machine| machine.name.clone())
                .unwrap_or_else(|| "Local".to_string())
        } else {
            "Local".to_string()
        };
        ChangesView {
            scope: changes.scope.id().to_string(),
            caption: changes.caption(),
            empty_text: changes.empty_text(),
            loading: changes.loading,
            error: changes.error(),
            project_name: thread
                .map(|thread| project_name_of(&self.projects, &thread.project_id))
                .unwrap_or_default(),
            running_in,
            branch: status
                .and_then(|status| status.branch.clone())
                .filter(|branch| !branch.is_empty())
                .unwrap_or_else(|| self.composer.branch_current.clone()),
            branch_detail: status.map_or_else(String::new, changes_branch_detail),
            commit_count: u64_f64(status.map_or(0, |status| status.dirty_files)),
            commit_enabled: is_git
                && status.is_some_and(|status| status.dirty_files > 0)
                && !changes.commit_busy,
            is_git,
            issue: if is_git {
                String::new()
            } else {
                status
                    .and_then(|status| status.issue.clone())
                    .filter(|issue| !issue.is_empty())
                    .unwrap_or_else(|| {
                        if status.is_some() {
                            "Not a git repository".to_string()
                        } else {
                            String::new()
                        }
                    })
            },
            pr_label,
            pr_number: u64_f64(pr_number),
            turn_id: changes.turn_id.clone(),
            commit: changes.commit.clone(),
            expanded_path: changes.expanded_path.clone(),
            patch_text: changes.patch_text.clone(),
            patch_state: changes.patch_state.to_string(),
            patch_truncated: changes.patch_truncated,
            file_count: usize_f64(changes.files.len()),
            commit_busy: changes.commit_busy,
            pr_busy: changes.pr_busy,
        }
        .to_value()
    }

    /// Resource `terminalState`.
    #[must_use]
    pub fn shell_terminal_value(&self) -> Value {
        let active = self.shell_terminal_active_id();
        let terminal = self
            .shell
            .terminals
            .iter()
            .find(|terminal| terminal.id == active);
        TerminalView {
            active_id: active,
            output: terminal
                .map(|terminal| {
                    let mut out = terminal.lines.join("\n");
                    if !terminal.partial.is_empty() {
                        if !out.is_empty() {
                            out.push('\n');
                        }
                        out.push_str(&terminal.partial);
                    }
                    out
                })
                .unwrap_or_default(),
            input: terminal
                .map(|terminal| terminal.input.clone())
                .unwrap_or_default(),
            running: terminal.is_some_and(|terminal| terminal.running),
            empty_text: if self.shell.terminals.is_empty() {
                "No terminal yet. Create one to run commands in this thread.".to_string()
            } else {
                String::new()
            },
        }
        .to_value()
    }

    /// Resource `terminalRows`.
    #[must_use]
    pub fn shell_terminal_rows_value(&self) -> Value {
        let active = self.shell_terminal_active_id();
        Value::list(
            self.shell
                .terminals
                .iter()
                .map(|terminal| {
                    TerminalRowView {
                        id: terminal.id.clone(),
                        title: terminal.title.clone(),
                        running: terminal.running,
                        active: terminal.id == active,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `usageState`.
    #[must_use]
    pub fn shell_usage_value(&self) -> Value {
        let (turns, input, output, cache, cost) = usage_totals(&self.shell.usage.buckets);
        UsageView {
            period: self.shell.usage.period.clone(),
            loading: self.shell.usage.loading,
            error: self.shell.usage.error.clone(),
            footnote: USAGE_FOOTNOTE.to_string(),
            total_line: format!(
                "{turns} turns \u{b7} {} input \u{b7} {} output \u{b7} {} cache \u{b7} ${cost:.2}",
                format_tokens(input),
                format_tokens(output),
                format_tokens(cache),
            ),
        }
        .to_value()
    }

    /// Resource `usageRows`.
    #[must_use]
    pub fn shell_usage_rows_value(&self) -> Value {
        Value::list(
            self.shell
                .usage
                .buckets
                .iter()
                .map(|bucket| {
                    UsageRowView {
                        key: bucket.key.clone(),
                        label: bucket.key.replace('/', " \u{b7} "),
                        turns: u64_f64(bucket.turns),
                        input_tokens: u64_f64(bucket.input_tokens),
                        output_tokens: u64_f64(bucket.output_tokens),
                        cache_tokens: u64_f64(bucket.cache_tokens),
                        cost_label: format!("${:.2}", bucket.cost_usd),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `usageLimitRows` (label/value records).
    #[must_use]
    pub fn shell_usage_limit_rows_value(&self) -> Value {
        Value::list(
            limits_rows(&self.shell.usage.limits)
                .iter()
                .map(|(label, value)| {
                    SessionFilterView {
                        id: label.clone(),
                        label: label.clone(),
                        detail: value.clone(),
                        selected: false,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `findState`.
    #[must_use]
    pub fn shell_find_value(&self) -> Value {
        let find = &self.shell.find;
        FindView {
            open: find.open,
            query: find.state.query.clone(),
            count_label: find.state.count_label(),
            error: find.state.error.clone().unwrap_or_default(),
            case_sensitive: find.state.case_sensitive,
            jump_key: find.jump_key.clone(),
            jump_rev: u64_f64(find.jump_rev),
            focus_rev: u64_f64(find.focus_rev),
            loading: find.state.loading,
            has_more: find.state.next_offset().is_some(),
        }
        .to_value()
    }

    /// Resource `machineState`.
    #[must_use]
    pub fn shell_machine_value(&self) -> Value {
        match machine_row(&self.shell_machine_input()) {
            MachineRowModel::SettingsShortcut {
                label, connected, ..
            } => MachineView {
                label,
                connected,
                warn: false,
                multi: false,
                footer: String::new(),
            }
            .to_value(),
            MachineRowModel::FilterMenu { label, warn, .. } => {
                let offline = self
                    .shell
                    .machines
                    .iter()
                    .filter(|machine| machine.status_detail.starts_with("Offline"))
                    .count();
                let paused = self
                    .shell
                    .machines
                    .iter()
                    .filter(|machine| machine.status_detail.starts_with("Paused"))
                    .count();
                let mut footer = format!("{} machines", self.shell.machines.len());
                if offline > 0 {
                    footer.push_str(&format!(" \u{b7} {offline} offline"));
                }
                if paused > 0 {
                    footer.push_str(&format!(" \u{b7} {paused} paused"));
                }
                MachineView {
                    label,
                    connected: self.link.is_live(),
                    warn,
                    multi: true,
                    footer,
                }
                .to_value()
            }
        }
    }

    /// Resource `environmentState`.
    #[must_use]
    pub fn shell_environment_value(&self) -> Value {
        let thread = self.selected_thread();
        EnvironmentView {
            open: self.shell.dock.env_open,
            branch: self.composer.branch_current.clone(),
            base_branch: self.composer.base_branch.clone().unwrap_or_default(),
            use_worktree: thread.is_some_and(|thread| thread.worktree.is_some())
                || self.composer.use_worktree,
            worktree_branch: thread
                .and_then(Self::shell_worktree_branch)
                .unwrap_or_default(),
            provider_label: thread
                .map(|thread| provider_label(&thread.provider.kind))
                .unwrap_or_default(),
            model: thread
                .and_then(|thread| thread.model.clone())
                .unwrap_or_default(),
            permission_mode: thread
                .map(|thread| {
                    koko_core::composer::permission_mode_label(thread.permission_mode).to_string()
                })
                .unwrap_or_default(),
            cwd: thread.map(|thread| thread.cwd.clone()).unwrap_or_default(),
        }
        .to_value()
    }

    /// Resource `addProjectState`.
    #[must_use]
    pub fn shell_add_project_value(&self) -> Value {
        let add = &self.shell.add_project;
        AddProjectView {
            open: add.open,
            path: add.path.clone(),
            parent: add.parent.clone().unwrap_or_default(),
            names: add
                .directories
                .iter()
                .map(|entry| entry.name.clone())
                .collect(),
            paths: add
                .directories
                .iter()
                .map(|entry| entry.path.clone())
                .collect(),
            has_more: add.has_more,
            loading: add.loading,
            error: add.error.clone(),
        }
        .to_value()
    }

    /// Resource `forkState`.
    #[must_use]
    pub fn shell_fork_value(&self) -> Value {
        match &self.shell.fork {
            Some(fork) => ForkView {
                open: true,
                mode: fork.mode.to_string(),
                title: if fork.mode == "move" {
                    "Continue on another machine".to_string()
                } else {
                    "Fork to another machine".to_string()
                },
                machine_id: fork.machine_id.clone().unwrap_or_default(),
                provider_kind: fork.provider_kind.clone(),
                note: fork.note.clone(),
                note_loading: fork.note_loading,
                push_origin: fork.push_origin,
                provision: fork.provision,
                confirm_enabled: fork.machine_id.is_some() && !fork.sending,
                confirm_label: if fork.mode == "move" {
                    "Continue there".to_string()
                } else {
                    "Fork thread".to_string()
                },
                sending: fork.sending,
                error: fork.error.clone(),
                machines: self
                    .shell
                    .machines
                    .iter()
                    .filter(|machine| !machine.local)
                    .map(|machine| ForkMachineView {
                        id: machine.id.clone(),
                        name: machine.name.clone(),
                    })
                    .collect(),
                agents: self
                    .composer
                    .providers
                    .iter()
                    .map(|provider| provider.kind.clone())
                    .collect(),
            }
            .to_value(),
            None => ForkView::default().to_value(),
        }
    }

    /// Resource `spaceRows`.
    #[must_use]
    pub fn shell_spaces_value(&self) -> Value {
        let mut rows = vec![
            SpaceRowView {
                id: String::new(),
                name: "All spaces".to_string(),
                color: String::new(),
                active: self.shell.active_space.is_none(),
            }
            .to_value(),
        ];
        for space in &self.shell.spaces {
            rows.push(
                SpaceRowView {
                    id: space.id.clone(),
                    name: space.name.clone(),
                    color: space.color.clone(),
                    active: self.shell.active_space.as_deref() == Some(space.id.as_str()),
                }
                .to_value(),
            );
        }
        Value::list(rows)
    }

    /// Resource `shellState`.
    #[must_use]
    pub fn shell_shell_value(&self) -> Value {
        ShellView {
            rail_page: self.shell.rail_page.clone(),
            split_dir: if self.shell.panes.len() > 1 {
                self.shell.split_dir.to_string()
            } else {
                String::new()
            },
            panes: self.shell.panes.clone(),
            active_pane: usize_f64(self.shell.active_pane),
            zoom: self.shell.zoom,
            zoom_label: zoom_label(self.shell.zoom),
            zoom_rev: u64_f64(self.shell.zoom_rev),
            agents_checking: self.shell.agents_checking,
            new_space_open: self.shell.new_space.is_some(),
            new_space_name: self
                .shell
                .new_space
                .as_ref()
                .map_or_else(String::new, |entry| entry.name.clone()),
            new_space_sending: self
                .shell
                .new_space
                .as_ref()
                .is_some_and(|entry| entry.sending),
            new_space_rename: self
                .shell
                .new_space
                .as_ref()
                .is_some_and(|entry| entry.rename_space_id.is_some()),
            caught_up_text: if self.filter.attention && self.shell_attention_items().is_empty() {
                "You\u{2019}re all caught up. No threads need attention.".to_string()
            } else {
                String::new()
            },
        }
        .to_value()
    }
}

/// Compact token count (`12.3k`, `1.2M`). Pure.
#[must_use]
pub fn format_tokens(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", u64_f64(count) / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}k", u64_f64(count) / 1_000.0)
    } else {
        count.to_string()
    }
}

impl Koko {
    /// Takes a pending OS notification for the platform layer.
    pub fn shell_take_os_notice(&mut self) -> Option<OsNotice> {
        self.shell.os_notice.take()
    }

    /// Shell state as JSON for the parent's UI-state file.
    #[must_use]
    pub fn shell_state_json(&self) -> Json {
        let dock_threads: serde_json::Map<String, Json> = self
            .shell
            .dock
            .per_thread
            .iter()
            .map(|(thread_id, state)| {
                (
                    thread_id.clone(),
                    json!({
                        "open": state.open,
                        "panels": state.panels.iter().map(|panel| panel.id()).collect::<Vec<_>>(),
                        "active_panel": state.active_panel.id(),
                        "tabs": state.tabs.iter().map(|tab| json!({
                            "kind": tab.kind.id(),
                            "title": tab.title,
                            "ref_id": tab.ref_id,
                        })).collect::<Vec<_>>(),
                        "active_tab": state.active_tab,
                    }),
                )
            })
            .collect();
        json!({
            "zoom": self.shell.zoom,
            "rail_page": self.shell.rail_page,
            "machine_filter": self.shell.machine_filter,
            "active_space": self.shell.active_space,
            "dock": {
                "open": self.shell.dock.open,
                "width": self.shell.dock.width,
                "panels": self.shell.dock.panels.iter().map(|panel| panel.id()).collect::<Vec<_>>(),
                "active_panel": self.shell.dock.active_panel.id(),
            },
            "dock_threads": dock_threads,
        })
    }

    /// Loads shell state written by [`Self::shell_state_json`].
    pub fn shell_load_state(&mut self, state: &Json) {
        if let Some(zoom) = state.get("zoom").and_then(Json::as_f64) {
            self.shell.zoom = zoom;
        }
        if let Some(page) = state.get("rail_page").and_then(Json::as_str) {
            self.shell.rail_page = page.to_string();
        }
        self.shell.machine_filter = json_opt_str(state, "machine_filter");
        self.shell.active_space = json_opt_str(state, "active_space");
        if let Some(dock) = state.get("dock") {
            self.shell.dock.open = dock.get("open").and_then(Json::as_bool).unwrap_or(false);
            if let Some(width) = dock.get("width").and_then(Json::as_f64) {
                self.shell.dock.width = width.clamp(DOCK_MIN_WIDTH, DOCK_MAX_WIDTH);
            }
            self.shell.dock.panels = dock
                .get("panels")
                .and_then(Json::as_array)
                .map(|panels| {
                    panels
                        .iter()
                        .filter_map(|panel| panel.as_str().and_then(ShellPanel::from_id))
                        .collect()
                })
                .unwrap_or_default();
            if let Some(panel) = dock
                .get("active_panel")
                .and_then(Json::as_str)
                .and_then(ShellPanel::from_id)
            {
                self.shell.dock.active_panel = panel;
            }
        }
        if let Some(threads) = state.get("dock_threads").and_then(Json::as_object) {
            for (thread_id, saved) in threads {
                let panels: Vec<ShellPanel> = saved
                    .get("panels")
                    .and_then(Json::as_array)
                    .map(|panels| {
                        panels
                            .iter()
                            .filter_map(|panel| panel.as_str().and_then(ShellPanel::from_id))
                            .collect()
                    })
                    .unwrap_or_default();
                let tabs: Vec<DockTab> = saved
                    .get("tabs")
                    .and_then(Json::as_array)
                    .map(|tabs| {
                        tabs.iter()
                            .filter_map(|tab| {
                                let kind = tab
                                    .get("kind")
                                    .and_then(Json::as_str)
                                    .and_then(TabKind::from_id)?;
                                Some(DockTab::new(
                                    kind,
                                    json_str(tab, "title"),
                                    thread_id.clone(),
                                    json_str(tab, "ref_id"),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                self.shell.dock.per_thread_order.push(thread_id.clone());
                self.shell.dock.per_thread.insert(
                    thread_id.clone(),
                    DockThreadState {
                        open: saved.get("open").and_then(Json::as_bool).unwrap_or(false),
                        panels,
                        active_panel: saved
                            .get("active_panel")
                            .and_then(Json::as_str)
                            .and_then(ShellPanel::from_id)
                            .unwrap_or(ShellPanel::Agents),
                        tabs,
                        active_tab: json_str(saved, "active_tab"),
                    },
                );
            }
        }
    }

    /// Answers shell-surface actions. `None` = not a shell
    /// source (the parent falls through to other modules).
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub fn shell_answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Option<Result<Answer, DataError>> {
        let mut frames: Vec<String> = Vec::new();
        match source {
            "bellToggle" => self.shell_bell_toggle(),
            "bellDismissAll" => self.shell_dismiss_all_attention(),
            "bellMenu" => self.shell.menu = Some(OpenMenu::Bell),
            "markUnread" => self.shell_mark_unread(&arg_str(args, 0)),
            "nextAttention" => frames.extend(self.shell_next_attention()),
            "menuOpen" => {
                frames.extend(self.shell_menu_open(&arg_str(args, 0), &arg_str(args, 1)));
            }
            "menuPick" => frames.extend(self.shell_menu_pick(store, &arg_str(args, 0))),
            "menuClose" => self.shell.menu = None,
            "renameEdit" => {
                if let Some(rename) = &mut self.shell.rename {
                    rename.text = arg_str(args, 0);
                }
            }
            "renameCommit" => frames.extend(self.shell_rename_commit()),
            "renameCancel" => self.shell.rename = None,
            "confirmAccept" => frames.extend(self.shell_confirm_accept()),
            "confirmCancel" => self.shell.confirm = None,
            "handoffPick" => {
                if let Some(handoff) = &self.shell.handoff {
                    let thread_id = handoff.thread_id.clone();
                    frames.extend(self.shell_start_handoff(store, &thread_id, &arg_str(args, 0)));
                }
            }
            "handoffClose" => self.shell.handoff = None,
            "toastDismiss" => {
                let id = f64_usize(arg_f64(args, 0)) as u64;
                self.shell.toasts.retain(|toast| toast.id != id);
            }
            "toastAction" => {
                frames.extend(self.shell_toast_action(store, f64_usize(arg_f64(args, 0)) as u64));
            }
            "toastOpen" => {
                let id = f64_usize(arg_f64(args, 0)) as u64;
                if let Some(thread_id) = self
                    .shell
                    .toasts
                    .iter()
                    .find(|toast| toast.id == id)
                    .and_then(|toast| toast.thread_id.clone())
                {
                    self.shell.toasts.retain(|toast| toast.id != id);
                    frames.extend(self.shell_select_thread(&thread_id));
                }
            }
            "archiveUndo" => frames.extend(self.shell_unarchive_thread(&arg_str(args, 0))),
            "unarchiveThread" => frames.extend(self.shell_unarchive_thread(&arg_str(args, 0))),
            "archivedOpen" => {
                let project = arg_str(args, 0);
                frames.extend(self.shell_archived_open(if project.is_empty() {
                    None
                } else {
                    Some(project)
                }));
            }
            "archivedClose" => self.shell.archived.open = false,
            "archivedSearch" => {
                self.shell.archived.query = arg_str(args, 0);
                self.shell.archived.cursor = None;
                frames.extend(self.shell_archived_fetch());
            }
            "archivedScope" => {
                self.shell.archived.scope_all = matches!(args.first(), Some(Value::Bool(true)));
                self.shell.archived.cursor = None;
                frames.extend(self.shell_archived_fetch());
            }
            "archivedDate" => {
                self.shell.archived.date_range = arg_str(args, 0);
                self.shell.archived.cursor = None;
                frames.extend(self.shell_archived_fetch());
            }
            "archivedChanged" => {
                self.shell.archived.has_changes = matches!(args.first(), Some(Value::Bool(true)));
                self.shell.archived.cursor = None;
                frames.extend(self.shell_archived_fetch());
            }
            "archivedSelect" => {
                let id = arg_str(args, 0);
                if let Some(at) = self.shell.archived.rows.iter().position(|row| row.id == id) {
                    self.shell.archived.selected = at;
                }
            }
            "archivedOpenThread" => {
                frames.extend(self.shell_archived_open_thread(&arg_str(args, 0)));
            }
            "archivedMore" => {
                if self.shell.archived.has_more {
                    frames.extend(self.shell_archived_fetch());
                }
            }
            "paletteOpen" => frames.extend(self.shell_palette_open()),
            "paletteClose" => self.shell.palette.open = false,
            "paletteEdit" => frames.extend(self.shell_palette_edit(arg_str(args, 0))),
            "paletteMove" => {
                let rows = self.shell_palette_rows();
                if !rows.is_empty() {
                    let delta = f64_i64(arg_f64(args, 0));
                    let at = usize_i64(self.shell.palette.selected) + delta;
                    self.shell.palette.selected =
                        usize::try_from(at.clamp(0, usize_i64(rows.len()) - 1)).unwrap_or(0);
                }
            }
            "palettePick" => frames.extend(self.shell_palette_pick(store, &arg_str(args, 0))),
            "coordinatorCreate" => {
                frames.extend(self.shell_create_coordinator(&arg_str(args, 0)));
            }
            "coordinatorPickProject" => {
                frames.extend(self.shell_coordinator_pick_project(&arg_str(args, 0)));
            }
            "coordinatorRefresh" => frames.extend(self.shell_coordinator_refresh()),
            "coordinatorSwitch" => {
                let mode = match arg_str(args, 3).as_str() {
                    "supervised" => Some(PermissionMode::Supervised),
                    "accept-edits" => Some(PermissionMode::AcceptEdits),
                    "auto" => Some(PermissionMode::Auto),
                    "full-access" => Some(PermissionMode::FullAccess),
                    _ => None,
                };
                let model = arg_str(args, 1);
                let effort = arg_str(args, 2);
                frames.extend(self.shell_coordinator_switch(
                    &arg_str(args, 0),
                    if model.is_empty() { None } else { Some(model) },
                    if effort.is_empty() {
                        None
                    } else {
                        Some(effort)
                    },
                    mode,
                ));
            }
            "coordinatorRedo" => {
                if let Some(project_id) = self
                    .selected_thread()
                    .and_then(|thread| thread.coordinator_project_id.clone())
                {
                    self.shell.confirm = Some(Confirm::RedoSetup { project_id });
                }
            }
            "coordinatorReset" => {
                if let Some(project_id) = self
                    .selected_thread()
                    .and_then(|thread| thread.coordinator_project_id.clone())
                {
                    self.shell.confirm = Some(Confirm::ResetCoordinator { project_id });
                }
            }
            "sessionsOpenCurrent" => {
                frames.extend(self.shell_sessions_open(self.composer_project()));
            }
            "sessionsOpen" => {
                let project = arg_str(args, 0);
                frames.extend(self.shell_sessions_open(if project.is_empty() {
                    None
                } else {
                    Some(project)
                }));
            }
            "sessionsClose" => self.shell.sessions.open = false,
            "sessionsSearch" => {
                self.shell.sessions.dialog.query = arg_str(args, 0);
                frames.extend(self.shell_sessions_fetch());
            }
            "sessionsAgent" => {
                let kind = arg_str(args, 0);
                self.shell.sessions.agent = if kind.is_empty() { None } else { Some(kind) };
                frames.extend(self.shell_sessions_fetch());
            }
            "sessionsProject" => {
                let project = arg_str(args, 0);
                self.shell.sessions.project = if project.is_empty() {
                    None
                } else {
                    Some(project)
                };
                frames.extend(self.shell_sessions_fetch());
            }
            "sessionsRefresh" => frames.extend(self.shell_sessions_fetch()),
            "sessionsEmptyAction" => match self.shell.sessions.dialog.empty_action() {
                Some(koko_core::sessions::CLEAR_SEARCH_LABEL) => {
                    self.shell.sessions.dialog.query.clear();
                    frames.extend(self.shell_sessions_fetch());
                }
                Some(koko_core::sessions::SHOW_ALL_PROJECTS_LABEL) => {
                    self.shell.sessions.project = None;
                    frames.extend(self.shell_sessions_fetch());
                }
                _ => {}
            },
            "sessionsMove" => {
                self.shell
                    .sessions
                    .dialog
                    .move_selection(f64_i64(arg_f64(args, 0)));
            }
            "sessionsSelect" => {
                let at = f64_usize(arg_f64(args, 0));
                if at < self.shell.sessions.dialog.rows.len() {
                    self.shell.sessions.dialog.selected = at;
                }
            }
            "sessionsResume" => frames.extend(self.shell_sessions_resume()),
            "sessionsNext" => {
                if let Some(cursor) = self.shell.sessions.dialog.next_page()
                    && let Ok(offset) = cursor.parse::<usize>()
                {
                    self.shell.sessions.page_to(offset);
                }
            }
            "sessionsPrev" => {
                if let Some(cursor) = self.shell.sessions.dialog.previous_page() {
                    let offset = cursor
                        .as_deref()
                        .and_then(|text| text.parse::<usize>().ok())
                        .unwrap_or(0);
                    self.shell.sessions.page_to(offset);
                }
            }
            "dockToggle" => {
                self.shell.dock.open = !self.shell.dock.open;
                if self.shell.dock.open && !self.shell.dock.panels.is_empty() {
                    let panel = self.shell.dock.active_panel;
                    frames.extend(self.shell_dock_choose_panel(panel));
                }
                self.shell.persist_dirty = true;
            }
            "dockPanel" | "dockAdd" => {
                if let Some(panel) = ShellPanel::from_id(&arg_str(args, 0)) {
                    frames.extend(self.shell_dock_choose_panel(panel));
                    self.shell.persist_dirty = true;
                }
            }
            "dockTab" => {
                let key = arg_str(args, 0);
                if self.shell.dock.tabs.iter().any(|tab| tab.key == key) {
                    self.shell.dock.active_tab = key;
                }
            }
            "dockTabClose" => {
                let key = arg_str(args, 0);
                self.shell
                    .dock
                    .tabs
                    .retain(|tab| tab.key != key || !tab.closable());
                if self.shell.dock.active_tab == key {
                    self.shell.dock.active_tab = self
                        .shell
                        .dock
                        .tabs
                        .last()
                        .map(|tab| tab.key.clone())
                        .unwrap_or_default();
                }
            }
            "dockResize" => {
                self.shell.dock.width = arg_f64(args, 0).clamp(DOCK_MIN_WIDTH, DOCK_MAX_WIDTH);
                self.shell.persist_dirty = true;
            }
            "dockContentAction" => {
                frames.extend(self.shell_dock_content_action(
                    store,
                    &arg_str(args, 0),
                    &arg_str(args, 1),
                    &arg_str(args, 2),
                ));
            }
            "dockPanelClose" => {
                if let Some(panel) = ShellPanel::from_id(&arg_str(args, 0)) {
                    self.shell.dock.close_panel(panel);
                    self.shell.persist_dirty = true;
                }
            }
            "changesScope" => frames.extend(self.shell_changes_scope(&arg_str(args, 0))),
            "changesCommit" => frames.extend(self.shell_changes_commit()),
            "changesPrCreate" => frames.extend(self.shell_changes_pr()),
            "changesPickTurn" => frames.extend(self.shell_changes_pick_turn(&arg_str(args, 0))),
            "changesPickCommit" => {
                frames.extend(self.shell_changes_pick_commit(&arg_str(args, 0)));
            }
            "changesFile" => frames.extend(self.shell_changes_file(&arg_str(args, 0))),
            "dockOpenTab" => {
                if let Some(kind) = TabKind::from_id(&arg_str(args, 0)) {
                    frames.extend(self.shell_dock_open_tab(
                        kind,
                        arg_str(args, 1),
                        arg_str(args, 2),
                    ));
                }
            }
            "explorerSearch" => frames.extend(self.shell_explorer_search(arg_str(args, 0))),
            "envToggle" => self.shell.dock.env_open = !self.shell.dock.env_open,
            "terminalCreate" => frames.extend(self.shell_terminal_create()),
            "terminalPick" => {
                let id = arg_str(args, 0);
                let key = format!("terminal:{id}");
                if self.shell.dock.tabs.iter().any(|tab| tab.key == key) {
                    self.shell.dock.active_tab = key;
                }
            }
            "terminalInput" => {
                let active = self.shell_terminal_active_id();
                if let Some(terminal) = self
                    .shell
                    .terminals
                    .iter_mut()
                    .find(|terminal| terminal.id == active)
                {
                    terminal.input = arg_str(args, 0);
                }
            }
            "terminalSend" => frames.extend(self.shell_terminal_send()),
            "terminalClose" => frames.extend(self.shell_terminal_close(&arg_str(args, 0))),
            "usageOpen" => frames.extend(self.shell_usage_open()),
            "usagePeriod" => {
                self.shell.usage.period = arg_str(args, 0);
                frames.extend(self.shell_usage_fetch());
            }
            "usageRefresh" => frames.extend(self.shell_usage_fetch()),
            "findOpen" => frames.extend(self.shell_find_open()),
            "findClose" => self.shell.find.open = false,
            "findEdit" => frames.extend(self.shell_find_edit(&arg_str(args, 0))),
            "findNext" => frames.extend(self.shell_find_step(1)),
            "findPrev" => frames.extend(self.shell_find_step(-1)),
            "findLoadMore" => frames.extend(self.shell_find_load_more()),
            "findCase" => {
                self.shell.find.state.case_sensitive = !self.shell.find.state.case_sensitive;
                if !self.shell.find.state.query.is_empty() {
                    // Fresh search (see shell_find_open): the
                    // previous search's pages must not append.
                    let query = self.shell.find.state.query.clone();
                    self.shell.find.state.begin_search(&query);
                    frames.extend(self.shell_find_search());
                }
            }
            "spacePick" => {
                let id = arg_str(args, 0);
                self.shell.active_space = if id.is_empty() { None } else { Some(id) };
                self.shell.persist_dirty = true;
            }
            "spacePickIndex" => {
                let index = arg_f64(args, 0);
                if index >= 0.0 {
                    #[allow(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "bounded by protocol ranges"
                    )]
                    let index = index as usize;
                    if let Some(space) = self.shell.spaces.get(index) {
                        self.shell.active_space = Some(space.id.clone());
                        self.shell.persist_dirty = true;
                    }
                }
            }
            "newSpaceEdit" => {
                if let Some(entry) = &mut self.shell.new_space {
                    entry.name = arg_str(args, 0);
                }
            }
            "newSpaceCommit" => frames.extend(self.shell_new_space_commit()),
            "newSpaceCancel" => self.shell.new_space = None,
            "machineRow" => frames.extend(self.shell_machine_row_press(store)),
            "machinePick" => {
                let id = arg_str(args, 0);
                self.shell.machine_filter = if id.is_empty() { None } else { Some(id) };
                self.shell.menu = None;
                self.shell.persist_dirty = true;
            }
            "addProjectOpen" => frames.extend(self.shell_add_project_open(store)),
            "addProjectBrowse" => {
                let path = arg_str(args, 0);
                frames.extend(self.shell_add_project_browse(if path.is_empty() {
                    None
                } else {
                    Some(path)
                }));
            }
            "addProjectAdd" => frames.extend(self.shell_add_project_add()),
            "addProjectClose" => self.shell.add_project.open = false,
            "forkMachine" => frames.extend(self.shell_fork_pick_machine(&arg_str(args, 0))),
            "forkAgent" => {
                if let Some(fork) = &mut self.shell.fork {
                    fork.provider_kind = arg_str(args, 0);
                }
            }
            "forkNote" => {
                if let Some(fork) = &mut self.shell.fork {
                    fork.note = arg_str(args, 0);
                }
            }
            "forkPush" => {
                if let Some(fork) = &mut self.shell.fork {
                    fork.push_origin = matches!(args.first(), Some(Value::Bool(true)));
                }
            }
            "forkProvision" => {
                if let Some(fork) = &mut self.shell.fork {
                    fork.provision = matches!(args.first(), Some(Value::Bool(true)));
                }
            }
            "forkConfirm" => frames.extend(self.shell_fork_confirm()),
            "forkClose" => self.shell.fork = None,
            "worktreeForce" => {
                if let Some(worktree) = &mut self.shell.worktree {
                    worktree.force = matches!(args.first(), Some(Value::Bool(true)));
                }
            }
            "worktreeDeleteBranch" => {
                if let Some(worktree) = &mut self.shell.worktree {
                    worktree.delete_branch = matches!(args.first(), Some(Value::Bool(true)));
                }
            }
            "worktreeRefresh" => {
                if let Some(worktree) = &self.shell.worktree {
                    let thread_id = worktree.thread_id.clone();
                    frames.extend(self.shell_open_worktree(&thread_id));
                }
            }
            "worktreeRemove" => {
                if let Some(worktree) = &mut self.shell.worktree
                    && worktree_remove_enabled(
                        worktree.inspection.as_ref(),
                        worktree.force,
                        worktree.busy,
                    )
                {
                    worktree.busy = true;
                    let params = json!({
                        "thread_id": worktree.thread_id,
                        "force": worktree.force,
                        "delete_branch": worktree.delete_branch,
                    });
                    frames.extend(
                        self.link
                            .surface_call("worktree.remove", "threads.worktree.remove", params)
                            .send,
                    );
                }
            }
            "worktreeClose" => self.shell.worktree = None,
            "childToggle" => {
                let parent = arg_str(args, 0);
                let open = self.children_expanded.get(&parent).copied().unwrap_or(true);
                self.children_expanded.insert(parent, !open);
                self.shell.persist_dirty = true;
            }
            "childDismiss" => {
                self.dismissed_children.insert(arg_str(args, 0));
                self.shell.persist_dirty = true;
            }
            "railPick" => {
                let page = arg_str(args, 0);
                self.shell.rail_page = page.clone();
                if page == "usage" {
                    frames.extend(self.shell_usage_fetch());
                }
                self.shell.persist_dirty = true;
            }
            "railPanel" => {
                self.shell.rail_page = arg_str(args, 0);
                if let Some(panel) = ShellPanel::from_id(&arg_str(args, 1)) {
                    frames.extend(self.shell_dock_choose_panel(panel));
                }
                self.shell.persist_dirty = true;
            }
            "zoomIn" => self.shell_zoom_step(1),
            "zoomOut" => self.shell_zoom_step(-1),
            "zoomActual" => self.shell_set_zoom(1.0),
            "windowFocus" => {
                self.shell.window_focused = matches!(args.first(), Some(Value::Bool(true)));
            }
            "selectThreadShell" => {
                frames.extend(self.shell_select_thread(&arg_str(args, 0)));
            }
            _ => return None,
        }
        self.send_frames(store, &frames);
        // persist_dirty flushes on the tick: socket mutations must
        // answer synchronously, so the storage write cannot ride
        // this reply.
        Some(ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toast(kind: ToastKind, created_ms: f64, ttl_ms: Option<f64>) -> Toast {
        Toast {
            id: 1,
            kind,
            title: "Thread".to_string(),
            body: "Finished working".to_string(),
            thread_id: Some("t1".to_string()),
            action: ToastAction::OpenThread,
            created_ms,
            ttl_ms,
            os_post: false,
        }
    }

    #[test]
    fn toast_expiry_keeps_sticky() {
        let mut toasts = vec![
            toast(ToastKind::Done, 0.0, Some(TOAST_TTL_MS)),
            toast(ToastKind::Approval, 0.0, None),
        ];
        toasts.retain(|toast| {
            toast
                .ttl_ms
                .is_none_or(|ttl| 6_001.0 - toast.created_ms < ttl)
        });
        assert_eq!(toasts.len(), 1);
        assert_eq!(toasts[0].kind, ToastKind::Approval);
    }

    #[test]
    fn toast_kinds_gate_and_label() {
        assert!(ToastKind::Done.is_agent());
        assert!(!ToastKind::Archived.is_agent());
        assert!(ToastKind::Question.is_sticky());
        assert_eq!(
            toast(ToastKind::Done, 0.0, None).action_label(),
            "Open thread"
        );
        let undo = Toast {
            action: ToastAction::UndoArchive {
                thread_id: "t1".to_string(),
            },
            ..toast(ToastKind::Archived, 0.0, Some(ARCHIVE_TOAST_TTL_MS))
        };
        assert_eq!(undo.action_label(), "Undo");
    }

    #[test]
    fn approval_bodies_are_verbatim() {
        let (kind, body) = approval_toast_body(
            &json!({ "approval": { "tool_name": "Bash", "summary": "Run rm -rf build" } }),
            "Claude Code",
            "Fix login",
        );
        assert_eq!(kind, ToastKind::Approval);
        assert_eq!(body, "Needs approval: Run rm -rf build");
        let (kind, body) = approval_toast_body(
            &json!({ "approval": { "tool_name": "AskUserQuestion", "questions": [{ "question": "Which file?" }] } }),
            "Claude Code",
            "Fix login",
        );
        assert_eq!(kind, ToastKind::Question);
        assert_eq!(body, "Claude Code is waiting for your answer: Which file?");
        let (_, body) = approval_toast_body(
            &json!({ "approval": { "tool_name": "koko_request_pick", "input": { "title": "the banner" } } }),
            "Codex",
            "Fix login",
        );
        assert_eq!(
            body,
            "Codex is waiting for your choice in \u{201c}the banner\u{201d}"
        );
    }

    #[test]
    fn menu_flatten_and_find() {
        let model = bell_menu(&BellMenuInput {
            attention_filter: false,
            attention_count: 2,
        });
        let rows = menu_rows_flatten(&model);
        assert!(rows.iter().any(|row| row.test_id == "bell-toggle"));
        let item = menu_item_find(&model, "toggle").expect("toggle item");
        assert_eq!(item.action, MenuAction::ToggleAttentionFilter);
        let dismiss = menu_item_find(&model, "dismiss").expect("dismiss item");
        assert!(!dismiss.disabled);
    }

    #[test]
    fn palette_rows_groups_and_archived_chip() {
        let projects = vec![ProjectSummary {
            id: "p1".to_string(),
            name: "Alpha".to_string(),
            path: "/alpha".to_string(),
            is_git: true,
            space_id: None,
        }];
        let full = PaletteContext {
            has_selected_thread: true,
            has_prev_thread: true,
            has_space: true,
        };
        let rows = palette_rows_build(&[], &projects, &[], &[], "", full);
        assert!(rows.iter().any(|row| row.id == "cmd:resume-session"));
        assert!(rows.iter().any(|row| row.id == "cmd:mark-unread"));
        assert!(rows.iter().any(|row| row.id == "cmd:go-back"));
        let rows = palette_rows_build(&[], &projects, &[], &[], "alp", PaletteContext::default());
        assert!(rows.iter().any(|row| row.id == "project:p1"));
        assert!(!rows.iter().any(|row| row.id == "cmd:mark-unread"));
    }

    #[test]
    fn palette_project_rows_carry_pack_folder_glyph() {
        let projects = vec![ProjectSummary {
            id: "p1".to_string(),
            name: "Alpha".to_string(),
            path: "/alpha".to_string(),
            is_git: true,
            space_id: None,
        }];
        let rows = palette_rows_build(&[], &projects, &[], &[], "alp", PaletteContext::default());
        let project = rows.iter().find(|row| row.id == "project:p1").unwrap();
        assert_eq!(
            palette_row_icon("anime", project),
            koko_core::icons::icon_data_url("anime", koko_core::icons::IconKind::Folder)
        );
        assert_ne!(
            palette_row_icon("anime", project),
            palette_row_icon("kawaii", project)
        );
        // Commands depict no file: symbol role unchanged.
        let rows = palette_rows_build(&[], &projects, &[], &[], "", PaletteContext::default());
        let command = rows.iter().find(|row| row.id.starts_with("cmd:")).unwrap();
        assert_eq!(palette_row_icon("anime", command), command.icon);
        assert!(command.icon.starts_with("symbol:"));
    }

    #[test]
    fn archived_date_filter_windows() {
        let rows = vec![
            ArchivedRow {
                id: "a".to_string(),
                title: "Old".to_string(),
                detail: String::new(),
                project_name: String::new(),
                updated_at: "2026-11-01T00:00:00Z".to_string(),
            },
            ArchivedRow {
                id: "b".to_string(),
                title: "New".to_string(),
                detail: String::new(),
                project_name: String::new(),
                updated_at: "2026-12-09T00:00:00Z".to_string(),
            },
        ];
        let now = days_from_civil(2026, 12, 10);
        let kept = archived_date_filter(rows.clone(), "7", now);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, "b");
        assert_eq!(archived_date_filter(rows, "all", now).len(), 2);
    }

    #[test]
    fn dock_tabs_focus_and_preview_replaces() {
        let mut tabs: Vec<DockTab> = Vec::new();
        let key = dock_tab_open(
            &mut tabs,
            DockTab::new(
                TabKind::File,
                "a.rs".to_string(),
                "t".to_string(),
                "a.rs".to_string(),
            ),
        );
        assert_eq!(key, "file:a.rs");
        dock_tab_open(
            &mut tabs,
            DockTab::new(
                TabKind::File,
                "a.rs".to_string(),
                "t".to_string(),
                "a.rs".to_string(),
            ),
        );
        assert_eq!(tabs.len(), 1);
        dock_tab_open(
            &mut tabs,
            DockTab::new(
                TabKind::Preview,
                "one".to_string(),
                "t".to_string(),
                "1".to_string(),
            ),
        );
        dock_tab_open(
            &mut tabs,
            DockTab::new(
                TabKind::Preview,
                "two".to_string(),
                "t".to_string(),
                "2".to_string(),
            ),
        );
        assert_eq!(
            tabs.iter()
                .filter(|tab| tab.kind == TabKind::Preview)
                .count(),
            1
        );
        assert!(
            !DockTab::new(
                TabKind::Chat,
                "Chat".to_string(),
                "t".to_string(),
                "t".to_string()
            )
            .closable()
        );
    }

    #[test]
    fn terminal_append_splits_lines() {
        let mut lines: Vec<String> = Vec::new();
        let mut partial = String::new();
        terminal_append(&mut lines, &mut partial, "one\ntwo\r\nthr");
        assert_eq!(lines, vec!["one".to_string(), "two".to_string()]);
        assert_eq!(partial, "thr");
        terminal_append(&mut lines, &mut partial, "ee\n");
        assert_eq!(lines[2], "three");
        assert!(partial.is_empty());
    }

    #[test]
    fn find_jump_key_prefers_block_id() {
        let hit = koko_protocol::surfaces::ThreadFindHit {
            seq: 42,
            part: "output".to_string(),
            item_id: "call-9".to_string(),
            offset: 3,
        };
        assert_eq!(find_jump_key(&hit, &[]), "tool:call-9");
        let hit = koko_protocol::surfaces::ThreadFindHit {
            part: "message".to_string(),
            item_id: "m-1".to_string(),
            ..hit
        };
        assert_eq!(find_jump_key(&hit, &[]), "user:m-1");
    }

    #[test]
    fn find_jump_row_key_picks_the_row_holding_the_offset() {
        let mk = |key: &str, kind: &'static str, text: &str| koko_core::transcript::TranscriptRow {
            kind,
            key: key.to_string(),
            text: text.to_string(),
            detail: String::new(),
            meta: String::new(),
            toggle: String::new(),
            expanded: false,
            live: false,
            error: false,
            icon: "",
            extra: String::new(),
            tone: "",
            indent: false,
            action_id: String::new(),
            action_params: String::new(),
            secondary_id: String::new(),
            detail_text: String::new(),
            hover_only: false,
            can_copy: false,
            can_save: false,
            clamped: false,
            depth: 0,
        };
        let rows = vec![
            mk("answer:b1:p0s0", "prose", "hello "),
            mk("answer:b1:p0s1", "prose", "world"),
            mk("user:b2", "user", "other"),
        ];
        let blocks = vec![
            Block::Assistant {
                id: "b1".to_string(),
                segment: 0,
                turn_id: "t1".to_string(),
                seq: 10,
                at: String::new(),
                text: "hello world".to_string(),
                thinking: None,
                thinking_complete: true,
                complete: true,
            },
            Block::User {
                id: "b2".to_string(),
                turn_id: "t2".to_string(),
                seq: 20,
                at: String::new(),
                message: koko_protocol::transcript::UserMessage::default(),
            },
        ];
        let hit = |seq: i64, offset: u32| koko_protocol::surfaces::ThreadFindHit {
            seq,
            part: "message".to_string(),
            item_id: "b1".to_string(),
            offset,
        };
        assert_eq!(
            find_jump_row_key(&rows, &hit(10, 2), &blocks),
            "answer:b1:p0s0"
        );
        assert_eq!(
            find_jump_row_key(&rows, &hit(10, 8), &blocks),
            "answer:b1:p0s1"
        );
        assert_eq!(
            find_jump_row_key(&rows, &hit(10, 99), &blocks),
            "answer:b1:p0s0"
        );
        assert_eq!(find_jump_row_key(&rows, &hit(20, 0), &blocks), "user:b2");
        assert_eq!(find_jump_row_key(&rows, &hit(99, 0), &blocks), "user:b1");
    }

    #[test]
    fn sessions_finish_merges_and_filters() {
        let mut partial: HashMap<String, Vec<SavedSession>> = HashMap::new();
        partial.insert(
            "codex".to_string(),
            vec![SavedSession {
                provider: "codex".to_string(),
                id: "s1".to_string(),
                title: "Fix login".to_string(),
                cwd: "/alpha".to_string(),
                updated_at: "2026-12-09T00:00:00Z".to_string(),
                model: None,
                thread_id: None,
            }],
        );
        partial.insert(
            "claude-code".to_string(),
            vec![
                SavedSession {
                    provider: "claude-code".to_string(),
                    id: "s1".to_string(),
                    title: "Fix login".to_string(),
                    cwd: "/alpha".to_string(),
                    updated_at: "2026-12-09T00:00:00Z".to_string(),
                    model: None,
                    thread_id: None,
                },
                SavedSession {
                    provider: "claude-code".to_string(),
                    id: "s2".to_string(),
                    title: "Elsewhere".to_string(),
                    cwd: "/other".to_string(),
                    updated_at: "2026-12-10T00:00:00Z".to_string(),
                    model: None,
                    thread_id: None,
                },
            ],
        );
        let merged = sessions_finish_fetch(&partial, &["/alpha".to_string()], "login");
        assert_eq!(merged.len(), 2);
        let mut ui = SessionsUi {
            all: merged,
            ..SessionsUi::default()
        };
        ui.page_to(0);
        assert_eq!(ui.dialog.rows.len(), 2);
        assert!(ui.dialog.next_cursor.is_none());
    }

    #[test]
    fn worktree_remove_gating() {
        let inspection = WorktreeInspection {
            exists: true,
            clean: false,
            merged: true,
            ..WorktreeInspection::default()
        };
        assert!(inspection.unsafe_to_remove());
        assert!(!worktree_remove_enabled(Some(&inspection), false, false));
        assert!(worktree_remove_enabled(Some(&inspection), true, false));
        let blocked = WorktreeInspection {
            blockers: vec!["in use".to_string()],
            ..inspection.clone()
        };
        assert!(!worktree_remove_enabled(Some(&blocked), true, false));
        assert!(!worktree_remove_enabled(None, true, false));
    }

    #[test]
    fn usage_totals_and_limits_rows() {
        let buckets = vec![
            UsageBucket {
                key: "claude-code".to_string(),
                turns: 2,
                input_tokens: 100,
                output_tokens: 50,
                cache_tokens: 10,
                cost_usd: 1.5,
            },
            UsageBucket {
                key: "codex".to_string(),
                turns: 1,
                input_tokens: 20,
                output_tokens: 5,
                cache_tokens: 0,
                cost_usd: 0.25,
            },
        ];
        assert_eq!(usage_totals(&buckets), (3, 120, 55, 10, 1.75));
        let rows = limits_rows(&json!({ "claude": { "weekly": "42%" }, "plan": "Pro" }));
        assert!(rows.iter().any(|(label, _)| label == "plan"));
        assert_eq!(format_tokens(1500), "1.5k");
    }

    #[test]
    fn machines_decode_tolerantly() {
        let machines = machines_from_json(
            &json!({ "machines": [
                { "id": "m1", "name": "Mac", "local": true, "status": "online" },
                { "id": "m2", "name": "Box", "status": "offline" },
            ] }),
            "This computer",
        );
        assert_eq!(machines.len(), 2);
        assert_eq!(machines[1].status_detail, "Offline");
        assert!(machines_from_json(&json!({}), "x").is_empty());
    }

    #[test]
    fn changes_captions_and_empty_texts() {
        let checkpoints = vec![
            Checkpoint {
                turn_id: "t1".to_string(),
                ..Checkpoint::default()
            },
            Checkpoint {
                turn_id: "t2".to_string(),
                ..Checkpoint::default()
            },
        ];
        let commits = vec![GitLogEntry {
            hash: "0123456789abcdef".to_string(),
            subject: "Fix the thing".to_string(),
            ..GitLogEntry::default()
        }];
        assert_eq!(
            changes_caption(ChangesScope::Thread, &[], "", "", &[], ""),
            "Thread changes \u{2014} everything since this thread started"
        );
        assert_eq!(
            changes_caption(ChangesScope::Turn, &checkpoints, "t2", "", &[], ""),
            "Turn 2 \u{2014} only what that turn changed"
        );
        assert_eq!(
            changes_caption(ChangesScope::Turn, &checkpoints, "missing", "", &[], ""),
            "One turn \u{2014} only what that turn changed"
        );
        assert_eq!(
            changes_caption(ChangesScope::Uncommitted, &[], "", "", &[], ""),
            "Uncommitted \u{2014} working tree against HEAD, untracked files included"
        );
        assert_eq!(
            changes_caption(ChangesScope::Branch, &[], "", "main", &[], ""),
            "Branch against main \u{2014} merge-base to working tree"
        );
        assert_eq!(
            changes_caption(ChangesScope::Branch, &[], "", "", &[], ""),
            "Branch against the base branch \u{2014} merge-base to working tree"
        );
        assert_eq!(
            changes_caption(
                ChangesScope::Commit,
                &[],
                "",
                "",
                &commits,
                "0123456789abcdef"
            ),
            "0123456 Fix the thing \u{2014} that commit against its parent"
        );
        assert_eq!(
            changes_caption(ChangesScope::Commit, &[], "", "", &[], ""),
            "One commit against its parent"
        );
        assert_eq!(
            changes_empty_text(ChangesScope::Thread, "ignored"),
            "No changes yet. Files the agent edits in this thread show up here with their diff."
        );
        assert_eq!(
            changes_empty_text(ChangesScope::Uncommitted, "Uncommitted \u{2014} x"),
            "No changes in this source. Uncommitted \u{2014} x."
        );
    }

    #[test]
    fn changes_sources_and_params() {
        assert_eq!(
            ChangesScope::Thread.source("", ""),
            Some(DiffSource::Thread)
        );
        assert_eq!(ChangesScope::Turn.source("", ""), None);
        assert_eq!(
            ChangesScope::Turn.source("t9", ""),
            Some(DiffSource::Turn {
                turn_id: "t9".to_string()
            })
        );
        assert_eq!(ChangesScope::Commit.source("", ""), None);
        let params = changes_diff_params(
            "thread-1",
            DiffSource::Commit {
                commit: "abc123".to_string(),
            },
            true,
            Some("src/lib.rs"),
        );
        assert_eq!(
            params,
            json!({
                "thread_id": "thread-1",
                "source": {"kind": "commit", "commit": "abc123"},
                "include_patch": true,
                "path": "src/lib.rs",
            })
        );
        let list_params = changes_diff_params("thread-1", DiffSource::Uncommitted, false, None);
        assert_eq!(list_params["source"], json!({"kind": "uncommitted"}));
        assert!(list_params.get("path").is_none());
        assert!(list_params.get("turn_id").is_none());
    }

    #[test]
    fn commit_message_and_branch_detail_parse_tolerantly() {
        assert_eq!(
            commit_message_from_json(&json!({"message": "Ship it"})),
            "Ship it"
        );
        assert_eq!(
            commit_message_from_json(&json!({"commit": {"message": "Nested"}})),
            "Nested"
        );
        assert_eq!(
            commit_message_from_json(&json!({"notice": "Committed \u{b7} From notice"})),
            "From notice"
        );
        assert_eq!(commit_message_from_json(&json!({})), "");
        let status = GitStatus {
            ahead: 2,
            behind: 1,
            ..GitStatus::default()
        };
        assert_eq!(changes_branch_detail(&status), "\u{2191}2 \u{2193}1");
        assert_eq!(changes_branch_detail(&GitStatus::default()), "");
        assert_eq!(
            pr_number_from_json(&json!({"pull_request": {"number": 42}})),
            Some(42)
        );
    }

    #[test]
    fn relative_labels() {
        let now = days_from_civil(2026, 12, 10) * 86_400_000;
        assert_eq!(relative_time_label("2026-12-10T01:00:00Z", now, 0), "Today");
        assert_eq!(
            relative_time_label("2026-12-09T01:00:00Z", now, 0),
            "Yesterday"
        );
        assert_eq!(
            relative_time_label("2026-12-01T01:00:00Z", now, 0),
            "1 week ago"
        );
    }
}
