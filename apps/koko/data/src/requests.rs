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
use koko_core::composer::{SecretCatch, SecretCatchPhase, SecretTargetCheck};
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

/// One entry of the pending stack.
#[derive(Debug, Clone, PartialEq)]
pub enum StackItem {
    /// A durable approval (tool approval, question, card family).
    Approval(Box<ApprovalRequest>),
    /// A non-pausing async question set.
    Async(Box<AsyncQuestionRequest>),
}

impl StackItem {
    /// Stable id (approval id, or async request id).
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Approval(request) => &request.id,
            Self::Async(request) => &request.id,
        }
    }

    /// Stack kind word for the shell (`approval`, `question`, …).
    #[must_use]
    pub fn kind_word(&self) -> &'static str {
        match self {
            Self::Async(_) => "async",
            Self::Approval(request) => stack_kind(request),
        }
    }

    /// Whether the card replaces the composer while open.
    #[must_use]
    pub fn blocking(&self) -> bool {
        match self {
            Self::Async(_) => false,
            Self::Approval(request) => is_blocking(card_kind(request)) || is_visual_answer(request),
        }
    }
}

/// Whether a request is the visual-answer card.
#[must_use]
pub fn is_visual_answer(request: &ApprovalRequest) -> bool {
    request.tool_name == "koko_visual_answer"
}

/// Stack kind word for one approval request.
#[must_use]
pub fn stack_kind(request: &ApprovalRequest) -> &'static str {
    if is_visual_answer(request) {
        return "visual";
    }
    if proposal_kind_for_tool(&request.tool_name).is_some() {
        return "coordinator";
    }
    match card_kind(request) {
        CardKind::Question => "question",
        CardKind::Confirm | CardKind::Select | CardKind::TextForm | CardKind::Elicitation => "form",
        CardKind::Secret | CardKind::Askpass => "secret",
        CardKind::Login => "login",
        CardKind::Permission => "permission",
        CardKind::Pick => "pick",
        CardKind::CoordinatorBrief | CardKind::CoordinatorSettings | CardKind::CoordinatorNotes => {
            "coordinator"
        }
        _ => "approval",
    }
}

/// Typed answers kept after their question left the stack without
/// being answered (it expired, e.g. a daemon restart), so they can
/// be restored into the composer instead of lost. Cleared when the
/// question is answered, declined, restored, or dismissed.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpiredDraft {
    /// Approval id, or async request id.
    pub key: String,
    /// Owning thread.
    pub thread_id: String,
    /// Composer lines the draft restores.
    pub lines: Vec<String>,
}

/// All request-stack interaction state. The parent adds one
/// `requests: RequestsUi` field to `Koko`.
#[derive(Debug, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct RequestsUi {
    /// Request id the interaction state below belongs to.
    pub active_id: String,
    /// Approval option cursor (0-based).
    pub cursor: usize,
    /// The decline note field is open.
    pub decline_open: bool,
    /// Decline note draft.
    pub decline_note: String,
    /// Well expanded past its clamp.
    pub well_open: bool,
    /// Approval id with a send in flight (empty = none).
    pub sending_id: String,
    /// Failure copy on the active card (empty = none).
    pub error: String,
    /// Blocking-question state for the active card.
    pub question: Option<QuestionState>,
    /// Async-question state for the active card.
    pub async_state: Option<AsyncState>,
    /// Async question step (0-based).
    pub async_step: usize,
    /// Async custom-row focus (the "Something else…" row).
    pub async_custom_open: bool,
    /// Live progress by approval id.
    pub progress: HashMap<String, RequestProgress>,
    /// Login paste-code draft.
    pub code_text: String,
    /// Secret-card value draft (masked in the shell; never logged).
    pub secret_value: String,
    /// Secret-card value revealed.
    pub secret_revealed: bool,
    /// Composer secret-catch strip state.
    pub secret_catch: Option<SecretCatch>,
    /// Secret values the user chose to keep as text.
    pub secret_kept: BTreeSet<String>,
    /// Secret-catch name draft.
    pub secret_name: String,
    /// Secret-catch target file draft.
    pub secret_file: String,
    /// Secret-catch target check outcome.
    pub secret_check: Option<SecretTargetCheck>,
    /// Manual add-secret strip is open (palette entry).
    pub manual_secret: bool,
    /// Manual secret value draft (never logged).
    pub manual_value: String,
    /// Coordinator proposal card for the active request.
    pub proposal: Option<ProposalCard>,
    /// Visual-answer drafted choice label (empty = none).
    pub visual_draft: String,
    /// Visual-answer drafted answer payload (JSON text).
    pub visual_draft_json: String,
    /// Last composer keystroke (unix ms) for the typing guard.
    pub typing_last_ms: i64,
    /// The typing guard was opened by Escape/click.
    pub typing_opened: bool,
    /// The stack is collapsed to its bar.
    pub collapsed: bool,
    /// Request ids already toasted (sticky-toast dedupe).
    pub toasted: HashSet<String>,
    /// Deadline countdown paused by hover/focus/typing.
    pub deadline_paused: bool,
    /// Questions of the active card, kept so its typed answers can
    /// be snapshotted if it leaves the stack unanswered.
    pub active_questions: Vec<UserInputQuestion>,
    /// Async request of the active card, same purpose.
    pub active_async: Option<AsyncQuestionRequest>,
    /// Thread the active card belongs to.
    pub active_thread: String,
    /// Expired-question drafts awaiting restore or dismissal.
    pub expired: Vec<ExpiredDraft>,
}

impl RequestsUi {
    /// Whether a send is in flight for `id`.
    #[must_use]
    pub fn sending(&self, id: &str) -> bool {
        !self.sending_id.is_empty() && self.sending_id == id
    }

    /// Whether the composer send gate must block for a secret.
    #[must_use]
    pub fn secret_pending(&self) -> bool {
        self.secret_catch.is_some()
    }

    /// Snapshots the outgoing card's typed answers as an expired
    /// draft. Answered/declined cards remove theirs again, so what
    /// remains is only what expiry would otherwise lose.
    fn snapshot_expired(&mut self) {
        if self.active_id.is_empty() {
            return;
        }
        let lines = if let Some(state) = &self.question {
            question_restore_lines(&self.active_questions, state)
        } else if let (Some(request), Some(state)) = (&self.active_async, &self.async_state) {
            async_restore_lines(request, state)
        } else {
            Vec::new()
        };
        if lines.is_empty() {
            return;
        }
        let draft = ExpiredDraft {
            key: self.active_id.clone(),
            thread_id: self.active_thread.clone(),
            lines,
        };
        if let Some(existing) = self.expired.iter_mut().find(|d| d.key == draft.key) {
            *existing = draft;
        } else {
            self.expired.push(draft);
        }
    }

    /// Rebinds interaction state when the active request changes.
    pub fn ensure_active(&mut self, item: Option<&StackItem>) {
        let id = item.map_or("", StackItem::id);
        if id == self.active_id {
            return;
        }
        self.snapshot_expired();
        self.active_id = id.to_string();
        self.active_questions = Vec::new();
        self.active_async = None;
        self.active_thread = String::new();
        self.cursor = 0;
        self.decline_open = false;
        self.decline_note.clear();
        self.well_open = false;
        self.error.clear();
        self.code_text.clear();
        self.secret_value.clear();
        self.secret_revealed = false;
        self.visual_draft.clear();
        self.visual_draft_json.clear();
        self.async_step = 0;
        self.async_custom_open = false;
        self.typing_opened = false;
        self.question = None;
        self.async_state = None;
        self.proposal = None;
        match item {
            Some(StackItem::Approval(request)) => {
                if matches!(
                    card_kind(request),
                    CardKind::Question
                        | CardKind::Confirm
                        | CardKind::Select
                        | CardKind::TextForm
                        | CardKind::Elicitation
                ) {
                    self.active_questions = form_questions(request);
                    self.active_thread = request.thread_id.clone();
                    self.question = Some(QuestionState::new(&self.active_questions));
                }
                self.proposal = build_proposal(request);
            }
            Some(StackItem::Async(request)) => {
                self.active_async = Some((**request).clone());
                self.async_state = Some(AsyncState::new(request));
            }
            None => {}
        }
    }

    /// Whether the typing guard still holds the active card.
    #[must_use]
    pub fn held(&self, item: &StackItem, now_ms: i64) -> bool {
        if self.typing_opened || !item.blocking() {
            return false;
        }
        self.typing_last_ms > 0 && now_ms - self.typing_last_ms < TYPING_STILL_MS
    }
}

/// The pending stack for the open thread: approvals first (daemon
/// order), then async questions.
#[must_use]
pub fn stack_items(koko: &Koko) -> Vec<StackItem> {
    let Some(state) = &koko.transcript else {
        return Vec::new();
    };
    let mut items: Vec<StackItem> = state
        .pending_approvals
        .iter()
        .cloned()
        .map(|r| StackItem::Approval(Box::new(r)))
        .collect();
    items.extend(
        state
            .pending_questions
            .iter()
            .cloned()
            .map(|r| StackItem::Async(Box::new(r))),
    );
    items
}

/// Normalized questions for a form-family request: the daemon's
/// normalized set when present, else one question built from the
/// native input (`message`/`title` + `options`).
#[must_use]
pub fn form_questions(request: &ApprovalRequest) -> Vec<UserInputQuestion> {
    if !request.questions.is_empty() {
        return request.questions.clone();
    }
    let input = &request.input;
    let text = ["question", "message", "prompt", "title"]
        .iter()
        .find_map(|k| input.get(k).and_then(serde_json::Value::as_str))
        .unwrap_or_default()
        .to_string();
    let options = input
        .get("options")
        .and_then(serde_json::Value::as_array)
        .map_or_default(|rows| {
            rows.iter()
                .filter_map(|row| {
                    row.as_str().map(str::to_string).or_else(|| {
                        row.get("label")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_string)
                    })
                })
                .map(|label| koko_protocol::requests::UserInputOption {
                    label,
                    ..Default::default()
                })
                .collect()
        });
    vec![UserInputQuestion {
        id: request.id.clone(),
        question: text,
        options,
        allow_custom: matches!(card_kind(request), CardKind::TextForm),
        ..Default::default()
    }]
}

/// Builds the coordinator proposal card for a request, when it is
/// one. Change rows come from the request input (`changes` with
/// `path`/`label`/`detail`, brief text under `text`).
#[must_use]
pub fn build_proposal(request: &ApprovalRequest) -> Option<ProposalCard> {
    let kind = proposal_kind_for_tool(&request.tool_name)?;
    let input = &request.input;
    match kind {
        ProposalKind::Brief => {
            let text = input
                .get("text")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            let replaces = input
                .get("replaces")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            Some(brief_card(
                text,
                if replaces {
                    BriefSave::ReplaceExisting
                } else {
                    BriefSave::SaveNew
                },
            ))
        }
        ProposalKind::Settings | ProposalKind::Notes => {
            let changes = input
                .get("changes")
                .and_then(serde_json::Value::as_array)
                .map_or_default(|rows| {
                    rows.iter()
                        .map(|row| ProposalChange {
                            path: row
                                .get("path")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                            label: row
                                .get("label")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                            old_label: row
                                .get("old")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                            new_label: row
                                .get("new")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                            selected: true,
                        })
                        .collect()
                });
            Some(if kind == ProposalKind::Settings {
                settings_card(changes)
            } else {
                notes_card(changes)
            })
        }
        ProposalKind::Git => {
            let action = git_action(input);
            Some(git_card(&action))
        }
    }
}

fn git_action(input: &serde_json::Value) -> GitAction {
    let text = |key: &str| {
        input
            .get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let word = text("action");
    let branch = text("branch");
    let remote = {
        let remote = text("remote");
        if remote.is_empty() {
            "origin".to_string()
        } else {
            remote
        }
    };
    let ahead = input
        .get("ahead")
        .and_then(serde_json::Value::as_u64)
        .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX));
    match word.as_str() {
        "push" => GitAction::Push {
            remote,
            branch,
            ahead,
        },
        "merge" => GitAction::MergePr {
            number: input
                .get("number")
                .and_then(serde_json::Value::as_u64)
                .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX)),
            title: text("title"),
            squash: input
                .get("squash")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
            checks: koko_core::coordinator::ChecksSummary::default(),
        },
        _ => GitAction::OpenPr {
            remote,
            branch,
            ahead,
            title: text("title"),
            base: text("base"),
        },
    }
}

// ---------------------------------------------------------------------------
// View shapes (field order is the Contract declaration order)
// ---------------------------------------------------------------------------

