use serde::{Deserialize, Serialize};

use super::Federation;
use crate::composer::PermissionMode;
use crate::model::ProviderInstance;

/// Where a task lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskScope {
    /// Everywhere.
    Global,
    /// One project.
    Project,
    /// A scope this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(TaskScope {
    "global" => Global,
    "project" => Project
});

// A future scope has no safe word to send back (widening it
// would move the item), so serialization fails instead of
// emitting "unknown" for the daemon to refuse.
impl Serialize for TaskScope {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let word = match self {
            Self::Global => "global",
            Self::Project => "project",
            Self::Unknown => {
                return Err(serde::ser::Error::custom(
                    "unknown scope cannot be sent back",
                ));
            }
        };
        serializer.serialize_str(word)
    }
}

/// Task board status. `running`/`needs_review` are daemon-set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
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
    Unknown,
}

crate::trimmed_wire_enum!(TaskStatus {
    "inbox" => Inbox,
    "todo" => Todo,
    "running" => Running,
    "needs_review" => NeedsReview,
    "done" => Done,
    "canceled" => Canceled
});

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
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
    Unknown,
}

crate::trimmed_wire_enum!(TaskRunState {
    "running" => Running,
    "waiting" => Waiting,
    "completed" => Completed,
    "failed" => Failed,
    "interrupted" => Interrupted
});

impl TaskRunState {
    /// Whether the run is still live.
    #[must_use]
    pub fn is_live(self) -> bool {
        matches!(self, Self::Running | Self::Waiting)
    }
}

/// Serde skip for an optional status: `Unknown` is not
/// user-settable, so copying a future status into create/update
/// params omits it (daemon default / leave unchanged) instead
/// of sending the literal `"unknown"` it would refuse.
#[allow(
    clippy::trivially_copy_pass_by_ref,
    clippy::ref_option,
    reason = "serde skip_serializing_if signature"
)]
fn status_absent_or_unknown(status: &Option<TaskStatus>) -> bool {
    // Daemon-set statuses (running/needs_review) are not
    // user-settable either: copying one into create/update
    // params omits it instead of asking the daemon to set it.
    status.is_none_or(|status| !status.is_user_settable())
}

/// Serde skip for an optional scope: a future scope copied
/// into update params omits it (leave unchanged) instead of
/// sending the literal `"unknown"` the daemon would refuse;
/// widening it to a known scope would be worse.
#[allow(
    clippy::trivially_copy_pass_by_ref,
    clippy::ref_option,
    reason = "serde skip_serializing_if signature"
)]
fn scope_absent_or_unknown(scope: &Option<TaskScope>) -> bool {
    matches!(scope, None | Some(TaskScope::Unknown))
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
    #[serde(default, skip_serializing_if = "status_absent_or_unknown")]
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
    #[serde(default, skip_serializing_if = "status_absent_or_unknown")]
    pub status: Option<TaskStatus>,
    /// New priority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<u8>,
    /// New scope.
    #[serde(default, skip_serializing_if = "scope_absent_or_unknown")]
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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TaskBatchMode {
    /// One thread per task.
    #[default]
    Separate,
    /// All tasks in one thread.
    Combined,
    /// A mode this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(TaskBatchMode {
    "separate" => Separate,
    "combined" => Combined
});

impl TaskBatchMode {
    /// Wire string. `Unknown` reads as the separate default, so
    /// it must never go back on the wire as the literal
    /// `"unknown"` a derive would emit (batch params are sent).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Combined => "combined",
            Self::Separate | Self::Unknown => "separate",
        }
    }
}

impl Serialize for TaskBatchMode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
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
