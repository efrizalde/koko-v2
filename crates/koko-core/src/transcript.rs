//! Transcript state model (M3): blocks seeded from a `threads.get`
//! snapshot, live events folded with seq dedupe, turns grouped for
//! rendering, and view rows derived for the shell.
//!
//! The fold mirrors the reference client's semantics: assistant
//! segments keyed `(message_id, segment)`, deltas append to the
//! open segment, completion reconciles to the full final text, the
//! answer is the `terminal_message_id` message at settlement, and
//! settled work folds under "Worked for".

use std::collections::{HashMap, HashSet};

use koko_protocol::model::Problem;
use koko_protocol::transcript::{
    ApprovalDecision, ApprovalRequest, ContentPart, EventOrigin, HtmlVisual, MediaRef, NoticeLevel,
    PullRequestLink, RuntimeTask, StopReason, ToolCall, TranscriptEntry, TranscriptEvent, Usage,
    UserMessage,
};
use serde_json::Value;

use crate::requests::ApprovalOrigin;

/// One transcript block (UI-shaped projection of an entry or event).
#[derive(Debug, Clone)]
pub enum Block {
    /// A user prompt.
    User {
        /// Message id.
        id: String,
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Timestamp.
        at: String,
        /// The prompt.
        message: UserMessage,
    },
    /// One assistant segment.
    Assistant {
        /// Message id.
        id: String,
        /// Segment index.
        segment: u32,
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Timestamp.
        at: String,
        /// Raw Markdown text.
        text: String,
        /// Reasoning text.
        thinking: Option<String>,
        /// Reasoning closed.
        thinking_complete: bool,
        /// Message finished.
        complete: bool,
    },
    /// A tool call.
    Tool {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Timestamp.
        at: String,
        /// The call.
        call: ToolCall,
        /// Settled output.
        output: Option<Value>,
        /// Accumulated streamed output.
        stream: String,
        /// Settled output not inlined.
        output_omitted: bool,
        /// Settled stream not inlined.
        stream_omitted: bool,
        /// Failed.
        is_error: bool,
        /// Finished.
        complete: bool,
        /// Attached MCP app (raw).
        mcp_app: Option<Value>,
    },
    /// An agent-produced image.
    Image {
        /// Image id.
        id: String,
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Timestamp.
        at: String,
        /// Source URL/path/data.
        source: String,
        /// Stored media.
        media: Option<MediaRef>,
    },
    /// An approval record.
    Approval {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// The request.
        approval: ApprovalRequest,
        /// Decision once answered.
        decision: Option<ApprovalDecision>,
        /// Auto-allowed by permission mode.
        auto: bool,
        /// Delegating agent that answered, when not the user.
        answered_by: Option<koko_protocol::requests::RequestAnswerer>,
    },
    /// A notice.
    Notice {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Timestamp.
        at: String,
        /// Severity.
        level: NoticeLevel,
        /// Text.
        text: String,
        /// Structured payload.
        data: Option<Value>,
        /// Classified cause.
        problem: Option<Problem>,
    },
    /// A runtime task.
    RuntimeTask {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// The task.
        task: RuntimeTask,
    },
    /// Turn settlement.
    TurnEnd {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Timestamp.
        at: String,
        /// Why it stopped.
        stop_reason: StopReason,
        /// Token usage.
        usage: Usage,
        /// Cost in USD.
        cost_usd: Option<f64>,
        /// Duration.
        duration_ms: u64,
        /// Final-answer message id.
        terminal_message_id: Option<String>,
        /// Failure text.
        error: Option<String>,
        /// Classified cause.
        problem: Option<Problem>,
    },
    /// An HTML visual.
    Visual {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// The visual.
        visual: HtmlVisual,
    },
    /// A marker row (session cleared, settings changed, reverted,
    /// rotation, history, browser open, outside change, PR link).
    Marker {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Timestamp.
        at: String,
        /// Marker kind.
        kind: MarkerKind,
    },
}

