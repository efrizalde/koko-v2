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
    /// Stable block id (survives virtualization; disclosure keys
    /// derive from it).
    #[must_use]
    pub fn id(&self) -> String {
        match self {
            Self::User { id, .. } => format!("user:{id}"),
            Self::Assistant { id, segment, .. } => format!("{id}#{segment}"),
            Self::Tool { call, .. } => format!("tool:{}", call.id),
            Self::Image { id, .. } => format!("image:{id}"),
            Self::Approval { approval, .. } => format!("approval:{}", approval.id),
            Self::Notice { seq, .. } => format!("notice:{seq}"),
            Self::RuntimeTask { task, .. } => format!("task:{}", task.id),
            Self::TurnEnd { turn_id, .. } => format!("end:{turn_id}"),
            Self::Visual { visual, .. } => format!("visual:{}", visual.id),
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

impl TranscriptState {
    /// A fresh state for a thread.
    #[must_use]
    pub fn new(thread_id: &str) -> Self {
        Self {
            thread_id: thread_id.to_string(),
            ..Default::default()
        }
    }

    /// Seeds from a first-page snapshot.
    pub fn seed(&mut self, snapshot: &koko_protocol::transcript::ThreadsGetResult) {
        self.blocks = snapshot
            .transcript
            .iter()
            .filter_map(entry_to_block)
            .collect();
        self.blocks.sort_by_key(Block::seq);
        self.last_seq = snapshot
            .thread
            .get("last_seq")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if let Some(as_of) = snapshot.as_of_seq {
            self.last_seq = self.last_seq.max(as_of);
        }
        self.next_before_seq = snapshot.next_before_seq;
        self.through_seq = self.last_seq;
        self.pending_approvals
            .clone_from(&snapshot.pending_approvals);
        self.pending_questions
            .clone_from(&snapshot.pending_questions);
        self.page_in_flight = None;
        self.page_failed = None;
        self.page_error = None;
    }

    /// Merges an older page: page blocks prepend, existing blocks
    /// win unless the page carries an older beginning of the same
    /// block.
    pub fn prepend_page(&mut self, snapshot: &koko_protocol::transcript::ThreadsGetResult) {
        let page_blocks: Vec<Block> = snapshot
            .transcript
            .iter()
            .filter_map(entry_to_block)
            .collect();
        let mut merged: HashMap<String, Block> = HashMap::new();
        for block in page_blocks {
            merged.insert(block.id(), block);
        }
        for block in std::mem::take(&mut self.blocks) {
            match merged.get(&block.id()) {
                Some(page_block) if page_block.seq() < block.seq() => {}
                _ => {
                    merged.insert(block.id(), block);
                }
            }
        }
        let mut blocks: Vec<Block> = merged.into_values().collect();
        blocks.sort_by_key(Block::seq);
        self.blocks = blocks;
        self.next_before_seq = snapshot.next_before_seq;
        self.page_in_flight = None;
        self.page_failed = None;
        self.page_error = None;
    }

    /// Marks an older-page fetch as in flight for `cursor`.
    pub fn note_page_started(&mut self, cursor: i64) {
        self.page_in_flight = Some(cursor);
        if self.page_failed == Some(cursor) {
            self.page_failed = None;
            self.page_error = None;
        }
    }

    /// Marks an older-page fetch as failed (explicit retry only).
    pub fn note_page_failed(&mut self, cursor: i64, error: impl Into<String>) {
        if self.page_in_flight == Some(cursor) {
            self.page_in_flight = None;
        }
        self.page_failed = Some(cursor);
        self.page_error = Some(error.into());
    }

    /// Whether the next older page is currently loading.
    #[must_use]
    pub fn page_loading(&self) -> bool {
        self.next_before_seq.is_some() && self.page_in_flight == self.next_before_seq
    }

    /// Error text for the next older page, when its last fetch failed.
    #[must_use]
    pub fn page_error_text(&self) -> Option<&str> {
        if self.next_before_seq.is_some() && self.page_failed == self.next_before_seq {
            Some(
                self.page_error
                    .as_deref()
                    .unwrap_or("Couldn't load earlier messages."),
            )
        } else {
            None
        }
    }

    /// Folds one live event. Returns true when state changed.
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub fn apply_event(
        &mut self,
        seq: i64,
        turn_id: Option<&str>,
        at: &str,
        event: &TranscriptEvent,
    ) -> bool {
        if seq <= self.last_seq {
            return false;
        }
        self.last_seq = seq;
        let turn = turn_id.map_or_else(|| self.latest_turn_id(), str::to_string);
        match event {
            TranscriptEvent::TurnStarted {
                message_id,
                message,
            }
            | TranscriptEvent::MessageSteered {
                message_id,
                message,
            } => {
                self.blocks.push(Block::User {
                    id: message_id.clone(),
                    turn_id: turn,
                    seq,
                    at: at.to_string(),
                    message: message.clone(),
                });
            }
            TranscriptEvent::TurnResumed => {
                self.blocks
                    .retain(|b| !matches!(b, Block::TurnEnd { turn_id: t, .. } if *t == turn));
            }
            TranscriptEvent::AssistantTextDelta { .. }
            | TranscriptEvent::AssistantThinkingDelta { .. }
            | TranscriptEvent::AssistantThinkingCompleted { .. }
            | TranscriptEvent::AssistantMessageCompleted { .. }
            | TranscriptEvent::ImageReceived { .. } => {
                self.apply_message_event(&turn, seq, at, event);
            }
            TranscriptEvent::TurnCompleted {
                stop_reason,
                usage,
                cost_usd,
                duration_ms,
                terminal_message_id,
            } => {
                self.finish_turn(&turn);
                self.blocks.push(Block::TurnEnd {
                    turn_id: turn,
                    seq,
                    at: at.to_string(),
                    stop_reason: *stop_reason,
                    usage: *usage,
                    cost_usd: *cost_usd,
                    duration_ms: *duration_ms,
                    terminal_message_id: terminal_message_id.clone(),
                    error: None,
                    problem: None,
                });
            }
            TranscriptEvent::TurnFailed { error, problem } => {
                self.finish_turn(&turn);
                self.blocks.push(Block::TurnEnd {
                    turn_id: turn,
                    seq,
                    at: at.to_string(),
                    stop_reason: StopReason::Error,
                    usage: Usage::default(),
                    cost_usd: None,
                    duration_ms: 0,
                    terminal_message_id: None,
                    error: Some(error.clone()),
                    problem: problem.clone(),
                });
            }
            TranscriptEvent::ToolCallStarted { .. }
            | TranscriptEvent::ToolCallOutputDelta { .. }
            | TranscriptEvent::ToolCallCompleted { .. }
            | TranscriptEvent::McpAppAttached { .. }
            | TranscriptEvent::RuntimeTask { .. } => {
                self.apply_tool_event(&turn, seq, at, event);
            }
            TranscriptEvent::ApprovalRequested { .. }
            | TranscriptEvent::ApprovalResolved { .. }
            | TranscriptEvent::ApprovalAutoAllowed { .. }
            | TranscriptEvent::AsyncQuestionsRequested { .. }
            | TranscriptEvent::AsyncQuestionsAnswered { .. }
            | TranscriptEvent::ProviderNotice { .. } => {
                self.apply_request_event(&turn, seq, at, event);
            }
            TranscriptEvent::WorkspaceReverted { .. }
            | TranscriptEvent::PullRequestLinked { .. }
            | TranscriptEvent::SessionCleared
            | TranscriptEvent::TurnSettingsChanged { .. }
            | TranscriptEvent::SessionTransitioned { .. }
            | TranscriptEvent::ContextRotated { .. } => {
                self.apply_marker_event(&turn, seq, at, event);
            }
            // Composer-side events (queue, command catalog, usage)
            // fold in the shell's composer state, not the
            // transcript blocks.
            TranscriptEvent::MessageQueued { .. }
            | TranscriptEvent::MessageRemoved { .. }
            | TranscriptEvent::MessageQueueUpdated { .. }
            | TranscriptEvent::ProviderCommandsUpdated { .. }
            | TranscriptEvent::ProviderUsageUpdated { .. }
            | TranscriptEvent::CheckpointUpdated { .. }
            | TranscriptEvent::Unknown => {
                return false;
            }
        }
        true
    }

    /// Folds assistant-message and image events.
    fn apply_message_event(&mut self, turn: &str, seq: i64, at: &str, event: &TranscriptEvent) {
        let turn = turn.to_string();
        match event {
            TranscriptEvent::AssistantTextDelta {
                message_id,
                origin,
                delta,
            } => {
                if origin.is_root() {
                    self.append_text(&turn, seq, at, message_id, delta, SegmentKind::Text);
                }
            }
            TranscriptEvent::AssistantThinkingDelta {
                message_id,
                origin,
                delta,
            } => {
                if origin.is_root() {
                    self.append_text(&turn, seq, at, message_id, delta, SegmentKind::Thinking);
                }
            }
            TranscriptEvent::AssistantThinkingCompleted { message_id, origin } => {
                if origin.is_root() {
                    for block in &mut self.blocks {
                        if let Block::Assistant {
                            id,
                            thinking_complete,
                            ..
                        } = block
                            && id == message_id
                        {
                            *thinking_complete = true;
                        }
                    }
                }
            }
            TranscriptEvent::AssistantMessageCompleted {
                message_id,
                origin,
                text,
                thinking,
            } => {
                if origin.is_root() {
                    self.reconcile_message(&turn, seq, at, message_id, text, thinking.as_deref());
                }
            }
            TranscriptEvent::ImageReceived {
                id,
                origin,
                source,
                media,
            } if origin.is_root() => {
                self.blocks.push(Block::Image {
                    id: id.clone(),
                    turn_id: turn,
                    seq,
                    at: at.to_string(),
                    source: source.clone(),
                    media: media.clone(),
                });
            }
            _ => {}
        }
    }

    /// Folds tool and runtime-task events.
    fn apply_tool_event(&mut self, turn: &str, seq: i64, at: &str, event: &TranscriptEvent) {
        let turn = turn.to_string();
        match event {
            TranscriptEvent::ToolCallStarted { call, origin } => {
                if origin.is_root() {
                    self.blocks.push(Block::Tool {
                        turn_id: turn,
                        seq,
                        at: at.to_string(),
                        call: call.clone(),
                        output: None,
                        stream: String::new(),
                        output_omitted: false,
                        stream_omitted: false,
                        is_error: false,
                        complete: false,
                        mcp_app: None,
                    });
                }
            }
            TranscriptEvent::ToolCallOutputDelta {
                tool_call_id,
                delta,
            } => {
                if let Some(block) = self.tool_block_mut(tool_call_id)
                    && let Block::Tool {
                        stream,
                        stream_omitted,
                        ..
                    } = block
                    && !*stream_omitted
                {
                    stream.push_str(delta);
                }
            }
            TranscriptEvent::ToolCallCompleted { .. } => {
                self.apply_tool_completed(event);
            }
            TranscriptEvent::McpAppAttached { tool_call_id, app } => {
                if let Some(block) = self.tool_block_mut(tool_call_id)
                    && let Block::Tool { mcp_app, .. } = block
                {
                    *mcp_app = Some(app.clone());
                }
            }
            TranscriptEvent::RuntimeTask { task } => {
                let existing = self.blocks.iter_mut().find_map(|b| match b {
                    Block::RuntimeTask { task: t, .. } if t.id == task.id => Some(t),
                    _ => None,
                });
                match existing {
                    Some(slot) => {
                        let started_seq = slot.started_seq;
                        *slot = task.clone();
                        slot.started_seq = started_seq;
                    }
                    None => self.blocks.push(Block::RuntimeTask {
                        turn_id: turn,
                        seq,
                        task: task.clone(),
                    }),
                }
            }
            _ => {}
        }
    }

    /// Applies a tool completion to its block.
    fn apply_tool_completed(&mut self, event: &TranscriptEvent) {
        let TranscriptEvent::ToolCallCompleted {
            tool_call_id,
            output,
            output_omitted,
            is_error,
        } = event
        else {
            return;
        };
        if let Some(block) = self.tool_block_mut(tool_call_id)
            && let Block::Tool {
                output: out,
                stream,
                output_omitted: omitted,
                is_error: err,
                complete,
                ..
            } = block
        {
            *complete = true;
            *err = *is_error;
            *omitted = *output_omitted;
            if *output_omitted {
                *out = None;
            } else {
                let stream_matches = output.as_str().is_some_and(|text| text == stream.as_str());
                *out = Some(output.clone());
                if stream_matches {
                    stream.clear();
                }
            }
        }
    }

    /// Folds approval and notice events.
    fn apply_request_event(&mut self, turn: &str, seq: i64, at: &str, event: &TranscriptEvent) {
        let turn = turn.to_string();
        match event {
            TranscriptEvent::ApprovalRequested { approval } => {
                if !self.pending_approvals.iter().any(|a| a.id == approval.id) {
                    self.pending_approvals.push(approval.clone());
                }
                self.blocks.push(Block::Approval {
                    turn_id: turn,
                    seq,
                    approval: approval.clone(),
                    decision: None,
                    auto: false,
                    answered_by: None,
                });
            }
            TranscriptEvent::ApprovalResolved {
                approval_id,
                decision,
                answered_by,
            } => {
                self.pending_approvals.retain(|a| a.id != *approval_id);
                for block in self.blocks.iter_mut().rev() {
                    if let Block::Approval {
                        approval,
                        decision: slot,
                        answered_by: by_slot,
                        ..
                    } = block
                        && approval.id == *approval_id
                    {
                        slot.clone_from(decision);
                        by_slot.clone_from(answered_by);
                        break;
                    }
                }
            }
            TranscriptEvent::AsyncQuestionsRequested { request } => {
                if !self.pending_questions.iter().any(|q| q.id == request.id) {
                    self.pending_questions.push(request.clone());
                }
            }
            TranscriptEvent::AsyncQuestionsAnswered { request_id, .. } => {
                self.pending_questions.retain(|q| q.id != *request_id);
            }
            TranscriptEvent::ApprovalAutoAllowed { approval } => {
                self.blocks.push(Block::Approval {
                    turn_id: turn,
                    seq,
                    approval: approval.clone(),
                    decision: Some(ApprovalDecision::AllowOnce),
                    auto: true,
                    answered_by: None,
                });
            }
            TranscriptEvent::ProviderNotice {
                level,
                text,
                data,
                problem,
            } => {
                self.blocks.push(Block::Notice {
                    turn_id: turn,
                    seq,
                    at: at.to_string(),
                    level: *level,
                    text: text.clone(),
                    data: data.clone(),
                    problem: problem.clone(),
                });
            }
            _ => {}
        }
    }

    /// Folds marker events.
    fn apply_marker_event(&mut self, turn: &str, seq: i64, at: &str, event: &TranscriptEvent) {
        let turn = turn.to_string();
        match event {
            TranscriptEvent::WorkspaceReverted { commit, to_turn_id } => {
                self.reverted_turns.insert(to_turn_id.clone());
                self.blocks.push(Block::Marker {
                    turn_id: turn,
                    seq,
                    at: at.to_string(),
                    kind: MarkerKind::Reverted {
                        commit: commit.clone(),
                    },
                });
            }
            TranscriptEvent::PullRequestLinked { link } => {
                self.blocks.push(Block::Marker {
                    turn_id: turn,
                    seq,
                    at: at.to_string(),
                    kind: MarkerKind::PullRequest { link: link.clone() },
                });
            }
            TranscriptEvent::SessionCleared => {
                self.blocks.push(Block::Marker {
                    turn_id: turn,
                    seq,
                    at: at.to_string(),
                    kind: MarkerKind::SessionCleared,
                });
            }
            TranscriptEvent::TurnSettingsChanged {
                provider,
                model,
                effort,
                ..
            } => {
                self.blocks.push(Block::Marker {
                    turn_id: turn,
                    seq,
                    at: at.to_string(),
                    kind: MarkerKind::SettingsChanged {
                        provider: crate::sidebar::provider_label(&provider.kind).to_string(),
                        model: model.clone(),
                        effort: effort.clone(),
                    },
                });
            }
            TranscriptEvent::SessionTransitioned { to, .. } => {
                self.blocks.push(Block::Marker {
                    turn_id: turn,
                    seq,
                    at: at.to_string(),
                    kind: MarkerKind::SettingsChanged {
                        provider: crate::sidebar::provider_label(&to.kind).to_string(),
                        model: None,
                        effort: None,
                    },
                });
            }
            TranscriptEvent::ContextRotated { .. } => {
                self.blocks.push(Block::Marker {
                    turn_id: turn,
                    seq,
                    at: at.to_string(),
                    kind: MarkerKind::Rotation {
                        reason: String::new(),
                        pending: false,
                        used_tokens: 0,
                        window_tokens: None,
                    },
                });
            }
            _ => {}
        }
    }

    fn latest_turn_id(&self) -> String {
        self.blocks
            .last()
            .map_or_default(|b| b.turn_id().to_string())
    }

    fn tool_block_mut(&mut self, tool_call_id: &str) -> Option<&mut Block> {
        self.blocks.iter_mut().rev().find(|b| match b {
            Block::Tool { call, .. } => call.id == tool_call_id,
            _ => false,
        })
    }

    /// Appends a delta to the message's open segment, creating the
    /// next segment when the last one is complete or a row-making
    /// block intervened.
    fn append_text(
        &mut self,
        turn: &str,
        seq: i64,
        at: &str,
        message_id: &str,
        delta: &str,
        kind: SegmentKind,
    ) {
        let open_idx = self.blocks.iter().rposition(|b| match b {
            Block::Assistant { id, complete, .. } => id == message_id && !complete,
            _ => false,
        });
        let intervened = open_idx.is_some_and(|idx| {
            self.blocks[idx + 1..]
                .iter()
                .any(|b| matches!(b, Block::Tool { .. } | Block::Image { .. }))
        });
        match open_idx {
            Some(idx) if !intervened => {
                if let Block::Assistant {
                    text,
                    thinking: think,
                    ..
                } = &mut self.blocks[idx]
                {
                    if kind == SegmentKind::Thinking {
                        think.get_or_insert_with(String::new).push_str(delta);
                    } else {
                        text.push_str(delta);
                    }
                }
            }
            _ => {
                let segment = self
                    .blocks
                    .iter()
                    .filter_map(|b| match b {
                        Block::Assistant { id, segment, .. } if id == message_id => Some(*segment),
                        _ => None,
                    })
                    .max()
                    .map_or(0, |s| s + 1);
                self.blocks.push(Block::Assistant {
                    id: message_id.to_string(),
                    segment,
                    turn_id: turn.to_string(),
                    seq,
                    at: at.to_string(),
                    text: if kind == SegmentKind::Thinking {
                        String::new()
                    } else {
                        delta.to_string()
                    },
                    thinking: if kind == SegmentKind::Thinking {
                        Some(delta.to_string())
                    } else {
                        None
                    },
                    thinking_complete: false,
                    complete: false,
                });
            }
        }
    }

    /// Reconciles a completed message to its full final text: the
    /// streamed segments are rewritten so their concatenation equals
    /// the final text; any suffix past the last segment becomes a
    /// trailing segment.
    fn reconcile_message(
        &mut self,
        turn: &str,
        seq: i64,
        at: &str,
        message_id: &str,
        text: &str,
        thinking: Option<&str>,
    ) {
        let mut remaining = text.to_string();
        let mut last_segment: Option<u32> = None;
        for block in &mut self.blocks {
            if let Block::Assistant {
                id,
                segment,
                text: seg_text,
                thinking: seg_thinking,
                thinking_complete,
                complete,
                ..
            } = block
            {
                if id != message_id {
                    continue;
                }
                last_segment = Some(*segment);
                if remaining.starts_with(seg_text.as_str()) && !seg_text.is_empty() {
                    remaining = remaining[seg_text.len()..].to_string();
                } else if seg_text.is_empty() {
                    // Thinking-only segment: keep, text lands later.
                } else {
                    // Streamed text diverged from final: rewrite this
                    // segment to the longest common prefix is unsafe;
                    // replace with the remaining final text wholesale
                    // on the last segment below.
                    *seg_text = String::new();
                }
                if let Some(final_thinking) = thinking
                    && seg_thinking.is_none()
                {
                    *seg_thinking = Some(final_thinking.to_string());
                }
                *thinking_complete = true;
                *complete = true;
            }
        }
        if !remaining.is_empty() {
            let segment = last_segment.map_or(0, |s| s + 1);
            // If segments were rewritten empty above, put the whole
            // remaining text on a fresh trailing segment.
            self.blocks.push(Block::Assistant {
                id: message_id.to_string(),
                segment,
                turn_id: turn.to_string(),
                seq,
                at: at.to_string(),
                text: remaining,
                thinking: thinking.map(str::to_string),
                thinking_complete: true,
                complete: true,
            });
        }
    }

    /// Marks the turn's open work complete at settlement.
    fn finish_turn(&mut self, turn: &str) {
        for block in &mut self.blocks {
            match block {
                Block::Assistant {
                    turn_id,
                    complete,
                    thinking_complete,
                    ..
                } if turn_id == turn => {
                    *complete = true;
                    *thinking_complete = true;
                }
                Block::Tool {
                    turn_id, complete, ..
                } if turn_id == turn => {
                    *complete = true;
                }
                _ => {}
            }
        }
    }

    /// Disclosure lookup with a default.
    #[must_use]
    pub fn disclosure(&self, key: &str, default: bool) -> bool {
        self.disclosures.get(key).copied().unwrap_or(default)
    }

    /// Toggles a disclosure.
    pub fn toggle_disclosure(&mut self, key: &str, default: DisclosureDefault) {
        let next = !self.disclosure(key, default.is_open());
        self.disclosures.insert(key.to_string(), next);
    }
}

/// Converts a snapshot entry to a block (non-root assistant/image
/// entries are activity, not transcript rows).
#[must_use]
pub fn entry_to_block(entry: &TranscriptEntry) -> Option<Block> {
    Some(match entry {
        TranscriptEntry::User {
            id,
            turn_id,
            seq,
            message,
            at,
        } => Block::User {
            id: id.clone(),
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            message: message.clone(),
        },
        TranscriptEntry::Assistant { .. }
        | TranscriptEntry::ToolCall { .. }
        | TranscriptEntry::Image { .. } => return content_entry_to_block(entry),
        TranscriptEntry::Approval {
            turn_id,
            seq,
            approval,
            decision,
            auto,
        } => Block::Approval {
            turn_id: turn_id.clone(),
            seq: *seq,
            approval: approval.clone(),
            decision: decision.clone(),
            auto: *auto,
            answered_by: None,
        },
        TranscriptEntry::TurnSummary {
            turn_id,
            seq,
            stop_reason,
            usage,
            cost_usd,
            duration_ms,
            terminal_message_id,
            error,
            problem,
            at,
        } => Block::TurnEnd {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            stop_reason: *stop_reason,
            usage: *usage,
            cost_usd: *cost_usd,
            duration_ms: *duration_ms,
            terminal_message_id: terminal_message_id.clone(),
            error: error.clone(),
            problem: problem.clone(),
        },
        TranscriptEntry::RuntimeTask {
            turn_id, seq, task, ..
        } => Block::RuntimeTask {
            turn_id: turn_id.clone(),
            seq: *seq,
            task: task.clone(),
        },
        TranscriptEntry::Notice {
            turn_id,
            seq,
            level,
            text,
            data,
            problem,
            at,
        } => Block::Notice {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            level: *level,
            text: text.clone(),
            data: data.clone(),
            problem: problem.clone(),
        },
        TranscriptEntry::Visual { .. }
        | TranscriptEntry::BrowserOpen { .. }
        | TranscriptEntry::Reverted { .. }
        | TranscriptEntry::OutsideRepoChanged { .. }
        | TranscriptEntry::PullRequestLinked { .. } => marker_entry_to_block(entry),
        TranscriptEntry::Rotation { .. }
        | TranscriptEntry::SessionCleared { .. }
        | TranscriptEntry::SettingsChanged { .. }
        | TranscriptEntry::History { .. } => rotation_entry_to_block(entry),
        TranscriptEntry::Unknown { .. } => return None,
    })
}

/// Converts assistant/tool/image entries to blocks (non-root
/// output is activity, not transcript rows).
fn content_entry_to_block(entry: &TranscriptEntry) -> Option<Block> {
    Some(match entry {
        TranscriptEntry::Assistant {
            id,
            turn_id,
            seq,
            origin,
            segment,
            text,
            thinking,
            thinking_complete,
            complete,
            at,
        } => {
            if !origin.is_root() {
                return None;
            }
            Block::Assistant {
                id: id.clone(),
                segment: *segment,
                turn_id: turn_id.clone(),
                seq: *seq,
                at: at.clone(),
                text: text.clone(),
                thinking: thinking.clone(),
                thinking_complete: *thinking_complete,
                complete: *complete,
            }
        }
        TranscriptEntry::ToolCall {
            turn_id,
            seq,
            origin,
            call,
            output,
            output_omitted,
            stream_omitted,
            is_error,
            complete,
            at,
            mcp_app,
        } => {
            if !origin.is_root() {
                return None;
            }
            Block::Tool {
                turn_id: turn_id.clone(),
                seq: *seq,
                at: at.clone(),
                call: call.clone(),
                output: output.clone(),
                stream: String::new(),
                output_omitted: *output_omitted,
                stream_omitted: *stream_omitted,
                is_error: *is_error,
                complete: *complete,
                mcp_app: mcp_app.clone(),
            }
        }
        TranscriptEntry::Image {
            id,
            turn_id,
            seq,
            origin,
            source,
            media,
            at,
        } => {
            if !origin.is_root() {
                return None;
            }
            Block::Image {
                id: id.clone(),
                turn_id: turn_id.clone(),
                seq: *seq,
                at: at.clone(),
                source: source.clone(),
                media: media.clone(),
            }
        }
        _ => return None,
    })
}

/// Converts visual/divider/link entries to blocks.
fn marker_entry_to_block(entry: &TranscriptEntry) -> Block {
    match entry {
        TranscriptEntry::Visual {
            turn_id,
            seq,
            visual,
            ..
        } => Block::Visual {
            turn_id: turn_id.clone(),
            seq: *seq,
            visual: visual.clone(),
        },
        TranscriptEntry::BrowserOpen {
            turn_id,
            seq,
            request,
            resolution,
            at,
        } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::BrowserOpen {
                host: request
                    .get("host")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                resolved: resolution.is_some(),
            },
        },
        TranscriptEntry::Reverted {
            turn_id,
            seq,
            commit,
            at,
        } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::Reverted {
                commit: commit.clone(),
            },
        },
        TranscriptEntry::OutsideRepoChanged {
            turn_id,
            seq,
            repos,
            at,
        } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::OutsideRepoChanged {
                names: repos
                    .iter()
                    .filter_map(|r| r.get("name").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect(),
            },
        },
        TranscriptEntry::PullRequestLinked {
            turn_id,
            seq,
            link,
            at,
        } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::PullRequest { link: link.clone() },
        },
        _ => Block::Marker {
            turn_id: entry.turn_id().to_string(),
            seq: entry.seq(),
            at: String::new(),
            kind: MarkerKind::SessionCleared,
        },
    }
}

