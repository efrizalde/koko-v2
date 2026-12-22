//! Pending-stack state: stack items, interaction state, proposal building.

use super::*;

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
    /// Card with a `requests.act` step in flight (empty =
    /// none): a second press of the same row (browser,
    /// retry, cancel, terminal, …) must not drive the
    /// daemon step twice behind the first.
    pub act_pending_id: String,
    /// The in-flight `requests.act` action word.
    pub act_pending_action: String,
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
    /// Cross-machine login handoff state for one card.
    pub login: Option<LoginHandoffUi>,
    /// Ids this daemon calls itself (`machine_id`,
    /// `environment_id`); a login naming another machine signs
    /// in there.
    pub local_machine_ids: Vec<String>,
    /// Local daemon advertises `requests.login.handoff.v1`.
    pub login_handoff_feature: bool,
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
    /// A `secrets.store` call is in flight: a second
    /// confirm must not store the same secret again
    /// behind it (its failure would paint over the
    /// first store's success).
    pub secret_storing: bool,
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

    /// Whether this exact `requests.act` step is already
    /// in flight for `id`. A different row (cancel behind
    /// browser) still goes through and takes the slot.
    #[must_use]
    pub fn act_pending(&self, id: &str, action: &str) -> bool {
        !self.act_pending_id.is_empty()
            && self.act_pending_id == id
            && self.act_pending_action == action
    }

    /// Settles the in-flight `requests.act` step for `id`:
    /// its answer, failure, or progress landed, or the
    /// card/link went away under it.
    pub fn settle_act(&mut self, id: &str) {
        if self.act_pending_id == id {
            self.act_pending_id.clear();
            self.act_pending_action.clear();
        }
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
        // The outgoing card's act step is settled or lost
        // with it; the incoming card must not inherit a
        // guard against its own same-named row.
        self.act_pending_id.clear();
        self.act_pending_action.clear();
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
            // Change paths address the setting/note verbatim
            // (toggle, test id, accepted list): a padded
            // spelling twins the canonical row, a blank one
            // renders a selected row naming nothing, and a
            // repeat applies twice. First mention wins.
            let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
            let changes = input
                .get("changes")
                .and_then(serde_json::Value::as_array)
                .map_or_default(|rows| {
                    rows.iter()
                        .filter_map(|row| {
                            let text = |key: &str| {
                                row.get(key)
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or_default()
                                    .trim()
                                    .to_string()
                            };
                            let path = text("path");
                            if path.is_empty() || !seen.insert(path.clone()) {
                                return None;
                            }
                            Some(ProposalChange {
                                path,
                                label: text("label"),
                                old_label: text("old"),
                                new_label: text("new"),
                                selected: true,
                            })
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
    // The action word selects the card verbatim: a padded
    // " push " fell through to the open-PR card, and padded
    // branch/remote/base rendered (and named) a ref nobody
    // proposed. A blank remote is the default origin.
    let text = |key: &str| {
        input
            .get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim()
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
