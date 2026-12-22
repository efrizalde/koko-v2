//! Composer state for the shell (M4): drafts, completion,
//! send/queue/steer delivery, pickers, attachments, usage.
//!
//! The Contract owns the editor text (instant typing); this
//! module mirrors it through `composerEdit` and pushes whole
//! replacements back through a restore revision (send-clear,
//! token picks, draft switches, recall, failed-send Edit).

use std::collections::{BTreeSet, HashMap, VecDeque};

use exact_data_seam::{Answer, DataError, Outcome, Request, Store, Value};
use koko_core::composer::{
    AtFilter, CommandContext, CommandScope, CompletionAction, CompletionItem, ComposerDraft,
    ComposerTarget, Delivery, DraftAttachment, DraftRefs, LARGE_PASTE_BYTES, LocalCommand,
    MentionRef, PendingSend, PendingState, ProviderSession, QueueState, SendGateInputs,
    SteerRequest, ThreadRef, Trigger, TriggerKind, TurnState, UsageProjection,
    agent_command_skills, assemble_parts, can_compact, can_steer, clamp_permission_mode,
    command_items, default_model, delivery_for, detect_trigger, draft_from_parts, effort_label,
    effort_options, find_model, insert_token, mention_items, mention_token, next_attachment_label,
    permission_mode_label, permission_pick, preserved_effort, recall_history, remove_token,
    send_gate, skill_items, thread_token, token_ranges_utf16, utf16_len,
};
use koko_core::coordinator::DraftContent;
use koko_protocol::composer::{
    BranchInfo, PermissionMode, ProviderCommand, ProviderStatus, QueuedMessage, SkillInfo,
    ThreadTargetParams, ThreadsCreateParams, ThreadsUpdateParams,
};
use koko_protocol::model::{ProviderInstance, ThreadStatus};
use koko_protocol::transcript::{ContentPart, UserMessage};
use serde_json::json;

use crate::shapes::{self, ContractValue};
use crate::{
    Koko, RowEntry, ThreadSource, arg_index, arg_str, arg_str_opt, arg_u64, canonical_id,
    canonical_org, dedupe_by_id, same_id,
};

/// App-storage file holding persisted drafts + picker memory.
pub const COMPOSER_STATE_PATH: &str = "app:/data/composer.json";
/// Cap on persisted drafts (reference store cap).
const MAX_DRAFTS: usize = 100;

/// Whether a composer send steers the running turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendMode {
    /// Steer the running turn with this draft.
    Steer,
    /// Plain send/queue delivery.
    Normal,
}

/// Direction of prompt recall through sent history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecallDirection {
    /// Step to an older sent prompt (up arrow).
    Older,
    /// Step back toward the live draft (down arrow).
    Newer,
}

/// One in-flight attachment pipeline step.
#[derive(Debug, Clone)]
pub struct UploadJob {
    /// Draft key owning the attachment.
    pub key: String,
    /// Attachment label.
    pub label: String,
    /// Stage: 0 = copy into app data, 1 = upload bytes,
    /// 2 = write pasted text file.
    pub stage: u8,
    /// Source path (`doc:` pick or app path).
    pub source: String,
    /// App-local copy path once copied.
    pub local_path: String,
    /// Pasted text for stage 2.
    pub text: String,
}

/// A draft send awaiting `threads.create`.
#[derive(Debug, Clone)]
pub struct CreatePending {
    /// Client-chosen thread id.
    pub thread_id: String,
    /// Client message id.
    pub message_id: String,
    /// Parts sent (restores the draft on failure).
    pub parts: Vec<ContentPart>,
    /// Draft key the send cleared: the failure restore
    /// lands there, not on whatever surface is open when
    /// the answer arrives.
    pub key: String,
}

/// What an in-flight queue mutation did optimistically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueuePendingKind {
    /// `queue.add`: the row stands in the tray.
    Add,
    /// `queue.update` (editing a queued message): the
    /// edited row stands in the tray.
    Update,
    /// `queue.remove`: the row is gone from the tray.
    Remove,
    /// Steering a queued message: the row is gone and a
    /// pending bubble carries it; settles on the send
    /// answer, not a queue answer.
    Steer,
}

/// One optimistic queue mutation awaiting its daemon
/// answer. The success answer names no operation (the
/// client only re-lists), and a `queue.list` issued
/// before the mutation lands answers without it — so
/// without this record the list replace drops an
/// added/edited row or resurrects a removed one, and
/// a failure (`QueueCallFailed`, which names only the
/// message) cannot roll the optimistic change back.
#[derive(Debug, Clone)]
pub struct QueuePendingOp {
    /// What was done optimistically.
    pub kind: QueuePendingKind,
    /// The optimistic row (add/update), or the row as
    /// it stood before removal (remove/steer rollback).
    pub row: QueuedMessage,
    /// The row before an update (failure rollback).
    pub prior: Option<QueuedMessage>,
    /// Tray position before a removal (rollback).
    pub index: usize,
}

/// Current time as an ISO 8601 UTC string (stash timestamps).
fn iso_now(store: &Store) -> String {
    let ms = crate::host::unix_ms(store) as i64;
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let day_secs = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        day_secs / 3600,
        (day_secs % 3600) / 60,
        day_secs % 60
    )
}

