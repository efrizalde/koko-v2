//! View-row derivation: turn, prompt, pending, settlement, and thinking rows, plus Markdown export.
//! Split from `transcript.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::dates::{clock_duration, clock_time, date_label, day_key};
use super::detail_rows::{files_row, image_row, markdown_rows, marker_row, tool_rows};
use super::entry::{system_row_text, user_attachments, user_images, user_text};
use super::failure::failure_card;
use super::presentation::visual_row;
use super::tool_line::{ThinkingState, TurnActivity};
use super::turns::{TurnGroup, group_turns};
use super::work::emit_work_chunks;
use super::{
    ApprovalDecision, ApprovalOrigin, Block, ContentPart, DisclosureDefault, NoticeLevel,
    StopReason, TranscriptState, UserMessage,
};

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

pub(super) fn row(kind: &'static str, key: String) -> TranscriptRow {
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
            r.expanded = state.disclosure(&key, DisclosureDefault::Closed);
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
        let expanded = state.disclosure(&key, DisclosureDefault::Closed);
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
    // Saturating: a corrupt clock at either i64 extreme
    // must not overflow against a real activity time.
    let silent_ms = ctx.now_ms.saturating_sub(last_activity);
    let mut r = row("work", format!("work:{}", group.turn_id));
    r.text = format!(
        "Working for {}",
        clock_duration(ctx.now_ms.saturating_sub(started))
    );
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
    let expanded = state.disclosure(&clamp_key, DisclosureDefault::Closed);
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
    // The hover footer (time, Copy, Save to note) rides on the
    // bubble row: in the reference it overlays the gap under the
    // bubble and takes no layout height of its own, so a separate
    // row would add a full footer pitch to every turn.
    let copy_text = user_copy_text(message);
    let can_copy = !copy_text.trim().is_empty();
    r.detail_text = copy_text;
    r.meta = clock_time(at, ctx.utc_offset_min);
    r.can_copy = can_copy;
    r.can_save = can_copy;
    if can_copy {
        r.action_id = "copy".to_string();
        r.extra = "Copy".to_string();
        r.secondary_id = "save-note".to_string();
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
            r.expanded = state.disclosure(&r.toggle, DisclosureDefault::Closed);
            r.error = true;
            rows.push(r);
        } else if *stop_reason == StopReason::Interrupted {
            let mut r = row("stopped", format!("stopped:{}", group.turn_id));
            r.text = "Stopped.".to_string();
            rows.push(r);
        }
        // Edited files.
        if let Some(diff_state) = state.diffs.get(group.turn_id.trim()).or_else(|| {
            state.diffs.iter().find_map(|(turn_id, diff)| {
                (turn_id.trim() == group.turn_id.trim()).then_some(diff)
            })
        }) && let Some(diff) = &diff_state.diff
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

pub(super) fn thinking_row(
    state: &TranscriptState,
    message_id: &str,
    thinking: &str,
    thinking_state: ThinkingState,
) -> TranscriptRow {
    let live = thinking_state == ThinkingState::Live;
    let key = format!("thinking:{message_id}");
    let expanded = state.disclosure(&key, DisclosureDefault::Closed);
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

pub(super) fn work_block_rows(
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
            r.error = task.is_failed();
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