/// Converts rotation/settings/history entries to marker blocks.
fn rotation_entry_to_block(entry: &TranscriptEntry) -> Block {
    match entry {
        TranscriptEntry::Rotation {
            turn_id,
            seq,
            reason,
            pending,
            used_tokens,
            window_tokens,
            at,
            ..
        } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::Rotation {
                reason: reason.clone(),
                pending: *pending,
                used_tokens: *used_tokens,
                window_tokens: *window_tokens,
            },
        },
        TranscriptEntry::SessionCleared { turn_id, seq, at } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::SessionCleared,
        },
        TranscriptEntry::SettingsChanged {
            turn_id,
            seq,
            provider,
            model,
            effort,
            at,
            ..
        } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::SettingsChanged {
                provider: crate::sidebar::provider_label(&provider.kind).to_string(),
                model: model.clone(),
                effort: effort.clone(),
            },
        },
        TranscriptEntry::History {
            turn_id,
            seq,
            from_machine_name,
            from_title,
            items,
            omitted,
            at,
        } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::History {
                from_machine_name: from_machine_name.clone(),
                from_title: from_title.clone(),
                items: items.clone(),
                omitted: *omitted,
            },
        },
        _ => Block::Marker {
            turn_id: entry.turn_id().to_string(),
            seq: entry.seq(),
            at: String::new(),
            kind: MarkerKind::SessionCleared,
        },
    }
}

/// User-message text for rendering: text parts joined, mentions
/// inlined as `@path`, system rows excluded (they render apart).
#[must_use]
pub fn user_text(message: &UserMessage) -> String {
    let mut out = String::new();
    for part in &message.parts {
        match part {
            ContentPart::Text { text } => out.push_str(text),
            ContentPart::FileMention { path } => {
                out.push('@');
                out.push_str(path);
            }
            ContentPart::Mention {
                name, display_name, ..
            } => {
                out.push('@');
                out.push_str(display_name.as_deref().unwrap_or(name));
            }
            ContentPart::Skill { name, .. } => {
                out.push('$');
                out.push_str(name);
            }
            _ => {}
        }
    }
    out
}

/// Whether a user message is a system row (renders small, not a
/// bubble).
#[must_use]
pub fn system_row_text(message: &UserMessage) -> Option<String> {
    message.parts.iter().find_map(|part| match part {
        ContentPart::SystemRow { text, .. } => Some(text.clone()),
        _ => None,
    })
}

/// Attachment chips of a user message: (name, `media_type`, `asset_id`).
#[must_use]
pub fn user_attachments(message: &UserMessage) -> Vec<(String, String, String)> {
    message
        .parts
        .iter()
        .filter_map(|part| match part {
            ContentPart::Attachment {
                asset_id,
                name,
                media_type,
                ..
            } => Some((name.clone(), media_type.clone(), asset_id.clone())),
            _ => None,
        })
        .collect()
}

/// Image sources in a user message (rendered as thumbnails
/// above the bubble): inline data URLs and media assets.
#[must_use]
pub fn user_images(message: &UserMessage) -> Vec<String> {
    message
        .parts
        .iter()
        .filter_map(|part| match part {
            ContentPart::Image { media_type, data } => {
                Some(format!("data:{media_type};base64,{data}"))
            }
            ContentPart::Media { media } => Some(format!("asset:{}", media.hash)),
            _ => None,
        })
        .collect()
}

/// Whether a block is root-origin assistant output (helper for
/// grouping; blocks only ever hold root output).
#[must_use]
pub fn is_root(origin: &EventOrigin) -> bool {
    origin.is_root()
}

// ---------------------------------------------------------------------------
// Turn grouping
// ---------------------------------------------------------------------------

/// A grouped turn for rendering.
#[derive(Debug, Clone)]
pub struct TurnGroup {
    /// Turn id.
    pub turn_id: String,
    /// The prompt block (first user block), if loaded.
    pub prompt: Option<usize>,
    /// Work block indices in reading order (excludes the answer's
    /// segments once settled; the answer's reasoning stays at the
    /// message's first position).
    pub work: Vec<usize>,
    /// Image block indices (gallery once settled; in sequence
    /// while running — kept in `work` then).
    pub images: Vec<usize>,
    /// The settled answer: joined text + reasoning.
    pub answer: Option<Answer>,
    /// Settlement block index.
    pub end: Option<usize>,
    /// Marker block indices after the turn.
    pub markers: Vec<usize>,
    /// Still running (has a prompt, no settlement).
    pub running: bool,
    /// Prompt timestamp (elapsed base).
    pub started_at: String,
}

/// The settled final answer of a turn.
#[derive(Debug, Clone)]
pub struct Answer {
    /// Message id.
    pub message_id: String,
    /// Joined Markdown text.
    pub text: String,
    /// Joined reasoning text.
    pub thinking: Option<String>,
    /// Block index where the message began (reasoning position).
    pub first_index: usize,
}

/// Groups blocks into turns. The answer is the
/// `terminal_message_id` message at settlement (fallback: last
/// non-empty root assistant message of a completed turn); until
/// then every message stays chronological work.
#[must_use]
pub fn group_turns(blocks: &[Block]) -> Vec<TurnGroup> {
    let mut order: Vec<String> = Vec::new();
    let mut by_turn: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, block) in blocks.iter().enumerate() {
        let turn = block.turn_id().to_string();
        if !by_turn.contains_key(&turn) {
            order.push(turn.clone());
        }
        by_turn.entry(turn).or_default().push(idx);
    }
    order
        .into_iter()
        .map(|turn_id| {
            let indices = by_turn.remove(&turn_id).unwrap_or_default();
            group_one(blocks, turn_id, &indices)
        })
        .collect()
}

fn group_one(blocks: &[Block], turn_id: String, indices: &[usize]) -> TurnGroup {
    let mut prompt = None;
    let mut end = None;
    let mut markers = Vec::new();
    let mut started_at = String::new();
    for &idx in indices {
        match &blocks[idx] {
            Block::User { at, .. } => {
                if prompt.is_none() {
                    prompt = Some(idx);
                    started_at.clone_from(at);
                }
            }
            Block::TurnEnd { .. } => end = Some(idx),
            Block::Marker { .. } => markers.push(idx),
            _ => {}
        }
    }
    let running = end.is_none() && prompt.is_some();
    // Answer selection.
    let mut answer = None;
    if let Some(end_idx) = end
        && let Block::TurnEnd {
            stop_reason,
            terminal_message_id,
            ..
        } = &blocks[end_idx]
    {
        let answer_id = terminal_message_id.clone().or_else(|| {
            if *stop_reason == StopReason::Completed {
                indices.iter().rev().find_map(|&idx| match &blocks[idx] {
                    Block::Assistant { id, text, .. } if !text.trim().is_empty() => {
                        Some(id.clone())
                    }
                    _ => None,
                })
            } else {
                None
            }
        });
        if let Some(message_id) = answer_id {
            let mut text = String::new();
            let mut thinking = String::new();
            let mut first_index = usize::MAX;
            for &idx in indices {
                if let Block::Assistant {
                    id,
                    text: seg_text,
                    thinking: seg_thinking,
                    ..
                } = &blocks[idx]
                    && *id == message_id
                {
                    first_index = first_index.min(idx);
                    text.push_str(seg_text);
                    if let Some(t) = seg_thinking {
                        thinking.push_str(t);
                    }
                }
            }
            if first_index != usize::MAX {
                answer = Some(Answer {
                    message_id,
                    text,
                    thinking: if thinking.is_empty() {
                        None
                    } else {
                        Some(thinking)
                    },
                    first_index,
                });
            }
        }
    }
    let answer_id = answer.as_ref().map(|a| a.message_id.clone());
    let mut work = Vec::new();
    let mut images = Vec::new();
    for &idx in indices {
        match &blocks[idx] {
            Block::User { .. } if Some(idx) == prompt => {}
            Block::TurnEnd { .. } | Block::Marker { .. } => {}
            Block::Assistant { id, .. } if answer_id.as_deref() == Some(id.as_str()) => {
                // Answer segments leave the work list; reasoning is
                // rendered at the message's first position by rows.
            }
            Block::Image { .. } if answer.is_some() => images.push(idx),
            _ => work.push(idx),
        }
    }
    TurnGroup {
        turn_id,
        prompt,
        work,
        images,
        answer,
        end,
        markers,
        running,
        started_at,
    }
}

// ---------------------------------------------------------------------------
// Markdown splitting
// ---------------------------------------------------------------------------

/// One part of an assistant Markdown text.
#[derive(Debug, Clone, PartialEq)]
pub enum MarkdownPart {
    /// Prose (rendered by the native Markdown reader).
    Prose(String),
    /// A fenced code block.
    Code {
        /// Language (first word of the info string; `text` fallback).
        lang: String,
        /// Exact fence source.
        code: String,
    },
    /// A Markdown image line.
    Image {
        /// Alt text.
        alt: String,
        /// Source as written.
        src: String,
    },
}

/// Splits Markdown into prose / code / image parts. Fences are
/// triple-backtick or triple-tilde; image lines split out of prose.
#[must_use]
pub fn split_markdown(text: &str) -> Vec<MarkdownPart> {
    let mut parts = Vec::new();
    let mut prose = String::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        if let Some(fence) = fence_open(trimmed) {
            if prose.trim().is_empty() {
                prose.clear();
            } else {
                push_prose(&mut parts, &std::mem::take(&mut prose));
            }
            let mut code = String::new();
            for inner in lines.by_ref() {
                if inner.trim_start().starts_with(fence) {
                    break;
                }
                code.push_str(inner);
                code.push('\n');
            }
            let lang = trimmed[fence.len()..]
                .split_whitespace()
                .next()
                .unwrap_or("text")
                .to_string();
            parts.push(MarkdownPart::Code { lang, code });
        } else {
            prose.push_str(line);
            prose.push('\n');
        }
    }
    if !prose.trim().is_empty() {
        push_prose(&mut parts, &prose);
    }
    parts
}

fn fence_open(trimmed: &str) -> Option<&'static str> {
    if trimmed.starts_with("```") {
        Some("```")
    } else if trimmed.starts_with("~~~") {
        Some("~~~")
    } else {
        None
    }
}

fn push_prose(parts: &mut Vec<MarkdownPart>, prose: &str) {
    // Split image lines out of prose.
    let mut buf = String::new();
    for line in prose.lines() {
        if let Some((alt, src)) = image_line(line.trim()) {
            if buf.trim().is_empty() {
                buf.clear();
            } else {
                parts.push(MarkdownPart::Prose(std::mem::take(&mut buf)));
            }
            parts.push(MarkdownPart::Image { alt, src });
        } else {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    if !buf.trim().is_empty() {
        parts.push(MarkdownPart::Prose(buf));
    }
}

fn image_line(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("![")?;
    let (alt, rest) = rest.split_once("](")?;
    let src = rest.strip_suffix(')')?;
    Some((alt.to_string(), src.trim().to_string()))
}

/// One run of a diff fence.
#[derive(Debug, Clone, PartialEq)]
pub struct DiffRun {
    /// `added` / `removed` / `hunk` / `context`.
    pub kind: &'static str,
    /// Exact source text of the run.
    pub text: String,
}

/// Splits diff/patch text into runs of neighbouring lines of one
/// kind (the fence's exact source, `+`/`-` included).
#[must_use]
pub fn split_diff_runs(code: &str) -> Vec<DiffRun> {
    let mut runs: Vec<DiffRun> = Vec::new();
    for line in code.lines() {
        let kind = if line.starts_with("@@") {
            "hunk"
        } else if line.starts_with('+') && !line.starts_with("+++") {
            "added"
        } else if line.starts_with('-') && !line.starts_with("---") {
            "removed"
        } else {
            "context"
        };
        match runs.last_mut() {
            Some(run) if run.kind == kind => {
                run.text.push('\n');
                run.text.push_str(line);
            }
            _ => runs.push(DiffRun {
                kind,
                text: line.to_string(),
            }),
        }
    }
    runs
}

/// Whether tool output looks like a patch (unified diff).
#[must_use]
pub fn looks_like_patch(text: &str) -> bool {
    text.lines().take(40).any(|line| line.starts_with("@@"))
        && text
            .lines()
            .take(40)
            .any(|line| line.starts_with("+++") || line.starts_with("---"))
}

// ---------------------------------------------------------------------------
// Tool activity lines
// ---------------------------------------------------------------------------

/// Whether a tool call has finished (verb tense for its row).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCompletion {
    /// The call settled; past tense.
    Complete,
    /// The call is still in flight; present tense.
    Running,
}

/// Whether the turn owning a work block is still running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TurnActivity {
    Running,
    Settled,
}