/// Gregorian calendar date for a day count since 1970-01-01.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// All composer-side state.
#[derive(Debug, Default)]
pub struct ComposerUi {
    /// Drafts by surface key.
    pub drafts: HashMap<String, ComposerDraft>,
    /// Picker-backed token references by surface key.
    pub refs: HashMap<String, DraftRefs>,
    /// Caret (UTF-16) in the active editor.
    pub caret: usize,
    /// Active completion trigger.
    pub trigger: Option<Trigger>,
    /// Trigger start dismissed with Escape.
    pub dismissed_start: Option<usize>,
    /// `@` filter override from the chips.
    pub at_filter: Option<AtFilter>,
    /// Latest file-search results.
    pub files: Vec<String>,
    /// Query the file results answer (`None` = no fetch
    /// recorded; a failed fetch resets it so the same query
    /// can retry instead of wedging on the stale record).
    pub files_query: Option<String>,
    /// File search in flight.
    pub files_loading: bool,
    /// Latest mention-thread candidates.
    pub mention_threads: Vec<koko_core::composer::ThreadCandidate>,
    /// Query the mention results answer (`None` = none
    /// recorded, as `files_query`).
    pub mention_query: Option<String>,
    /// Mention search in flight.
    pub mention_loading: bool,
    /// Skills for the current project/provider.
    pub skills: Vec<SkillInfo>,
    /// Key the skills answer (`None` = none recorded, as
    /// `files_query`).
    pub skills_key: Option<String>,
    /// Skills load in flight.
    pub skills_loading: bool,
    /// Provider statuses + catalogs.
    pub providers: Vec<ProviderStatus>,
    /// Per-account catalogs (`kind/instance`).
    pub catalogs: HashMap<String, ProviderStatus>,
    /// Catalog fetches already requested (`kind/instance`).
    pub catalog_requested: std::collections::HashSet<String>,
    /// Configured accounts.
    pub accounts: Vec<koko_protocol::composer::AccountSummary>,
    /// Next-message target for the active surface.
    pub target: ComposerTarget,
    /// Draft-surface target (persisted).
    pub draft_target: ComposerTarget,
    /// Provider commands for the open thread.
    pub provider_commands: Vec<ProviderCommand>,
    /// Context-ring projection.
    pub usage: UsageProjection,
    /// Follow-up queue for the open thread.
    pub queue: QueueState,
    /// Optimistic queue mutations awaiting their daemon
    /// answer, in issue order (all threads: the tray
    /// only shows the open one, but an answer can land
    /// after the person leaves and returns).
    pub queue_pending: Vec<QueuePendingOp>,
    /// Composer feedback line (call failures, refusals).
    pub feedback: String,
    /// Whole-editor replacement for the Contract to apply.
    pub restore_text: String,
    /// Caret after a restore.
    pub restore_caret: usize,
    /// Restore revision (bumps on every replacement).
    pub restore_rev: u64,
    /// Bumps when the shell should open the file picker.
    pub attach_rev: u64,
    /// Branches for the draft project.
    pub branches: Vec<BranchInfo>,
    /// Current branch name.
    pub branch_current: String,
    /// Chosen base branch (None = current).
    pub base_branch: Option<String>,
    /// Draft creates a worktree.
    pub use_worktree: bool,
    /// Favorite models (`kind:model`).
    pub favorites: Vec<String>,
    /// Recent models (`kind:model`, newest first).
    pub recents: Vec<String>,
    /// Model-picker search text.
    pub model_search: String,
    /// Model-picker agent (provider kind).
    pub model_agent: String,
    /// Model-picker catalog cap (Show more).
    pub model_cap: usize,
    /// Persisted state loaded.
    pub loaded: bool,
    /// Persisted-state read already issued: a second ask
    /// before it lands must not issue a second read whose
    /// parse reloads the file over edits made since.
    pub load_requested: bool,
    /// Persist pending.
    pub persist_dirty: bool,
    /// Last persist (monotonic ms).
    pub last_persist_ms: f64,
    /// Upload pipeline.
    pub uploads: VecDeque<UploadJob>,
    /// Upload currently in flight.
    pub upload_in_flight: Option<UploadJob>,
    /// Reattach sequence: makes each reattach's local copy
    /// path unique, so an earlier upload still in flight
    /// cannot settle the reattached file by label alone.
    pub upload_seq: u64,
    /// Draft create in flight.
    pub create_pending: Option<CreatePending>,
    /// Recall cursor (index into history from the end).
    pub recall_index: Option<usize>,
    /// Draft + refs saved when recall began, restored whole
    /// (attachments/quotes included) when recall steps back
    /// past the newest history entry.
    pub recall_saved: Option<(ComposerDraft, DraftRefs)>,
    /// Worktree seeding progress line.
    pub workspace_line: String,
    /// Stashed prompts (persisted).
    pub stash: koko_core::composer::PromptStash,
    /// The stash list is open.
    pub stash_open: bool,
}

mod answer;
mod attachments;
mod completion;
mod fold;
mod helpers;
mod models;
mod persist;
mod queue_pending;
mod send;
mod state;
mod value;

#[cfg(test)]
mod tests;

use helpers::*;