/// Stack chrome: visibility, slivers, typing hint, collapse.
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct RequestStackView {
    /// The stack renders at all.
    pub visible: bool,
    /// The typing guard holds the card behind the hint.
    pub held: bool,
    /// Typing-hint copy (`typing-hint`).
    pub hint: String,
    /// Collapsed to the bar (`request-collapsed-bar`).
    pub collapsed: bool,
    /// Pending count.
    pub count: f64,
    /// Header badge (`1 of N`, empty for one).
    pub badge: String,
    /// Queued slivers behind the card (`request-sliver`).
    pub slivers: f64,
    /// The active card replaces the composer.
    pub blocking: bool,
}

impl RequestStackView {
    /// Contract value (record, declaration order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            Value::Bool(self.visible),
            Value::Bool(self.held),
            Value::str(&self.hint),
            Value::Bool(self.collapsed),
            Value::Number(self.count),
            Value::str(&self.badge),
            Value::Number(self.slivers),
            Value::Bool(self.blocking),
        ])
    }
}

/// One numbered option row (`approval-row-N` / `question-option-N`).
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct RequestOptionView {
    /// Stable key.
    pub key: String,
    /// Reference test id.
    pub test_id: String,
    /// Row label.
    pub label: String,
    /// Supporting description.
    pub description: String,
    /// Digit chip (1-based; 0 = none).
    pub number: f64,
    /// Picked (radio/checkbox state).
    pub selected: bool,
    /// Keyboard cursor row.
    pub cursor: bool,
    /// Decline row.
    pub decline: bool,
    /// Tag chip (`Default`, empty = none).
    pub tag: String,
    /// Preview text for the focused row.
    pub preview: String,
    /// Row disabled (sending).
    pub disabled: bool,
    /// This row is the one sending.
    pub sending: bool,
}

impl RequestOptionView {
    /// Contract value (record, declaration order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            Value::str(&self.key),
            Value::str(&self.test_id),
            Value::str(&self.label),
            Value::str(&self.description),
            Value::Number(self.number),
            Value::Bool(self.selected),
            Value::Bool(self.cursor),
            Value::Bool(self.decline),
            Value::str(&self.tag),
            Value::str(&self.preview),
            Value::Bool(self.disabled),
            Value::Bool(self.sending),
        ])
    }
}

/// One well line (`approval-command` / `approval-diff` rows).
#[derive(Debug, Clone, PartialEq)]
pub struct RequestWellLine {
    /// Line text.
    pub text: String,
    /// Diff mark (`+`/`−`/space; `$`/`&&` gutter for commands).
    pub mark: String,
}

impl RequestWellLine {
    /// Contract value (record, declaration order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![Value::str(&self.text), Value::str(&self.mark)])
    }
}

/// One coordinator change row (checkbox).
#[derive(Debug, Clone, PartialEq)]
pub struct RequestChangeView {
    /// Change path (the accept key).
    pub key: String,
    /// Reference test id.
    pub test_id: String,
    /// Row label.
    pub label: String,
    /// Old → new detail.
    pub detail: String,
    /// Ticked for acceptance.
    pub selected: bool,
}

impl RequestChangeView {
    /// Contract value (record, declaration order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            Value::str(&self.key),
            Value::str(&self.test_id),
            Value::str(&self.label),
            Value::str(&self.detail),
            Value::Bool(self.selected),
        ])
    }
}

/// The active card, ready to render.
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct RequestCardView {
    /// Stack kind word (`approval`/`question`/`async`/`secret`/
    /// `login`/`permission`/`coordinator`/`visual`/`form`/`pick`).
    pub kind: String,
    /// Request id.
    pub key: String,
    /// Panel test id (`approval-panel`, `question-panel`, …).
    pub test_id: String,
    /// Card title.
    pub title: String,
    /// Meta line under the title.
    pub meta: String,
    /// Header chip.
    pub chip: String,
    /// Agent display name.
    pub agent: String,
    /// The card replaces the composer.
    pub blocking: bool,
    /// A send is in flight.
    pub sending: bool,
    /// Failure copy (`request-error`; empty = none).
    pub error: String,
    /// Well kind (`command`/`diff`/`file`/`plan`/`grant`/`text`).
    pub well_kind: String,
    /// Well lines (clamped unless `well_open`).
    pub well_lines: Vec<RequestWellLine>,
    /// Well file basename.
    pub well_file: String,
    /// Well directory.
    pub well_dir: String,
    /// Well added count (diff).
    pub well_added: f64,
    /// Well removed count (diff).
    pub well_removed: f64,
    /// Well expanded.
    pub well_open: bool,
    /// Expand toggle label (`Show all N lines`/`Show less`).
    pub well_expand_label: String,
    /// Option rows.
    pub options: Vec<RequestOptionView>,
    /// Decline note field open (`approval-note`).
    pub decline_open: bool,
    /// Decline note draft.
    pub decline_note: String,
    /// Decline note placeholder.
    pub decline_placeholder: String,
    /// Decline footer route copy (`to send your note` /
    /// `to send it as your next message`; empty = closed).
    pub decline_hint: String,
    /// Primary button label.
    pub primary_label: String,
    /// Primary button enabled.
    pub primary_enabled: bool,
    /// Secondary button label (`Decline`/`Back`/empty).
    pub secondary_label: String,
    /// Step aside (`Layout · 1 of 3`; empty = none).
    pub step_label: String,
    /// Review step active.
    pub review: bool,
    /// Question body (Markdown source; empty = none).
    pub body: String,
    /// Multi-select hint (`Select all that apply.`).
    pub body_hint: String,
    /// Custom row open (`question-answer`).
    pub custom_open: bool,
    /// Custom answer draft.
    pub custom_text: String,
    /// Deadline countdown label (empty = no deadline).
    pub deadline_label: String,
    /// Deadline held (`Wait for me` pressed).
    pub deadline_held: bool,
    /// Progress phase word (`asking`/`waiting`/…).
    pub progress_phase: String,
    /// Progress URL (login page / settings link).
    pub progress_url: String,
    /// Progress one-time code.
    pub progress_code: String,
    /// Progress account line.
    pub progress_account: String,
    /// Progress error line.
    pub progress_error: String,
    /// Login code draft.
    pub code_text: String,
    /// Secret value draft (masked by the shell).
    pub secret_value: String,
    /// Secret value revealed.
    pub secret_revealed: bool,
    /// Coordinator brief draft.
    pub brief_text: String,
    /// Coordinator change rows.
    pub changes: Vec<RequestChangeView>,
    /// Proposal footnote / warning line.
    pub footnote: String,
    /// Visual-answer hint line.
    pub visual_hint: String,
    /// Visual-answer drafted label.
    pub visual_draft: String,
    /// Hint fragments line (`↑ ↓ to move · 1–N or ↵ to choose`).
    pub hint_line: String,
}

impl RequestCardView {
    /// Contract value (record, declaration order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            Value::str(&self.kind),
            Value::str(&self.key),
            Value::str(&self.test_id),
            Value::str(&self.title),
            Value::str(&self.meta),
            Value::str(&self.chip),
            Value::str(&self.agent),
            Value::Bool(self.blocking),
            Value::Bool(self.sending),
            Value::str(&self.error),
            Value::str(&self.well_kind),
            Value::list(
                self.well_lines
                    .iter()
                    .map(RequestWellLine::to_value)
                    .collect(),
            ),
            Value::str(&self.well_file),
            Value::str(&self.well_dir),
            Value::Number(self.well_added),
            Value::Number(self.well_removed),
            Value::Bool(self.well_open),
            Value::str(&self.well_expand_label),
            Value::list(
                self.options
                    .iter()
                    .map(RequestOptionView::to_value)
                    .collect(),
            ),
            Value::Bool(self.decline_open),
            Value::str(&self.decline_note),
            Value::str(&self.decline_placeholder),
            Value::str(&self.decline_hint),
            Value::str(&self.primary_label),
            Value::Bool(self.primary_enabled),
            Value::str(&self.secondary_label),
            Value::str(&self.step_label),
            Value::Bool(self.review),
            Value::str(&self.body),
            Value::str(&self.body_hint),
            Value::Bool(self.custom_open),
            Value::str(&self.custom_text),
            Value::str(&self.deadline_label),
            Value::Bool(self.deadline_held),
            Value::str(&self.progress_phase),
            Value::str(&self.progress_url),
            Value::str(&self.progress_code),
            Value::str(&self.progress_account),
            Value::str(&self.progress_error),
            Value::str(&self.code_text),
            Value::str(&self.secret_value),
            Value::Bool(self.secret_revealed),
            Value::str(&self.brief_text),
            Value::list(
                self.changes
                    .iter()
                    .map(RequestChangeView::to_value)
                    .collect(),
            ),
            Value::str(&self.footnote),
            Value::str(&self.visual_hint),
            Value::str(&self.visual_draft),
            Value::str(&self.hint_line),
        ])
    }
}

/// The composer secret-catch strip (`secret-catch`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SecretCatchView {
    /// The strip renders.
    pub visible: bool,
    /// `detected` or `name`.
    pub phase: String,
    /// Strip title (`Looks like an API key.`).
    pub title: String,
    /// Second line (provider / no-workspace copy).
    pub line: String,
    /// Variable-name draft.
    pub name: String,
    /// Target-file draft.
    pub file: String,
    /// Target-check message (empty before a check).
    pub check_text: String,
    /// Confirm button label (`Store`/`Replace`).
    pub confirm_label: String,
    /// Storing is allowed right now.
    pub can_store: bool,
    /// A workspace exists to store into.
    pub has_workspace: bool,
    /// Manual secret value draft (manual phase only).
    pub manual_value: String,
}

impl SecretCatchView {
    /// Contract value (record, declaration order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            Value::Bool(self.visible),
            Value::str(&self.phase),
            Value::str(&self.title),
            Value::str(&self.line),
            Value::str(&self.name),
            Value::str(&self.file),
            Value::str(&self.check_text),
            Value::str(&self.confirm_label),
            Value::Bool(self.can_store),
            Value::Bool(self.has_workspace),
            Value::str(&self.manual_value),
        ])
    }
}

/// A sticky toast descriptor for a request arrival.
#[derive(Debug, Clone, PartialEq)]
pub struct RequestToast {
    /// Request id (dedupe key).
    pub key: String,
    /// Toast title.
    pub title: String,
    /// Toast body (waiting line).
    pub body: String,
    /// Sticky until the request resolves.
    pub sticky: bool,
    /// `approval` or `question`.
    pub kind: String,
}

impl RequestToast {
    /// Contract value (record, declaration order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            Value::str(&self.key),
            Value::str(&self.title),
            Value::str(&self.body),
            Value::Bool(self.sticky),
            Value::str(&self.kind),
        ])
    }
}

/// Question title: first paragraph as plain text, capped.
#[must_use]
pub fn question_title(question: &UserInputQuestion) -> String {
    let first = question
        .question
        .split("\n\n")
        .next()
        .unwrap_or_default()
        .trim();
    if first.is_empty() {
        return question
            .header
            .clone()
            .unwrap_or_else(|| "Question".to_string());
    }
    first.chars().take(TITLE_CAP).collect()
}

/// Question body: everything after the title paragraph.
#[must_use]
pub fn question_body(question: &UserInputQuestion) -> String {
    let mut parts = question.question.splitn(2, "\n\n");
    let _ = parts.next();
    parts.next().unwrap_or_default().trim().to_string()
}

/// Deadline countdown label from progress (`ends_at`/`remaining_ms`).
#[must_use]
pub fn deadline_label(progress: Option<&RequestProgress>, now_ms: i64) -> String {
    let Some(progress) = progress else {
        return String::new();
    };
    if progress.phase == RequestPhase::Held {
        return "Waiting for you".to_string();
    }
    let remaining = if let Some(ms) = progress.remaining_ms {
        Some(i64::try_from(ms).unwrap_or(i64::MAX))
    } else if let Some(ends) = &progress.ends_at {
        parse_rfc3339_ms(ends).map(|end| end - now_ms)
    } else {
        None
    };
    match remaining {
        Some(ms) if ms > 0 => format!("Answering automatically in {}", wait_text(ms)),
        Some(_) => "Answering automatically…".to_string(),
        None => String::new(),
    }
}

/// Wait-duration text (`45 s`, `10 min`, `1 h 30 min`).
#[must_use]
pub fn wait_text(ms: i64) -> String {
    let secs = (ms + 999) / 1000;
    if secs < 60 {
        format!("{secs} s")
    } else if secs < 3600 {
        format!("{} min", secs / 60)
    } else {
        let hours = secs / 3600;
        let mins = (secs % 3600) / 60;
        if mins == 0 {
            format!("{hours} h")
        } else {
            format!("{hours} h {mins} min")
        }
    }
}