/// Marker row kinds.
#[derive(Debug, Clone)]
pub enum MarkerKind {
    /// "New session" divider.
    SessionCleared,
    /// Provider/model switch line.
    SettingsChanged {
        /// Provider label.
        provider: String,
        /// New model.
        model: Option<String>,
        /// New effort.
        effort: Option<String>,
    },
    /// Workspace reverted.
    Reverted {
        /// Commit.
        commit: String,
    },
    /// Context rotation.
    Rotation {
        /// Reason.
        reason: String,
        /// Handoff pending.
        pending: bool,
        /// Tokens used.
        used_tokens: u64,
        /// Window size.
        window_tokens: Option<u64>,
    },
    /// Carried-over history.
    History {
        /// Source machine name.
        from_machine_name: String,
        /// Source thread title.
        from_title: String,
        /// Carried items (raw).
        items: Vec<Value>,
        /// Omitted count.
        omitted: u32,
    },
    /// Browser-open request.
    BrowserOpen {
        /// Host.
        host: String,
        /// Resolved (opened/dismissed).
        resolved: bool,
    },
    /// Outside-repo change warning.
    OutsideRepoChanged {
        /// Changed repo names.
        names: Vec<String>,
    },
    /// Pull request card.
    PullRequest {
        /// The link.
        link: PullRequestLink,
    },
}

impl Block {
    /// Whether the block carries a non-blank identity a
    /// merge may dedupe on. Seq-keyed blocks always do.
    #[must_use]
    pub fn has_identity(&self) -> bool {
        let identity = match self {
            Self::User { id, .. } | Self::Assistant { id, .. } | Self::Image { id, .. } => {
                id.as_str()
            }
            Self::Tool { call, .. } => call.id.as_str(),
            Self::Approval { approval, .. } => approval.id.as_str(),
            Self::RuntimeTask { task, .. } => task.id.as_str(),
            Self::TurnEnd { turn_id, .. } => turn_id.as_str(),
            Self::Visual { visual, .. } => visual.id.as_str(),
            Self::Notice { .. } | Self::Marker { .. } => return true,
        };
        !identity.trim().is_empty()
    }

    /// Stable block id (survives virtualization; disclosure keys
    /// derive from it).
    #[must_use]
    pub fn id(&self) -> String {
        // Padding is not part of an identity: a padded copy
        // of a block must dedupe (and key disclosure) as the
        // same block, not list beside itself.
        match self {
            Self::User { id, .. } => format!("user:{}", id.trim()),
            Self::Assistant { id, segment, .. } => format!("{}#{segment}", id.trim()),
            Self::Tool { call, .. } => format!("tool:{}", call.id.trim()),
            Self::Image { id, .. } => format!("image:{}", id.trim()),
            Self::Approval { approval, .. } => format!("approval:{}", approval.id.trim()),
            Self::Notice { seq, .. } => format!("notice:{seq}"),
            Self::RuntimeTask { task, .. } => format!("task:{}", task.id.trim()),
            Self::TurnEnd { turn_id, .. } => format!("end:{}", turn_id.trim()),
            Self::Visual { visual, .. } => format!("visual:{}", visual.id.trim()),
            Self::Marker { seq, kind, .. } => {
                let name = match kind {
                    MarkerKind::SessionCleared => "cleared",
                    MarkerKind::SettingsChanged { .. } => "settings",
                    MarkerKind::Reverted { .. } => "revert",
                    MarkerKind::Rotation { .. } => "rotation",
                    MarkerKind::History { .. } => "history",
                    MarkerKind::BrowserOpen { .. } => "browser",
                    MarkerKind::OutsideRepoChanged { .. } => "outside",
                    MarkerKind::PullRequest { .. } => "pr",
                };
                format!("{name}:{seq}")
            }
        }
    }

    /// First-visible seq.
    #[must_use]
    pub fn seq(&self) -> i64 {
        match self {
            Self::User { seq, .. }
            | Self::Assistant { seq, .. }
            | Self::Tool { seq, .. }
            | Self::Image { seq, .. }
            | Self::Approval { seq, .. }
            | Self::Notice { seq, .. }
            | Self::RuntimeTask { seq, .. }
            | Self::TurnEnd { seq, .. }
            | Self::Visual { seq, .. }
            | Self::Marker { seq, .. } => *seq,
        }
    }

