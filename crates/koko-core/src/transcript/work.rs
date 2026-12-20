//! Work-area members, chunks, launch groups, and their row emission.
//! Split from `transcript.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::detail_rows::{markdown_rows, tool_result_rows};
use super::rows::{RowContext, TranscriptRow, row, thinking_row, work_block_rows};
use super::summary::{cut, run_summary};
use super::tool_line::{
    RunActivity, ThinkingState, ToolCompletion, ToolResultFlags, TurnActivity, input_string,
    leaf_name, normalized, tool_line,
};
use super::turns::TurnGroup;
use super::{Block, DisclosureDefault, TranscriptState};

/// One piece of a turn's work area: a block, or one half of an
/// assistant block (reasoning joins a run; narration stands alone).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum WorkMember {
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
        Block::RuntimeTask { task, .. } if task.kind.trim().eq_ignore_ascii_case("agent") => {
            Some(LaunchKind::Subagents)
        }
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
                return match status.trim().to_lowercase().as_str() {
                    "failed" | "error" => "failed",
                    "stopped" | "cancelled" | "canceled" | "interrupted" => "stopped",
                    "completed" | "done" | "complete" => "done",
                    _ => "working",
                };
            }
            if *complete { "done" } else { "working" }
        }
        Block::RuntimeTask { task, .. } => match task.status.trim().to_lowercase().as_str() {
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
                    .as_deref()
                    .filter(|d| !d.trim().is_empty())
                    .unwrap_or(fallback_title)
            } else {
                &task.title
            };
            (cut(title, 120), ctx.provider_label.clone())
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
            let key = format!("tool:{}", call.id.trim());
            let expanded = state.disclosure(&key, DisclosureDefault::Closed);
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
pub(super) fn emit_work_chunks(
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
                let expanded = state.disclosure(&key, DisclosureDefault::Closed);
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
                let default = if working > 0 {
                    if working <= 3 {
                        DisclosureDefault::Open
                    } else {
                        DisclosureDefault::Closed
                    }
                } else if failed > 0 {
                    DisclosureDefault::Open
                } else {
                    DisclosureDefault::Closed
                };
                let expanded = state.disclosure(&key, default);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::RuntimeTask;

    #[test]
    fn launch_phase_trims_padded_status_words() {
        // A padded status is still that status: " failed "
        // must not read as still working forever.
        for (status, phase) in [
            (" failed ", "failed"),
            ("\tCompleted\n", "done"),
            (" cancelled", "stopped"),
            ("running", "working"),
        ] {
            let mut state = TranscriptState::new("t1");
            state.blocks = vec![Block::RuntimeTask {
                turn_id: "turn1".to_string(),
                seq: 1,
                task: RuntimeTask {
                    status: status.to_string(),
                    ..Default::default()
                },
            }];
            assert_eq!(
                launch_phase(&state, WorkMember::Block(0)),
                phase,
                "{status:?}"
            );
        }
    }
}