/// Minimal RFC 3339 → unix-ms parser (UTC `Z` and `±hh:mm` offsets).
#[must_use]
pub fn parse_rfc3339_ms(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() < 20 {
        return None;
    }
    let num = |from: usize, to: usize| -> Option<i64> { text.get(from..to)?.parse().ok() };
    let year = num(0, 4)?;
    let month = num(5, 7)?;
    let day = num(8, 10)?;
    let hour = num(11, 13)?;
    let minute = num(14, 16)?;
    let second = num(17, 19)?;
    let mut offset_min = 0i64;
    if bytes[19] == b'+' || bytes[19] == b'-' {
        let sign = if bytes[19] == b'-' { -1 } else { 1 };
        offset_min = sign * (num(20, 22)? * 60 + num(23, 25)?);
    }
    let days = days_from_civil(year, month, day);
    Some(((days * 24 + hour) * 60 + minute - offset_min) * 60_000 + second * 1000)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Clamps a well to its row budget, returning (lines, expand label).
#[must_use]
pub fn clamped_well(well: &CardWell, open: bool) -> (Vec<RequestWellLine>, String) {
    let clamp = if well.kind == "diff" {
        DIFF_CLAMP
    } else {
        COMMAND_CLAMP
    };
    let total = well.lines.len();
    let shown = if open || total <= clamp { total } else { clamp };
    let lines = well
        .lines
        .iter()
        .take(shown)
        .enumerate()
        .map(|(i, text)| RequestWellLine {
            text: text.clone(),
            mark: well
                .marks
                .get(i)
                .cloned()
                .unwrap_or_else(|| gutter(well, i)),
        })
        .collect();
    let label = if total <= clamp {
        String::new()
    } else if open {
        "Show less".to_string()
    } else {
        format!("Show all {total} lines")
    };
    (lines, label)
}

fn gutter(well: &CardWell, index: usize) -> String {
    if well.kind != "command" {
        return String::new();
    }
    if index == 0 {
        "$".to_string()
    } else {
        "&&".to_string()
    }
}

/// Toast descriptor for a pending item (sticky; deduped by the
/// caller through `RequestsUi::toasted`).
#[must_use]
pub fn toast_for(item: &StackItem, provider_kind: &str) -> RequestToast {
    let agent = agent_name(provider_kind);
    match item {
        StackItem::Approval(request) => {
            let question = matches!(
                card_kind(request),
                CardKind::Question
                    | CardKind::Confirm
                    | CardKind::Select
                    | CardKind::TextForm
                    | CardKind::Elicitation
            );
            if question {
                let text = request.questions.first().map_or_default(question_title);
                RequestToast {
                    key: request.id.clone(),
                    title: "Question".to_string(),
                    body: format!("{agent} is waiting for your answer: {text}"),
                    sticky: true,
                    kind: "question".to_string(),
                }
            } else {
                RequestToast {
                    key: request.id.clone(),
                    title: "Approval needed".to_string(),
                    body: format!("Needs approval: {}", request.summary),
                    sticky: true,
                    kind: "approval".to_string(),
                }
            }
        }
        StackItem::Async(request) => RequestToast {
            key: request.id.clone(),
            title: "Question".to_string(),
            body: format!(
                "{agent} is waiting for your answer: {}",
                request
                    .questions
                    .first()
                    .map_or_default(|q| q.title.clone())
            ),
            sticky: true,
            kind: "question".to_string(),
        },
    }
}

// ---------------------------------------------------------------------------
// Card builders
// ---------------------------------------------------------------------------

fn panel_test_id(kind: &str) -> &'static str {
    match kind {
        "question" | "form" | "async" => "question-panel",
        "login" => "login-panel",
        "permission" => "permission-panel",
        "secret" => "secret-panel",
        "coordinator" => "coordinator-panel",
        "visual" => "visual-answer-bar",
        _ => "approval-panel",
    }
}

fn hint_line(sending: bool) -> String {
    if sending {
        "Sending your choice…".to_string()
    } else {
        "↑ ↓ to move · 1–9 or ↵ to choose".to_string()
    }
}

/// Estimates the rendered card height from its view fields, for
/// the transcript bottom spacer (the card floats over the tail).
#[must_use]
pub fn card_height_estimate(card: &RequestCardView) -> f64 {
    // Card padding (14*2) + title row (24).
    let mut height = 40.0;
    if !card.meta.is_empty() {
        height += 28.0;
    }
    if !card.body.is_empty() {
        let lines = (card.body.chars().count() as f64 / 68.0).ceil()
            + card.body.matches('\n').count() as f64;
        height += 10.0 + (lines * 20.0).clamp(20.0, 220.0);
    }
    if !card.body_hint.is_empty() {
        height += 26.0;
    }
    if !card.well_kind.is_empty() {
        height += 26.0;
        if !card.well_file.is_empty() {
            height += 19.0;
        }
        height += card.well_lines.len() as f64 * 17.0;
        if !card.well_expand_label.is_empty() {
            height += 24.0;
        }
    }
    if !card.progress_phase.is_empty()
        || !card.progress_url.is_empty()
        || !card.progress_code.is_empty()
        || !card.progress_error.is_empty()
    {
        height += 70.0;
    }
    if !card.options.is_empty() {
        let n = card.options.len() as f64;
        height += 10.0 + n * 36.0 + (n - 1.0) * 4.0;
        if card.decline_open {
            height += 27.0;
        }
    }
    if !card.primary_label.is_empty() || !card.secondary_label.is_empty() {
        height += 40.0;
    }
    if !card.error.is_empty() {
        height += 26.0;
    }
    // Hints footer (approval/question kinds always render one).
    height += 22.0;
    height
}

/// Builds the stack chrome for the current pending list.
#[must_use]
pub fn stack_view(
    ui: &RequestsUi,
    items: &[StackItem],
    provider_kind: &str,
    now_ms: i64,
) -> RequestStackView {
    let Some(first) = items.first() else {
        return RequestStackView {
            visible: false,
            held: false,
            hint: String::new(),
            collapsed: false,
            count: 0.0,
            badge: String::new(),
            slivers: 0.0,
            blocking: false,
        };
    };
    let held = ui.held(first, now_ms);
    RequestStackView {
        visible: true,
        held,
        hint: match first {
            StackItem::Approval(request) if held => typing_hint(request, provider_kind),
            _ => String::new(),
        },
        collapsed: ui.collapsed,
        count: items.len() as f64,
        badge: if items.len() > 1 {
            format!("1 of {}", items.len())
        } else {
            String::new()
        },
        slivers: (items.len() - 1) as f64,
        blocking: first.blocking(),
    }
}

fn base_card(item: &StackItem, ui: &RequestsUi, provider_kind: &str) -> RequestCardView {
    let kind = item.kind_word().to_string();
    RequestCardView {
        test_id: panel_test_id(&kind).to_string(),
        kind,
        key: item.id().to_string(),
        title: String::new(),
        meta: String::new(),
        chip: String::new(),
        agent: agent_name(provider_kind).to_string(),
        blocking: item.blocking(),
        sending: ui.sending(item.id()),
        error: if ui.active_id == item.id() {
            ui.error.clone()
        } else {
            String::new()
        },
        well_kind: String::new(),
        well_lines: Vec::new(),
        well_file: String::new(),
        well_dir: String::new(),
        well_added: 0.0,
        well_removed: 0.0,
        well_open: ui.well_open,
        well_expand_label: String::new(),
        options: Vec::new(),
        decline_open: ui.decline_open,
        decline_note: ui.decline_note.clone(),
        decline_placeholder: format!("Tell {} what to do instead", agent_name(provider_kind)),
        decline_hint: String::new(),
        primary_label: String::new(),
        primary_enabled: false,
        secondary_label: String::new(),
        step_label: String::new(),
        review: false,
        body: String::new(),
        body_hint: String::new(),
        custom_open: false,
        custom_text: String::new(),
        deadline_label: String::new(),
        deadline_held: false,
        progress_phase: String::new(),
        progress_url: String::new(),
        progress_code: String::new(),
        progress_account: String::new(),
        progress_error: String::new(),
        code_text: ui.code_text.clone(),
        secret_value: ui.secret_value.clone(),
        secret_revealed: ui.secret_revealed,
        brief_text: String::new(),
        changes: Vec::new(),
        footnote: String::new(),
        visual_hint: String::new(),
        visual_draft: ui.visual_draft.clone(),
        hint_line: hint_line(ui.sending(item.id())),
    }
}

fn fill_progress(
    card: &mut RequestCardView,
    progress: Option<&RequestProgress>,
    now_ms: i64,
    privacy: PrivacyMask,
) {
    let Some(progress) = progress else {
        return;
    };
    card.progress_phase = phase_word(progress.phase).to_string();
    card.progress_url = progress.url.clone().unwrap_or_default();
    // Privacy masking (M6): the device code is a bare secret and
    // the signed-in account is identity; both render masked while
    // masking is on. The sign-in URL stays verbatim (link href,
    // not displayed text).
    card.progress_code = privacy.display_secret(progress.user_code.as_deref().unwrap_or_default());
    card.progress_account = privacy.display(progress.account.as_deref().unwrap_or_default());
    card.progress_error = privacy.display(progress.error.as_deref().unwrap_or_default());
    card.deadline_label = deadline_label(Some(progress), now_ms);
    card.deadline_held = progress.phase == RequestPhase::Held;
}

fn phase_word(phase: RequestPhase) -> &'static str {
    match phase {
        RequestPhase::Asking => "asking",
        RequestPhase::Waiting => "waiting",
        RequestPhase::PasteCode => "paste_code",
        RequestPhase::Verifying => "verifying",
        RequestPhase::Done => "done",
        RequestPhase::Failed => "failed",
        RequestPhase::NotGranted => "not_granted",
        RequestPhase::Paused => "paused",
        RequestPhase::Held => "held",
        RequestPhase::Unknown => "unknown",
    }
}

fn approval_options(card: &ApprovalCard, ui: &RequestsUi, sending: bool) -> Vec<RequestOptionView> {
    card.options
        .iter()
        .enumerate()
        .map(|(i, option)| RequestOptionView {
            key: format!("option-{i}"),
            test_id: format!("approval-row-{}", i + 1),
            label: option.label.clone(),
            description: option.description.clone(),
            number: (i + 1) as f64,
            selected: false,
            cursor: ui.cursor == i,
            decline: option.decline,
            tag: String::new(),
            preview: String::new(),
            disabled: sending,
            sending: sending && ui.cursor == i,
        })
        .collect()
}

fn question_options(
    question: &UserInputQuestion,
    state: &QuestionState,
    step: usize,
    sending: bool,
) -> Vec<RequestOptionView> {
    let picked = state.picked.get(step).cloned().unwrap_or_default();
    let mut rows: Vec<RequestOptionView> = question
        .options
        .iter()
        .enumerate()
        .map(|(i, option)| RequestOptionView {
            key: format!("q{step}-option-{i}"),
            test_id: format!("question-option-{i}"),
            label: option.label.clone(),
            description: option.description.clone().unwrap_or_default(),
            number: (i + 1) as f64,
            selected: picked.contains(&option.label),
            cursor: state.cursor == i,
            decline: false,
            tag: if i == 0 && !question.multi_select {
                "Default".to_string()
            } else {
                String::new()
            },
            preview: option.preview.clone().unwrap_or_default(),
            disabled: sending,
            sending: false,
        })
        .collect();
    if question.allow_custom && !question.secret {
        rows.push(RequestOptionView {
            key: format!("q{step}-custom"),
            test_id: "question-row-custom".to_string(),
            label: "Something else…".to_string(),
            description: String::new(),
            number: (question.options.len() + 1) as f64,
            selected: false,
            cursor: state.cursor == question.options.len(),
            decline: false,
            tag: String::new(),
            preview: String::new(),
            disabled: sending,
            sending: false,
        });
    }
    rows
}

