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

pub(crate) use std::collections::{BTreeSet, HashMap, HashSet};

pub(crate) use exact_data_seam::{Answer, DataError, Store, Value};
pub(crate) use koko_core::composer::{
    DockPanel as CoreDockPanel, LocalCommand, LocalCommandAction, TERMINAL_COLS, TERMINAL_ROWS,
    provider_label,
};
pub(crate) use koko_core::coordinator::{
    BackgroundTasks, ContextRefresh, CoordinatorDraft, CoordinatorOverrides, CoordinatorRole,
    CoordinatorSendDecision, CoordinatorTarget, DraftContent, DraftPurpose, ProposalCard,
    ProposalKind, RoleDefault, TurnActivity, build_open_params, decide_after_open,
    decide_before_send, edits_not_blocked_chip, effective_settings, harness_switch_block,
    is_coordinator_thread, refresh_context_available, role_chip, thread_placeholder,
    validate_target,
};
pub(crate) use koko_core::find::{FindState, loaded_seq_range, needs_older_page};
pub(crate) use koko_core::handoff::{handoff_seed_for_thread, validate_handoff_target};
pub(crate) use koko_core::menus::{
    AppMenuInput, BellMenuInput, ChildMenuInput, HandoffProvider, MachineChoice, MachineMenuInput,
    MachineRowModel, MenuAction, MenuItem, MenuModel, ProjectMenuInput, SpaceChoice, StopRoute,
    ThreadMenuInput, TitlebarMenuInput, app_menu, bell_menu, child_menu, handoff_menu,
    handoff_model, machine_row, project_menu, thread_menu, titlebar_menu,
};
pub(crate) use koko_core::sessions::{
    RELEASE_TOAST, SESSION_PROVIDER_KINDS, SESSIONS_PAGE_SIZE, SessionScope, SessionsDialog,
    SessionsLoadState, filter_sessions, merge_sessions, resume_decision, scope_queries,
    session_imported, session_subtitle, session_title,
};
pub(crate) use koko_core::settings_model::{
    CoordinatorAutonomy, CoordinatorWorkspace, ZOOM_STEPS, nearest_zoom_index, zoom_label,
};
pub(crate) use koko_core::sidebar::{
    AttentionItem, attention_items, bell_kind, dismiss_attention_signals, mark_unread_signals,
    next_attention_thread_id,
};
pub(crate) use koko_core::transcript::{
    Block, RowContext, TranscriptState, build_rows as build_transcript_rows,
};
pub(crate) use koko_protocol::composer::{
    PermissionMode, ThreadsCreateParams, ThreadsUpdateParams,
};
pub(crate) use koko_protocol::methods;
pub(crate) use koko_protocol::model::{
    ProjectSummary, ProviderInstance, RawEvent, ThreadStatus, ThreadSummary, is_free_chat_project,
};
pub(crate) use koko_protocol::requests::ApprovalsRespondParams;
pub(crate) use koko_protocol::surfaces::{
    Checkpoint, CheckpointsResult, CoordinatorOpenResult, CoordinatorSwitchParams, DiffSource,
    GitLogEntry, GitLogResult, GitStatus, ProjectsAddParams, ProjectsBrowseResult,
    ProjectsUpdateParams, SavedSession, SessionsListResult, Space, SpacesListResult, TaskSummary,
    TerminalInfo, TerminalsCreateParams, ThreadsDiffParams, UsageBucket, UsageSummaryResult,
};
pub(crate) use koko_protocol::transcript::{
    ApprovalDecision, ContentPart, DiffFile, ThreadsDiffResult, UserMessage,
};
pub(crate) use serde_json::{Value as Json, json};

pub(crate) use crate::shapes::{self, ContractValue};
pub(crate) use crate::{Koko, PatchInclusion, ThreadSource, arg_f64, arg_str};

mod answer;
mod attention;
mod dialog_actions;
mod dialog_state;
mod dock_actions;
mod dock_rows;
mod dock_state;
mod dock_values;
mod dock_views;
mod helpers;
mod menus;
mod palette_actions;
mod palette_state;
mod shell_actions;
mod shell_state;
mod surface_fold;
mod values;
mod views;

pub use dialog_state::*;
pub use dock_state::*;
pub use dock_views::*;
pub use helpers::*;
pub use palette_state::*;
pub use shell_state::*;
pub use values::*;
pub use views::*;

#[cfg(test)]
mod tests;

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
/// Dock minimum width in px. Parity floor: matches the
/// contract dock `min-width` and the platform pan clamp
/// (docs/m9-transcript-composer.md, dock width decision).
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