impl TurnActivity {
    fn is_running(self) -> bool {
        matches!(self, Self::Running)
    }
}

/// A folded run's activity: settled, running with live work, or
/// running and waiting on the next step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunActivity {
    Settled,
    Running,
    Waiting,
}

impl RunActivity {
    fn is_running(self) -> bool {
        matches!(self, Self::Running | Self::Waiting)
    }

    fn is_waiting(self) -> bool {
        matches!(self, Self::Waiting)
    }
}

/// Whether a thinking row is live or settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ThinkingState {
    Live,
    Settled,
}

/// Which segment of an assistant message a delta extends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SegmentKind {
    Text,
    Thinking,
}

/// How a tool result was delivered (truncated and/or failed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ToolResultFlags {
    omitted: bool,
    is_error: bool,
}

/// A tool row's verb + detail.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolLine {
    /// Activity kind (`command`/`read`/`edit`/...).
    pub kind: &'static str,
    /// Verb ("Ran", "Reading", ...).
    pub verb: String,
    /// Detail text (path, command, query...).
    pub detail: String,
    /// Detail renders in mono.
    pub mono: bool,
}

fn verb(kind: &str, completion: ToolCompletion) -> &'static str {
    match (kind, completion) {
        ("command", ToolCompletion::Complete) => "Ran",
        ("command", ToolCompletion::Running) => "Running",
        ("read", ToolCompletion::Complete) => "Read",
        ("read", ToolCompletion::Running) => "Reading",
        ("search", ToolCompletion::Complete) => "Searched",
        ("search", ToolCompletion::Running) => "Searching",
        ("list", ToolCompletion::Complete) => "Listed",
        ("list", ToolCompletion::Running) => "Listing",
        ("write", ToolCompletion::Complete) => "Wrote",
        ("write", ToolCompletion::Running) => "Writing",
        ("edit", ToolCompletion::Complete) => "Edited",
        ("edit", ToolCompletion::Running) => "Editing",
        ("fetch", ToolCompletion::Complete) => "Fetched",
        ("fetch", ToolCompletion::Running) => "Fetching",
        ("delegate", ToolCompletion::Complete) => "Delegated",
        ("delegate", ToolCompletion::Running) => "Delegating",
        ("plan", ToolCompletion::Complete) => "Updated the plan",
        ("plan", ToolCompletion::Running) => "Updating the plan",
        ("image", ToolCompletion::Complete) => "Viewed",
        ("image", ToolCompletion::Running) => "Viewing",
        (_, ToolCompletion::Complete) => "Used",
        (_, ToolCompletion::Running) => "Using",
    }
}

fn line(kind: &'static str, detail: String, completion: ToolCompletion) -> ToolLine {
    ToolLine {
        kind,
        verb: verb(kind, completion).to_string(),
        detail,
        mono: true,
    }
}

fn input_string(input: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        input
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    })
}

fn compact_path(value: Option<String>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    if value == "." {
        return "current directory".to_string();
    }
    if value == ".." {
        return "parent directory".to_string();
    }
    let clean = value
        .strip_prefix("file://")
        .unwrap_or(&value)
        .trim_end_matches(['\\', '/']);
    let parts: Vec<&str> = clean.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    if parts.len() > 2 {
        format!("…/{}", parts[parts.len() - 2..].join("/"))
    } else {
        parts.join("/")
    }
}

fn normalized(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .flat_map(char::to_lowercase)
        .collect()
}

fn leaf_name(name: &str) -> String {
    let leaf = name.rsplit(['.', '/', ':']).next().unwrap_or(name);
    normalized(leaf)
}

fn changed_paths(input: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    if let Some(patch) = input_string(input, &["patch", "diff"]) {
        for line in patch.lines() {
            if let Some(path) = line.strip_prefix("+++ ") {
                let path = path.trim().trim_start_matches("b/");
                if path != "/dev/null" && !paths.contains(&path.to_string()) {
                    paths.push(path.to_string());
                }
            }
        }
    }
    paths
}

/// Derives a tool row's activity line (common kinds; long-tail
/// names humanize).
#[must_use]
/// A titled call ("Read tests/checkout.rs", ACP-style) as a line:
/// the leading verb names the kind, the rest is the detail.
fn title_line(title: Option<String>, completion: ToolCompletion) -> Option<ToolLine> {
    let title = title?;
    let (word, rest) = title.split_once(char::is_whitespace)?;
    let kind = match word.to_lowercase().as_str() {
        "reading" | "read" => "read",
        "searching" | "searched" => "search",
        "listing" | "listed" => "list",
        "running" | "ran" => "command",
        "editing" | "edited" => "edit",
        "writing" | "wrote" => "write",
        "fetching" | "fetched" => "fetch",
        "delegating" | "delegated" => "delegate",
        "viewing" | "viewed" => "image",
        _ => return None,
    };
    Some(line(kind, rest.trim().to_string(), completion))
}

/// Provider-agnostic, tense-aware activity for a tool call.
#[must_use]
pub fn tool_line(call: &ToolCall, completion: ToolCompletion) -> ToolLine {
    let name = &call.name;
    let leaf = leaf_name(name);
    let input = &call.input;
    let is = |set: &[&str]| set.contains(&leaf.as_str());

    if is(&[
        "bash",
        "shell",
        "command",
        "exec",
        "execute",
        "runcommand",
        "terminal",
        "execcommand",
    ]) || leaf.contains("bash")
    {
        if let Some(command) = input_string(input, &["command", "cmd"]) {
            return line("command", command, completion);
        }
        if let Some(titled) = title_line(input_string(input, &["title"]), completion) {
            return titled;
        }
        let target = input_string(input, &["title"]).map(|t| {
            let stripped = ["run", "execute", "command", "terminal"]
                .iter()
                .find_map(|prefix| {
                    t.to_lowercase().starts_with(prefix).then(|| {
                        t[prefix.len()..]
                            .trim_start_matches([':', '-', ' '])
                            .to_string()
                    })
                })
                .unwrap_or(t);
            stripped.trim().to_string()
        });
        return line(
            "command",
            target
                .filter(|t| normalized(t) != "terminal")
                .unwrap_or_default(),
            completion,
        );
    }
    if is(&[
        "read", "readfile", "view", "viewfile", "getfile", "openfile",
    ]) || leaf.starts_with("read")
    {
        let path = input_string(input, &["file_path", "filePath", "path"]);
        let detail = compact_path(path);
        if !detail.is_empty() {
            return line("read", detail, completion);
        }
        let titled = title_line(input_string(input, &["title"]), completion);
        return line(
            "read",
            titled.map_or_else(String::new, |t| t.detail),
            completion,
        );
    }
    if is(&["write", "writefile", "createfile", "create"]) {
        let path = input_string(input, &["file_path", "filePath", "path"]);
        return line("write", compact_path(path), completion);
    }
    if is(&[
        "edit",
        "editfile",
        "updatefile",
        "applypatch",
        "patch",
        "multiedit",
    ]) || leaf.starts_with("edit")
    {
        let paths = changed_paths(input);
        let detail = if paths.is_empty() {
            let direct = compact_path(input_string(input, &["file_path", "filePath", "path"]));
            if direct.is_empty() {
                title_line(input_string(input, &["title"]), completion)
                    .map_or_else(String::new, |t| t.detail)
            } else {
                direct
            }
        } else {
            paths.join(", ")
        };
        return line("edit", detail, completion);
    }
    if let Some(found) = search_tool_line(&leaf, input, completion) {
        return found;
    }
    if let Some(command) = input_string(input, &["command", "cmd"]) {
        return line("command", command, completion);
    }
    let detail = input_string(input, &["title", "query", "path", "file_path", "filePath"])
        .unwrap_or_default();
    let label = humanize_tool_name(name);
    line(
        "other",
        if detail.is_empty() { label } else { detail },
        completion,
    )
}

/// Search/list/web/delegate/plan/image tool lines.
fn search_tool_line(leaf: &str, input: &Value, completion: ToolCompletion) -> Option<ToolLine> {
    let is = |set: &[&str]| set.contains(&leaf);
    if is(&["grep", "search", "find", "glob", "ripgrep", "codesearch"])
        || leaf.starts_with("search")
    {
        let query = input_string(input, &["pattern", "query"]);
        let path = compact_path(input_string(input, &["path", "directory", "cwd"]));
        let detail = match (query, path.is_empty()) {
            (Some(q), false) => format!("for {q} in {path}"),
            (Some(q), true) => format!("for {q}"),
            (None, false) => format!("in {path}"),
            (None, true) => input_string(input, &["title"]).map_or_default(|t| {
                t.split_once(char::is_whitespace)
                    .filter(|(w, _)| {
                        matches!(
                            w.to_lowercase().as_str(),
                            "search" | "searching" | "searched" | "find"
                        )
                    })
                    .map_or_else(|| t.clone(), |(_, rest)| rest.trim().to_string())
            }),
        };
        return Some(line("search", detail, completion));
    }
    if is(&["ls", "list", "listfiles", "listdir"]) || leaf.starts_with("list") {
        let path = compact_path(input_string(input, &["path", "directory", "cwd"]));
        return Some(line(
            "list",
            if path.is_empty() {
                "current directory".to_string()
            } else {
                path
            },
            completion,
        ));
    }
    if is(&["websearch", "searchweb"]) {
        let query = input_string(input, &["query"]);
        return Some(line(
            "search",
            query.map_or_else(|| "the web".to_string(), |q| format!("the web for {q}")),
            completion,
        ));
    }
    if is(&["webfetch", "fetch", "fetchurl", "httpget"]) {
        return Some(line(
            "fetch",
            input_string(input, &["url", "uri", "query"]).unwrap_or_default(),
            completion,
        ));
    }
    if is(&["task", "delegate", "spawnagent", "subagent", "agent"]) {
        return Some(line(
            "delegate",
            input_string(input, &["description", "prompt", "title"]).unwrap_or_default(),
            completion,
        ));
    }
    if is(&["todowrite", "plan", "updateplan", "todoread"]) {
        return Some(line("plan", String::new(), completion));
    }
    if is(&["viewimage", "image", "imagegen", "generateimage"]) {
        return Some(line(
            "image",
            input_string(input, &["path", "file_path", "filePath", "title"])
                .unwrap_or_else(|| "an image".to_string()),
            completion,
        ));
    }
    None
}

fn humanize_tool_name(name: &str) -> String {
    let leaf = name.rsplit(['.', '/', ':']).next().unwrap_or(name);
    let mut out = String::new();
    let mut prev_lower = false;
    for ch in leaf.chars() {
        if ch == '_' || ch == '-' {
            out.push(' ');
            prev_lower = false;
        } else if ch.is_ascii_uppercase() && prev_lower {
            out.push(' ');
            out.extend(ch.to_lowercase());
            prev_lower = false;
        } else {
            out.push(ch);
            prev_lower = ch.is_ascii_lowercase();
        }
    }
    let out = out.trim().to_string();
    if out.is_empty() {
        name.to_string()
    } else {
        out
    }
}

/// Tool result text extraction: strings pass through; objects look
/// for text-bearing fields; anything else pretty-prints.
#[must_use]
pub fn tool_output_text(output: &Value) -> String {
    match output {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Object(map) => {
            for key in ["text", "output", "stdout", "result", "content", "message"] {
                if let Some(s) = map.get(key).and_then(Value::as_str) {
                    return s.to_string();
                }
            }
            // Content-block arrays (provider-native).
            if let Some(blocks) = map.get("content").and_then(Value::as_array) {
                let mut out = String::new();
                for block in blocks {
                    if let Some(s) = block.get("text").and_then(Value::as_str) {
                        out.push_str(s);
                    }
                }
                if !out.is_empty() {
                    return out;
                }
            }
            serde_json::to_string_pretty(output).unwrap_or_default()
        }
        Value::Array(items) => {
            let mut out = String::new();
            for item in items {
                if let Some(s) = item.get("text").and_then(Value::as_str) {
                    out.push_str(s);
                }
            }
            if out.is_empty() {
                serde_json::to_string_pretty(output).unwrap_or_default()
            } else {
                out
            }
        }
        other => other.to_string(),
    }
}

/// Language for a tool result surface: from the read tool's file
/// extension, else `text`.
#[must_use]
pub fn tool_result_language(call: &ToolCall) -> String {
    let leaf = leaf_name(&call.name);
    if (leaf.starts_with("read") || leaf == "view")
        && let Some(path) = input_string(&call.input, &["file_path", "filePath", "path"])
        && let Some(ext) = path.rsplit('.').next()
        && ext.len() <= 12
        && ext != path
    {
        return ext.to_string();
    }
    "text".to_string()
}

// ---------------------------------------------------------------------------
// Failure card copy
// ---------------------------------------------------------------------------

/// One failure-card action.
#[derive(Debug, Clone, PartialEq)]
pub struct FailureAction {
    /// Action id (`retry`, `sign_in`, ...).
    pub id: String,
    /// Button label.
    pub label: String,
    /// Action params (daemon-supplied, when any).
    pub params: Option<Value>,
}

#[allow(clippy::unnecessary_wraps, reason = "uniform handler signature")]
fn action(id: &str, label: impl Into<String>) -> Option<FailureAction> {
    Some(FailureAction {
        id: id.to_string(),
        label: label.into(),
        params: None,
    })
}

/// A rendered failure card.
#[derive(Debug, Clone, PartialEq)]
pub struct FailureCard {
    /// Card title.
    pub title: String,
    /// Card body.
    pub body: String,
    /// Primary action (id, label, params).
    pub primary: Option<FailureAction>,
    /// Secondary action.
    pub secondary: Option<FailureAction>,
    /// Technical detail for "Show details".
    pub detail: String,
    /// Card tone (`info`/`warning`/`neutral`/`danger`).
    pub tone: &'static str,
}

fn tool_label(subject: &str) -> String {
    match subject {
        "claude" => "Claude Code".to_string(),
        "codex" => "Codex".to_string(),
        "opencode" => "OpenCode".to_string(),
        "pi" => "pi".to_string(),
        "omp" => "Oh My Pi".to_string(),
        "cursor" => "Cursor".to_string(),
        "grok" => "Grok Build".to_string(),
        "gh" => "GitHub CLI".to_string(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => other.to_string(),
            }
        }
    }
}

/// Builds the failure card for a failed turn, mirroring the
/// reference client's turn-failure copy. `provider_label` names
/// the thread's agent ("Claude Code"); `machine` names the
/// daemon machine when remote.
#[must_use]
pub fn failure_card(
    problem: Option<&Problem>,
    error: &str,
    provider_label: &str,
    machine: Option<&str>,
) -> FailureCard {
    let detail = problem
        .and_then(|p| p.detail.clone())
        .unwrap_or_else(|| error.to_string());
    let Some(problem) = problem else {
        // No daemon problem: the reference sorts the agent's own
        // text with the goal "finish this reply" and offers no
        // fix button, only the details.
        return FailureCard {
            title: "Couldn't finish this reply".to_string(),
            body: "Try again. If it keeps happening, copy the details and report them.".to_string(),
            primary: None,
            secondary: None,
            detail,
            tone: "danger",
        };
    };
    let subject = problem.subject.as_deref().unwrap_or_default();
    let daemon_primary = problem.action.as_ref().map(|a| FailureAction {
        id: a.id.clone(),
        label: a.label.clone(),
        params: a.params.clone(),
    });
    let daemon_secondary = problem.secondary.as_ref().map(|a| FailureAction {
        id: a.id.clone(),
        label: a.label.clone(),
        params: a.params.clone(),
    });
    let where_ = machine.unwrap_or("this computer");
    let on_machine = machine.map_or_else(String::new, |m| format!(" on {m}"));
    let label = tool_label(subject);
    let mut card = match problem.kind.as_str() {
        "tool_missing" => tool_missing_card(problem, subject, &label, where_, detail),
        "signed_out" | "permission" | "offline" | "update_needed" | "not_found" => {
            access_failure_card(
                problem,
                subject,
                &label,
                provider_label,
                where_,
                &on_machine,
                detail,
            )
        }
        "invalid_input" => FailureCard {
            title: "Couldn't send your message".to_string(),
            body: problem.hint.clone().unwrap_or_else(|| {
                "Koko didn't accept that. Check what you entered, then try again.".to_string()
            }),
            primary: None,
            secondary: None,
            detail,
            tone: "warning",
        },
        "conflict" => FailureCard {
            title: problem
                .title
                .clone()
                .unwrap_or_else(|| "Couldn't send your message".to_string()),
            body: problem.hint.clone().unwrap_or_else(|| {
                "Something changed at the same time. Refresh, then try again.".to_string()
            }),
            primary: action("retry", "Try again".to_string()),
            secondary: None,
            detail,
            tone: "warning",
        },
        _ => FailureCard {
            title: problem
                .title
                .clone()
                .unwrap_or_else(|| format!("{provider_label} stopped before it could answer")),
            body: problem.hint.clone().unwrap_or_else(|| {
                "Send your message again. If it keeps happening, copy the details and report them."
                    .to_string()
            }),
            primary: action("retry", "Try again".to_string()),
            secondary: None,
            detail,
            tone: "danger",
        },
    };
    if daemon_primary.is_some() {
        card.primary = daemon_primary;
    }
    if daemon_secondary.is_some() {
        card.secondary = daemon_secondary;
    }
    card
}

/// Tool-missing failure card (install the agent's CLI).
fn tool_missing_card(
    problem: &Problem,
    subject: &str,
    label: &str,
    where_: &str,
    detail: String,
) -> FailureCard {
    if subject.is_empty() {
        FailureCard {
            title: problem
                .title
                .clone()
                .unwrap_or_else(|| "Couldn't send your message".to_string()),
            body: problem.hint.clone().unwrap_or_else(|| {
                format!(
                    "A program Koko needs isn't installed on {where_}. Install it, then try again."
                )
            }),
            primary: None,
            secondary: action("retry", "Check again"),
            detail,
            tone: "info",
        }
    } else {
        FailureCard {
            title: format!("Install {label} to send your message"),
            body: format!("{label} isn't installed on {where_}, or Koko can't find it."),
            primary: action("install_tool", format!("Install {label}")),
            secondary: action("retry", "Check again"),
            detail,
            tone: "info",
        }
    }
}