fn review_rows(questions: &[UserInputQuestion], state: &QuestionState) -> Vec<RequestOptionView> {
    questions
        .iter()
        .enumerate()
        .map(|(i, question)| {
            let answers = if question.secret {
                "Hidden answer".to_string()
            } else {
                let mut texts = state.picked.get(i).cloned().unwrap_or_default();
                let custom = state.custom.get(i).cloned().unwrap_or_default();
                if !custom.trim().is_empty() {
                    texts.push(custom.trim().to_string());
                }
                let mut line = texts.join("\n");
                if let Some(attachments) = state.attachments.get(i)
                    && !attachments.is_empty()
                {
                    let names: Vec<&str> = attachments.iter().map(|a| a.name.as_str()).collect();
                    line = format!("{line}\nWith {}", names.join(", "));
                }
                line
            };
            RequestOptionView {
                key: format!("review-{i}"),
                test_id: format!("question-review-{i}"),
                label: question_title(question),
                description: answers,
                number: 0.0,
                selected: false,
                cursor: false,
                decline: false,
                tag: String::new(),
                preview: String::new(),
                disabled: false,
                sending: false,
            }
        })
        .collect()
}

/// Builds the active card view for the stack head.
#[must_use]
pub fn card_view(
    ui: &RequestsUi,
    item: &StackItem,
    provider_kind: &str,
    cwd: &str,
    now_ms: i64,
    privacy: PrivacyMask,
) -> RequestCardView {
    let mut card = base_card(item, ui, provider_kind);
    let progress = ui.progress.get(item.id());
    fill_progress(&mut card, progress, now_ms, privacy);
    match item {
        StackItem::Async(request) => {
            let state = ui
                .async_state
                .clone()
                .unwrap_or_else(|| AsyncState::new(request));
            let step = ui.async_step.min(request.questions.len().saturating_sub(1));
            if let Some(question) = request.questions.get(step) {
                card.title.clone_from(&question.title);
                card.step_label = if request.questions.len() > 1 {
                    format!("{} of {}", step + 1, request.questions.len())
                } else {
                    String::new()
                };
                card.options = question
                    .options
                    .iter()
                    .enumerate()
                    .map(|(i, label)| RequestOptionView {
                        key: format!("async-{step}-{i}"),
                        test_id: format!("question-option-{i}"),
                        label: label.clone(),
                        description: String::new(),
                        number: (i + 1) as f64,
                        selected: state.picked.get(step).cloned().flatten().as_deref()
                            == Some(label.as_str()),
                        cursor: ui.cursor == i,
                        decline: false,
                        tag: String::new(),
                        preview: String::new(),
                        disabled: card.sending,
                        sending: false,
                    })
                    .collect();
                card.options.push(RequestOptionView {
                    key: format!("async-{step}-custom"),
                    test_id: "question-row-custom".to_string(),
                    label: "Something else…".to_string(),
                    description: String::new(),
                    number: (question.options.len() + 1) as f64,
                    selected: false,
                    cursor: ui.cursor == question.options.len(),
                    decline: false,
                    tag: String::new(),
                    preview: String::new(),
                    disabled: card.sending,
                    sending: false,
                });
                card.custom_open = ui.async_custom_open;
                card.custom_text = state.custom.get(step).cloned().unwrap_or_default();
            }
            card.primary_label = if card.sending {
                "Sending…".to_string()
            } else if step + 1 < request.questions.len() {
                "Next".to_string()
            } else {
                "Send".to_string()
            };
            card.primary_enabled = !card.sending
                && (step + 1 < request.questions.len() || state.joined(request).is_some());
            card.secondary_label = if step > 0 {
                "Back".to_string()
            } else {
                String::new()
            };
            card
        }
        StackItem::Approval(request) => {
            approval_card_view(&mut card, ui, request, provider_kind, cwd);
            card
        }
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)]
fn approval_card_view(
    card: &mut RequestCardView,
    ui: &RequestsUi,
    request: &ApprovalRequest,
    provider_kind: &str,
    cwd: &str,
) {
    let kind = card_kind(request);
    let sending = card.sending;
    if is_visual_answer(request) {
        let title = request
            .input
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Visual");
        card.title = title.to_string();
        card.visual_hint = if ui.visual_draft.is_empty() {
            format!(
                "{} is waiting for your answer. Pick in the visual, or reply in your own words.",
                agent_name(provider_kind)
            )
        } else {
            format!("{} selected. Press ↵ to send it.", ui.visual_draft)
        };
        card.primary_label = "Send".to_string();
        card.primary_enabled = !sending && !ui.visual_draft.is_empty();
        card.secondary_label = "Skip".to_string();
        return;
    }
    if let Some(proposal) = &ui.proposal {
        card.title.clone_from(&proposal.title);
        card.meta.clone_from(&proposal.detail);
        card.brief_text = proposal.brief_text.clone().unwrap_or_default();
        card.footnote = proposal
            .footnote
            .clone()
            .or_else(|| proposal.warning.clone())
            .unwrap_or_default();
        if let Some((checks, _tone)) = &proposal.checks {
            card.meta = format!("{} · {checks}", card.meta);
        }
        card.changes = proposal
            .changes
            .iter()
            .map(|change| RequestChangeView {
                key: change.path.clone(),
                test_id: change.test_id(proposal.kind),
                label: change.label.clone(),
                detail: if change.old_label.is_empty() {
                    change.new_label.clone()
                } else {
                    format!("{} → {}", change.old_label, change.new_label)
                },
                selected: change.selected,
            })
            .collect();
        card.primary_label = if sending {
            proposal.saving_label.to_string()
        } else {
            proposal.current_accept_label()
        };
        card.primary_enabled = !sending && proposal.accept_enabled();
        card.secondary_label = proposal.decline_label.to_string();
        return;
    }
    match kind {
        CardKind::Question
        | CardKind::Confirm
        | CardKind::Select
        | CardKind::TextForm
        | CardKind::Elicitation => {
            question_card_view(card, ui, request, sending);
        }
        CardKind::Login => {
            card.title = "Sign in".to_string();
            card.meta = match card.progress_phase.as_str() {
                "paste_code" => "Paste the code from your browser.".to_string(),
                "verifying" => "Checking…".to_string(),
                "done" => format!("Signed in as {}", card.progress_account),
                "failed" => card.progress_error.clone(),
                _ => "Choose how to sign in.".to_string(),
            };
            card.options = login_options(card, ui);
            card.primary_label = if card.progress_phase == "paste_code" {
                "Continue".to_string()
            } else {
                String::new()
            };
            card.primary_enabled = !sending && !ui.code_text.trim().is_empty();
            card.secondary_label = "Decline".to_string();
        }
        CardKind::Permission => {
            card.title = "Permission needed".to_string();
            card.meta = match card.progress_phase.as_str() {
                "not_granted" => {
                    "Not granted yet. Open Settings, allow it, then check again.".to_string()
                }
                "done" => "Granted".to_string(),
                "failed" => card.progress_error.clone(),
                _ => "Allow this in Settings, then check again.".to_string(),
            };
            card.options = permission_options(card, ui);
            card.secondary_label = "Decline".to_string();
        }
        CardKind::Secret | CardKind::Askpass => {
            card.title = if kind == CardKind::Askpass {
                "Password needed".to_string()
            } else {
                "Secret needed".to_string()
            };
            card.meta.clone_from(&request.summary);
            card.primary_label = if sending {
                "Sending…".to_string()
            } else {
                "Submit".to_string()
            };
            card.primary_enabled = !sending && !ui.secret_value.is_empty();
            card.secondary_label = "Decline".to_string();
        }
        CardKind::Pick => {
            card.title = if request.summary.is_empty() {
                "Pick one".to_string()
            } else {
                request.summary.clone()
            };
            card.meta = "Choose in the picker, then continue.".to_string();
            card.primary_label = "Continue".to_string();
            card.primary_enabled = !sending;
            card.secondary_label = "Decline".to_string();
        }
        _ => {
            let built = approval_card(request, provider_kind, cwd);
            card.title.clone_from(&built.title);
            card.meta.clone_from(&built.meta);
            card.chip.clone_from(&built.chip);
            let (lines, label) = clamped_well(&built.well, ui.well_open);
            // A well with no visible lines (e.g. an ACP edit that
            // carries only a path) renders nothing, like the
            // reference card.
            let has_well = lines.iter().any(|line| !line.text.trim().is_empty());
            if has_well {
                card.well_kind = built.well.kind.to_string();
                card.well_lines = lines;
                card.well_expand_label = label;
                card.well_file.clone_from(&built.well.file);
                card.well_dir.clone_from(&built.well.dir);
                card.well_added = built.well.added as f64;
                card.well_removed = built.well.removed as f64;
            }
            card.options = approval_options(&built, ui, sending);
            if ui.decline_open {
                card.decline_hint = if built.reason_forwards {
                    "to send your note".to_string()
                } else {
                    "to send it as your next message".to_string()
                };
            }
            card.primary_label = String::new();
            card.secondary_label = String::new();
        }
    }
}

fn question_card_view(
    card: &mut RequestCardView,
    ui: &RequestsUi,
    request: &ApprovalRequest,
    sending: bool,
) {
    let questions = form_questions(request);
    let state = ui
        .question
        .clone()
        .unwrap_or_else(|| QuestionState::new(&questions));
    let kind = card_kind(request);
    if kind == CardKind::Confirm {
        card.title = questions
            .first()
            .map_or_else(|| "Confirm".to_string(), question_title);
        card.options = ["Confirm", "Do not confirm", "Decline"]
            .iter()
            .enumerate()
            .map(|(i, label)| RequestOptionView {
                key: format!("confirm-{i}"),
                test_id: ["confirm-yes", "confirm-no", "confirm-decline"][i].to_string(),
                label: label.to_string(),
                description: String::new(),
                number: (i + 1) as f64,
                selected: false,
                cursor: ui.cursor == i,
                decline: i == 2,
                tag: String::new(),
                preview: String::new(),
                disabled: sending,
                sending: sending && ui.cursor == i,
            })
            .collect();
        return;
    }
    if state.step >= questions.len() {
        card.title = "Review your answers".to_string();
        card.step_label = format!("{} answered", questions.len());
        card.body = "Check your answers before sending.".to_string();
        card.review = true;
        card.options = review_rows(&questions, &state);
        card.primary_label = state.primary_label(&questions).to_string();
        card.primary_enabled = state.can_advance(&questions);
        card.secondary_label = "Back".to_string();
        return;
    }
    let question = &questions[state.step];
    card.title = question_title(question);
    card.body = question_body(question);
    card.body_hint = if question.multi_select {
        "Select all that apply.".to_string()
    } else {
        String::new()
    };
    card.step_label = if questions.len() > 1 {
        let header = question.header.clone().unwrap_or_default();
        if header.is_empty() {
            format!("{} of {}", state.step + 1, questions.len())
        } else {
            format!("{header} · {} of {}", state.step + 1, questions.len())
        }
    } else {
        String::new()
    };
    card.options = question_options(question, &state, state.step, sending);
    card.custom_open = state.custom_open;
    card.custom_text = state.custom.get(state.step).cloned().unwrap_or_default();
    card.primary_label = state.primary_label(&questions).to_string();
    card.primary_enabled = state.can_advance(&questions);
    card.secondary_label = if state.step > 0 {
        "Back".to_string()
    } else {
        "Decline".to_string()
    };
    if !card.deadline_label.is_empty() && !card.deadline_held {
        card.meta = card.deadline_label.clone();
    }
}

fn login_options(card: &RequestCardView, ui: &RequestsUi) -> Vec<RequestOptionView> {
    let sending = card.sending;
    let mut rows: Vec<RequestOptionView> = Vec::new();
    let mut push = |key: &str, test_id: &str, label: &str, description: &str, decline: bool| {
        let index = rows.len();
        rows.push(RequestOptionView {
            key: key.to_string(),
            test_id: test_id.to_string(),
            label: label.to_string(),
            description: description.to_string(),
            number: (index + 1) as f64,
            selected: false,
            cursor: ui.cursor == index,
            decline,
            tag: String::new(),
            preview: String::new(),
            disabled: sending,
            sending: false,
        });
    };
    match card.progress_phase.as_str() {
        "paste_code" => {
            push("paste", "login-row-paste", "Paste the code", "", false);
            push("cancel", "login-row-cancel", "Cancel", "", true);
        }
        "failed" => {
            push("retry", "login-row-retry", "Try again", "", false);
            push("cancel", "login-row-cancel", "Cancel", "", true);
        }
        "done" => {
            push("done", "login-row-done", "Done", "", false);
        }
        _ => {
            push(
                "browser",
                "login-row-browser",
                "Sign in in your browser",
                "",
                false,
            );
            push(
                "terminal",
                "login-row-terminal",
                "Sign in in a terminal",
                "",
                false,
            );
            push("cancel", "login-row-cancel", "Cancel", "", true);
        }
    }
    rows
}

