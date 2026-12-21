//! Turn grouping for rendering.
//! Split from `transcript.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{Block, HashMap, StopReason};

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
        // Padding is not identity: a padded copy of a turn
        // groups with its turn instead of splitting the
        // prompt, work, and settlement across two groups.
        // The group carries the canonical spelling, so
        // disclosure/diff keys derive from it too.
        let turn = block.turn_id().trim().to_string();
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
    let answer = end.and_then(|end_idx| settle_answer(blocks, indices, end_idx));
    let answer_id = answer.as_ref().map(|a| a.message_id.clone());
    let mut work = Vec::new();
    let mut images = Vec::new();
    for &idx in indices {
        match &blocks[idx] {
            Block::User { .. } if Some(idx) == prompt => {}
            Block::TurnEnd { .. } | Block::Marker { .. } => {}
            Block::Assistant { id, .. } if answer_id.as_deref() == Some(id.trim()) => {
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

/// The settled answer for a turn ending at `end_idx`: the
/// terminal message's segments joined, or (completed only)
/// the last non-empty assistant message. A padded terminal
/// id still names its message; a blank one names nothing
/// and falls back like an absent one instead of matching
/// blank-id segments.
fn settle_answer(blocks: &[Block], indices: &[usize], end_idx: usize) -> Option<Answer> {
    let Block::TurnEnd {
        stop_reason,
        terminal_message_id,
        ..
    } = &blocks[end_idx]
    else {
        return None;
    };
    let message_id = terminal_message_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .or_else(|| {
            if *stop_reason == StopReason::Completed {
                indices.iter().rev().find_map(|&idx| match &blocks[idx] {
                    // A blank id names no message: picking it
                    // would join every blank-id segment into
                    // one invented answer, so the fallback
                    // skips to the last identified message.
                    Block::Assistant { id, text, .. }
                        if !text.trim().is_empty() && !id.trim().is_empty() =>
                    {
                        Some(id.trim().to_string())
                    }
                    _ => None,
                })
            } else {
                None
            }
        })?;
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
            && id.trim() == message_id
        {
            first_index = first_index.min(idx);
            text.push_str(seg_text);
            if let Some(t) = seg_thinking {
                thinking.push_str(t);
            }
        }
    }
    (first_index != usize::MAX).then_some(Answer {
        message_id,
        text,
        thinking: if thinking.is_empty() {
            None
        } else {
            Some(thinking)
        },
        first_index,
    })
}