/// Sign-in/limit/offline/update/model access failure cards.
fn access_failure_card(
    problem: &Problem,
    subject: &str,
    label: &str,
    provider_label: &str,
    where_: &str,
    on_machine: &str,
    detail: String,
) -> FailureCard {
    match problem.kind.as_str() {
        "signed_out" => FailureCard {
            title: format!("{label} is signed out{on_machine}"),
            body: "Sign in, then send your message again.".to_string(),
            primary: action("sign_in", "Sign in".to_string()),
            secondary: action("use_another_account", "Use another account"),
            detail,
            tone: "warning",
        },
        "permission" => permission_card(problem, subject, provider_label, detail),
        "offline" => FailureCard {
            title: format!("Couldn't reach {provider_label}{on_machine}"),
            body: "Check the connection, then send your message again.".to_string(),
            primary: action("retry", "Try again".to_string()),
            secondary: None,
            detail,
            tone: "neutral",
        },
        "update_needed" if !subject.is_empty() => FailureCard {
            title: format!("Update {label}"),
            body: format!(
                "The installed {label} is older than Koko needs. Update it, then send your message again."
            ),
            primary: action("update_agent", format!("Update {label}")),
            secondary: action("retry", "Check again"),
            detail,
            tone: "info",
        },
        "update_needed" => FailureCard {
            title: "Update Koko to send your message".to_string(),
            body: problem
                .hint
                .clone()
                .unwrap_or_else(|| format!("This needs a newer Koko on {where_}.")),
            primary: action("update", "Update".to_string()),
            secondary: None,
            detail,
            tone: "info",
        },
        "not_found"
            if !subject.is_empty() && !matches!(subject, "attachment" | "github_remote" | "gh") =>
        {
            FailureCard {
                title: format!("{label} couldn't use this model"),
                body: "Choose another model, then send your message again.".to_string(),
                primary: action("choose_model", "Choose another model"),
                secondary: None,
                detail,
                tone: "neutral",
            }
        }
        "not_found" => FailureCard {
            title: "Couldn't send your message".to_string(),
            body: problem
                .hint
                .clone()
                .unwrap_or_else(|| "Koko couldn't find that.".to_string()),
            primary: action("retry", "Refresh".to_string()),
            secondary: None,
            detail,
            tone: "neutral",
        },
        _ => FailureCard {
            title: "Couldn't send your message".to_string(),
            body: problem.hint.clone().unwrap_or_else(|| {
                "Try again. If it keeps happening, copy the details and report them.".to_string()
            }),
            primary: action("retry", "Try again".to_string()),
            secondary: None,
            detail,
            tone: "danger",
        },
    }
}

/// Permission and usage-limit failure cards.
fn permission_card(
    problem: &Problem,
    subject: &str,
    provider_label: &str,
    detail: String,
) -> FailureCard {
    match subject {
        "rate_limit" => {
            let reset = problem
                .hint
                .as_deref()
                .and_then(|hint| hint.split_inclusive('.').next())
                .filter(|first| first.starts_with("Your limit resets"))
                .map(|first| format!("{first} "));
            FailureCard {
                title: format!("{provider_label} reached its usage limit"),
                body: format!(
                    "{}Wait for the limit to reset, or use another account or model, then send your message again.",
                    reset.unwrap_or_default()
                ),
                primary: action("use_another_account", "Use another account"),
                secondary: None,
                detail,
                tone: "warning",
            }
        }
        _ => FailureCard {
            title: "Koko isn't allowed to send your message".to_string(),
            body: problem.hint.clone().unwrap_or_else(|| {
                "Access was refused. Check the permissions, then try again.".to_string()
            }),
            primary: action("retry", "Try again".to_string()),
            secondary: None,
            detail,
            tone: "warning",
        },
    }
}

/// Elapsed label for the working header (`45s`, `2m 5s`, `1h 5m`).
#[must_use]
pub fn clock_duration(ms: i64) -> String {
    let secs = (ms / 1000).max(0);
    if secs < 60 {
        return format!("{secs}s");
    }
    let mins = secs / 60;
    let rem = secs % 60;
    if mins < 60 {
        return if rem == 0 {
            format!("{mins}m")
        } else {
            format!("{mins}m {rem}s")
        };
    }
    let hours = mins / 60;
    let rem_mins = mins % 60;
    if rem_mins == 0 {
        format!("{hours}h")
    } else {
        format!("{hours}h {rem_mins}m")
    }
}

// ---------------------------------------------------------------------------
// View rows
// ---------------------------------------------------------------------------

/// One rendered transcript row (shaped for the shell by the data
/// crate).
#[derive(Debug, Clone)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // a view row: flags are its API
pub struct TranscriptRow {
    /// Row kind (`date`, `user`, `work`, `thinking`, `tool`,
    /// `prose`, `code`, `image`, `notice`, `approval`, `task`,
    /// `failure`, `stopped`, `footer`, `files`, `marker`,
    /// `silence`, `empty`, `system`).
    pub kind: &'static str,
    /// Stable key.
    pub key: String,
    /// Primary text (title/label/body depending on kind).
    pub text: String,
    /// Secondary text (detail/subcopy).
    pub detail: String,
    /// Tertiary text (meta: time, counts).
    pub meta: String,
    /// Disclosure key this row toggles, when any.
    pub toggle: String,
    /// Disclosure state (expanded).
    pub expanded: bool,
    /// Running/live state (shimmer, spinner).
    pub live: bool,
    /// Error tone.
    pub error: bool,
    /// Icon kind hint for the shell.
    pub icon: &'static str,
    /// Extra payload (code language, image source, action ids).
    pub extra: String,
    /// Failure-card tone (`info`/`warning`/`neutral`/`danger`).
    pub tone: &'static str,
    /// Member of an expanded work run (indented under its summary).
    pub indent: bool,
    /// Primary action id (failure cards, files Undo).
    pub action_id: String,
    /// Primary action params (JSON, when daemon-supplied).
    pub action_params: String,
    /// Secondary action id (failure cards).
    pub secondary_id: String,
    /// Technical detail for the failure details box / file patch.
    pub detail_text: String,
    /// Row appears only while its bubble is hovered/focused.
    pub hover_only: bool,
    /// Copy action is available for this row.
    pub can_copy: bool,
    /// Save-to-note action is available for this row.
    pub can_save: bool,
    /// Prompt text is currently clamped.
    pub clamped: bool,
    /// Nesting depth under a group row (0 = top level).
    pub depth: u32,
}

fn row(kind: &'static str, key: String) -> TranscriptRow {
    TranscriptRow {
        kind,
        key,
        text: String::new(),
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
    }
}

/// Context the row builder needs from the shell.
#[derive(Debug, Clone, Default)]
pub struct RowContext {
    /// Now, unix ms.
    pub now_ms: i64,
    /// Local UTC offset in minutes (from the framework clock).
    pub utc_offset_min: i64,
    /// Provider label of the open thread ("Claude Code").
    pub provider_label: String,
    /// Daemon machine name when remote.
    pub machine: Option<String>,
    /// Optimistic sends for this thread (M4).
    pub pending: Vec<crate::composer::PendingSend>,
    /// The open thread is a subagent/delegated child thread.
    pub thread_is_subagent: bool,
    /// Selected thread id (the open thread, when known).
    pub selected_thread_id: String,
}

/// Exports the loaded transcript as Markdown (M9 export/share):
/// title, then user/assistant turns in seq order. Tool calls and
/// notices are named, not dumped; thinking is omitted. Only
/// loaded blocks export, so a paged thread exports what is loaded.
#[must_use]
pub fn export_markdown(state: &TranscriptState, title: &str) -> String {
    let mut out = String::new();
    if !title.trim().is_empty() {
        out.push_str("# ");
        out.push_str(title.trim());
        out.push_str("\n\n");
    }
    for block in &state.blocks {
        match block {
            Block::User { message, .. } => {
                out.push_str("## You\n\n");
                for part in &message.parts {
                    match part {
                        ContentPart::Text { text } => {
                            out.push_str(text.trim());
                            out.push_str("\n\n");
                        }
                        ContentPart::Image { .. } | ContentPart::Media { .. } => {
                            out.push_str("[image]\n\n");
                        }
                        _ => {}
                    }
                }
            }
            Block::Assistant { text, .. } if !text.trim().is_empty() => {
                out.push_str("## Assistant\n\n");
                out.push_str(text.trim());
                out.push_str("\n\n");
            }
            Block::Tool { call, is_error, .. } => {
                out.push_str("> Tool: ");
                out.push_str(&call.name);
                if *is_error {
                    out.push_str(" (failed)");
                }
                out.push_str("\n\n");
            }
            Block::Notice { text, .. } if !text.trim().is_empty() => {
                out.push_str("> ");
                out.push_str(text.trim());
                out.push_str("\n\n");
            }
            _ => {}
        }
    }
    out.trim_end().to_string() + "\n"
}

/// Builds the rendered rows for the open thread.
#[must_use]
pub fn build_rows(state: &TranscriptState, ctx: &RowContext) -> Vec<TranscriptRow> {
    let mut rows = Vec::new();
    if state.blocks.is_empty() && ctx.pending.is_empty() && state.next_before_seq.is_none() {
        let mut r = row("empty", "empty".to_string());
        r.text = "Send a message to start the conversation.".to_string();
        rows.push(r);
        return rows;
    }
    if state.next_before_seq.is_some() {
        rows.push(earlier_row(state));
    }
    if state.blocks.is_empty() && ctx.pending.is_empty() {
        let mut r = row("empty", "empty".to_string());
        r.text = "Send a message to start the conversation.".to_string();
        rows.push(r);
    }
    let groups = group_turns(&state.blocks);
    let mut last_day: Option<String> = None;
    for group in &groups {
        // Date separator when the turn's day changes.
        let day = day_key(&group.started_at, ctx.utc_offset_min);
        if !day.is_empty() && last_day.as_deref() != Some(day.as_str()) {
            let mut r = row("date", format!("date:{day}"));
            r.text = date_label(&group.started_at, ctx.now_ms, ctx.utc_offset_min);
            rows.push(r);
            last_day = Some(day);
        }
        build_turn_rows(state, ctx, group, &mut rows);
        // Markers after the turn.
        for &idx in &group.markers {
            if let Block::Marker { kind, .. } = &state.blocks[idx] {
                rows.push(marker_row(&state.blocks[idx], kind));
            }
        }
    }
    pending_rows(ctx, &mut rows);
    // Bottom spacer: the composer floats over the transcript, so
    // the tail needs room to scroll clear of it (reference spacer =
    // composer height + 64px).
    rows.push(row("spacer", "spacer".to_string()));
    // Code rows carry their wrap disclosure (default: no wrap, the
    // block scrolls horizontally like the reference).
    for r in &mut rows {
        if r.kind == "code" {
            let key = format!("wrap:{}", r.key);
            r.expanded = state.disclosure(&key, false);
            r.toggle = key;
        }
    }
    rows
}

/// Earlier-page status row shown at the top while older history
/// remains unloaded.
fn earlier_row(state: &TranscriptState) -> TranscriptRow {
    let cursor = state.next_before_seq.unwrap_or_default();
    let mut r = row("earlier", "earlier-status".to_string());
    r.meta = cursor.to_string();
    r.icon = "earlier";
    if state.page_loading() {
        r.text = "Loading earlier messages…".to_string();
        r.live = true;
    } else if let Some(error) = state.page_error_text() {
        r.text = error.to_string();
        r.error = true;
        r.action_id = "retry-earlier".to_string();
        r.extra = "Retry".to_string();
    } else {
        r.text = "Scroll up for earlier messages".to_string();
    }
    r
}

fn build_turn_rows(
    state: &TranscriptState,
    ctx: &RowContext,
    group: &TurnGroup,
    rows: &mut Vec<TranscriptRow>,
) {
    let blocks = &state.blocks;
    prompt_rows(state, ctx, group, rows);
    // Work header + work rows.
    let has_work =
        !group.work.is_empty() || group.answer.as_ref().is_some_and(|a| a.thinking.is_some());
    if group.running {
        running_rows(state, ctx, group, rows);
    } else if has_work {
        let duration = group.end.and_then(|idx| match &blocks[idx] {
            Block::TurnEnd { duration_ms, .. } => Some(*duration_ms),
            _ => None,
        });
        let key = format!("work:{}", group.turn_id);
        let expanded = state.disclosure(&key, false);
        let mut r = row("work", key.clone());
        r.text = match duration {
            Some(ms) => format!(
                "Worked for {}",
                clock_duration(i64::try_from(ms).unwrap_or(0))
            ),
            None => "Worked".to_string(),
        };
        r.toggle = key;
        r.expanded = expanded;
        rows.push(r);
        if expanded {
            emit_work_chunks(state, ctx, group, TurnActivity::Settled, rows);
        }
    }
    // Answer.
    if let Some(answer) = &group.answer {
        markdown_rows(&answer.text, &format!("answer:{}", answer.message_id), rows);
        for &idx in &group.images {
            if let Block::Image { source, media, .. } = &blocks[idx] {
                rows.push(image_row(&blocks[idx], source, media.as_ref()));
            }
        }
    }
    settlement_rows(state, ctx, group, rows);
}

/// Renders a running turn's working header and live work rows.
fn running_rows(
    state: &TranscriptState,
    ctx: &RowContext,
    group: &TurnGroup,
    rows: &mut Vec<TranscriptRow>,
) {
    let blocks = &state.blocks;
    let started = crate::sidebar::parse_rfc3339_ms(&group.started_at).unwrap_or(ctx.now_ms);
    // Silence notice: only when nothing is live (no running
    // tool/task, no streaming text, no pending approval) and
    // the turn has shown nothing for 60s.
    let has_live_work = group.work.iter().any(|&idx| match &blocks[idx] {
        Block::Tool { complete, .. } => !complete,
        Block::RuntimeTask { task, .. } => task.is_active(),
        Block::Assistant {
            text,
            thinking,
            complete,
            ..
        } => !complete && (!text.is_empty() || thinking.is_some()),
        Block::Approval { decision, .. } => decision.is_none(),
        _ => false,
    });
    let last_activity = blocks
        .iter()
        .filter(|b| b.turn_id() == group.turn_id)
        .filter_map(|b| crate::sidebar::parse_rfc3339_ms(b.at()))
        .max()
        .unwrap_or(started);
    let silent_ms = ctx.now_ms - last_activity;
    let mut r = row("work", format!("work:{}", group.turn_id));
    r.text = format!("Working for {}", clock_duration(ctx.now_ms - started));
    r.live = true;
    if !has_live_work && silent_ms >= 60_000 {
        r.detail = if silent_ms < 120_000 {
            format!(
                "· No response from {} for {} s",
                ctx.provider_label,
                silent_ms / 1000
            )
        } else {
            format!(
                "· No response from {} for {} min",
                ctx.provider_label,
                silent_ms / 60_000
            )
        };
    }
    rows.push(r);
    if group.work.is_empty() {
        let mut t = row("thinking", format!("thinking-live:{}", group.turn_id));
        t.text = "Thinking".to_string();
        t.live = true;
        rows.push(t);
    }
    emit_work_chunks(state, ctx, group, TurnActivity::Running, rows);
}

/// Renders the turn prompt (or its system row), its subagent
/// prompt clamp toggle, and its hover footer.
fn prompt_rows(
    state: &TranscriptState,
    ctx: &RowContext,
    group: &TurnGroup,
    rows: &mut Vec<TranscriptRow>,
) {
    if let Some(idx) = group.prompt
        && let Block::User { message, at, .. } = &state.blocks[idx]
    {
        push_prompt_rows(state, ctx, &state.blocks[idx], message, at, rows);
    }
}

/// Copy text for a user bubble: text parts only, falling back to
/// the rendered bubble text (mentions/skills) when there are none.
#[must_use]
pub fn user_copy_text(message: &UserMessage) -> String {
    let mut text = String::new();
    for part in &message.parts {
        if let ContentPart::Text { text: part_text } = part {
            text.push_str(part_text);
        }
    }
    if text.trim().is_empty() {
        user_text(message)
    } else {
        text
    }
}

const PROMPT_CLAMP_LINES: usize = 6;
const PROMPT_CLAMP_CHARS: usize = 540;

fn prompt_needs_clamp(text: &str) -> bool {
    text.lines().count() > PROMPT_CLAMP_LINES || text.chars().count() > PROMPT_CLAMP_CHARS
}

fn clamped_prompt_text(text: &str) -> String {
    if text.lines().count() > PROMPT_CLAMP_LINES {
        return text
            .lines()
            .take(PROMPT_CLAMP_LINES)
            .collect::<Vec<_>>()
            .join("\n");
    }
    let kept: String = text.chars().take(PROMPT_CLAMP_CHARS).collect();
    format!("{}…", kept.trim_end())
}

fn prompt_clamp_key(block: &Block) -> String {
    if block.at().is_empty() {
        format!("prompt:{}", block.id())
    } else {
        format!("prompt:{}", block.at())
    }
}

/// Prompt bubble rows with the subagent-thread clamp and the
/// hover-only footer (time, Copy, Save to note).
fn push_prompt_rows(
    state: &TranscriptState,
    ctx: &RowContext,
    block: &Block,
    message: &UserMessage,
    at: &str,
    rows: &mut Vec<TranscriptRow>,
) {
    let key = block.id();
    if let Some(system) = system_row_text(message) {
        let mut r = row("system", key);
        r.text = system;
        rows.push(r);
        return;
    }
    for (i, source) in user_images(message).into_iter().enumerate() {
        let mut img = row("userimage", format!("{key}:img{i}"));
        img.extra = source;
        img.text = "Loading image…".to_string();
        rows.push(img);
    }
    let full_text = user_text(message);
    let clamp_key = prompt_clamp_key(block);
    let needs_clamp = ctx.thread_is_subagent && prompt_needs_clamp(&full_text);
    let expanded = state.disclosure(&clamp_key, false);
    let clamped = needs_clamp && !expanded;
    let mut r = row("user", key.clone());
    r.text = if clamped {
        clamped_prompt_text(&full_text)
    } else {
        full_text
    };
    r.clamped = clamped;
    if !clamped {
        let attachments = user_attachments(message);
        if !attachments.is_empty() {
            r.detail = attachments
                .iter()
                .map(|(name, _, _)| name.clone())
                .collect::<Vec<_>>()
                .join("\n");
        }
    }
    rows.push(r);
    if needs_clamp {
        let mut toggle = row("prompttoggle", format!("{key}:clamp"));
        toggle.text = if expanded {
            "Show less".to_string()
        } else {
            "Show full prompt".to_string()
        };
        toggle.toggle = clamp_key;
        toggle.expanded = expanded;
        rows.push(toggle);
    }
    let copy_text = user_copy_text(message);
    let can_copy = !copy_text.trim().is_empty();
    let mut footer = row("userfooter", format!("{key}:footer"));
    footer.text = copy_text;
    footer.meta = clock_time(at, ctx.utc_offset_min);
    footer.hover_only = true;
    footer.can_copy = can_copy;
    footer.can_save = can_copy;
    footer.toggle = key;
    if can_copy {
        footer.action_id = "copy".to_string();
        footer.extra = "Copy".to_string();
        footer.secondary_id = "save-note".to_string();
        footer.detail = "Save to note".to_string();
    }
    rows.push(footer);
}

/// User bubble rows (thumbnails + bubble) for one message.
fn push_user_rows(
    message: &koko_protocol::transcript::UserMessage,
    key: &str,
    kind: &'static str,
    rows: &mut Vec<TranscriptRow>,
) {
    if let Some(system) = system_row_text(message) {
        let mut r = row("system", key.to_string());
        r.text = system;
        rows.push(r);
        return;
    }
    for (i, source) in user_images(message).into_iter().enumerate() {
        let mut img = row("userimage", format!("{key}:img{i}"));
        img.extra = source;
        img.text = "Loading image…".to_string();
        rows.push(img);
    }
    let mut r = row(kind, key.to_string());
    r.text = user_text(message);
    let attachments = user_attachments(message);
    if !attachments.is_empty() {
        r.detail = attachments
            .iter()
            .map(|(name, _, _)| name.clone())
            .collect::<Vec<_>>()
            .join("\n");
    }
    rows.push(r);
}