fn permission_options(card: &RequestCardView, ui: &RequestsUi) -> Vec<RequestOptionView> {
    let sending = card.sending;
    let rows: Vec<(&str, &str, &str, bool)> = match card.progress_phase.as_str() {
        "done" => vec![("done", "permission-done", "Done", false)],
        "not_granted" => vec![
            ("open", "permission-row-open", "Open Settings", false),
            ("check", "permission-row-check", "Check again", false),
            ("stop", "permission-stop", "Stop", true),
        ],
        "failed" => vec![
            ("reopen", "permission-reopen", "Try again", false),
            ("stop", "permission-stop", "Stop", true),
        ],
        _ => vec![
            ("open", "permission-row-open", "Open Settings", false),
            ("check", "permission-row-check", "Check again", false),
            ("granted", "permission-row-granted", "I allowed it", false),
            ("stop", "permission-row-decline", "Decline", true),
        ],
    };
    rows.into_iter()
        .enumerate()
        .map(|(i, (key, test_id, label, decline))| RequestOptionView {
            key: key.to_string(),
            test_id: test_id.to_string(),
            label: label.to_string(),
            description: String::new(),
            number: (i + 1) as f64,
            selected: false,
            cursor: ui.cursor == i,
            decline,
            tag: String::new(),
            preview: String::new(),
            disabled: sending,
            sending: false,
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Koko handlers
// ---------------------------------------------------------------------------

impl Koko {
    fn provider_kind(&self) -> String {
        self.selected_thread()
            .map_or_default(|t| t.provider.kind.clone())
    }

    fn active_item(&self) -> Option<StackItem> {
        stack_items(self).into_iter().next()
    }

    /// Rebinds card state to the stack head; returns toast
    /// descriptors for requests not toasted yet. Call after every
    /// transcript fold and on thread open.
    pub fn requests_sync(&mut self) -> Vec<RequestToast> {
        let items = stack_items(self);
        self.requests.ensure_active(items.first());
        if self.requests.active_thread.is_empty()
            && let Some(thread_id) = &self.selected_id
        {
            self.requests.active_thread = thread_id.clone();
        }
        if !self.requests.sending_id.is_empty()
            && !items.iter().any(|i| i.id() == self.requests.sending_id)
        {
            self.requests.sending_id.clear();
            self.requests.error.clear();
        }
        let live: HashSet<&str> = items.iter().map(StackItem::id).collect();
        self.requests
            .progress
            .retain(|id, _| live.contains(id.as_str()));
        let provider = self.provider_kind();
        let mut toasts = Vec::new();
        for item in &items {
            if self.requests.toasted.insert(item.id().to_string()) {
                toasts.push(toast_for(item, &provider));
            }
        }
        toasts
    }

    /// Stack chrome value for the shell resource.
    pub fn requests_stack_value(&mut self) -> Value {
        let _ = self.requests_sync();
        let items = stack_items(self);
        let provider = self.provider_kind();
        stack_view(&self.requests, &items, &provider, self.last_now_ms).to_value()
    }

    /// Secret-catch strip value for the shell resource.
    pub fn secret_catch_value(&self) -> Value {
        if self.requests.manual_secret {
            let has_workspace = self.composer_project().is_some();
            let check = self.requests.secret_check.as_ref();
            return SecretCatchView {
                visible: true,
                phase: "manual".to_string(),
                title: "Add a secret to this workspace".to_string(),
                line: if has_workspace {
                    String::new()
                } else {
                    koko_core::composer::SECRET_NO_WORKSPACE_LINE.to_string()
                },
                name: self.requests.secret_name.clone(),
                file: self.requests.secret_file.clone(),
                check_text: check.map_or_else(String::new, |check| {
                    check.message(&self.requests.secret_file, &self.requests.secret_name)
                }),
                confirm_label: check.map_or_else(
                    || "Store".to_string(),
                    |check| check.confirm_label().to_string(),
                ),
                can_store: has_workspace
                    && !self.requests.manual_value.trim().is_empty()
                    && !self.requests.secret_name.trim().is_empty()
                    && !self.requests.secret_file.trim().is_empty()
                    && !check.is_some_and(|check| check.blocked()),
                has_workspace,
                manual_value: self.requests.manual_value.clone(),
            }
            .to_value();
        }
        let Some(catch) = &self.requests.secret_catch else {
            return SecretCatchView::default().to_value();
        };
        let has_workspace = self.composer_project().is_some();
        let check = self.requests.secret_check.as_ref();
        SecretCatchView {
            visible: true,
            phase: match catch.phase {
                SecretCatchPhase::Detected => "detected".to_string(),
                SecretCatchPhase::Name => "name".to_string(),
            },
            title: koko_core::composer::SECRET_DETECTED_TITLE.to_string(),
            line: catch.secret.detected_line(has_workspace),
            name: self.requests.secret_name.clone(),
            file: self.requests.secret_file.clone(),
            check_text: check.map_or_else(String::new, |check| {
                check.message(&self.requests.secret_file, &self.requests.secret_name)
            }),
            confirm_label: check.map_or_else(
                || "Store".to_string(),
                |check| check.confirm_label().to_string(),
            ),
            can_store: has_workspace
                && !self.requests.secret_name.trim().is_empty()
                && !self.requests.secret_file.trim().is_empty()
                && !check.is_some_and(|check| check.blocked()),
            has_workspace,
            manual_value: String::new(),
        }
        .to_value()
    }

    /// Active card value for the shell resource.
    pub fn requests_card_value(&mut self) -> Value {
        let _ = self.requests_sync();
        let provider = self.provider_kind();
        let cwd = self.thread_cwd();
        if let Some(item) = self.active_item() {
            card_view(
                &self.requests,
                &item,
                &provider,
                &cwd,
                self.last_now_ms,
                self.settings_panel.privacy,
            )
            .to_value()
        } else {
            let empty = StackItem::Async(Box::default());
            let mut view = card_view(
                &self.requests,
                &empty,
                &provider,
                &cwd,
                self.last_now_ms,
                self.settings_panel.privacy,
            );
            view.kind = String::new();
            view.key = String::new();
            view.title = String::new();
            view.options.clear();
            view.to_value()
        }
    }

    /// The selected thread's workspace folder (project root).
    #[must_use]
    pub fn thread_cwd(&self) -> String {
        let Some(thread) = self.selected_thread() else {
            return String::new();
        };
        self.projects
            .iter()
            .find(|project| project.id == thread.project_id)
            .map(|project| project.path.clone())
            .unwrap_or_default()
    }

    /// Extra transcript bottom room the floating request stack and
    /// queue tray need beyond the plain composer spacer, so the
    /// tail scrolls clear of both overlays.
    #[must_use]
    pub fn composer_overlay_extra(&self) -> f64 {
        let items = stack_items(self);
        let provider = self.provider_kind();
        let stack = stack_view(&self.requests, &items, &provider, self.last_now_ms);
        let mut extra = 0.0;
        if stack.visible {
            if stack.held || stack.collapsed {
                extra += 44.0;
            } else if let Some(item) = self.active_item() {
                let cwd = self.thread_cwd();
                let card = card_view(
                    &self.requests,
                    &item,
                    &provider,
                    &cwd,
                    self.last_now_ms,
                    self.settings_panel.privacy,
                );
                extra += card_height_estimate(&card) + 8.0;
                extra += stack.slivers * 10.0;
            }
        }
        let queued = self.composer.queue.items.len() as f64;
        if queued > 0.0 {
            extra += 66.0 + queued * 26.0;
        }
        extra.min(720.0)
    }

    /// Records a composer keystroke for the typing guard.
    pub fn requests_note_typing(&mut self, now_ms: i64) {
        self.requests.typing_last_ms = now_ms;
        self.requests.deadline_paused = true;
    }

    /// Opens a held card (hint click) and uncollapses the stack.
    pub fn requests_open(&mut self) {
        self.requests.typing_opened = true;
        self.requests.collapsed = false;
        self.announce();
    }

    /// Collapses/expands the stack (`request-hide`).
    pub fn requests_toggle_collapsed(&mut self) {
        self.requests.collapsed = !self.requests.collapsed;
        self.announce();
    }

    /// Composer placeholder override while a request waits.
    #[must_use]
    pub fn requests_placeholder(&self) -> Option<&'static str> {
        match self.active_item()? {
            StackItem::Approval(request) => {
                if is_visual_answer(&request) {
                    Some(VISUAL_PLACEHOLDER)
                } else {
                    Some(pending_placeholder(&request))
                }
            }
            StackItem::Async(_) => None,
        }
    }

    /// Whether the composer is replaced by the active card.
    #[must_use]
    pub fn requests_composer_hidden(&self) -> bool {
        self.active_item().is_some_and(|item| item.blocking())
            && !self.requests.collapsed
            && !self
                .active_item()
                .is_some_and(|item| self.requests.held(&item, self.last_now_ms))
    }

    /// Whether the send gate must block for a caught secret.
    #[must_use]
    pub fn requests_secret_pending(&self) -> bool {
        self.requests.secret_pending()
    }

    /// Whether a digit typed in an empty composer routes to the card.
    #[must_use]
    pub fn requests_route_digit(&self) -> bool {
        self.active_item().is_some() && !self.requests.collapsed
    }

    /// Whether Escape in an empty composer routes to the card.
    #[must_use]
    pub fn requests_route_escape(&self) -> bool {
        self.active_item().is_some()
    }

    fn respond(&mut self, id: &str, decision: ApprovalDecision) -> Vec<String> {
        // Computer-consent answer floor: inside its first 750 ms the
        // card ignores answers (the daemon refuses them too), so a
        // stray click cannot hand over the cursor. Nothing is sent
        // or marked sending; the card simply stays answerable.
        if self.last_now_ms > 0
            && let Some(StackItem::Approval(request)) = self.active_item()
            && request.id == id
            && answer_floor_remaining_ms(
                &request,
                parse_rfc3339_ms(&request.created_at),
                self.last_now_ms,
            ) > 0
        {
            self.requests.error = "You can answer in a moment\u{2026}".to_string();
            self.announce();
            return Vec::new();
        }
        // Settle once: a second answer for a card already sending
        // (double click, keyboard repeat, another surface) must not
        // emit a second approvals.respond. A failure clears
        // sending_id, so retry after failure still works.
        if self.requests.sending(id) {
            return Vec::new();
        }
        self.requests.sending_id = id.to_string();
        self.requests.error.clear();
        if let Some(state) = &mut self.requests.question {
            state.sending = true;
        }
        if let Some(state) = &mut self.requests.async_state {
            state.sending = true;
        }
        let params = ApprovalsRespondParams {
            approval_id: id.to_string(),
            decision,
        };
        self.link.approval_respond(&params).send
    }

    fn queue_text(&mut self, store: &Store, text: String) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        let queued = QueuedMessage {
            id: self.next_id(store),
            thread_id,
            message: UserMessage {
                parts: vec![ContentPart::Text { text }],
            },
        };
        self.composer.queue.upsert(queued.clone());
        self.link.queue_add(&queued).send
    }

    /// Declines the active request. A note forwards through the
    /// permission response on Claude/daemon cards; elsewhere it
    /// queues as the next message.
    pub fn requests_decline(&mut self, store: &Store, note: Option<String>) -> Vec<String> {
        let Some(item) = self.active_item() else {
            return Vec::new();
        };
        let mut frames = Vec::new();
        match &item {
            StackItem::Approval(request) => {
                let forwards = approval_card(request, &self.provider_kind(), "").reason_forwards;
                let note = note.filter(|n| !n.trim().is_empty());
                if forwards {
                    frames
                        .extend(self.respond(&request.id, ApprovalDecision::Deny { reason: note }));
                } else {
                    frames
                        .extend(self.respond(&request.id, ApprovalDecision::Deny { reason: None }));
                    if let Some(text) = note {
                        frames.extend(self.queue_text(store, text));
                    }
                }
            }
            StackItem::Async(_) => {}
        }
        if let StackItem::Approval(request) = &item {
            self.requests
                .expired
                .retain(|draft| draft.key != request.id);
        }
        self.requests.decline_open = false;
        self.requests.decline_note.clear();
        frames
    }

    /// Opens the decline note field (approval cards).
    pub fn requests_decline_open(&mut self) {
        self.requests.decline_open = true;
        self.announce();
    }

    /// Updates the decline note draft.
    pub fn requests_decline_note(&mut self, text: String) {
        self.requests.decline_note = text;
        self.announce();
    }

    /// Submits the decline note (Enter in `approval-note`).
    pub fn requests_decline_submit(&mut self, store: &Store) -> Vec<String> {
        let note = self.requests.decline_note.clone();
        self.requests_decline(store, Some(note))
    }

    /// Closes the decline note without sending (Escape).
    pub fn requests_decline_cancel(&mut self) {
        self.requests.decline_open = false;
        self.announce();
    }

    /// Toggles the well expansion (⌘E / `approval-expand`).
    pub fn requests_toggle_well(&mut self) {
        self.requests.well_open = !self.requests.well_open;
        self.announce();
    }

    /// Moves the option cursor by `delta` (wraps).
    pub fn requests_move_cursor(&mut self, delta: i64) {
        let Some(item) = self.active_item() else {
            return;
        };
        let count = self.option_count(&item);
        if count == 0 {
            return;
        }
        let next = (self.cursor_of(&item) as i64 + delta).rem_euclid(count as i64);
        self.set_cursor(&item, next as usize);
        self.announce();
    }

    fn option_count(&self, item: &StackItem) -> usize {
        let provider = self.provider_kind();
        card_view(
            &self.requests,
            item,
            &provider,
            "",
            self.last_now_ms,
            self.settings_panel.privacy,
        )
        .options
        .len()
    }

    fn cursor_of(&self, item: &StackItem) -> usize {
        match item {
            StackItem::Approval(request)
                if matches!(
                    card_kind(request),
                    CardKind::Question
                        | CardKind::Select
                        | CardKind::TextForm
                        | CardKind::Elicitation
                ) =>
            {
                self.requests
                    .question
                    .as_ref()
                    .map_or(self.requests.cursor, |q| q.cursor)
            }
            _ => self.requests.cursor,
        }
    }

    fn set_cursor(&mut self, item: &StackItem, cursor: usize) {
        self.requests.cursor = cursor;
        if let StackItem::Approval(request) = item
            && matches!(
                card_kind(request),
                CardKind::Question | CardKind::Select | CardKind::TextForm | CardKind::Elicitation
            )
            && let Some(state) = &mut self.requests.question
        {
            state.cursor = cursor;
        }
    }

    /// Chooses option row `index` (click or digit).
    pub fn requests_choose(&mut self, store: &Store, index: usize) -> Vec<String> {
        let Some(item) = self.active_item() else {
            return Vec::new();
        };
        if self.requests.sending(item.id()) {
            return Vec::new();
        }
        self.set_cursor(&item, index);
        match &item {
            StackItem::Async(request) => self.async_choose(request, index),
            StackItem::Approval(request) => self.approval_choose(store, request, index),
        }
    }

    fn approval_choose(
        &mut self,
        store: &Store,
        request: &ApprovalRequest,
        index: usize,
    ) -> Vec<String> {
        if is_visual_answer(request) {
            return Vec::new();
        }
        if self.requests.proposal.is_some() {
            return Vec::new();
        }
        match card_kind(request) {
            CardKind::Question | CardKind::Select | CardKind::TextForm | CardKind::Elicitation => {
                self.question_choose(request, index)
            }
            CardKind::Confirm => match index {
                0 => self.respond(
                    &request.id,
                    ApprovalDecision::Submit {
                        response: serde_json::json!({ "confirmed": true }),
                    },
                ),
                1 => self.respond(
                    &request.id,
                    ApprovalDecision::Submit {
                        response: serde_json::json!({ "confirmed": false }),
                    },
                ),
                _ => self.requests_decline(store, None),
            },
            CardKind::Login | CardKind::Permission => {
                let provider = self.provider_kind();
                let item = StackItem::Approval(Box::new(request.clone()));
                let view = card_view(
                    &self.requests,
                    &item,
                    &provider,
                    "",
                    self.last_now_ms,
                    self.settings_panel.privacy,
                );
                let Some(row) = view.options.get(index) else {
                    return Vec::new();
                };
                let action = row.key.clone();
                if action == "cancel" || action == "stop" {
                    return self.requests_decline(store, None);
                }
                if action == "done" {
                    return Vec::new();
                }
                self.requests_act(store, &action, None)
            }
            CardKind::Secret | CardKind::Askpass | CardKind::Pick => Vec::new(),
            _ => {
                let built = approval_card(request, &self.provider_kind(), &self.thread_cwd());
                let Some(option) = built.options.get(index) else {
                    return Vec::new();
                };
                if option.decline {
                    self.requests.decline_open = true;
                    self.announce();
                    return Vec::new();
                }
                let decision = option.decision.clone();
                self.respond(&request.id, decision)
            }
        }
    }

    fn question_choose(&mut self, request: &ApprovalRequest, index: usize) -> Vec<String> {
        let questions = form_questions(request);
        let Some(state) = &mut self.requests.question else {
            return Vec::new();
        };
        if state.step >= questions.len() {
            state.step = index.min(questions.len().saturating_sub(1));
            state.cursor = 0;
            self.announce();
            return Vec::new();
        }
        let question = &questions[state.step];
        if index >= question.options.len() {
            state.custom_open = true;
            state.cursor = question.options.len();
            self.announce();
            return Vec::new();
        }
        let label = question.options[index].label.clone();
        state.cursor = index;
        let step = state.step;
        if let Some(slot) = state.touched.get_mut(step) {
            *slot = true;
        }
        if let Some(picked) = state.picked.get_mut(step) {
            if question.multi_select {
                if let Some(pos) = picked.iter().position(|l| l == &label) {
                    picked.remove(pos);
                } else {
                    picked.push(label);
                }
            } else {
                *picked = vec![label];
            }
        }
        self.announce();
        Vec::new()
    }

    fn async_choose(&mut self, request: &AsyncQuestionRequest, index: usize) -> Vec<String> {
        let step = self.requests.async_step;
        let Some(question) = request.questions.get(step) else {
            return Vec::new();
        };
        if index >= question.options.len() {
            self.requests.async_custom_open = true;
            self.requests.cursor = question.options.len();
            self.announce();
            return Vec::new();
        }
        let label = question.options[index].clone();
        if let Some(state) = &mut self.requests.async_state {
            if let Some(slot) = state.picked.get_mut(step) {
                *slot = Some(label);
            }
            if let Some(slot) = state.touched.get_mut(step) {
                *slot = true;
            }
        }
        self.requests.cursor = index;
        self.announce();
        Vec::new()
    }

    /// Digit key (1–9) on the active card.
    pub fn requests_digit(&mut self, store: &Store, digit: usize) -> Vec<String> {
        if digit == 0 {
            return Vec::new();
        }
        self.requests_choose(store, digit - 1)
    }

    /// Enter on the active card.
    pub fn requests_enter(&mut self, store: &Store) -> Vec<String> {
        let Some(item) = self.active_item() else {
            return Vec::new();
        };
        if self.requests.decline_open {
            return self.requests_decline_submit(store);
        }
        match &item {
            StackItem::Async(_) => self.async_next(store),
            StackItem::Approval(request) => {
                if is_visual_answer(request) {
                    return self.visual_send(store);
                }
                if self.requests.proposal.is_some() {
                    return self.proposal_accept(store);
                }
                match card_kind(request) {
                    CardKind::Question
                    | CardKind::Select
                    | CardKind::TextForm
                    | CardKind::Elicitation => self.question_next(store),
                    CardKind::Login => {
                        if self
                            .requests
                            .progress
                            .get(&request.id)
                            .is_some_and(|p| p.phase == RequestPhase::PasteCode)
                        {
                            self.login_submit_code(store)
                        } else {
                            let cursor = self.requests.cursor;
                            self.requests_choose(store, cursor)
                        }
                    }
                    CardKind::Secret | CardKind::Askpass => self.secret_submit(store),
                    CardKind::Pick => self.pick_submit(store, serde_json::json!({})),
                    _ => {
                        let cursor = self.requests.cursor;
                        self.requests_choose(store, cursor)
                    }
                }
            }
        }
    }

    /// Escape on the active card: close the note, open a held
    /// card, or cancel the turn.
    /// The card's primary button, dispatched by card kind.
    pub fn requests_primary(&mut self, store: &Store) -> Vec<String> {
        match self.active_item() {
            Some(StackItem::Async(_)) => self.async_next(store),
            Some(StackItem::Approval(request)) => match stack_kind(&request) {
                "question" | "form" => self.question_next(store),
                "visual" => self.visual_send(store),
                "coordinator" => self.proposal_accept(store),
                "login" => self.login_submit_code(store),
                "secret" => self.secret_submit(store),
                _ => self.requests_enter(store),
            },
            None => Vec::new(),
        }
    }

    /// The card's secondary button, dispatched by card kind.
    pub fn requests_secondary(&mut self, store: &Store) -> Vec<String> {
        match self.active_item() {
            Some(StackItem::Async(_)) => {
                self.async_back();
                Vec::new()
            }
            Some(StackItem::Approval(request)) => match stack_kind(&request) {
                "visual" => self.visual_skip(store),
                "coordinator" => self.proposal_decline(store),
                "question" | "form" => {
                    let step = self
                        .requests
                        .question
                        .as_ref()
                        .map_or(0, |state| state.step);
                    if step > 0 {
                        self.question_back();
                        Vec::new()
                    } else {
                        self.requests_decline_open();
                        Vec::new()
                    }
                }
                "login" | "permission" | "secret" | "pick" => self.requests_decline(store, None),
                _ => {
                    self.requests_decline_open();
                    Vec::new()
                }
            },
            None => Vec::new(),
        }
    }

    pub fn requests_escape(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        if self.requests.decline_open {
            self.requests_decline_cancel();
            return Vec::new();
        }
        let Some(item) = self.active_item() else {
            return Vec::new();
        };
        if self.requests.held(&item, self.last_now_ms) {
            self.requests_open();
            return Vec::new();
        }
        if let Some(state) = &mut self.requests.question
            && state.custom_open
        {
            state.custom_open = false;
            self.announce();
            return Vec::new();
        }
        match self.selected_id.clone() {
            Some(thread_id) => self.link.interrupt(&thread_id).send,
            None => Vec::new(),
        }
    }

    /// Key dispatch for the card (`up`/`down`/`enter`/`escape`/
    /// `cmd-e`/digits).
    pub fn requests_key(&mut self, store: &Store, key: &str) -> Vec<String> {
        match key {
            "up" => {
                self.requests_move_cursor(-1);
                Vec::new()
            }
            "down" => {
                self.requests_move_cursor(1);
                Vec::new()
            }
            "enter" => self.requests_enter(store),
            "escape" => self.requests_escape(store),
            "cmd-e" => {
                self.requests_toggle_well();
                Vec::new()
            }
            other => match other.parse::<usize>() {
                Ok(digit) if (1..=9).contains(&digit) => self.requests_digit(store, digit),
                _ => Vec::new(),
            },
        }
    }

    /// Updates the current question's custom answer draft.
    pub fn question_custom(&mut self, text: String) {
        if let Some(state) = &mut self.requests.question {
            let step = state.step;
            if let Some(slot) = state.custom.get_mut(step) {
                *slot = text;
            }
            if let Some(slot) = state.touched.get_mut(step) {
                *slot = true;
            }
            state.custom_open = true;
        }
        self.announce();
    }

    /// Adds an attachment to the current question (max 6).
    pub fn question_attach(&mut self, attachment: koko_protocol::requests::UserInputAttachment) {
        if let Some(state) = &mut self.requests.question {
            let step = state.step;
            if let Some(slot) = state.attachments.get_mut(step)
                && slot.len() < koko_protocol::requests::MAX_ANSWER_ATTACHMENTS
            {
                slot.push(attachment);
            }
        }
        self.announce();
    }

    /// Removes an attachment from the current question.
    pub fn question_detach(&mut self, index: usize) {
        if let Some(state) = &mut self.requests.question {
            let step = state.step;
            if let Some(slot) = state.attachments.get_mut(step)
                && index < slot.len()
            {
                slot.remove(index);
            }
        }
        self.announce();
    }

    /// Primary button on a question card (Next/Review/Send).
    pub fn question_next(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Approval(request)) = self.active_item() else {
            return Vec::new();
        };
        let questions = form_questions(&request);
        let Some(state) = &mut self.requests.question else {
            return Vec::new();
        };
        if !state.can_advance(&questions) {
            return Vec::new();
        }
        if state.step >= questions.len() || questions.len() <= 1 {
            return self.question_submit(&request, &questions);
        }
        state.step += 1;
        state.cursor = 0;
        state.custom_open = questions
            .get(state.step)
            .is_some_and(|q| q.options.is_empty() && q.allow_custom && !q.secret);
        self.requests.cursor = 0;
        self.announce();
        Vec::new()
    }

    fn question_submit(
        &mut self,
        request: &ApprovalRequest,
        questions: &[UserInputQuestion],
    ) -> Vec<String> {
        let Some(state) = &self.requests.question else {
            return Vec::new();
        };
        match state.answers(questions) {
            // Approving a plan takes the approval option alone; a
            // note beside it would silently keep Plan. Hold the
            // send and say so, keeping both the pick and the note.
            Ok(answers) if plan_note_blocks_approval(request, &answers) => {
                self.requests.error = "Approving the plan takes the approval option alone. Clear the note to start implementing, or pick another option.".to_string();
                self.announce();
                Vec::new()
            }
            Ok(answers) => self.respond(
                &request.id,
                ApprovalDecision::Submit {
                    response: normalized_submit(&answers),
                },
            ),
            Err(message) => {
                self.requests.error = message.to_string();
                self.announce();
                Vec::new()
            }
        }
    }

    /// Back button on a question card.
    pub fn question_back(&mut self) {
        if let Some(state) = &mut self.requests.question
            && state.step > 0
        {
            state.step -= 1;
            state.cursor = 0;
            self.requests.cursor = 0;
        }
        self.announce();
    }

    /// Jumps to a question step (review-row edit).
    pub fn question_edit_step(&mut self, step: usize) {
        if let Some(state) = &mut self.requests.question {
            state.step = step;
            state.cursor = 0;
            self.requests.cursor = 0;
        }
        self.announce();
    }

    /// `Wait for me` on a deadline question (`requests.act hold`).
    pub fn question_hold(&mut self, store: &Store) -> Vec<String> {
        self.requests_act(store, "hold", None)
    }

    /// Pauses/resumes a deadline countdown (hover/focus/typing).
    pub fn requests_deadline_pause(&mut self, store: &Store, paused: bool) -> Vec<String> {
        if self.requests.deadline_paused == paused {
            return Vec::new();
        }
        self.requests.deadline_paused = paused;
        self.requests_act(store, if paused { "pause" } else { "resume" }, None)
    }

    /// Updates the current async question's custom draft.
    pub fn async_custom(&mut self, text: String) {
        let step = self.requests.async_step;
        if let Some(state) = &mut self.requests.async_state {
            if let Some(slot) = state.custom.get_mut(step) {
                *slot = text;
            }
            if let Some(slot) = state.touched.get_mut(step) {
                *slot = true;
            }
        }
        self.requests.async_custom_open = true;
        self.announce();
    }

    /// Primary button on the async panel.
    pub fn async_next(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Async(request)) = self.active_item() else {
            return Vec::new();
        };
        if self.requests.async_step + 1 < request.questions.len() {
            self.requests.async_step += 1;
            self.requests.cursor = 0;
            self.requests.async_custom_open = false;
            self.announce();
            return Vec::new();
        }
        let Some(state) = &self.requests.async_state else {
            return Vec::new();
        };
        let Some(answers) = state.joined(&request) else {
            return Vec::new();
        };
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        // Settle once, as in respond(): no second threads.answer
        // while this async request is already sending.
        if self.requests.sending(&request.id) {
            return Vec::new();
        }
        self.requests.sending_id = request.id.clone();
        if let Some(state) = &mut self.requests.async_state {
            state.sending = true;
        }
        self.link
            .thread_answer(&thread_id, &request.id, &answers)
            .send
    }

    /// Back button on the async panel.
    pub fn async_back(&mut self) {
        if self.requests.async_step > 0 {
            self.requests.async_step -= 1;
            self.requests.cursor = 0;
            self.requests.async_custom_open = false;
        }
        self.announce();
    }

    /// Updates the secret-card value draft.
    pub fn secret_value(&mut self, text: String) {
        self.requests.secret_value = text;
        self.announce();
    }

    /// Toggles secret-card value reveal.
    pub fn secret_toggle_reveal(&mut self) {
        self.requests.secret_revealed = !self.requests.secret_revealed;
        self.announce();
    }

    /// Submits the secret/askpass card.
    pub fn secret_submit(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Approval(request)) = self.active_item() else {
            return Vec::new();
        };
        let value = self.requests.secret_value.clone();
        if value.is_empty() {
            return Vec::new();
        }
        let response = if request
            .input
            .get("confirm")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
        {
            serde_json::json!({ "confirmed": true })
        } else if request
            .input
            .get("mode")
            .and_then(serde_json::Value::as_str)
            == Some("value")
        {
            serde_json::json!({ "value": value })
        } else {
            serde_json::json!({ "secret": value })
        };
        self.requests.secret_value.clear();
        self.respond(&request.id, ApprovalDecision::Submit { response })
    }

    /// Composer text changed: scan for a caught secret.
    pub fn secret_scan_text(&mut self, previous: &str, next: &str) {
        if let Some(catch) = &self.requests.secret_catch {
            self.requests.secret_catch = catch.relocate(next);
            if self.requests.secret_catch.is_some() {
                return;
            }
        }
        let kept = self.requests.secret_kept.clone();
        self.requests.secret_catch = SecretCatch::scan(previous, next, &kept);
        if let Some(catch) = &self.requests.secret_catch {
            self.requests.secret_name = catch.secret.name.clone();
        }
    }

    /// `Keep as text` on the secret-catch strip.
    pub fn secret_keep(&mut self) {
        if let Some(catch) = self.requests.secret_catch.take() {
            self.requests.secret_kept = catch.keep_as_text();
        }
        self.announce();
    }

    /// Opens the manual add-secret strip (palette entry).
    pub fn secret_manual_open(&mut self) {
        self.requests.manual_secret = true;
        self.requests.manual_value.clear();
        if self.requests.secret_file.is_empty() {
            self.requests.secret_file = ".env.local".to_string();
        }
        self.announce();
    }

    /// Manual secret value draft.
    pub fn secret_manual_value_set(&mut self, text: String) {
        self.requests.manual_value = text;
        self.announce();
    }

    /// Closes the manual add-secret strip.
    pub fn secret_manual_cancel(&mut self) {
        self.requests.manual_secret = false;
        self.requests.manual_value.clear();
        self.requests.secret_check = None;
        self.announce();
    }

    /// `Store privately` on the secret-catch strip.
    pub fn secret_store_open(&mut self) {
        if let Some(catch) = &mut self.requests.secret_catch {
            catch.open_name_form();
        }
        if self.requests.secret_file.is_empty() {
            self.requests.secret_file = ".env.local".to_string();
        }
        self.announce();
    }

    /// Back from the secret name form.
    pub fn secret_store_cancel(&mut self) {
        if let Some(catch) = &mut self.requests.secret_catch {
            catch.cancel_name_form();
        }
        self.announce();
    }

    /// Secret-catch name draft.
    pub fn secret_name(&mut self, text: String) {
        self.requests.secret_name = text;
        self.announce();
    }

    /// Secret-catch target file draft; re-checks the target.
    pub fn secret_file(&mut self, store: &Store, text: String) -> Vec<String> {
        let _ = store;
        self.requests.secret_file = text;
        self.secret_check_target()
    }

    /// Asks the daemon whether the secret target file is safe.
    pub fn secret_check_target(&mut self) -> Vec<String> {
        let Some(project) = self.composer_project() else {
            return Vec::new();
        };
        self.link
            .surface_call(
                "secrets.target",
                "secrets.target",
                serde_json::json!({
                    "project_id": project,
                    "file": self.requests.secret_file,
                    "name": self.requests.secret_name,
                }),
            )
            .send
    }

    /// Confirms storing the caught secret; replaces it in the
    /// draft with its `$NAME` token on success (the Surface event
    /// carries the outcome; see `requests_on_surface`).
    pub fn secret_confirm(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        if self.requests.secret_check.is_some_and(|c| c.blocked()) {
            return Vec::new();
        }
        let Some(project) = self.composer_project() else {
            return Vec::new();
        };
        let value = if self.requests.manual_secret {
            if self.requests.manual_value.trim().is_empty() {
                return Vec::new();
            }
            self.requests.manual_value.clone()
        } else {
            let Some(catch) = &self.requests.secret_catch else {
                return Vec::new();
            };
            if catch.phase != SecretCatchPhase::Name {
                return Vec::new();
            }
            catch.secret.value.clone()
        };
        self.link
            .surface_call(
                "secrets.store",
                "secrets.store",
                serde_json::json!({
                    "project_id": project,
                    "file": self.requests.secret_file,
                    "name": self.requests.secret_name,
                    "value": value,
                }),
            )
            .send
    }

    /// Folds a `secrets.*` surface result.
    pub fn requests_on_surface(&mut self, tag: &str, result: &serde_json::Value) {
        match tag {
            "secrets.target" => {
                self.requests.secret_check = Some(SecretTargetCheck {
                    exists: result
                        .get("exists")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false),
                    ignored: result
                        .get("ignored")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false),
                    tracked: result
                        .get("tracked")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false),
                    replaces: result
                        .get("replaces")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false),
                });
            }
            "secrets.store" => {
                if self.requests.manual_secret {
                    self.requests.manual_secret = false;
                    self.requests.manual_value.clear();
                    self.composer.feedback = koko_core::composer::secret_stored_feedback(
                        &self.requests.secret_name.clone(),
                        &self.requests.secret_file.clone(),
                        result
                            .get("gitignore_updated")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false),
                    );
                }
                if let Some(catch) = self.requests.secret_catch.take() {
                    let name = self.requests.secret_name.clone();
                    let key = self.composer_key();
                    let replaced = self
                        .composer
                        .drafts
                        .get(&key)
                        .map(|draft| catch.secret.replace_with_stored(&draft.text, &name));
                    if let Some(text) = replaced {
                        if let Some(draft) = self.composer.drafts.get_mut(&key) {
                            draft.text = text.clone();
                        }
                        let caret = koko_core::composer::utf16_len(&text);
                        self.restore_editor(text, caret);
                    }
                    self.composer.feedback = koko_core::composer::secret_stored_feedback(
                        &name,
                        &self.requests.secret_file,
                        result
                            .get("gitignore_updated")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false),
                    );
                }
                self.requests.secret_check = None;
            }
            _ => {}
        }
        self.announce();
    }

    /// Folds a `secrets.*` surface failure.
    pub fn requests_on_surface_failed(&mut self, tag: &str, message: &str) {
        if tag == "secrets.store" || tag == "secrets.target" {
            self.requests.error = message.to_string();
            self.announce();
        }
    }

    /// Dispatches a `requests.act` action on the active card.
    pub fn requests_act(
        &mut self,
        store: &Store,
        action: &str,
        value: Option<String>,
    ) -> Vec<String> {
        let _ = store;
        let Some(item) = self.active_item() else {
            return Vec::new();
        };
        let params = RequestsActParams {
            approval_id: item.id().to_string(),
            action: action.to_string(),
            value,
        };
        self.link.requests_act(&params).send
    }

    /// Login code draft.
    pub fn login_code(&mut self, text: String) {
        self.requests.code_text = text;
        self.announce();
    }

    /// Submits the pasted login code.
    pub fn login_submit_code(&mut self, store: &Store) -> Vec<String> {
        let code = self.requests.code_text.trim().to_string();
        if code.is_empty() {
            return Vec::new();
        }
        self.requests.code_text.clear();
        self.requests_act(store, "paste", Some(code))
    }

    /// Toggles one coordinator change row.
    pub fn proposal_toggle(&mut self, path: &str) {
        if let Some(card) = &mut self.requests.proposal
            && let Some(change) = card.changes.iter_mut().find(|c| c.path == path)
        {
            change.selected = !change.selected;
        }
        self.announce();
    }

    /// Edits the coordinator brief draft.
    pub fn proposal_brief(&mut self, text: String) {
        if let Some(card) = &mut self.requests.proposal {
            card.brief_text = Some(text);
        }
        self.announce();
    }

    /// Accepts the coordinator proposal.
    pub fn proposal_accept(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Approval(request)) = self.active_item() else {
            return Vec::new();
        };
        let Some(card) = &self.requests.proposal else {
            return Vec::new();
        };
        if !card.accept_enabled() {
            return Vec::new();
        }
        let response = match card.kind {
            ProposalKind::Brief => {
                serde_json::json!({ "text": card.brief_text.clone().unwrap_or_default() })
            }
            ProposalKind::Settings | ProposalKind::Notes => {
                serde_json::json!({ "accepted": card.accepted_paths() })
            }
            ProposalKind::Git => serde_json::json!({}),
        };
        self.respond(&request.id, ApprovalDecision::Submit { response })
    }

    /// Declines the coordinator proposal.
    pub fn proposal_decline(&mut self, store: &Store) -> Vec<String> {
        self.requests_decline(store, None)
    }

    /// Submits a pick-card result object.
    pub fn pick_submit(&mut self, store: &Store, result: serde_json::Value) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Approval(request)) = self.active_item() else {
            return Vec::new();
        };
        self.respond(&request.id, ApprovalDecision::Submit { response: result })
    }

    /// Records a visual-answer draft from the page.
    pub fn visual_draft(&mut self, label: String, answer_json: String) {
        self.requests.visual_draft = label;
        self.requests.visual_draft_json = answer_json;
        self.announce();
    }

    /// Sends the drafted visual answer.
    pub fn visual_send(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Approval(request)) = self.active_item() else {
            return Vec::new();
        };
        if self.requests.visual_draft.is_empty() {
            return Vec::new();
        }
        let answer: serde_json::Value = serde_json::from_str(&self.requests.visual_draft_json)
            .unwrap_or_else(|_| serde_json::json!(self.requests.visual_draft));
        self.respond(
            &request.id,
            ApprovalDecision::Submit {
                response: serde_json::json!({
                    "answer": answer,
                    "label": self.requests.visual_draft,
                }),
            },
        )
    }

    /// Skips the visual answer.
    pub fn visual_skip(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Approval(request)) = self.active_item() else {
            return Vec::new();
        };
        self.respond(
            &request.id,
            ApprovalDecision::Deny {
                reason: Some("skipped".to_string()),
            },
        )
    }

    /// Answers the visual with a typed composer reply.
    pub fn visual_reply(&mut self, store: &Store, text: &str) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Approval(request)) = self.active_item() else {
            return Vec::new();
        };
        self.respond(
            &request.id,
            ApprovalDecision::Submit {
                response: serde_json::json!({ "reply": text }),
            },
        )
    }

    /// Deadline-record `Change answer`: queues the correction.
    pub fn record_change_answer(
        &mut self,
        store: &Store,
        question: &str,
        chose: &str,
        rather: &str,
    ) -> Vec<String> {
        self.queue_text(
            store,
            format!("I'd rather have “{rather}” for “{question}” instead of “{chose}”."),
        )
    }

    /// Restart-expired record `Reply in chat`: queues the answer.
    pub fn record_reply_in_chat(
        &mut self,
        store: &Store,
        question: &str,
        answer: &str,
    ) -> Vec<String> {
        self.queue_text(store, format!("For “{question}”: {answer}"))
    }

    /// Refreshes pending requests from the daemon.
    pub fn requests_refresh(&mut self) -> Vec<String> {
        let thread = self.selected_id.clone();
        let mut frames = self.link.approvals_list(thread.as_deref()).send;
        frames.extend(self.link.requests_progress(thread.as_deref()).send);
        frames
    }

    /// Folds `RequestAnswered`.
    pub fn requests_on_answered(&mut self, approval_id: &str) {
        // An answered question's typed draft is settled, not expired.
        self.requests
            .expired
            .retain(|draft| draft.key != approval_id);
        if self.requests.sending_id == approval_id {
            self.requests.sending_id.clear();
        }
        // A settled secret/askpass value must not linger in view
        // state (the daemon redacts stored/broadcast copies; the
        // client drops its draft on settle, success or decline).
        self.requests.secret_value.clear();
        self.requests.secret_revealed = false;
        self.requests.code_text.clear();
        if let Some(state) = &mut self.requests.question {
            state.sending = false;
        }
        if let Some(state) = &mut self.requests.async_state {
            state.sending = false;
        }
        self.announce();
    }

    /// Composer lines expired questions in the open thread would
    /// restore, in expiry order. Empty means no notice to show.
    #[must_use]
    pub fn requests_expired_lines(&self) -> Vec<String> {
        let Some(thread_id) = &self.selected_id else {
            return Vec::new();
        };
        self.requests
            .expired
            .iter()
            .filter(|draft| &draft.thread_id == thread_id)
            .flat_map(|draft| draft.lines.clone())
            .collect()
    }

    /// Restores expired-question answers into the open thread's
    /// composer as editable text and forgets the drafts. Nothing is
    /// sent. False when there is nothing to restore.
    pub fn requests_expired_restore(&mut self) -> bool {
        let lines = self.requests_expired_lines();
        if lines.is_empty() {
            return false;
        }
        let Some(thread_id) = self.selected_id.clone() else {
            return false;
        };
        let merged = merge_restore_text(&self.draft_mut().text.clone(), &lines);
        self.draft_mut().text = merged.clone();
        self.composer.persist_dirty = true;
        let caret = utf16_len(&merged);
        self.restore_editor(merged, caret);
        self.requests
            .expired
            .retain(|draft| draft.thread_id != thread_id);
        self.announce();
        true
    }

    /// Forgets the open thread's expired-question drafts.
    pub fn requests_expired_dismiss(&mut self) {
        if let Some(thread_id) = &self.selected_id {
            self.requests
                .expired
                .retain(|draft| &draft.thread_id != thread_id);
        }
        self.announce();
    }

    /// Folds `RequestFailed`: the card stays with failure copy.
    pub fn requests_on_failed(&mut self, approval_id: &str, message: &str) {
        if self.requests.sending_id == approval_id {
            self.requests.sending_id.clear();
        }
        if let Some(state) = &mut self.requests.question {
            state.sending = false;
        }
        if let Some(state) = &mut self.requests.async_state {
            state.sending = false;
        }
        self.requests.error = if message.is_empty() {
            SEND_FAILED.to_string()
        } else {
            message.to_string()
        };
        self.announce();
    }

    /// Folds `RequestProgress`.
    pub fn requests_on_progress(&mut self, progress: RequestProgress) {
        self.requests
            .progress
            .insert(progress.approval_id.clone(), progress);
        self.announce();
    }

    /// Folds `ApprovalsListed`: reconciles the open thread's
    /// pending approvals with the daemon's unresolved list.
    pub fn requests_on_listed(&mut self, approvals: Vec<ApprovalRequest>) {
        if let Some(state) = &mut self.transcript {
            let thread_id = state.thread_id.clone();
            state.pending_approvals = approvals
                .into_iter()
                .filter(|a| a.thread_id.is_empty() || a.thread_id == thread_id)
                .collect();
        }
        let _ = self.requests_sync();
        self.announce();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koko_protocol::requests::UserInputOption;

    fn approval(tool: &str, input: serde_json::Value) -> StackItem {
        StackItem::Approval(Box::new(ApprovalRequest {
            id: "a1".to_string(),
            thread_id: "t1".to_string(),
            tool_name: tool.to_string(),
            input,
            summary: "bash: git status".to_string(),
            ..Default::default()
        }))
    }

    #[test]
    fn stack_badge_and_slivers() {
        let ui = RequestsUi::default();
        let items = vec![
            approval("Bash", serde_json::json!({"command": "ls"})),
            approval("Bash", serde_json::json!({"command": "pwd"})),
        ];
        let view = stack_view(&ui, &items, "claude-code", 1_000);
        assert!(view.visible);
        assert_eq!(view.badge, "1 of 2");
        assert_eq!(view.slivers, 1.0);
        assert!(!view.blocking);
        assert!(!view.held);
    }

    #[test]
    fn typing_guard_holds_blocking_cards() {
        let mut ui = RequestsUi {
            typing_last_ms: 10_000,
            ..Default::default()
        };
        let question = approval("koko_ask_user", serde_json::json!({}));
        assert!(ui.held(&question, 10_500));
        assert!(!ui.held(&question, 12_000));
        ui.typing_opened = true;
        assert!(!ui.held(&question, 10_500));
        let tool = approval("Bash", serde_json::json!({"command": "ls"}));
        ui.typing_opened = false;
        assert!(!ui.held(&tool, 10_500));
    }

    #[test]
    fn approval_card_rows_and_well_clamp() {
        let ui = RequestsUi::default();
        let item = approval(
            "Bash",
            serde_json::json!({"command": "a && b; c | d && e && f && g && h"}),
        );
        let card = card_view(
            &ui,
            &item,
            "claude-code",
            "/home/test/project",
            0,
            PrivacyMask::default(),
        );
        assert_eq!(card.title, "Run this command?");
        assert_eq!(card.options[0].test_id, "approval-row-1");
        assert_eq!(card.options[0].label, "Run once");
        assert!(card.options.last().unwrap().decline);
        assert_eq!(card.well_lines.len(), COMMAND_CLAMP);
        assert_eq!(card.well_expand_label, "Show all 8 lines");
        assert_eq!(card.well_lines[0].mark, "$");
    }

    #[test]
    fn question_card_steps_review_and_custom() {
        let mut ui = RequestsUi::default();
        let item = StackItem::Approval(Box::new(ApprovalRequest {
            id: "q1".to_string(),
            tool_name: "koko_ask_user".to_string(),
            questions: vec![
                UserInputQuestion {
                    id: "layout".to_string(),
                    header: Some("Layout".to_string()),
                    question: "Layout?\n\nPick one.".to_string(),
                    options: vec![
                        UserInputOption {
                            label: "Grid".to_string(),
                            ..Default::default()
                        },
                        UserInputOption {
                            label: "List".to_string(),
                            ..Default::default()
                        },
                    ],
                    allow_custom: true,
                    ..Default::default()
                },
                UserInputQuestion {
                    id: "scope".to_string(),
                    question: "Scope?".to_string(),
                    multi_select: true,
                    options: vec![UserInputOption {
                        label: "Workspace".to_string(),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            ],
            ..Default::default()
        }));
        ui.ensure_active(Some(&item));
        let card = card_view(
            &ui,
            &item,
            "claude-code",
            "/home/test/project",
            0,
            PrivacyMask::default(),
        );
        assert_eq!(card.title, "Layout?");
        assert_eq!(card.body, "Pick one.");
        assert_eq!(card.step_label, "Layout · 1 of 2");
        assert_eq!(card.options[0].tag, "Default");
        assert_eq!(card.options.last().unwrap().label, "Something else…");
        assert_eq!(card.primary_label, "Next");
        assert!(card.primary_enabled);
        if let Some(state) = &mut ui.question {
            state.step = 2;
            state.picked[1] = vec!["Workspace".to_string()];
        }
        let card = card_view(
            &ui,
            &item,
            "claude-code",
            "/home/test/project",
            0,
            PrivacyMask::default(),
        );
        assert!(card.review);
        assert_eq!(card.title, "Review your answers");
        assert_eq!(card.options[0].description, "Grid");
        assert_eq!(card.primary_label, "Send");
    }

    #[test]
    fn deadline_labels() {
        assert_eq!(wait_text(45_000), "45 s");
        assert_eq!(wait_text(600_000), "10 min");
        assert_eq!(wait_text(5_400_000), "1 h 30 min");
        let progress = RequestProgress {
            phase: RequestPhase::Asking,
            remaining_ms: Some(90_000),
            ..Default::default()
        };
        assert_eq!(
            deadline_label(Some(&progress), 0),
            "Answering automatically in 1 min"
        );
        assert_eq!(
            parse_rfc3339_ms("2026-12-10T00:00:00Z"),
            Some(1_796_860_800_000)
        );
    }

    #[test]
    fn toast_copy() {
        let item = approval("Bash", serde_json::json!({}));
        let toast = toast_for(&item, "claude-code");
        assert_eq!(toast.body, "Needs approval: bash: git status");
        assert!(toast.sticky);
    }

    #[test]
    fn proposal_settings_card() {
        let item = approval(
            "koko_coordinator_settings",
            serde_json::json!({
                "changes": [
                    {"path": "lead_autonomy", "label": "Before starting work", "old": "Act", "new": "Propose large"}
                ]
            }),
        );
        let StackItem::Approval(request) = &item else {
            panic!("approval");
        };
        let card = build_proposal(request).expect("proposal");
        assert_eq!(card.current_accept_label(), "Apply 1 change");
        assert_eq!(card.accepted_paths(), vec!["lead_autonomy"]);
        let mut ui = RequestsUi::default();
        ui.ensure_active(Some(&item));
        let view = card_view(&ui, &item, "claude-code", "", 0, PrivacyMask::default());
        assert_eq!(view.kind, "coordinator");
        assert_eq!(view.changes[0].test_id, "coordinator-setting-lead_autonomy");
        assert_eq!(view.changes[0].detail, "Act → Propose large");
    }

    #[test]
    fn form_questions_fallback() {
        let StackItem::Approval(request) = approval(
            "ui_select",
            serde_json::json!({"message": "Pick", "options": ["a", "b"]}),
        ) else {
            panic!("approval");
        };
        let questions = form_questions(&request);
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].options.len(), 2);
        assert_eq!(question_title(&questions[0]), "Pick");
    }
}
