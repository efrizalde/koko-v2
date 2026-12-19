//! Request card view shapes and label helpers.

use super::*;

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
    /// Effective sign-in page to open (login card; the handoff
    /// URL when the return is caught here, else the progress
    /// URL; empty while a catch is in flight or still owed).
    pub login_url: String,
    /// Machine the login signs in on (empty = this computer).
    pub login_remote: String,
    /// Paste-the-callback-address form shows (login fallback).
    pub callback_visible: bool,
    /// Why the address is asked for (empty = form hidden).
    pub callback_why: String,
    /// Callback input placeholder (`http://localhost:PORT/…`).
    pub callback_placeholder: String,
    /// Callback-address draft.
    pub callback_text: String,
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
            Value::str(&self.login_url),
            Value::str(&self.login_remote),
            Value::Bool(self.callback_visible),
            Value::str(&self.callback_why),
            Value::str(&self.callback_placeholder),
            Value::str(&self.callback_text),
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

/// The expired-question restore notice above the thread
/// composer (`expired-notice`): typed answers whose question
/// left the stack unanswered, offered back as editable composer
/// text. Restore sends nothing; dismiss forgets the drafts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExpiredNoticeView {
    /// The notice renders.
    pub visible: bool,
    /// Notice title.
    pub title: String,
    /// Second line (restore copy; nothing is sent).
    pub line: String,
    /// Restore button label.
    pub restore_label: String,
    /// Dismiss button label.
    pub dismiss_label: String,
}

impl ExpiredNoticeView {
    /// Contract value (record, declaration order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            Value::Bool(self.visible),
            Value::str(&self.title),
            Value::str(&self.line),
            Value::str(&self.restore_label),
            Value::str(&self.dismiss_label),
        ])
    }
}

/// Notice for the open thread's restorable expired-answer lines
/// (one line per answered question). No lines, no notice.
#[must_use]
pub fn expired_notice_view(lines: &[String]) -> ExpiredNoticeView {
    match lines.len() {
        0 => ExpiredNoticeView::default(),
        1 => ExpiredNoticeView {
            visible: true,
            title: "A question expired before your answer was sent".to_string(),
            line: "Restore your typed answer into the composer? Nothing will be sent.".to_string(),
            restore_label: "Restore answer".to_string(),
            dismiss_label: "Dismiss".to_string(),
        },
        count => ExpiredNoticeView {
            visible: true,
            title: "Questions expired before your answers were sent".to_string(),
            line: format!(
                "Restore your {count} typed answers into the composer? Nothing will be sent."
            ),
            restore_label: "Restore answers".to_string(),
            dismiss_label: "Dismiss".to_string(),
        },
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
pub fn clamped_well(well: &CardWell, state: WellState) -> (Vec<RequestWellLine>, String) {
    let clamp = if well.kind == "diff" {
        DIFF_CLAMP
    } else {
        COMMAND_CLAMP
    };
    let total = well.lines.len();
    let shown = if state == WellState::Open || total <= clamp {
        total
    } else {
        clamp
    };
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
    } else if state == WellState::Open {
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

pub(super) fn panel_test_id(kind: &str) -> &'static str {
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

pub(super) fn hint_line(send: SendState) -> String {
    if send == SendState::Sending {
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