/// Optimistic pending-send rows after the last turn: the bubble
/// (dimmed), then the failure line with Retry/Edit or the
/// waiting label.
fn pending_rows(ctx: &RowContext, rows: &mut Vec<TranscriptRow>) {
    for send in &ctx.pending {
        let message = koko_protocol::transcript::UserMessage {
            parts: send.parts.clone(),
        };
        let key = format!("pending:{}", send.message_id);
        let before = rows.len();
        push_user_rows(&message, &key, "pendinguser", rows);
        for r in &mut rows[before..] {
            if r.kind == "pendinguser" {
                r.toggle.clone_from(&send.message_id);
                r.meta = match &send.state {
                    crate::composer::PendingState::Sending => "sending".to_string(),
                    crate::composer::PendingState::Accepted { .. } => "accepted".to_string(),
                    crate::composer::PendingState::Waiting { .. } => "waiting".to_string(),
                    crate::composer::PendingState::Failed { .. } => "failed".to_string(),
                };
            }
        }
        match &send.state {
            crate::composer::PendingState::Failed { .. } => {
                let mut r = row("sendfailed", format!("sendfailed:{}", send.message_id));
                r.text = send.failure_line().unwrap_or_default();
                r.toggle.clone_from(&send.message_id);
                rows.push(r);
            }
            crate::composer::PendingState::Waiting { machine } => {
                let mut r = row("waiting", format!("waiting:{}", send.message_id));
                r.text = format!("Waiting for {machine}");
                rows.push(r);
            }
            _ => {}
        }
    }
}

/// Renders failure/stopped, edited-files and footer rows.
fn settlement_rows(
    state: &TranscriptState,
    ctx: &RowContext,
    group: &TurnGroup,
    rows: &mut Vec<TranscriptRow>,
) {
    let blocks = &state.blocks;
    // Settlement lines.
    if let Some(end_idx) = group.end
        && let Block::TurnEnd {
            stop_reason,
            error,
            problem,
            at,
            ..
        } = &blocks[end_idx]
    {
        if let Some(error_text) = error {
            let card = failure_card(
                problem.as_ref(),
                error_text,
                &ctx.provider_label,
                ctx.machine.as_deref(),
            );
            let mut r = row("failure", format!("failure:{}", group.turn_id));
            r.text = card.title;
            r.detail = card.body;
            r.tone = card.tone;
            r.icon = match card.primary.as_ref().map(|a| a.id.as_str()) {
                Some("install_tool") => "install",
                Some("sign_in") => "signin",
                Some("update_agent" | "update") => "update",
                Some("choose_model") => "model",
                Some("use_another_account") => "account",
                Some(_) => "retry",
                None => "none",
            };
            if let Some(primary) = &card.primary {
                r.extra.clone_from(&primary.label);
                r.action_id.clone_from(&primary.id);
                if let Some(params) = &primary.params {
                    r.action_params = params.to_string();
                }
            }
            if let Some(secondary) = &card.secondary {
                r.meta.clone_from(&secondary.label);
                r.secondary_id.clone_from(&secondary.id);
            }
            r.detail_text.clone_from(&card.detail);
            r.toggle = format!("details:{}", group.turn_id);
            r.expanded = state.disclosure(&r.toggle, false);
            r.error = true;
            rows.push(r);
        } else if *stop_reason == StopReason::Interrupted {
            let mut r = row("stopped", format!("stopped:{}", group.turn_id));
            r.text = "Stopped.".to_string();
            rows.push(r);
        }
        // Edited files.
        if let Some(diff_state) = state.diffs.get(&group.turn_id)
            && let Some(diff) = &diff_state.diff
            && !diff.files.is_empty()
        {
            files_row(state, group, diff, rows);
        }
        // Footer: copy + clock time, under the answer only (a failed
        // turn with no answer gets no footer in the reference).
        if group.answer.is_some() {
            let mut r = row("footer", format!("footer:{}", group.turn_id));
            r.meta = clock_time(at, ctx.utc_offset_min);
            if let Some(answer) = &group.answer {
                r.text.clone_from(&answer.text);
            }
            rows.push(r);
        }
    }
}

fn thinking_row(
    state: &TranscriptState,
    message_id: &str,
    thinking: &str,
    thinking_state: ThinkingState,
) -> TranscriptRow {
    let live = thinking_state == ThinkingState::Live;
    let key = format!("thinking:{message_id}");
    let expanded = state.disclosure(&key, false);
    let mut r = row("thinking", key.clone());
    r.text = if live {
        "Thinking".to_string()
    } else {
        "Thought".to_string()
    };
    r.live = live;
    r.toggle = key;
    r.expanded = expanded;
    if expanded {
        r.detail = thinking.to_string();
    }
    r
}

fn work_block_rows(
    state: &TranscriptState,
    idx: usize,
    activity: TurnActivity,
    rows: &mut Vec<TranscriptRow>,
) {
    let running = activity.is_running();
    let block = &state.blocks[idx];
    match block {
        Block::Assistant {
            id,
            text,
            thinking,
            thinking_complete,
            complete,
            ..
        } => {
            if let Some(thinking) = thinking
                && !thinking.is_empty()
            {
                rows.push(thinking_row(
                    state,
                    id,
                    thinking,
                    if running && !thinking_complete && text.is_empty() {
                        ThinkingState::Live
                    } else {
                        ThinkingState::Settled
                    },
                ));
            }
            if !text.is_empty() {
                if running && !complete {
                    // Live tail caret, as the reference draws it.
                    markdown_rows(&format!("{text}|"), &block.id(), rows);
                } else {
                    markdown_rows(text, &block.id(), rows);
                }
            } else if running && !complete && thinking.is_none() {
                let mut t = row("thinking", format!("thinking-live:{id}"));
                t.text = "Thinking".to_string();
                t.live = true;
                rows.push(t);
            }
        }
        Block::Tool { .. } => tool_rows(state, block, rows),
        Block::Image { source, media, .. } => {
            rows.push(image_row(block, source, media.as_ref()));
        }
        Block::Notice { level, text, .. } => {
            let mut r = row("notice", block.id());
            r.text.clone_from(text);
            r.error = *level == NoticeLevel::Error;
            r.icon = if *level == NoticeLevel::Error {
                "error"
            } else {
                "info"
            };
            rows.push(r);
        }
        Block::Approval {
            approval,
            decision,
            auto,
            answered_by,
            ..
        } => {
            let mut r = row("approval", block.id());
            r.text = crate::requests::record_text(
                approval,
                decision.as_ref(),
                if *auto {
                    ApprovalOrigin::FullAccess
                } else {
                    ApprovalOrigin::Manual
                },
                answered_by.as_ref(),
            );
            r.live = decision.is_none();
            r.error = matches!(decision, Some(ApprovalDecision::Deny { .. }));
            r.icon = if decision.is_some() {
                "check"
            } else {
                "pending"
            };
            rows.push(r);
        }
        Block::RuntimeTask { task, .. } => {
            let mut r = row("task", block.id());
            r.text.clone_from(&task.title);
            r.detail = task.detail.clone().unwrap_or_default();
            r.live = task.is_active();
            r.error = task.status == "failed";
            r.icon = "task";
            rows.push(r);
        }
        Block::User { message, .. } => {
            // Mid-turn user message (steered).
            let mut r = row("user", block.id());
            r.text = user_text(message);
            rows.push(r);
        }
        Block::Visual { visual, .. } => {
            rows.push(visual_row(block, visual));
        }
        Block::TurnEnd { .. } | Block::Marker { .. } => {}
    }
}

/// One piece of a turn's work area: a block, or one half of an
/// assistant block (reasoning joins a run; narration stands alone).
#[derive(Debug, Clone, Copy, PartialEq)]
enum WorkMember {
    Block(usize),
    AssistantThinking(usize),
    AssistantText(usize),
    AnswerThinking,
}

enum WorkChunk {
    Single(WorkMember),
    Run(Vec<WorkMember>),
    LaunchGroup {
        kind: LaunchKind,
        launches: Vec<WorkMember>,
        leading: Vec<WorkMember>,
    },
}

/// Which launch family a launch member belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LaunchKind {
    Subagents,
    Delegations,
}

impl LaunchKind {
    fn key_prefix(self) -> &'static str {
        match self {
            Self::Subagents => "subagents",
            Self::Delegations => "delegations",
        }
    }

    fn title(self, count: usize) -> String {
        match self {
            Self::Subagents => format!("{count} subagents"),
            Self::Delegations => format!("{count} delegated agents"),
        }
    }
}

fn member_id(state: &TranscriptState, group: &TurnGroup, member: WorkMember) -> String {
    match member {
        WorkMember::Block(idx)
        | WorkMember::AssistantThinking(idx)
        | WorkMember::AssistantText(idx) => state.blocks[idx].id(),
        WorkMember::AnswerThinking => group
            .answer
            .as_ref()
            .map_or_else(String::new, |a| a.message_id.clone()),
    }
}

/// The turn's work members in order, with answer reasoning at the
/// answer message's first position.
fn work_members(state: &TranscriptState, group: &TurnGroup) -> Vec<WorkMember> {
    let mut members = Vec::new();
    let mut inserted_reasoning = false;
    for &idx in &group.work {
        if !inserted_reasoning
            && let Some(answer) = &group.answer
            && answer.thinking.is_some()
            && idx > answer.first_index
        {
            members.push(WorkMember::AnswerThinking);
            inserted_reasoning = true;
        }
        match &state.blocks[idx] {
            Block::Assistant { text, thinking, .. } if !text.is_empty() => {
                if thinking.as_ref().is_some_and(|t| !t.is_empty()) {
                    members.push(WorkMember::AssistantThinking(idx));
                }
                members.push(WorkMember::AssistantText(idx));
            }
            _ => members.push(WorkMember::Block(idx)),
        }
    }
    if !inserted_reasoning
        && let Some(answer) = &group.answer
        && answer.thinking.is_some()
    {
        members.push(WorkMember::AnswerThinking);
    }
    members
}

/// A member that keeps its own row between runs: narration, approvals,
/// notices, images, visuals, mid-turn messages, delegations.
fn member_stands_alone(state: &TranscriptState, member: WorkMember) -> bool {
    match member {
        WorkMember::AssistantText(_) => true,
        WorkMember::AssistantThinking(_) | WorkMember::AnswerThinking => false,
        WorkMember::Block(idx) => match &state.blocks[idx] {
            Block::Tool { call, complete, .. } => {
                tool_line(
                    call,
                    if *complete {
                        ToolCompletion::Complete
                    } else {
                        ToolCompletion::Running
                    },
                )
                .kind
                    == "delegate"
            }
            Block::RuntimeTask { .. } => false,
            Block::Assistant { text, .. } => !text.is_empty(),
            _ => true,
        },
    }
}

/// The launch family of a member, when it launches a subagent or a
/// delegated agent.
fn launch_kind(state: &TranscriptState, member: WorkMember) -> Option<LaunchKind> {
    let WorkMember::Block(idx) = member else {
        return None;
    };
    match &state.blocks[idx] {
        Block::Tool { call, complete, .. } => {
            let leaf = leaf_name(&call.name);
            if leaf == "kokoagentdelegate" || normalized(&call.name).contains("kokoagentdelegate") {
                return Some(LaunchKind::Delegations);
            }
            if tool_line(
                call,
                if *complete {
                    ToolCompletion::Complete
                } else {
                    ToolCompletion::Running
                },
            )
            .kind
                == "delegate"
            {
                return Some(LaunchKind::Subagents);
            }
            None
        }
        Block::RuntimeTask { task, .. } if task.kind == "agent" => Some(LaunchKind::Subagents),
        _ => None,
    }
}

/// A thinking-only member (reasoning with no narration yet).
fn member_is_thinking_only(state: &TranscriptState, member: WorkMember) -> bool {
    match member {
        WorkMember::AssistantThinking(_) | WorkMember::AnswerThinking => true,
        WorkMember::AssistantText(_) => false,
        WorkMember::Block(idx) => match &state.blocks[idx] {
            Block::Assistant { text, .. } => text.is_empty(),
            _ => false,
        },
    }
}

fn chunk_members(state: &TranscriptState, members: Vec<WorkMember>) -> Vec<WorkChunk> {
    fn flush_run(run: &mut Vec<WorkMember>, chunks: &mut Vec<WorkChunk>) {
        if !run.is_empty() {
            chunks.push(WorkChunk::Run(std::mem::take(run)));
        }
    }

    fn flush_launch(
        launch_group: &mut Option<(LaunchKind, Vec<WorkMember>, Vec<WorkMember>)>,
        chunks: &mut Vec<WorkChunk>,
    ) {
        if let Some((kind, launches, leading)) = launch_group.take() {
            if launches.len() >= 2 {
                chunks.push(WorkChunk::LaunchGroup {
                    kind,
                    launches,
                    leading,
                });
            } else {
                if !leading.is_empty() {
                    chunks.push(WorkChunk::Run(leading));
                }
                for launch in launches {
                    chunks.push(WorkChunk::Single(launch));
                }
            }
        }
    }

    let mut chunks = Vec::new();
    let mut run: Vec<WorkMember> = Vec::new();
    let mut launch_group: Option<(LaunchKind, Vec<WorkMember>, Vec<WorkMember>)> = None;
    let mut held_thinking: Vec<WorkMember> = Vec::new();
    for member in members {
        if let Some(kind) = launch_kind(state, member) {
            flush_run(&mut run, &mut chunks);
            match &mut launch_group {
                Some((group_kind, launches, leading)) if *group_kind == kind => {
                    // Thinking held between same-kind launches is
                    // absorbed above the group.
                    leading.append(&mut held_thinking);
                    launches.push(member);
                }
                Some(_) => {
                    // Kind switch flushes the current group; held
                    // thinking rides above the next group.
                    flush_launch(&mut launch_group, &mut chunks);
                    launch_group = Some((kind, vec![member], std::mem::take(&mut held_thinking)));
                }
                None => {
                    launch_group = Some((kind, vec![member], std::mem::take(&mut held_thinking)));
                }
            }
            continue;
        }
        if member_is_thinking_only(state, member) && launch_group.is_some() {
            held_thinking.push(member);
            continue;
        }
        if member_stands_alone(state, member) {
            flush_run(&mut run, &mut chunks);
            flush_launch(&mut launch_group, &mut chunks);
            if !held_thinking.is_empty() {
                chunks.push(WorkChunk::Run(std::mem::take(&mut held_thinking)));
            }
            chunks.push(WorkChunk::Single(member));
        } else {
            if launch_group.is_some() {
                flush_launch(&mut launch_group, &mut chunks);
                if !held_thinking.is_empty() {
                    chunks.push(WorkChunk::Run(std::mem::take(&mut held_thinking)));
                }
            }
            run.push(member);
        }
    }
    flush_run(&mut run, &mut chunks);
    flush_launch(&mut launch_group, &mut chunks);
    if !held_thinking.is_empty() {
        chunks.push(WorkChunk::Run(held_thinking));
    }
    chunks
}

/// Launch lifecycle phase (`working`/`done`/`failed`/`stopped`).
fn launch_phase(state: &TranscriptState, member: WorkMember) -> &'static str {
    let WorkMember::Block(idx) = member else {
        return "done";
    };
    match &state.blocks[idx] {
        Block::Tool {
            complete,
            is_error,
            output,
            ..
        } => {
            if *is_error {
                return "failed";
            }
            if let Some(status) = output
                .as_ref()
                .and_then(|o| input_string(o, &["status", "phase", "state"]))
            {
                return match status.to_lowercase().as_str() {
                    "failed" | "error" => "failed",
                    "stopped" | "cancelled" | "canceled" | "interrupted" => "stopped",
                    "completed" | "done" | "complete" => "done",
                    _ => "working",
                };
            }
            if *complete { "done" } else { "working" }
        }
        Block::RuntimeTask { task, .. } => match task.status.to_lowercase().as_str() {
            "failed" | "error" => "failed",
            "stopped" | "cancelled" | "canceled" | "interrupted" => "stopped",
            "completed" | "done" | "complete" => "done",
            _ => "working",
        },
        _ => "done",
    }
}

fn launch_phase_label(phase: &str) -> &'static str {
    match phase {
        "working" => "Working",
        "failed" => "Failed",
        "stopped" => "Stopped",
        _ => "Done",
    }
}

/// (title, provider) for one launch member row.
fn launch_member_info(
    state: &TranscriptState,
    ctx: &RowContext,
    member: WorkMember,
    kind: LaunchKind,
) -> (String, String) {
    let fallback_title = match kind {
        LaunchKind::Subagents => "Subagent",
        LaunchKind::Delegations => "Delegated agent",
    };
    let WorkMember::Block(idx) = member else {
        return (fallback_title.to_string(), ctx.provider_label.clone());
    };
    match &state.blocks[idx] {
        Block::Tool { call, complete, .. } => {
            let detail = tool_line(
                call,
                if *complete {
                    ToolCompletion::Complete
                } else {
                    ToolCompletion::Running
                },
            )
            .detail;
            let title = input_string(&call.input, &["description", "prompt", "title", "task"])
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| {
                    if detail.trim().is_empty() {
                        fallback_title.to_string()
                    } else {
                        detail
                    }
                });
            let provider = input_string(
                &call.input,
                &[
                    "provider",
                    "provider_kind",
                    "agent",
                    "agent_kind",
                    "model",
                    "subagent_type",
                    "subagentType",
                ],
            )
            .unwrap_or_else(|| ctx.provider_label.clone());
            (cut(&title, 120), provider)
        }
        Block::RuntimeTask { task, .. } => {
            let title = if task.title.trim().is_empty() {
                task.detail
                    .clone()
                    .filter(|d| !d.trim().is_empty())
                    .unwrap_or_else(|| fallback_title.to_string())
            } else {
                task.title.clone()
            };
            (cut(&title, 120), ctx.provider_label.clone())
        }
        _ => (fallback_title.to_string(), ctx.provider_label.clone()),
    }
}

/// Status segments for a launch group: working/done/failed/stopped.
fn launch_status_segments(
    state: &TranscriptState,
    launches: &[WorkMember],
) -> (String, usize, usize) {
    let mut working = 0usize;
    let mut done = 0usize;
    let mut failed = 0usize;
    let mut stopped = 0usize;
    for &member in launches {
        match launch_phase(state, member) {
            "working" => working += 1,
            "failed" => failed += 1,
            "stopped" => stopped += 1,
            _ => done += 1,
        }
    }
    let mut segments = Vec::new();
    if working > 0 {
        segments.push(format!("{working} working"));
    }
    if done > 0 {
        segments.push(format!("{done} done"));
    }
    if failed > 0 {
        segments.push(format!("{failed} failed"));
    }
    if stopped > 0 {
        segments.push(format!("{stopped} stopped"));
    }
    (segments.join(" · "), working, failed)
}

fn launch_member_rows(
    state: &TranscriptState,
    ctx: &RowContext,
    member: WorkMember,
    kind: LaunchKind,
    rows: &mut Vec<TranscriptRow>,
) {
    let phase = launch_phase(state, member);
    let (title, provider) = launch_member_info(state, ctx, member, kind);
    let WorkMember::Block(idx) = member else {
        return;
    };
    let block = &state.blocks[idx];
    let mut r = row("launchmember", format!("{}:launch", block.id()));
    r.text = title;
    r.detail = launch_phase_label(phase).to_string();
    r.meta = provider;
    r.icon = phase;
    r.live = phase == "working";
    r.error = phase == "failed";
    r.indent = true;
    r.depth = 1;
    r.extra = kind.key_prefix().to_string();
    if let Block::RuntimeTask { task, .. } = block {
        r.detail_text = task.detail.clone().unwrap_or_default();
    }
    // A launch tool's settled result stays reachable from its
    // member row, indented one level deeper.
    let mut result_rows = Vec::new();
    if let Block::Tool {
        call,
        output,
        stream,
        output_omitted,
        stream_omitted,
        is_error,
        ..
    } = block
    {
        let has_result = output.is_some() || !stream.is_empty() || *output_omitted;
        if has_result {
            let key = format!("tool:{}", call.id);
            let expanded = state.disclosure(&key, false);
            r.toggle = key;
            r.expanded = expanded;
            if expanded {
                tool_result_rows(
                    call,
                    output.as_ref(),
                    stream,
                    ToolResultFlags {
                        omitted: *output_omitted || *stream_omitted,
                        is_error: *is_error,
                    },
                    &mut result_rows,
                );
            }
        }
    }
    rows.push(r);
    for mut rr in result_rows {
        rr.indent = true;
        rr.depth = 2;
        rows.push(rr);
    }
}

