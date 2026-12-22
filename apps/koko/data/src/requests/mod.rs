//! Request-stack state for the shell (M5): the docked card above
//! the composer — tool approvals, blocking questions, async
//! questions, secret/login/permission cards, coordinator
//! proposals and visual answers.
//!
//! The daemon is authoritative: this module never resolves a card
//! optimistically. A pick marks the card sending; the card leaves
//! when the transcript fold drops it from the pending list (or a
//! `RequestFailed` event puts the verbatim failure copy on it).
//! Card view-models come from `koko_core::requests` /
//! `koko_core::coordinator`; this module owns interaction state
//! (cursor, decline note, typing guard, question steps) and the
//! daemon calls.

use std::collections::{BTreeSet, HashMap, HashSet};

use exact_data_seam::{Store, Value};
use koko_core::composer::utf16_len;
use koko_core::composer::{
    GitignoreUpdate, SecretCatch, SecretCatchPhase, SecretTargetCheck, WorkspacePresence,
};
use koko_core::coordinator::{
    BriefSave, GitAction, ProposalCard, ProposalChange, ProposalKind, brief_card, git_card,
    notes_card, proposal_kind_for_tool, settings_card,
};
use koko_core::requests::{
    ApprovalCard, AsyncState, CardKind, CardWell, QuestionState, agent_name,
    answer_floor_remaining_ms, approval_card, async_restore_lines, card_kind, is_blocking,
    merge_restore_text, pending_placeholder, plan_note_blocks_approval, question_restore_lines,
    typing_hint,
};
use koko_core::settings::PrivacyMask;
use koko_protocol::composer::QueuedMessage;
use koko_protocol::requests::{
    ApprovalsRespondParams, AsyncQuestionRequest, RequestPhase, RequestProgress, RequestsActParams,
    UserInputQuestion, normalized_submit,
};
use koko_protocol::transcript::{ApprovalDecision, ApprovalRequest, ContentPart, UserMessage};

use crate::Koko;

/// Verbatim send-failure copy for approval picks.
pub const SEND_FAILED: &str = "Unable to send your choice. Check the connection and pick again.";
/// Composer placeholder while a visual answer waits.
pub const VISUAL_PLACEHOLDER: &str = "Or reply in your own words";
/// Typing-guard stillness before a held card opens (ms).
pub const TYPING_STILL_MS: i64 = 1_500;
/// Command-well clamp (rows) before expansion.
pub const COMMAND_CLAMP: usize = 6;
/// Diff-well clamp (rows) before expansion.
pub const DIFF_CLAMP: usize = 8;
/// Question title cap (chars).
pub const TITLE_CAP: usize = 200;

mod actions;
mod card;
mod login;
mod questions;
mod secret;
mod stack;
mod surface;
mod view;

#[cfg(test)]
mod tests;

pub(crate) use card::*;
pub(crate) use login::*;
pub(crate) use stack::*;
pub(crate) use view::*;

use view::{hint_line, panel_test_id};

/// Whether a request card's pick is in flight to the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SendState {
    /// The pick was sent; options disable until it settles.
    Sending,
    /// No pick in flight.
    Idle,
}

/// Whether a card well renders expanded past its clamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WellState {
    /// Expanded: every line shows.
    Open,
    /// Clamped to the row budget.
    Closed,
}

/// A deadline countdown's pause state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeadlineState {
    /// Paused (hover/focus/typing holds it).
    Paused,
    /// Counting down.
    #[allow(
        dead_code,
        reason = "resume arm; app.contract has no hover/focus action on the request card to drive pause/resume"
    )]
    Running,
}

/// Whether a remote sign-in's loopback callback is known, so
/// the sign-in page can be offered again while waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RemoteCallback {
    /// Remote machine and callback port both known.
    Present,
    /// Local sign-in, or the callback is not known yet.
    Absent,
}
