//! Transcript state fold: seeding, paging, live-event application, and disclosure toggles.
//! Split from `transcript.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::entry::entry_to_block;
use super::tool_line::SegmentKind;
use super::{
    ApprovalDecision, Block, DisclosureDefault, HashMap, MarkerKind, StopReason, TranscriptEvent,
    TranscriptState, Usage,
};

/// Whether two wire ids name the same thing: padding is not
/// part of an identity, and a blank id names nothing, so it
/// never matches — not even another blank.
fn same_id(a: &str, b: &str) -> bool {
    !a.trim().is_empty() && a.trim() == b.trim()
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
        // One row per identified block, as in
        // `prepend_page`: a snapshot listing a block twice
        // (padded copy included) still shows it once, the
        // later copy winning. Blank-id blocks have no
        // identity to collapse on and always list.
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut blocks: Vec<Block> = snapshot
            .transcript
            .iter()
            .filter_map(entry_to_block)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .filter(|block| !block.has_identity() || seen.insert(block.id()))
            .collect();
        blocks.reverse();
        self.blocks = blocks;
        // Equal seqs tie-break by block id, matching
        // `prepend_page`, so the same set orders the same
        // however it was paged in.
        self.blocks
            .sort_by(|a, b| a.seq().cmp(&b.seq()).then_with(|| a.id().cmp(&b.id())));
        // A last_seq past i64::MAX arrives as a u64 JSON
        // number; saturate instead of reading it as 0 (which
        // would rewind the paging cursor to the beginning).
        self.last_seq = snapshot.thread.get("last_seq").map_or(0, |value| {
            value
                .as_i64()
                .or_else(|| value.as_u64().map(|n| i64::try_from(n).unwrap_or(i64::MAX)))
                .unwrap_or(0)
        });
        if let Some(as_of) = snapshot.as_of_seq {
            self.last_seq = self.last_seq.max(as_of);
        }
        self.next_before_seq = snapshot.next_before_seq;
        self.through_seq = self.last_seq;
        // A snapshot listing one request twice (padded copy
        // included) still asks once; a blank id can never be
        // answered or resolved, so it is not pending.
        self.pending_approvals.clear();
        for approval in &snapshot.pending_approvals {
            if !approval.id.trim().is_empty()
                && !self
                    .pending_approvals
                    .iter()
                    .any(|kept| same_id(&kept.id, &approval.id))
            {
                self.pending_approvals.push(approval.clone());
            }
        }
        self.pending_questions.clear();
        for request in &snapshot.pending_questions {
            if !request.id.trim().is_empty()
                && !self
                    .pending_questions
                    .iter()
                    .any(|kept| same_id(&kept.id, &request.id))
            {
                self.pending_questions.push(request.clone());
            }
        }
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
        // A blank identity names no block, so it cannot
        // dedupe: blank-id blocks always list (like hashless
        // commits in the git-log fold), never collapse into
        // whichever copy merged last.
        let mut merged: HashMap<String, Block> = HashMap::new();
        let mut anonymous: Vec<Block> = Vec::new();
        for block in page_blocks {
            if block.has_identity() {
                merged.insert(block.id(), block);
            } else {
                anonymous.push(block);
            }
        }
        for block in std::mem::take(&mut self.blocks) {
            if !block.has_identity() {
                anonymous.push(block);
                continue;
            }
            match merged.get(&block.id()) {
                Some(page_block) if page_block.seq() < block.seq() => {}
                _ => {
                    merged.insert(block.id(), block);
                }
            }
        }
        let mut blocks: Vec<Block> = merged.into_values().chain(anonymous).collect();
        // Equal seqs tie-break by block id: identified
        // blocks arrive via a hash map, so seq alone would
        // order them by hash iteration.
        blocks.sort_by(|a, b| a.seq().cmp(&b.seq()).then_with(|| a.id().cmp(&b.id())));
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
                    Block::RuntimeTask { task: t, .. } if same_id(&t.id, &task.id) => Some(t),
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
                if !approval.id.trim().is_empty()
                    && !self
                        .pending_approvals
                        .iter()
                        .any(|a| same_id(&a.id, &approval.id))
                {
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
                self.pending_approvals
                    .retain(|a| !same_id(&a.id, approval_id));
                for block in self.blocks.iter_mut().rev() {
                    if let Block::Approval {
                        approval,
                        decision: slot,
                        answered_by: by_slot,
                        ..
                    } = block
                        && same_id(&approval.id, approval_id)
                    {
                        slot.clone_from(decision);
                        by_slot.clone_from(answered_by);
                        break;
                    }
                }
            }
            TranscriptEvent::AsyncQuestionsRequested { request } => {
                if !request.id.trim().is_empty()
                    && !self
                        .pending_questions
                        .iter()
                        .any(|q| same_id(&q.id, &request.id))
                {
                    self.pending_questions.push(request.clone());
                }
            }
            TranscriptEvent::AsyncQuestionsAnswered { request_id, .. } => {
                self.pending_questions
                    .retain(|q| !same_id(&q.id, request_id));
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
                // Canonical spelling; a blank target names
                // no turn and hides no files card.
                let to_turn_id = to_turn_id.trim();
                if !to_turn_id.is_empty() {
                    self.reverted_turns.insert(to_turn_id.to_string());
                }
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
            Block::Tool { call, .. } => same_id(&call.id, tool_call_id),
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
                    .map_or(0, |s| s.saturating_add(1));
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
        // Final thinking lands exactly once, on the first
        // segment, replacing streamed fragments: copying it
        // onto every segment would multiply it when the
        // segments join into the grouped answer.
        let mut thinking_placed = false;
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
                if let Some(final_thinking) = thinking {
                    *seg_thinking = if thinking_placed {
                        None
                    } else {
                        thinking_placed = true;
                        Some(final_thinking.to_string())
                    };
                }
                *thinking_complete = true;
                *complete = true;
            }
        }
        // A thinking-only completion (no streamed segments, no
        // text) still owns a segment, or the thinking is lost.
        let thinking_only = remaining.is_empty()
            && last_segment.is_none()
            && thinking.is_some_and(|t| !t.is_empty());
        if !remaining.is_empty() || thinking_only {
            let segment = last_segment.map_or(0, |s| s.saturating_add(1));
            // If segments were rewritten empty above, put the whole
            // remaining text on a fresh trailing segment.
            self.blocks.push(Block::Assistant {
                id: message_id.to_string(),
                segment,
                turn_id: turn.to_string(),
                seq,
                at: at.to_string(),
                text: remaining,
                thinking: if thinking_placed {
                    None
                } else {
                    thinking.map(str::to_string)
                },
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
    pub fn disclosure(&self, key: &str, default: DisclosureDefault) -> bool {
        self.disclosures
            .get(key)
            .copied()
            .unwrap_or_else(|| default.is_open())
    }

    /// Toggles a disclosure.
    pub fn toggle_disclosure(&mut self, key: &str, default: DisclosureDefault) {
        let next = !self.disclosure(key, default);
        self.disclosures.insert(key.to_string(), next);
    }
}