fn emit_member(
    state: &TranscriptState,
    group: &TurnGroup,
    member: WorkMember,
    activity: TurnActivity,
    rows: &mut Vec<TranscriptRow>,
) {
    let running = activity.is_running();
    match member {
        WorkMember::Block(idx) => work_block_rows(state, idx, activity, rows),
        WorkMember::AssistantThinking(idx) => {
            if let Block::Assistant {
                id,
                text,
                thinking,
                thinking_complete,
                ..
            } = &state.blocks[idx]
                && let Some(thinking) = thinking
                && !thinking.is_empty()
            {
                rows.push(thinking_row(
                    state,
                    id,
                    thinking,
                    if running && !thinking_complete && text.is_empty() {
                        ThinkingState::Live
                    } else {
                        ThinkingState::Settled
                    },
                ));
            }
        }
        WorkMember::AssistantText(idx) => {
            if let Block::Assistant { text, complete, .. } = &state.blocks[idx]
                && !text.is_empty()
            {
                if running && !complete {
                    markdown_rows(&format!("{text}|"), &state.blocks[idx].id(), rows);
                } else {
                    markdown_rows(text, &state.blocks[idx].id(), rows);
                }
            }
        }
        WorkMember::AnswerThinking => {
            if let Some(answer) = &group.answer
                && let Some(thinking) = &answer.thinking
            {
                rows.push(thinking_row(
                    state,
                    &answer.message_id,
                    thinking,
                    ThinkingState::Settled,
                ));
            }
        }
    }
}

/// Emits the turn's work area: runs folded into summary rows,
/// launch groups with their member rows, standalone members as
/// their own rows.
fn emit_work_chunks(
    state: &TranscriptState,
    ctx: &RowContext,
    group: &TurnGroup,
    activity: TurnActivity,
    rows: &mut Vec<TranscriptRow>,
) {
    let running = activity.is_running();
    let chunks = chunk_members(state, work_members(state, group));
    let last = chunks.len().saturating_sub(1);
    for (i, chunk) in chunks.into_iter().enumerate() {
        match chunk {
            WorkChunk::Single(member) => emit_member(state, group, member, activity, rows),
            WorkChunk::Run(members) => {
                let run_activity = if running && i == last {
                    RunActivity::Waiting
                } else if running {
                    RunActivity::Running
                } else {
                    RunActivity::Settled
                };
                let (label, live, failed) = run_summary(state, &members, run_activity);
                let key = format!("group:{}", member_id(state, group, members[0]));
                let expanded = state.disclosure(&key, false);
                let mut r = row("run", key.clone());
                r.text = label;
                r.detail = live;
                r.meta = failed;
                r.toggle = key;
                r.expanded = expanded;
                r.live = running && !r.detail.is_empty();
                rows.push(r);
                if expanded {
                    let start = rows.len();
                    for member in members {
                        emit_member(state, group, member, activity, rows);
                    }
                    for r in &mut rows[start..] {
                        r.indent = true;
                        r.depth = r.depth.max(1);
                    }
                }
            }
            WorkChunk::LaunchGroup {
                kind,
                launches,
                leading,
            } => {
                for member in leading {
                    emit_member(state, group, member, activity, rows);
                }
                let (segments, working, failed) = launch_status_segments(state, &launches);
                let key = format!(
                    "{}:{}",
                    kind.key_prefix(),
                    member_id(state, group, launches[0])
                );
                let default_open = if working > 0 {
                    working <= 3
                } else {
                    failed > 0
                };
                let expanded = state.disclosure(&key, default_open);
                let mut r = row("launchgroup", key.clone());
                r.text = kind.title(launches.len());
                r.detail = segments;
                r.toggle = key;
                r.expanded = expanded;
                r.live = working > 0;
                r.error = failed > 0;
                r.icon = kind.key_prefix();
                rows.push(r);
                if expanded {
                    for member in launches {
                        launch_member_rows(state, ctx, member, kind, rows);
                    }
                }
            }
        }
    }
}

fn basename(path: &str) -> String {
    path.trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
        .to_string()
}

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        let kept: String = text.chars().take(max - 1).collect();
        format!("{}…", kept.trim_end())
    } else {
        text.to_string()
    }
}

/// Files a read/edit call acted on, for distinct counting.
fn summary_file_keys(call: &ToolCall, detail: &str) -> Vec<String> {
    if let Some(changes) = call.input.get("changes").and_then(Value::as_array) {
        let paths: Vec<String> = changes
            .iter()
            .filter_map(|c| input_string(c, &["path", "file_path", "filePath"]))
            .collect();
        if !paths.is_empty() {
            return paths;
        }
    }
    if let Some(direct) = input_string(&call.input, &["file_path", "filePath", "path"]) {
        return vec![direct];
    }
    let detail = detail.trim();
    if detail.is_empty() || detail == "a file" {
        return Vec::new();
    }
    detail
        .split(", ")
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// "Read reserve.ts", "Ran bun test", "Searched for chunkWork": a
/// call's action with its target, or `None` when it names none.
fn action_string(call: &ToolCall, completion: ToolCompletion) -> Option<String> {
    let tl = tool_line(call, completion);
    match tl.kind {
        "read" | "edit" | "write" => {
            let keys = summary_file_keys(call, &tl.detail);
            let first = keys.first()?;
            let more = if keys.len() > 1 {
                format!(" and {} more", keys.len() - 1)
            } else {
                String::new()
            };
            Some(format!("{} {}{}", tl.verb, basename(first), more))
        }
        "command" | "search" => {
            if tl.detail.is_empty() {
                None
            } else {
                Some(format!("{} {}", tl.verb, cut(&tl.detail, 48)))
            }
        }
        _ => None,
    }
}

fn live_action(call: &ToolCall) -> String {
    if let Some(named) = action_string(call, ToolCompletion::Running) {
        return named;
    }
    let tl = tool_line(call, ToolCompletion::Running);
    if tl.detail.is_empty() {
        tl.verb
    } else {
        format!("{} {}", tl.verb, tl.detail)
    }
}

fn summary_category(kind: &str) -> &'static str {
    match kind {
        "command" => "command",
        "edit" | "write" => "edit",
        "read" => "read",
        "search" | "list" | "fetch" => "search",
        "delegate" => "agent",
        _ => "tool",
    }
}

fn summary_phrase(category: &str, count: usize) -> String {
    let plural = |one: &str| {
        if count == 1 {
            one.to_string()
        } else {
            format!("{one}s")
        }
    };
    match category {
        "command" => format!("ran {count} {}", plural("command")),
        "edit" => format!("edited {count} {}", plural("file")),
        "read" => format!("read {count} {}", plural("file")),
        "search" => format!("searched {count} {}", plural("time")),
        "agent" => format!("delegated {count} {}", plural("task")),
        _ => format!("used {count} {}", plural("tool")),
    }
}

/// "edited 2 files", "ran 3 commands", … in summary order; reads and
/// edits count distinct files.
fn summary_phrases(settled: &[&ToolCall]) -> Vec<String> {
    const ORDER: [&str; 6] = ["edit", "command", "read", "search", "agent", "tool"];
    let mut counts: Vec<(&str, usize)> = Vec::new();
    let mut file_keys: Vec<(&str, Vec<String>)> = Vec::new();
    for call in settled {
        let tl = tool_line(call, ToolCompletion::Complete);
        let category = summary_category(tl.kind);
        if category == "read" || category == "edit" {
            let keys = summary_file_keys(call, &tl.detail);
            if !keys.is_empty() {
                match file_keys.iter_mut().find(|(c, _)| *c == category) {
                    Some((_, seen)) => {
                        for key in keys {
                            if !seen.contains(&key) {
                                seen.push(key);
                            }
                        }
                    }
                    None => file_keys.push((category, keys)),
                }
                continue;
            }
        }
        match counts.iter_mut().find(|(c, _)| *c == category) {
            Some((_, n)) => *n += 1,
            None => counts.push((category, 1)),
        }
    }
    for (category, keys) in file_keys {
        match counts.iter_mut().find(|(c, _)| *c == category) {
            Some((_, n)) => *n += keys.len(),
            None => counts.push((category, keys.len())),
        }
    }
    ORDER
        .iter()
        .filter_map(|category| {
            counts
                .iter()
                .find(|(c, _)| c == category)
                .filter(|(_, n)| *n > 0)
                .map(|(_, n)| summary_phrase(category, *n))
        })
        .collect()
}

fn join_summary_phrases(phrases: &[String]) -> String {
    if phrases.is_empty() {
        return "Used tools".to_string();
    }
    let text = phrases.join(" · ");
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => text,
    }
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
        None => text.to_string(),
    }
}

fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => text.to_string(),
    }
}

/// The newest thing still happening in a run: a call in flight, or
/// reasoning still streaming.
fn run_live_tail(
    state: &TranscriptState,
    members: &[WorkMember],
    activity: RunActivity,
) -> Option<String> {
    let running = activity.is_running();
    let waiting = activity.is_waiting();
    for member in members.iter().rev() {
        match member {
            WorkMember::Block(idx) => match &state.blocks[*idx] {
                Block::Tool { call, complete, .. } if !complete => {
                    return Some(live_action(call));
                }
                Block::Assistant {
                    text,
                    thinking_complete,
                    complete,
                    ..
                } if running && !complete && !thinking_complete && text.is_empty() => {
                    return Some("Thinking".to_string());
                }
                _ => {}
            },
            WorkMember::AssistantThinking(idx) => {
                if let Block::Assistant {
                    text,
                    thinking_complete,
                    complete,
                    ..
                } = &state.blocks[*idx]
                    && running
                    && !complete
                    && !thinking_complete
                    && text.is_empty()
                {
                    return Some("Thinking".to_string());
                }
            }
            _ => {}
        }
    }
    if waiting {
        Some("Thinking".to_string())
    } else {
        None
    }
}

/// A run's summary line: settled counts, the live tail, failures apart.
fn run_summary(
    state: &TranscriptState,
    members: &[WorkMember],
    activity: RunActivity,
) -> (String, String, String) {
    let mut settled: Vec<&ToolCall> = Vec::new();
    let mut failed = 0usize;
    let mut background = 0usize;
    let mut thought = false;
    for member in members {
        match member {
            WorkMember::Block(idx) => match &state.blocks[*idx] {
                Block::Tool {
                    call,
                    complete,
                    is_error,
                    ..
                } => {
                    if *is_error {
                        failed += 1;
                    } else if *complete {
                        settled.push(call);
                    }
                }
                Block::RuntimeTask { .. } => background += 1,
                Block::Assistant { thinking, .. }
                    if thinking.as_ref().is_some_and(|t| !t.trim().is_empty()) =>
                {
                    thought = true;
                }
                _ => {}
            },
            WorkMember::AssistantThinking(_) | WorkMember::AnswerThinking => thought = true,
            WorkMember::AssistantText(_) => {}
        }
    }
    let live = run_live_tail(state, members, activity);
    let sole = if settled.is_empty() {
        None
    } else {
        let first = action_string(settled[0], ToolCompletion::Complete);
        match first {
            Some(action)
                if settled.iter().all(|c| {
                    action_string(c, ToolCompletion::Complete).as_deref() == Some(action.as_str())
                }) =>
            {
                Some(action)
            }
            _ => None,
        }
    };
    let mut phrases = match sole {
        Some(action) => vec![action],
        None => summary_phrases(&settled),
    };
    if background > 0 {
        phrases.push(format!(
            "started {background} background {}",
            if background == 1 { "task" } else { "tasks" }
        ));
    }
    let label = if !phrases.is_empty() {
        join_summary_phrases(&phrases)
    } else if live.is_none() && failed == 0 {
        if thought {
            "Thought".to_string()
        } else {
            "Used tools".to_string()
        }
    } else {
        String::new()
    };
    let live_out = live.map_or_else(String::new, |l| {
        if label.is_empty() {
            upper_first(&l)
        } else {
            lower_first(&l)
        }
    });
    let failed_out = if failed == 0 {
        String::new()
    } else if !label.is_empty() || !live_out.is_empty() {
        format!("{failed} failed")
    } else if failed == 1 {
        "1 call failed".to_string()
    } else {
        format!("{failed} calls failed")
    };
    (label, live_out, failed_out)
}

/// A failed call's row label: "Failed to search for markPaid …".
fn failed_tool_label(tl: &ToolLine) -> String {
    if tl.kind == "other" {
        return if tl.detail.is_empty() {
            "Tool call failed".to_string()
        } else {
            format!("Failed to use {}", tl.detail)
        };
    }
    let action = match tl.kind {
        "command" => "run a command",
        "read" => "read",
        "search" => "search",
        "list" => "list",
        "write" => "write",
        "edit" => "edit",
        "fetch" => "fetch",
        "delegate" => "delegate",
        _ => "use the tool",
    };
    if tl.detail.is_empty() {
        format!("Failed to {action}")
    } else {
        format!("Failed to {action} {}", tl.detail)
    }
}

/// Renders one tool row plus its expanded result.
fn tool_rows(state: &TranscriptState, block: &Block, rows: &mut Vec<TranscriptRow>) {
    let Block::Tool {
        call,
        output,
        stream,
        output_omitted,
        stream_omitted,
        is_error,
        complete,
        ..
    } = block
    else {
        return;
    };
    let tl = tool_line(
        call,
        if *complete {
            ToolCompletion::Complete
        } else {
            ToolCompletion::Running
        },
    );
    let key = format!("tool:{}", call.id);
    let has_result = output.is_some() || !stream.is_empty() || *output_omitted;
    let expanded = state.disclosure(&key, false);
    let mut r = row("tool", key.clone());
    if *is_error {
        r.text = failed_tool_label(&tl);
        r.detail = String::new();
    } else {
        r.text.clone_from(&tl.verb);
        r.detail.clone_from(&tl.detail);
    }
    r.icon = if *is_error && tl.kind != "fetch" {
        "alert"
    } else {
        tl.kind
    };
    r.live = !complete;
    r.error = *is_error;
    if has_result {
        r.toggle = key;
        r.expanded = expanded;
    }
    rows.push(r);
    if expanded && has_result {
        tool_result_rows(
            call,
            output.as_ref(),
            stream,
            ToolResultFlags {
                omitted: *output_omitted || *stream_omitted,
                is_error: *is_error,
            },
            rows,
        );
    }
}

fn tool_result_rows(
    call: &ToolCall,
    output: Option<&Value>,
    stream: &str,
    flags: ToolResultFlags,
    rows: &mut Vec<TranscriptRow>,
) {
    let mut r = row("result", format!("result:{}", call.id));
    r.error = flags.is_error;
    if flags.omitted && output.is_none() && stream.is_empty() {
        r.text = "Loading the saved result.".to_string();
        r.live = true;
        rows.push(r);
        return;
    }
    let text = match output {
        Some(value) => tool_output_text(value),
        None => stream.to_string(),
    };
    if looks_like_patch(&text) {
        r.kind = "diff";
        r.text.clone_from(&text);
        rows.push(r);
        for (j, run) in split_diff_runs(&text).into_iter().enumerate() {
            let mut rr = row("diffrun", format!("result:{}r{j}", call.id));
            rr.extra = run.kind.to_string();
            rr.text = run.text;
            rows.push(rr);
        }
        return;
    }
    r.kind = "code";
    r.extra = tool_result_language(call);
    r.text = text;
    rows.push(r);
}

fn image_row(block: &Block, source: &str, media: Option<&MediaRef>) -> TranscriptRow {
    let mut r = row("image", block.id());
    r.extra = media.map_or_else(|| source.to_string(), |m| format!("asset:{}", m.hash));
    r.text = "Loading image…".to_string();
    r
}

/// Emits prose rows, splitting GitHub-style tables into `tablerow`
/// rows (the native Markdown reader has no table support). A table is
/// a run of `|` lines whose second line is a `| --- |` separator;
/// cells are joined with `\t` in `text`, the header row carries
/// `extra = "header"`.
fn prose_rows(prose: &str, key_prefix: &str, rows: &mut Vec<TranscriptRow>) {
    let lines: Vec<&str> = prose.lines().collect();
    let mut start = 0;
    let mut seg = 0;
    let mut i = 0;
    while i < lines.len() {
        if is_table_start(&lines, i) {
            if i > start {
                push_prose_row(&lines[start..i], &format!("{key_prefix}s{seg}"), rows);
                seg += 1;
            }
            let mut j = i;
            while j < lines.len() && lines[j].trim_start().starts_with('|') {
                j += 1;
            }
            for (k, line) in lines[i..j].iter().enumerate() {
                if k == 1 {
                    continue; // separator line
                }
                let mut r = row("tablerow", format!("{key_prefix}t{seg}r{k}"));
                if k == 0 {
                    r.extra = "header".to_string();
                }
                r.text = table_cells(line).join("\t");
                rows.push(r);
            }
            seg += 1;
            start = j;
            i = j;
        } else {
            i += 1;
        }
    }
    if start < lines.len() {
        push_prose_row(&lines[start..], &format!("{key_prefix}s{seg}"), rows);
    }
}

fn push_prose_row(lines: &[&str], key: &str, rows: &mut Vec<TranscriptRow>) {
    let text = lines.join("\n");
    if text.trim().is_empty() {
        return;
    }
    let mut r = row("prose", key.to_string());
    r.text = text;
    rows.push(r);
}

fn is_table_start(lines: &[&str], i: usize) -> bool {
    if i + 1 >= lines.len() || !lines[i].trim_start().starts_with('|') {
        return false;
    }
    let sep = lines[i + 1].trim();
    sep.starts_with('|')
        && sep
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
        && sep.contains('-')
}

fn table_cells(line: &str) -> Vec<String> {
    let trimmed = line.trim().trim_matches('|');
    trimmed.split('|').map(|c| c.trim().to_string()).collect()
}

fn markdown_rows(text: &str, key_prefix: &str, rows: &mut Vec<TranscriptRow>) {
    for (i, part) in split_markdown(text).into_iter().enumerate() {
        match part {
            MarkdownPart::Prose(prose) => {
                prose_rows(&prose, &format!("{key_prefix}:p{i}"), rows);
            }
            MarkdownPart::Code { lang, code } => {
                if lang == "diff" || lang == "patch" {
                    let mut r = row("diff", format!("{key_prefix}:c{i}"));
                    r.extra = lang;
                    r.text.clone_from(&code);
                    rows.push(r);
                    for (j, run) in split_diff_runs(&code).into_iter().enumerate() {
                        let mut rr = row("diffrun", format!("{key_prefix}:c{i}r{j}"));
                        rr.extra = run.kind.to_string();
                        rr.text = run.text;
                        rows.push(rr);
                    }
                } else {
                    let mermaid = lang == "mermaid";
                    let mut r = row("code", format!("{key_prefix}:c{i}"));
                    r.extra = if mermaid {
                        "Mermaid diagram".to_string()
                    } else {
                        lang
                    };
                    r.text = code;
                    rows.push(r);
                    if mermaid {
                        let mut c = row("caption", format!("{key_prefix}:c{i}cap"));
                        c.text = "Diagrams can't be drawn on this platform yet. Copy the source to view it elsewhere."
                            .to_string();
                        rows.push(c);
                    }
                }
            }
            MarkdownPart::Image { alt, src } => {
                let mut r = row("image", format!("{key_prefix}:i{i}"));
                r.text = alt;
                r.extra = src;
                rows.push(r);
            }
        }
    }
}