    /// Owning turn id.
    #[must_use]
    pub fn turn_id(&self) -> &str {
        match self {
            Self::User { turn_id, .. }
            | Self::Assistant { turn_id, .. }
            | Self::Tool { turn_id, .. }
            | Self::Image { turn_id, .. }
            | Self::Approval { turn_id, .. }
            | Self::Notice { turn_id, .. }
            | Self::RuntimeTask { turn_id, .. }
            | Self::TurnEnd { turn_id, .. }
            | Self::Visual { turn_id, .. }
            | Self::Marker { turn_id, .. } => turn_id,
        }
    }

    /// Timestamp.
    #[must_use]
    pub fn at(&self) -> &str {
        match self {
            Self::User { at, .. }
            | Self::Assistant { at, .. }
            | Self::Tool { at, .. }
            | Self::Image { at, .. }
            | Self::Notice { at, .. }
            | Self::TurnEnd { at, .. }
            | Self::Marker { at, .. } => at,
            Self::Approval { approval, .. } => &approval.created_at,
            Self::RuntimeTask { task, .. } => &task.started_at,
            Self::Visual { .. } => "",
        }
    }
}

/// Edited-files diff state for one turn.
#[derive(Debug, Clone, Default)]
pub struct TurnDiffState {
    /// Whether the fetch was requested.
    pub requested: bool,
    /// The diff, once loaded (`None` after a failed fetch = no card).
    pub diff: Option<koko_protocol::transcript::ThreadsDiffResult>,
}

/// Lazy per-file patch state.
#[derive(Debug, Clone, PartialEq)]
pub enum PatchState {
    /// Fetch in flight.
    Loading,
    /// Patch text loaded.
    Loaded(String),
    /// Fetch failed.
    Failed,
}

/// Whether a disclosure starts expanded before the reader
/// toggles it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisclosureDefault {
    /// Expanded until toggled shut.
    Open,
    /// Collapsed until toggled open.
    Closed,
}

impl DisclosureDefault {
    /// The expanded state this default resolves to.
    #[must_use]
    pub fn is_open(self) -> bool {
        matches!(self, Self::Open)
    }
}

/// Per-open-thread transcript state.
#[derive(Debug, Default)]
pub struct TranscriptState {
    /// Thread this state belongs to.
    pub thread_id: String,
    /// Folded blocks, seq order.
    pub blocks: Vec<Block>,
    /// Last applied event seq (dedupe cursor).
    pub last_seq: i64,
    /// Cursor for the next older page.
    pub next_before_seq: Option<i64>,
    /// Frozen projection point for paging.
    pub through_seq: i64,
    /// Unanswered approvals (blocking cards, M5).
    pub pending_approvals: Vec<ApprovalRequest>,
    /// Unanswered async questions.
    pub pending_questions: Vec<koko_protocol::requests::AsyncQuestionRequest>,
    /// Turns reverted via Undo (files card hides, marker shows).
    pub reverted_turns: std::collections::HashSet<String>,
    /// Per-file patches keyed `{turn}:{path}`.
    pub patches: HashMap<String, PatchState>,
    /// Disclosure overrides keyed `work:{turn}` / `tool:{id}` /
    /// `thinking:{id}` / `files:{turn}` / `result:{id}`.
    pub disclosures: HashMap<String, bool>,
    /// Per-turn diffs.
    pub diffs: HashMap<String, TurnDiffState>,
    /// Cursor with a page fetch in flight.
    pub page_in_flight: Option<i64>,
    /// Cursor whose last page fetch failed (explicit retry only).
    pub page_failed: Option<i64>,
    /// Error text for the failed older-page fetch, when known.
    pub page_error: Option<String>,
    /// Tool calls with a hydration fetch in flight.
    pub hydrating: HashSet<String>,
}

mod dates;
mod detail_rows;
mod entry;
mod failure;
mod markdown;
mod presentation;
mod rows;
mod state;
mod summary;
mod tool_line;
mod turns;
mod work;

pub use dates::*;
pub use entry::*;
pub use failure::*;
pub use markdown::*;
pub use presentation::*;
pub use rows::*;
pub use tool_line::*;
pub use turns::*;

#[cfg(test)]
mod tests;