fn files_row(
    state: &TranscriptState,
    group: &TurnGroup,
    diff: &koko_protocol::transcript::ThreadsDiffResult,
    rows: &mut Vec<TranscriptRow>,
) {
    if state.reverted_turns.contains(&group.turn_id) {
        return;
    }
    let key = format!("files:{}", group.turn_id);
    let expanded = state.disclosure(&key, true);
    let show_all = state.disclosure(&format!("files-all:{}", group.turn_id), false);
    let mut r = row("files", key.clone());
    r.text = format!(
        "Edited {} file{}",
        diff.files.len(),
        if diff.files.len() == 1 { "" } else { "s" }
    );
    r.meta = format!("+{} -{}", diff.total_additions(), diff.total_deletions());
    r.toggle = key;
    r.expanded = expanded;
    let is_last = state.blocks.iter().rev().find_map(|b| match b {
        Block::TurnEnd { turn_id, .. } => Some(turn_id.as_str()),
        _ => None,
    }) == Some(group.turn_id.as_str());
    if is_last {
        r.action_id = "undo".to_string();
    }
    if diff.files.len() > 5 && expanded {
        r.extra = if show_all {
            "Show less".to_string()
        } else {
            format!(
                "Show {} more file{}",
                diff.files.len() - 5,
                if diff.files.len() - 5 == 1 { "" } else { "s" }
            )
        };
    }
    rows.push(r);
    if expanded {
        let take = if show_all { diff.files.len() } else { 5 };
        for (i, f) in diff.files.iter().take(take).enumerate() {
            let mut fr = row("file", format!("file:{}:{i}", group.turn_id));
            fr.text.clone_from(&f.path);
            fr.meta = format!("+{} -{}", f.additions, f.deletions);
            fr.detail = format!("+{}", f.additions);
            fr.extra = format!("-{}", f.deletions);
            fr.toggle = format!("patch:{}:{}", group.turn_id, f.path);
            fr.expanded = state.disclosure(&fr.toggle, false);
            if fr.expanded {
                fr.detail_text = patch_text(state, &group.turn_id, &f.path);
            }
            rows.push(fr);
        }
    }
}

/// Inline patch text for one edited file (lazy per-file diff).
fn patch_text(state: &TranscriptState, turn_id: &str, path: &str) -> String {
    match state.patches.get(&format!("{turn_id}:{path}")) {
        Some(PatchState::Loaded(text)) => text.clone(),
        Some(PatchState::Failed) => "Unable to load this file's changes.".to_string(),
        _ => "Loading changes…".to_string(),
    }
}

fn marker_row(block: &Block, kind: &MarkerKind) -> TranscriptRow {
    let mut r = row("marker", block.id());
    match kind {
        MarkerKind::SessionCleared => {
            r.text = "New session".to_string();
            r.kind = "divider";
        }
        MarkerKind::SettingsChanged {
            provider,
            model,
            effort,
        } => {
            let mut text = provider.clone();
            if let Some(model) = model {
                text.push_str(" · ");
                text.push_str(model);
            }
            if let Some(effort) = effort {
                text.push_str(" · ");
                text.push_str(effort);
            }
            r.text = text;
            r.kind = "divider";
        }
        MarkerKind::Reverted { .. } => {
            r.text = "Reverted to before this turn".to_string();
            r.icon = "undo";
        }
        MarkerKind::Rotation {
            pending,
            used_tokens,
            window_tokens,
            ..
        } => {
            r.text = if *pending {
                "Refreshing context…".to_string()
            } else {
                match window_tokens {
                    Some(window) => {
                        format!("Context refreshed ({used_tokens} of {window} tokens)")
                    }
                    None => "Context refreshed".to_string(),
                }
            };
            r.live = *pending;
        }
        MarkerKind::History {
            from_machine_name,
            items,
            omitted,
            ..
        } => {
            r.text = format!("Earlier on {from_machine_name}");
            r.meta = format!("{} messages", items.len() + *omitted as usize);
        }
        MarkerKind::BrowserOpen { host, resolved } => {
            r.text = if *resolved {
                format!("Opened {host}")
            } else {
                format!("Open {host}?")
            };
            r.icon = "browser";
        }
        MarkerKind::OutsideRepoChanged { names } => {
            r.text = format!("Changed outside this repo: {}", names.join(", "));
            r.icon = "warning";
        }
        MarkerKind::PullRequest { link } => {
            r.kind = "pr";
            r.text = format!("{}/{} #{}", link.owner, link.repo, link.number);
            r.detail = format!("{}/{}", link.owner, link.repo);
            r.extra.clone_from(&link.url);
            r.meta = match link.reason.as_str() {
                "created" => "Opened".to_string(),
                "pushed" => "Pushed".to_string(),
                other => other.to_string(),
            };
            r.action_id = "open-pr".to_string();
            r.secondary_id = "pr-detail".to_string();
            r.action_params = link.number.to_string();
            r.icon = "pr";
        }
    }
    r
}

/// Static-fallback presentation for an HTML visual (the live
/// sandboxed surface is a platform capability; the picture +
/// open-in-browser fallback is always available).
#[derive(Debug, Clone, PartialEq)]
pub struct VisualPresentation {
    /// Display title.
    pub title: String,
    /// Status word (`Live visual` / `Static preview`).
    pub status: String,
    /// Render mode (`live` / `static`).
    pub mode: &'static str,
    /// Height cap in CSS px (0 = auto).
    pub height: u32,
    /// Whether "Open in browser" is offered.
    pub can_open_browser: bool,
}

/// Whether the shell can render a visual live, or only as a
/// static preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualSupport {
    /// Live rendering is available.
    Live,
    /// Static preview only.
    StaticOnly,
}

/// Presentation data for one visual.
#[must_use]
pub fn visual_presentation(visual: &HtmlVisual, support: VisualSupport) -> VisualPresentation {
    let live_supported = support == VisualSupport::Live;
    VisualPresentation {
        title: if visual.title.trim().is_empty() {
            "Visual".to_string()
        } else {
            visual.title.clone()
        },
        status: if live_supported {
            "Live visual".to_string()
        } else {
            "Static preview".to_string()
        },
        mode: if live_supported { "live" } else { "static" },
        height: visual.height,
        can_open_browser: true,
    }
}

fn visual_row(block: &Block, visual: &HtmlVisual) -> TranscriptRow {
    let presentation = visual_presentation(visual, VisualSupport::StaticOnly);
    let mut r = row("visual", block.id());
    r.text = presentation.title;
    r.detail = presentation.status;
    r.meta = if presentation.height > 0 {
        format!("{}px", presentation.height)
    } else {
        String::new()
    };
    r.extra = presentation.mode.to_string();
    r.action_id = "open-browser".to_string();
    r.action_params.clone_from(&visual.id);
    r.toggle.clone_from(&visual.id);
    r.icon = "visual";
    r
}

/// Pull-request presentation derived from `github.pr.detail`.
#[derive(Debug, Clone, PartialEq)]
pub struct PullRequestPresentation {
    /// PR number.
    pub number: u64,
    /// Display title.
    pub title: String,
    /// State word (`Open`/`Draft`/`Has conflicts`/`Merged`/`Closed`).
    pub state_word: String,
    /// Checks summary label.
    pub checks_label: String,
    /// Review summary label.
    pub review_label: String,
    /// `+adds -dels` (hyphen-minus).
    pub diffstat: String,
    /// Head branch.
    pub head: String,
    /// Base branch.
    pub base: String,
    /// `head → base` when both are known.
    pub branch_label: String,
    /// Whether merge is currently offered.
    pub can_merge: bool,
    /// Why merge is unavailable (empty when it is).
    pub merge_block_reason: String,
    /// Web URL.
    pub url: String,
}

fn pr_state_word(detail: &koko_protocol::surfaces::PullRequestDetail) -> String {
    match detail.state.to_lowercase().as_str() {
        "merged" => "Merged".to_string(),
        "closed" => "Closed".to_string(),
        "open" => {
            let merge_state = detail.merge_state_status.to_lowercase();
            if merge_state == "dirty" || merge_state == "conflicting" {
                "Has conflicts".to_string()
            } else if detail.draft {
                "Draft".to_string()
            } else {
                "Open".to_string()
            }
        }
        "" => "Open".to_string(),
        other => upper_first(other),
    }
}

fn pr_checks_label(detail: &koko_protocol::surfaces::PullRequestDetail) -> String {
    fn counts_label(passed: u64, failed: u64, pending: u64, total: u64) -> String {
        if total == 0 {
            return "No checks".to_string();
        }
        if failed > 0 {
            return format!("{failed} failing");
        }
        if pending > 0 {
            return format!("{pending} pending");
        }
        format!("{passed}/{total} checks passing")
    }
    match &detail.checks {
        Value::String(text) => match text.to_lowercase().as_str() {
            "success" | "passing" | "passed" => "Checks passing".to_string(),
            "failure" | "failing" | "failed" => "Checks failing".to_string(),
            "pending" | "running" => "Checks pending".to_string(),
            "" => "No checks".to_string(),
            _ => text.clone(),
        },
        Value::Object(map) => {
            let num = |keys: &[&str]| -> u64 {
                keys.iter()
                    .find_map(|k| map.get(*k).and_then(Value::as_u64))
                    .unwrap_or(0)
            };
            let passed = num(&["passed", "success", "successful", "succeeded"]);
            let failed = num(&["failed", "failure", "failures"]);
            let pending = num(&["pending", "running", "queued"]);
            let total = num(&["total"]).max(passed + failed + pending);
            if total > 0 {
                return counts_label(passed, failed, pending, total);
            }
            match map
                .get("state")
                .or_else(|| map.get("status"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_lowercase()
                .as_str()
            {
                "success" | "passing" => "Checks passing".to_string(),
                "failure" | "failing" => "Checks failing".to_string(),
                "pending" | "running" => "Checks pending".to_string(),
                _ => "No checks".to_string(),
            }
        }
        Value::Array(items) => {
            let mut passed = 0u64;
            let mut failed = 0u64;
            let mut pending = 0u64;
            for item in items {
                let word = item
                    .get("conclusion")
                    .or_else(|| item.get("status"))
                    .or_else(|| item.get("state"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_lowercase();
                match word.as_str() {
                    "success" | "passed" | "passing" => passed += 1,
                    "failure" | "failed" | "cancelled" | "canceled" | "timed_out" => failed += 1,
                    _ => pending += 1,
                }
            }
            counts_label(passed, failed, pending, items.len() as u64)
        }
        _ => "No checks".to_string(),
    }
}

fn pr_review_label(detail: &koko_protocol::surfaces::PullRequestDetail) -> String {
    match detail.review_decision.to_lowercase().as_str() {
        "approved" => "Approved".to_string(),
        "changes_requested" => "Changes requested".to_string(),
        "commented" => "Commented".to_string(),
        "dismissed" => "Review dismissed".to_string(),
        "review_required" | "needs_review" => "Needs review".to_string(),
        "" => {
            if detail.state.eq_ignore_ascii_case("open") {
                "Needs review".to_string()
            } else {
                String::new()
            }
        }
        other => upper_first(&other.replace('_', " ")),
    }
}

/// Presentation data for one pull request.
#[must_use]
pub fn pull_request_presentation(
    detail: &koko_protocol::surfaces::PullRequestDetail,
) -> PullRequestPresentation {
    let state_word = pr_state_word(detail);
    let merge_state = detail.merge_state_status.to_lowercase();
    let merge_block_reason = if state_word == "Merged" {
        "Already merged".to_string()
    } else if state_word == "Closed" {
        "Closed".to_string()
    } else if detail.draft {
        "Draft pull request".to_string()
    } else if merge_state == "dirty" || merge_state == "conflicting" {
        "Has conflicts".to_string()
    } else if merge_state == "blocked" {
        "Blocked by branch protection".to_string()
    } else if merge_state == "behind" {
        "Branch is behind base".to_string()
    } else {
        String::new()
    };
    PullRequestPresentation {
        number: detail.number,
        title: if detail.title.trim().is_empty() {
            format!("#{}", detail.number)
        } else {
            detail.title.clone()
        },
        state_word,
        checks_label: pr_checks_label(detail),
        review_label: pr_review_label(detail),
        diffstat: format!("+{} -{}", detail.additions, detail.deletions),
        head: detail.head.clone(),
        base: detail.base.clone(),
        branch_label: if !detail.head.is_empty() && !detail.base.is_empty() {
            format!("{} → {}", detail.head, detail.base)
        } else {
            String::new()
        },
        can_merge: merge_block_reason.is_empty(),
        merge_block_reason,
        url: detail.url.clone(),
    }
}

/// A transcript row for a fetched pull-request detail.
#[must_use]
pub fn pull_request_detail_row(
    detail: &koko_protocol::surfaces::PullRequestDetail,
) -> TranscriptRow {
    let p = pull_request_presentation(detail);
    let mut r = row("pr", format!("pr:{}", p.number));
    r.text.clone_from(&p.title);
    r.detail.clone_from(&p.state_word);
    r.meta.clone_from(&p.diffstat);
    r.extra.clone_from(&p.url);
    r.detail_text = [
        p.checks_label.clone(),
        p.review_label.clone(),
        p.branch_label.clone(),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    r.action_params = p.number.to_string();
    r.secondary_id = "open-pr".to_string();
    if p.can_merge {
        r.action_id = "merge".to_string();
    } else {
        r.tone = "neutral";
    }
    r.error = p.state_word == "Has conflicts" || p.checks_label.ends_with("failing");
    r.icon = "pr";
    r
}

/// One-line settled approval record text.
#[must_use]
pub fn approval_row_text(
    approval: &ApprovalRequest,
    decision: Option<&ApprovalDecision>,
    origin: ApprovalOrigin,
) -> String {
    let summary = if approval.summary.is_empty() {
        tool_line(
            &ToolCall {
                id: approval.tool_call_id.clone().unwrap_or_default(),
                name: approval.tool_name.clone(),
                input: approval.input.clone(),
                parent_id: None,
            },
            ToolCompletion::Complete,
        )
        .detail
    } else {
        approval.summary.clone()
    };
    match decision {
        Some(ApprovalDecision::AllowOnce) => {
            if origin == ApprovalOrigin::FullAccess {
                format!("Allowed {summary} (auto)")
            } else {
                format!("Allowed {summary}")
            }
        }
        Some(ApprovalDecision::AllowAlways) => format!("Always allowed {summary}"),
        Some(ApprovalDecision::Deny { .. }) => format!("Denied {summary}"),
        Some(ApprovalDecision::Submit { .. }) => format!("Answered: {summary}"),
        _ => format!("Waiting to approve {summary}"),
    }
}

/// Day key (YYYY-MM-DD) of an RFC 3339 timestamp.
#[must_use]
pub fn day_key(at: &str, utc_offset_min: i64) -> String {
    let Some(ms) = crate::sidebar::parse_rfc3339_ms(at) else {
        return String::new();
    };
    let days = (ms + utc_offset_min * 60_000).div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Date separator label: "Today · Wednesday, Dec 9, 2026".
#[must_use]
pub fn date_label(at: &str, now_ms: i64, utc_offset_min: i64) -> String {
    let Some(ms) = crate::sidebar::parse_rfc3339_ms(at) else {
        return String::new();
    };
    let shift = utc_offset_min * 60_000;
    let days = (ms + shift).div_euclid(86_400_000);
    let now_days = (now_ms + shift).div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let weekday = weekday_name(days);
    let month_name = month_name(month);
    let base = format!("{weekday}, {month_name} {day}, {year}");
    match now_days - days {
        0 => format!("Today · {base}"),
        1 => format!("Yesterday · {base}"),
        _ => base,
    }
}

/// Clock time "2:32 PM" from an RFC 3339 timestamp, at the local offset.
#[must_use]
pub fn clock_time(at: &str, utc_offset_min: i64) -> String {
    let Some(ms) = crate::sidebar::parse_rfc3339_ms(at) else {
        return String::new();
    };
    let local = (ms + utc_offset_min * 60_000).rem_euclid(86_400_000);
    let hour = local / 3_600_000;
    let minute = (local % 3_600_000) / 60_000;
    let suffix = if hour < 12 { "AM" } else { "PM" };
    let hour12 = (hour + 11) % 12 + 1;
    format!("{hour12}:{minute:02} {suffix}")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (
        year,
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

fn weekday_name(days: i64) -> &'static str {
    // 1970-01-01 was a Thursday.
    match (days + 4).rem_euclid(7) {
        0 => "Sunday",
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        _ => "Saturday",
    }
}

fn month_name(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koko_protocol::transcript::decode_entry;
    use serde_json::json;

    fn snapshot(entries: &[Value], last_seq: i64) -> koko_protocol::transcript::ThreadsGetResult {
        serde_json::from_value(json!({
            "thread": {"id": "t1", "last_seq": last_seq},
            "transcript": entries,
            "next_before_seq": 3,
            "as_of_seq": last_seq,
        }))
        .unwrap()
    }

    #[test]
    fn approval_row_text_marks_full_access_origin() {
        let approval = ApprovalRequest {
            summary: "run the tests".to_string(),
            ..Default::default()
        };
        assert_eq!(
            approval_row_text(
                &approval,
                Some(&ApprovalDecision::AllowOnce),
                ApprovalOrigin::FullAccess,
            ),
            "Allowed run the tests (auto)"
        );
        assert_eq!(
            approval_row_text(
                &approval,
                Some(&ApprovalDecision::AllowOnce),
                ApprovalOrigin::Manual,
            ),
            "Allowed run the tests"
        );
    }

    #[test]
    fn seed_and_group_settled_turn() {
        let snap = snapshot(
            &[
                json!({"role": "user", "id": "m1", "turn_id": "turn1", "seq": 1,
                       "message": {"parts": [{"type": "text", "text": "hi"}]},
                       "at": "2026-12-09T06:00:00Z"}),
                json!({"role": "assistant", "id": "a1", "turn_id": "turn1", "seq": 2,
                       "segment": 0, "text": "working on it", "complete": true,
                       "at": "2026-12-09T06:00:01Z"}),
                json!({"role": "tool_call", "turn_id": "turn1", "seq": 3,
                       "call": {"id": "c1", "name": "Read", "input": {"file_path": "/a/b/c.rs"}},
                       "output": "contents", "is_error": false, "complete": true,
                       "at": "2026-12-09T06:00:02Z"}),
                json!({"role": "assistant", "id": "a2", "turn_id": "turn1", "seq": 4,
                       "segment": 0, "text": "done **now**", "thinking": "hmm",
                       "complete": true, "at": "2026-12-09T06:00:03Z"}),
                json!({"role": "turn_summary", "turn_id": "turn1", "seq": 5,
                       "stop_reason": "completed", "usage": {}, "duration_ms": 4200,
                       "terminal_message_id": "a2", "at": "2026-12-09T06:00:04Z"}),
            ],
            5,
        );
        let mut state = TranscriptState::new("t1");
        state.seed(&snap);
        assert_eq!(state.blocks.len(), 5);
        let groups = group_turns(&state.blocks);
        assert_eq!(groups.len(), 1);
        let group = &groups[0];
        assert!(!group.running);
        let answer = group.answer.as_ref().unwrap();
        assert_eq!(answer.text, "done **now**");
        assert_eq!(answer.thinking.as_deref(), Some("hmm"));
        // Work holds the interim prose + tool, not the answer.
        assert_eq!(group.work.len(), 2);

        let ctx = RowContext {
            now_ms: crate::sidebar::parse_rfc3339_ms("2026-12-09T06:05:00Z").unwrap(),
            utc_offset_min: 0,
            provider_label: "Claude Code".to_string(),
            machine: None,
            pending: Vec::new(),
            thread_is_subagent: false,
            selected_thread_id: "t1".to_string(),
        };
        let rows = build_rows(&state, &ctx);
        let kinds: Vec<&str> = rows.iter().map(|r| r.kind).collect();
        assert_eq!(
            kinds,
            [
                "earlier",
                "date",
                "user",
                "userfooter",
                "work",
                "prose",
                "footer",
                "spacer"
            ]
        );
        assert_eq!(rows[0].text, "Scroll up for earlier messages");
        assert_eq!(rows[4].text, "Worked for 4s");
        assert_eq!(rows[1].text, "Today · Wednesday, Dec 9, 2026");
        let footer = &rows[3];
        assert_eq!(footer.text, "hi");
        assert_eq!(footer.meta, "6:00 AM");
        assert!(footer.hover_only && footer.can_copy && footer.can_save);
        assert_eq!(footer.action_id, "copy");
        assert_eq!(footer.secondary_id, "save-note");
    }

    #[test]
    fn work_runs_fold_into_summary_rows() {
        let snap = snapshot(
            &[
                json!({"role": "user", "id": "m1", "turn_id": "turn1", "seq": 1,
                       "message": {"parts": [{"type": "text", "text": "fix it"}]},
                       "at": "2026-12-09T06:00:00Z"}),
                json!({"role": "tool_call", "turn_id": "turn1", "seq": 2,
                       "call": {"id": "c1", "name": "Edit",
                                "input": {"file_path": "/a/reserve.ts"}},
                       "output": "ok", "is_error": false, "complete": true,
                       "at": "2026-12-09T06:00:01Z"}),
                json!({"role": "tool_call", "turn_id": "turn1", "seq": 3,
                       "call": {"id": "c2", "name": "Bash",
                                "input": {"command": "bun test"}},
                       "output": "pass", "is_error": false, "complete": true,
                       "at": "2026-12-09T06:00:02Z"}),
                json!({"role": "tool_call", "turn_id": "turn1", "seq": 4,
                       "call": {"id": "c3", "name": "Grep",
                                "input": {"pattern": "markPaid", "path": "src/checkout"}},
                       "output": "boom", "is_error": true, "complete": true,
                       "at": "2026-12-09T06:00:03Z"}),
                json!({"role": "assistant", "id": "a2", "turn_id": "turn1", "seq": 5,
                       "segment": 0, "text": "done", "complete": true,
                       "at": "2026-12-09T06:00:04Z"}),
                json!({"role": "turn_summary", "turn_id": "turn1", "seq": 6,
                       "stop_reason": "completed", "usage": {}, "duration_ms": 9000,
                       "terminal_message_id": "a2", "at": "2026-12-09T06:00:05Z"}),
            ],
            6,
        );
        let mut state = TranscriptState::new("t1");
        state.seed(&snap);
        let ctx = RowContext {
            now_ms: crate::sidebar::parse_rfc3339_ms("2026-12-09T06:05:00Z").unwrap(),
            utc_offset_min: 0,
            provider_label: "Claude Code".to_string(),
            machine: None,
            pending: Vec::new(),
            thread_is_subagent: false,
            selected_thread_id: "t1".to_string(),
        };
        state.toggle_disclosure("work:turn1", DisclosureDefault::Closed);
        let rows = build_rows(&state, &ctx);
        let run = rows.iter().find(|r| r.kind == "run").unwrap();
        assert_eq!(run.text, "Edited 1 file · ran 1 command");
        assert_eq!(run.meta, "1 failed");
        assert!(!rows.iter().any(|r| r.kind == "tool"));
        state.toggle_disclosure(&run.key.clone(), DisclosureDefault::Closed);
        let rows = build_rows(&state, &ctx);
        let tools: Vec<&TranscriptRow> = rows.iter().filter(|r| r.kind == "tool").collect();
        assert_eq!(tools.len(), 3);
        assert!(tools.iter().all(|r| r.indent));
        assert_eq!(
            tools[2].text,
            "Failed to search for markPaid in src/checkout"
        );
        assert_eq!(tools[2].icon, "alert");
    }

    #[test]
    fn fold_deltas_and_reconcile() {
        let mut state = TranscriptState::new("t1");
        state.seed(&snapshot(&[], 0));
        let mut ev = |seq, kind: Value| {
            let event = koko_protocol::transcript::decode_event(&kind);
            state.apply_event(seq, Some("turn1"), "2026-12-09T06:00:00Z", &event)
        };
        assert!(ev(
            1,
            json!({"kind": "turn_started", "message_id": "m1",
            "message": {"parts": [{"type": "text", "text": "go"}]}})
        ));
        assert!(ev(
            2,
            json!({"kind": "assistant_text_delta", "message_id": "a1", "delta": "Hel"})
        ));
        assert!(ev(
            3,
            json!({"kind": "assistant_text_delta", "message_id": "a1", "delta": "lo"})
        ));
        // Duplicate seq is a no-op.
        assert!(!ev(
            3,
            json!({"kind": "assistant_text_delta", "message_id": "a1", "delta": "x"})
        ));
        assert!(ev(
            4,
            json!({"kind": "tool_call_started",
            "call": {"id": "c1", "name": "Bash", "input": {"command": "ls"}}})
        ));
        // Text after a tool opens a new segment.
        assert!(ev(
            5,
            json!({"kind": "assistant_text_delta", "message_id": "a1", "delta": " world"})
        ));
        assert!(ev(
            6,
            json!({"kind": "assistant_message_completed", "message_id": "a1",
            "text": "Hello world!", "thinking": null})
        ));
        assert!(ev(
            7,
            json!({"kind": "turn_completed", "stop_reason": "completed",
            "usage": {}, "duration_ms": 1000, "terminal_message_id": "a1"})
        ));
        let groups = group_turns(&state.blocks);
        assert_eq!(groups[0].answer.as_ref().unwrap().text, "Hello world!");
    }

    #[test]
    fn markdown_split_and_diff() {
        let parts = split_markdown("intro\n\n```rust\nfn main() {}\n```\n\n![cat](cat.png)\n\nend");
        assert_eq!(parts.len(), 4);
        assert!(matches!(&parts[1], MarkdownPart::Code { lang, .. } if lang == "rust"));
        assert!(matches!(&parts[2], MarkdownPart::Image { src, .. } if src == "cat.png"));
        let runs = split_diff_runs("@@ -1 +1 @@\n-old\n+new\n ctx");
        assert_eq!(runs.len(), 4);
        assert_eq!(runs[1].kind, "removed");
        assert!(looks_like_patch("--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b"));
        // Tables split into tablerow rows around prose.
        let mut rows = Vec::new();
        markdown_rows(
            "before\n\n| A | B |\n| --- | --- |\n| `x` | 1 |\n\nafter",
            "k",
            &mut rows,
        );
        let kinds: Vec<&str> = rows.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, ["prose", "tablerow", "tablerow", "prose"]);
        assert_eq!(rows[1].extra, "header");
        assert_eq!(rows[1].text, "A\tB");
        assert_eq!(rows[2].text, "`x`\t1");
        assert_eq!(clock_time("2026-12-08T03:00:00Z", 0), "3:00 AM");
        assert_eq!(clock_time("2026-12-08T15:04:00Z", 0), "3:04 PM");
        assert_eq!(clock_time("2026-12-09T02:13:00Z", 420), "9:13 AM");
        assert_eq!(day_key("2026-12-08T20:30:00Z", 420), "2026-12-09");
    }

    #[test]
    fn tool_lines_and_failure_card() {
        let read = ToolCall {
            id: "1".into(),
            name: "Read".into(),
            input: json!({"file_path": "/home/x/src/main.rs"}),
            parent_id: None,
        };
        let tl = tool_line(&read, ToolCompletion::Complete);
        assert_eq!(tl.verb, "Read");
        assert_eq!(tl.detail, "…/src/main.rs");
        let grep = ToolCall {
            id: "2".into(),
            name: "Grep".into(),
            input: json!({"pattern": "todo", "path": "src"}),
            parent_id: None,
        };
        assert_eq!(
            tool_line(&grep, ToolCompletion::Running).detail,
            "for todo in src"
        );

        let problem: Problem = serde_json::from_value(json!({
            "kind": "tool_missing", "subject": "claude", "detail": "spawn claude ENOENT"
        }))
        .unwrap();
        let card = failure_card(Some(&problem), "err", "Claude Code", None);
        assert_eq!(card.title, "Install Claude Code to send your message");
        assert_eq!(
            card.body,
            "Claude Code isn't installed on this computer, or Koko can't find it."
        );
        assert_eq!(card.primary.unwrap().label, "Install Claude Code");
        assert_eq!(card.tone, "info");
        let bare = failure_card(None, "boom", "Claude Code", None);
        assert_eq!(bare.title, "Couldn't finish this reply");
        assert!(bare.primary.is_none());
        assert_eq!(bare.tone, "danger");

        // A daemon problem with its own title and hint (ACP session
        // reopen failure) renders both verbatim.
        let reopen: Problem = serde_json::from_value(json!({
            "kind": "internal", "subject": "acp",
            "title": "Echo couldn't reopen this conversation",
            "hint": "Try again, or start a new thread if it keeps happening.",
            "detail": "session/load echo-session-1: method not found: session/load"
        }))
        .unwrap();
        let card = failure_card(Some(&reopen), "err", "Echo", None);
        assert_eq!(card.title, "Echo couldn't reopen this conversation");
        assert_eq!(
            card.body,
            "Try again, or start a new thread if it keeps happening."
        );
    }

    fn test_ctx() -> RowContext {
        RowContext {
            now_ms: crate::sidebar::parse_rfc3339_ms("2026-12-09T06:05:00Z").unwrap(),
            utc_offset_min: 0,
            provider_label: "Claude Code".to_string(),
            machine: None,
            pending: Vec::new(),
            thread_is_subagent: false,
            selected_thread_id: "t1".to_string(),
        }
    }

    #[test]
    fn earlier_row_loading_and_error_states() {
        let mut state = TranscriptState::new("t1");
        state.seed(&snapshot(
            &[
                json!({"role": "user", "id": "m1", "turn_id": "turn1", "seq": 4,
                       "message": {"parts": [{"type": "text", "text": "hi"}]},
                       "at": "2026-12-09T06:00:00Z"}),
            ],
            4,
        ));
        state.note_page_started(3);
        let rows = build_rows(&state, &test_ctx());
        assert_eq!(rows[0].kind, "earlier");
        assert_eq!(rows[0].text, "Loading earlier messages…");
        assert!(rows[0].live);
        state.note_page_failed(3, "Network down");
        let rows = build_rows(&state, &test_ctx());
        assert_eq!(rows[0].text, "Network down");
        assert!(rows[0].error);
        assert_eq!(rows[0].action_id, "retry-earlier");
        assert_eq!(rows[0].extra, "Retry");
    }

    #[test]
    fn subagent_prompt_clamp_toggles() {
        let prompt = (1..=8)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let snap = snapshot(
            &[
                json!({"role": "user", "id": "m1", "turn_id": "turn1", "seq": 1,
                       "message": {"parts": [{"type": "text", "text": prompt}]},
                       "at": "2026-12-09T06:00:00Z"}),
            ],
            1,
        );
        let mut state = TranscriptState::new("t1");
        state.seed(&snap);
        let mut ctx = test_ctx();
        ctx.thread_is_subagent = true;
        let rows = build_rows(&state, &ctx);
        let user = rows.iter().find(|r| r.kind == "user").unwrap();
        assert!(user.clamped);
        assert_eq!(user.text.lines().count(), 6);
        let toggle = rows.iter().find(|r| r.kind == "prompttoggle").unwrap();
        assert_eq!(toggle.text, "Show full prompt");
        assert_eq!(toggle.toggle, "prompt:2026-12-09T06:00:00Z");
        state.toggle_disclosure(&toggle.toggle.clone(), DisclosureDefault::Closed);
        let rows = build_rows(&state, &ctx);
        let user = rows.iter().find(|r| r.kind == "user").unwrap();
        assert!(!user.clamped);
        assert_eq!(user.text.lines().count(), 8);
        let toggle = rows.iter().find(|r| r.kind == "prompttoggle").unwrap();
        assert_eq!(toggle.text, "Show less");
        // Non-subagent threads never clamp.
        let rows = build_rows(&state, &test_ctx());
        assert!(!rows.iter().any(|r| r.kind == "prompttoggle"));
    }

    #[test]
    fn launch_groups_fold_consecutive_launches() {
        let snap = snapshot(
            &[
                json!({"role": "user", "id": "m1", "turn_id": "turn1", "seq": 1,
                       "message": {"parts": [{"type": "text", "text": "go"}]},
                       "at": "2026-12-09T06:00:00Z"}),
                json!({"role": "tool_call", "turn_id": "turn1", "seq": 2,
                       "call": {"id": "c1", "name": "Task",
                                "input": {"description": "Search the repo", "provider": "codex"}},
                       "output": "done", "is_error": false, "complete": true,
                       "at": "2026-12-09T06:00:01Z"}),
                json!({"role": "assistant", "id": "a1", "turn_id": "turn1", "seq": 3,
                       "segment": 0, "text": "", "thinking": "planning", "complete": true,
                       "at": "2026-12-09T06:00:02Z"}),
                json!({"role": "tool_call", "turn_id": "turn1", "seq": 4,
                       "call": {"id": "c2", "name": "Task",
                                "input": {"description": "Write tests"}},
                       "output": "done", "is_error": false, "complete": true,
                       "at": "2026-12-09T06:00:03Z"}),
                json!({"role": "tool_call", "turn_id": "turn1", "seq": 5,
                       "call": {"id": "c3", "name": "koko_agent_delegate",
                                "input": {"description": "Review", "provider": "claude-code"}},
                       "output": "done", "is_error": false, "complete": true,
                       "at": "2026-12-09T06:00:04Z"}),
                json!({"role": "tool_call", "turn_id": "turn1", "seq": 6,
                       "call": {"id": "c4", "name": "koko_agent_delegate",
                                "input": {"description": "Verify"}},
                       "output": "boom", "is_error": true, "complete": true,
                       "at": "2026-12-09T06:00:05Z"}),
                json!({"role": "assistant", "id": "a2", "turn_id": "turn1", "seq": 7,
                       "segment": 0, "text": "done", "complete": true,
                       "at": "2026-12-09T06:00:06Z"}),
                json!({"role": "turn_summary", "turn_id": "turn1", "seq": 8,
                       "stop_reason": "completed", "usage": {}, "duration_ms": 9000,
                       "terminal_message_id": "a2", "at": "2026-12-09T06:00:07Z"}),
            ],
            8,
        );
        let mut state = TranscriptState::new("t1");
        state.seed(&snap);
        state.toggle_disclosure("work:turn1", DisclosureDefault::Closed);
        let rows = build_rows(&state, &test_ctx());
        let groups: Vec<&TranscriptRow> = rows.iter().filter(|r| r.kind == "launchgroup").collect();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].text, "2 subagents");
        assert_eq!(groups[0].key, "subagents:tool:c1");
        assert_eq!(groups[0].detail, "2 done");
        assert!(!groups[0].expanded);
        assert_eq!(groups[1].text, "2 delegated agents");
        assert_eq!(groups[1].key, "delegations:tool:c3");
        assert_eq!(groups[1].detail, "1 done · 1 failed");
        assert!(groups[1].expanded); // failed opens by default
        // Held thinking renders above the subagent group.
        let thinking_at = rows.iter().position(|r| r.kind == "thinking").unwrap();
        let group_at = rows.iter().position(|r| r.kind == "launchgroup").unwrap();
        assert!(thinking_at < group_at);
        let members: Vec<&TranscriptRow> =
            rows.iter().filter(|r| r.kind == "launchmember").collect();
        assert_eq!(members.len(), 2); // only the open delegation group
        assert_eq!(members[0].text, "Review");
        assert_eq!(members[0].meta, "claude-code");
        assert!(members.iter().all(|r| r.indent && r.depth == 1));
        assert_eq!(members[1].detail, "Failed");
        // Explicit disclosure opens the subagent group too.
        state.toggle_disclosure("subagents:tool:c1", DisclosureDefault::Closed);
        let rows = build_rows(&state, &test_ctx());
        let members: Vec<&TranscriptRow> =
            rows.iter().filter(|r| r.kind == "launchmember").collect();
        assert_eq!(members.len(), 4);
        assert_eq!(members[0].text, "Search the repo");
        assert_eq!(members[0].meta, "codex");
    }

    #[test]
    fn pull_request_and_visual_presentation() {
        let detail: koko_protocol::surfaces::PullRequestDetail = serde_json::from_value(json!({
            "number": 42, "title": "Fix checkout", "state": "open", "draft": false,
            "head": "fix/checkout", "base": "main", "additions": 10, "deletions": 3,
            "merge_state_status": "dirty", "review_decision": "changes_requested",
            "checks": {"passed": 3, "failed": 1, "pending": 0, "total": 4},
            "url": "https://example.test/pr/42"
        }))
        .unwrap();
        let p = pull_request_presentation(&detail);
        assert_eq!(p.state_word, "Has conflicts");
        assert_eq!(p.checks_label, "1 failing");
        assert_eq!(p.review_label, "Changes requested");
        assert_eq!(p.diffstat, "+10 -3");
        assert_eq!(p.branch_label, "fix/checkout → main");
        assert!(!p.can_merge);
        assert_eq!(p.merge_block_reason, "Has conflicts");
        let r = pull_request_detail_row(&detail);
        assert_eq!(r.kind, "pr");
        assert_eq!(r.action_params, "42");
        assert_eq!(r.action_id, "");

        let visual = HtmlVisual {
            id: "v1".to_string(),
            title: String::new(),
            height: 320,
        };
        let vp = visual_presentation(&visual, VisualSupport::StaticOnly);
        assert_eq!(vp.title, "Visual");
        assert_eq!(vp.status, "Static preview");
        assert_eq!(vp.mode, "static");
        assert!(vp.can_open_browser);
    }

    #[test]
    fn unknown_entry_decodes_tolerantly() {
        let entry = decode_entry(&json!({"role": "future_thing", "seq": 9, "turn_id": "t"}));
        assert!(matches!(entry, TranscriptEntry::Unknown { .. }));
        assert_eq!(entry.seq(), 9);
    }

    #[test]
    fn export_markdown_names_turns_and_tools() {
        let mut state = TranscriptState::new("t1");
        state.blocks = vec![
            Block::User {
                id: "u1".into(),
                turn_id: "turn-1".into(),
                seq: 1,
                at: String::new(),
                message: UserMessage {
                    parts: vec![ContentPart::Text {
                        text: "Fix it".into(),
                    }],
                },
            },
            Block::Assistant {
                id: "a1".into(),
                segment: 0,
                turn_id: "turn-1".into(),
                seq: 2,
                at: String::new(),
                text: "Done.".into(),
                thinking: Some("secret reasoning".into()),
                thinking_complete: true,
                complete: true,
            },
        ];
        let md = export_markdown(&state, "Fix the test");
        assert_eq!(
            md,
            "# Fix the test\n\n## You\n\nFix it\n\n## Assistant\n\nDone.\n"
        );
        assert!(!md.contains("secret reasoning"));
    }
}
