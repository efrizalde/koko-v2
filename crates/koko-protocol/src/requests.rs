//! Interactive request wire types (M5): normalized questions,
//! async questions, request progress, and the RPC params/results
//! for approvals, answers, request actions and revert.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::transcript::{ApprovalDecision, ApprovalRequest};

/// Most attachments on one answer.
pub const MAX_ANSWER_ATTACHMENTS: usize = 6;

/// One question of a request, whatever harness asked it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct UserInputQuestion {
    /// The key the answer goes under.
    #[serde(default)]
    pub id: String,
    /// A very short label, e.g. "Layout".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    /// The question (Markdown).
    #[serde(default)]
    pub question: String,
    /// Selectable options (empty for free-text questions).
    #[serde(default)]
    pub options: Vec<UserInputOption>,
    /// More than one option may be chosen.
    #[serde(default)]
    pub multi_select: bool,
    /// The user may write their own answer.
    #[serde(default)]
    pub allow_custom: bool,
    /// The answer is hidden in the transcript.
    #[serde(default)]
    pub secret: bool,
    /// The harness can take files/images with the answer.
    #[serde(default)]
    pub attachments: bool,
}

/// One selectable option of a question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UserInputOption {
    /// Option label (the answer text for most harnesses).
    #[serde(default)]
    pub label: String,
    /// Supporting description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Preview shown while focused (Markdown, capped daemon-side).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    /// The harness's own id for the option (Cursor).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// The answer to one question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UserInputAnswer {
    /// [`UserInputQuestion::id`].
    pub id: String,
    /// Option labels, or the user's own text.
    #[serde(default)]
    pub answers: Vec<String>,
    /// Files/images sent with the answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<UserInputAttachment>,
}

/// A file or picture sent with an answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UserInputAttachment {
    /// `image`, `file` or `window`.
    #[serde(default)]
    pub kind: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// An uploaded image or capture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<String>,
    /// An absolute path, for a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// Whether a waiting request asks the user to answer or to approve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PendingRequestKind {
    /// Approve/decline a tool call or card.
    #[default]
    Approval,
    /// Answer questions.
    Question,
}

/// Who answered a request when it was not the user: a delegating agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RequestAnswerer {
    /// The answering agent's thread.
    #[serde(default)]
    pub thread_id: String,
    /// Its title.
    #[serde(default)]
    pub title: String,
}

/// Tool names whose requests are questions rather than approvals.
pub const USER_INPUT_TOOLS: &[&str] = &[
    "AskUserQuestion",
    "koko_request_secret",
    "koko_visual_answer",
    "koko_request_pick",
    "koko_request_login",
    "koko_askpass",
    "koko_request_permission",
    "koko_coordinator_brief",
    "koko_coordinator_settings",
    "koko_coordinator_notes",
    "request_user_input",
    "opencode_question",
    "cursor_ask_question",
    "koko_ask_user",
    "mcp_elicitation",
    "ui_select",
    "ui_input",
    "ui_editor",
    "ui_confirm",
];

/// Whether a tool name asks the user a question.
#[must_use]
pub fn is_user_input_tool(tool_name: &str) -> bool {
    USER_INPUT_TOOLS.contains(&tool_name)
}

/// Builds the normalized Submit response (`{"koko_answers":[…]}`).
#[must_use]
pub fn normalized_submit(answers: &[UserInputAnswer]) -> Value {
    serde_json::json!({ "koko_answers": answers })
}

/// Validates normalized answers against their questions the way the
/// daemon's `encode_answers` does, returning the reference failure
/// copy when invalid. `None` means the daemon will accept them.
#[must_use]
pub fn validate_answers(
    questions: &[UserInputQuestion],
    answers: &[UserInputAnswer],
) -> Option<&'static str> {
    const MISMATCH: &str =
        "The response does not match this request. Check the answers and try again.";
    if answers.len() != questions.len() {
        return Some(MISMATCH);
    }
    for (question, answer) in questions.iter().zip(answers) {
        if answer.id != question.id {
            return Some(MISMATCH);
        }
        if answer.attachments.len() > MAX_ANSWER_ATTACHMENTS {
            return Some(MISMATCH);
        }
        if !answer.attachments.is_empty() && !question.attachments {
            return Some(MISMATCH);
        }
        let texts: Vec<&str> = answer
            .answers
            .iter()
            .map(|a| a.trim())
            .filter(|a| !a.is_empty())
            .collect();
        if texts.is_empty() && answer.attachments.is_empty() {
            return Some(MISMATCH);
        }
        // A single choice may carry a short note after the picked
        // option, where a written answer is already accepted:
        // exactly [option, note]. Exact questions (no written
        // answer, or a secret) stay one value. Mirrors the daemon's
        // encode_answers (koko main v0.3.2).
        let option_note = !question.multi_select
            && texts.len() == 2
            && question.allow_custom
            && !question.secret
            && question.options.iter().any(|o| o.label == texts[0]);
        if !question.multi_select && texts.len() > 1 && !option_note {
            return Some(MISMATCH);
        }
        if !question.options.is_empty() && !question.allow_custom {
            for text in &texts {
                if !question.options.iter().any(|o| o.label == *text) {
                    return Some(MISMATCH);
                }
            }
        }
    }
    None
}

/// Tool name of the daemon's computer-use consent card.
pub const COMPUTER_CONSENT_TOOL: &str = "koko_computer_use";
/// How long a computer-use consent card ignores answers after it
/// appears (ms), so a click meant for something else cannot hand
/// over the cursor. The daemon enforces the same floor and refuses
/// (does not queue) an early answer; the client mirrors it so the
/// card never sends an answer the daemon will reject.
pub const COMPUTER_ANSWER_FLOOR_MS: i64 = 750;

/// Whether a request is the daemon's computer-use consent card.
#[must_use]
pub fn is_computer_consent(request: &ApprovalRequest) -> bool {
    request.tool_name == COMPUTER_CONSENT_TOOL
}

/// How long a card ignores answers after it appears (ms): the
/// computer-consent floor, else zero.
#[must_use]
pub fn answer_floor_ms(request: &ApprovalRequest) -> i64 {
    if is_computer_consent(request) {
        COMPUTER_ANSWER_FLOOR_MS
    } else {
        0
    }
}

/// The exact plan-approval form a request presents, when it is one:
/// an `ExitPlanMode` card, or an `AskUserQuestion` marked
/// `koko_plan_exit` whose shown question is exactly the provider's
/// form (one question, option labels in order, no duplicate ids or
/// labels, at least two options, a named approval option). A
/// malformed or unmarked form returns `None` and is never guessed
/// at. Mirrors the daemon's `ApprovalRequest::is_plan_approval`
/// form check (koko main v0.3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanExitForm {
    /// The provider's id for the approval option.
    pub approve_option_id: String,
    /// The approval option's label, as shown.
    pub approve_label: String,
    /// The question text the answer goes under.
    pub question: String,
    /// Every option label, in presented order.
    pub option_labels: Vec<String>,
}

/// The exact plan-exit form `request` presents, if any. See
/// [`PlanExitForm`]; `ExitPlanMode` cards carry no structured form
/// and return `None` here (their approval is the allow decision).
#[must_use]
pub fn plan_exit_form(request: &ApprovalRequest) -> Option<PlanExitForm> {
    if request.tool_name != "AskUserQuestion" {
        return None;
    }
    let exit = request.input.get("koko_plan_exit")?;
    let approve_id = exit.get("approve_option_id").and_then(Value::as_str)?;
    let options = exit.get("options").and_then(Value::as_array)?;
    let mut ids = std::collections::HashSet::new();
    let mut labels = std::collections::HashSet::new();
    let mut approve_label = None;
    let mut option_labels = Vec::new();
    for option in options {
        let id = option.get("id").and_then(Value::as_str)?;
        let label = option.get("label").and_then(Value::as_str)?;
        if !ids.insert(id) || !labels.insert(label) {
            return None;
        }
        if id == approve_id {
            approve_label = Some(label.to_string());
        }
        option_labels.push(label.to_string());
    }
    let approve_label = approve_label?;
    if options.len() < 2 {
        return None;
    }
    let questions = request.input.get("questions").and_then(Value::as_array)?;
    let [question] = questions.as_slice() else {
        return None;
    };
    let text = question.get("question").and_then(Value::as_str)?;
    let shown: Vec<Option<&str>> = question
        .get("options")
        .and_then(Value::as_array)
        .map(|options| {
            options
                .iter()
                .map(|option| option.get("label").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    let presented: Vec<Option<&str>> = option_labels
        .iter()
        .map(|label| Some(label.as_str()))
        .collect();
    if shown != presented {
        return None;
    }
    Some(PlanExitForm {
        approve_option_id: approve_id.to_string(),
        approve_label,
        question: text.to_string(),
        option_labels,
    })
}

/// Whether `decision` approves `request` as the provider's own
/// plan-approval prompt, in the exact form presented: an
/// `ExitPlanMode` card allowed, or a structured exit-plan question
/// answered with its approval option and nothing else (by label or
/// id, in the native `answers` map or this client's normalized
/// `koko_answers`, which the daemon converts before its own check).
/// Refining, cancelling, a note beside the approval, a malformed
/// form, or any other question is not a plan approval and leaves
/// Plan in place.
#[must_use]
pub fn is_plan_approval(request: &ApprovalRequest, decision: &ApprovalDecision) -> bool {
    match request.tool_name.as_str() {
        "ExitPlanMode" => matches!(
            decision,
            ApprovalDecision::AllowOnce | ApprovalDecision::AllowAlways
        ),
        "AskUserQuestion" => {
            let ApprovalDecision::Submit { response } = decision else {
                return false;
            };
            let Some(form) = plan_exit_form(request) else {
                return false;
            };
            let alone =
                |answer: &str| answer == form.approve_label || answer == form.approve_option_id;
            if let Some(answer) = response
                .get("answers")
                .and_then(|answers| answers.get(&form.question))
            {
                return match answer {
                    Value::String(answer) => alone(answer),
                    Value::Array(answers) => {
                        answers.len() == 1 && answers[0].as_str().is_some_and(alone)
                    }
                    _ => false,
                };
            }
            // Normalized form: exactly one answer, for this question,
            // holding the approval option alone.
            let Some(answers) = response.get("koko_answers").and_then(Value::as_array) else {
                return false;
            };
            let [answer] = answers.as_slice() else {
                return false;
            };
            if answer.get("id").and_then(Value::as_str) != Some(form.question.as_str()) {
                return false;
            }
            match answer.get("answers").and_then(Value::as_array) {
                Some(texts) => texts.len() == 1 && texts[0].as_str().is_some_and(alone),
                None => false,
            }
        }
        _ => false,
    }
}

/// The confirmation text the daemon puts in a catastrophic-delete
/// card's summary, naming the resolved target. A recursive delete
/// of a root, system, home or workspace folder asks even in Full
/// access; the card must show this reason and the target.
#[must_use]
pub fn catastrophic_confirmation_reason(target: &str) -> String {
    format!(
        "This command recursively deletes {target}. Koko asks before deleting a root, system, home or workspace folder, even in Full access."
    )
}

/// The catastrophic-delete target a request confirms, when its
/// summary is exactly the daemon's confirmation reason. Anything
/// else (an ordinary command summary that merely mentions deleting)
/// is not a catastrophic-delete confirm.
#[must_use]
pub fn catastrophic_delete_target(request: &ApprovalRequest) -> Option<&str> {
    let rest = request
        .summary
        .strip_prefix("This command recursively deletes ")?;
    let target = rest.strip_suffix(
        ". Koko asks before deleting a root, system, home or workspace folder, even in Full access.",
    )?;
    if target.is_empty() || target.contains('\n') {
        None
    } else {
        Some(target)
    }
}

/// Whether a question expired because the daemon restarted: denied
/// with the restart reason, and it actually asked questions. Its
/// typed answers can only go back as composer text (restore), never
/// as a late answer.
#[must_use]
pub fn expired_question(request: &ApprovalRequest, decision: Option<&ApprovalDecision>) -> bool {
    let restarted = matches!(
        decision,
        Some(ApprovalDecision::Deny { reason: Some(reason) }) if reason == "daemon restarted"
    );
    restarted
        && (!request.questions.is_empty()
            || request
                .input
                .get("questions")
                .and_then(Value::as_array)
                .is_some_and(|questions| !questions.is_empty()))
}

/// A provider question that does not pause the running turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AsyncQuestion {
    /// Question title.
    #[serde(default)]
    pub title: String,
    /// Option labels (empty means free text only).
    #[serde(default)]
    pub options: Vec<String>,
}

/// A set of async questions awaiting answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AsyncQuestionRequest {
    /// Request id (`threads.answer` keys on it).
    #[serde(default)]
    pub id: String,
    /// The questions, in answer order.
    #[serde(default)]
    pub questions: Vec<AsyncQuestion>,
}

/// Which live card a [`RequestProgress`] describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RequestKind {
    /// CLI/service sign-in.
    Login,
    /// OS privacy permission.
    Permission,
    /// Question deadline state.
    #[default]
    Question,
    /// Terminal-backed request.
    Terminal,
    /// A kind this client does not know.
    #[serde(other)]
    Unknown,
}

/// Live phase of a request card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RequestPhase {
    /// Waiting for the user to start.
    #[default]
    Asking,
    /// Waiting on an external step.
    Waiting,
    /// Waiting for a pasted code.
    PasteCode,
    /// Verifying a step.
    Verifying,
    /// Finished successfully.
    Done,
    /// Finished with a failure.
    Failed,
    /// Permission not granted.
    NotGranted,
    /// Deadline paused.
    Paused,
    /// Deadline held.
    Held,
    /// A phase this client does not know.
    #[serde(other)]
    Unknown,
}

/// Live state of a request card, pushed as `requests.progress`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RequestProgress {
    /// The card's approval id.
    #[serde(default)]
    pub approval_id: String,
    /// Owning thread.
    #[serde(default)]
    pub thread_id: String,
    /// Card kind.
    #[serde(default)]
    pub kind: RequestKind,
    /// Card phase.
    #[serde(default)]
    pub phase: RequestPhase,
    /// `browser` or `terminal` for a login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// A login's sign-in page, or a permission's settings link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The one-time code the page asks for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_code: Option<String>,
    /// The terminal a sign-in or terminal request opened (raw
    /// `TerminalInfo`; the terminal surface types it in M7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<Value>,
    /// Who is signed in, once known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// `error` in the shape clients word (raw `Problem`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<Value>,
    /// Loopback callback a login page returns to (raw
    /// `LoginHandoff`); another computer's daemon catches it via
    /// `requests.login.handoff`, or the user pastes the address
    /// with `requests.act` `callback`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callback: Option<Value>,
    /// What went wrong, in a sentence that says what to do next.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// When the wait ends (login timeout or question deadline).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<String>,
    /// Time left while a deadline is paused, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_ms: Option<u64>,
    /// Last update (RFC 3339).
    #[serde(default)]
    pub updated_at: String,
}

/// `approvals.respond` params: the decision flattened beside the id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApprovalsRespondParams {
    /// Approval to answer.
    pub approval_id: String,
    /// The decision.
    #[serde(flatten)]
    pub decision: ApprovalDecision,
}

/// `approvals.list` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ApprovalsListParams {
    /// Restrict to one thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

/// `approvals.list` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ApprovalsListResult {
    /// Unresolved approvals, oldest first.
    #[serde(default)]
    pub approvals: Vec<crate::transcript::ApprovalRequest>,
}

/// `threads.answer` params (async questions only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadsAnswerParams {
    /// Owning thread.
    pub thread_id: String,
    /// Async request id.
    pub request_id: String,
    /// One answer per question, in order.
    pub answers: Vec<String>,
}

/// `requests.progress` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RequestsProgressParams {
    /// Restrict to one thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

/// `requests.progress` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RequestsProgressResult {
    /// Live card states.
    #[serde(default)]
    pub items: Vec<RequestProgress>,
}

/// `requests.act` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestsActParams {
    /// The card's approval id.
    pub approval_id: String,
    /// Action name (login: browser/terminal/paste/callback/cancel/
    /// retry; permission: check/granted/stop; deadline:
    /// pause/resume/hold).
    pub action: String,
    /// Action value (pasted code, callback address).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// `threads.revert` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadsRevertParams {
    /// Owning thread.
    pub thread_id: String,
    /// Turn whose checkpoint to restore.
    pub turn_id: String,
}

/// `threads.revert` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ThreadsRevertResult {
    /// The restored checkpoint commit.
    #[serde(default)]
    pub commit: String,
    /// Whether the provider conversation was rewound too.
    #[serde(default)]
    pub conversation_rewound: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(id: &str, multi: bool, custom: bool) -> UserInputQuestion {
        UserInputQuestion {
            id: id.into(),
            question: id.into(),
            options: vec![
                UserInputOption {
                    label: "Grid".into(),
                    ..Default::default()
                },
                UserInputOption {
                    label: "List".into(),
                    ..Default::default()
                },
            ],
            multi_select: multi,
            allow_custom: custom,
            ..Default::default()
        }
    }

    #[test]
    fn respond_params_flatten_the_decision() {
        let params = ApprovalsRespondParams {
            approval_id: "a1".into(),
            decision: ApprovalDecision::Deny {
                reason: Some("Use staging.".into()),
            },
        };
        let value = serde_json::to_value(&params).unwrap();
        assert_eq!(value["approval_id"], "a1");
        assert_eq!(value["decision"], "deny");
        assert_eq!(value["reason"], "Use staging.");

        let params = ApprovalsRespondParams {
            approval_id: "a1".into(),
            decision: ApprovalDecision::Submit {
                response: normalized_submit(&[UserInputAnswer {
                    id: "Layout?".into(),
                    answers: vec!["Grid".into()],
                    attachments: Vec::new(),
                }]),
            },
        };
        let value = serde_json::to_value(&params).unwrap();
        assert_eq!(value["decision"], "submit");
        assert_eq!(value["response"]["koko_answers"][0]["answers"][0], "Grid");
    }

    #[test]
    fn answers_validate_like_the_daemon() {
        let questions = vec![question("Layout?", false, false)];
        let ok = vec![UserInputAnswer {
            id: "Layout?".into(),
            answers: vec!["Grid".into()],
            attachments: Vec::new(),
        }];
        assert_eq!(validate_answers(&questions, &ok), None);

        let unknown = vec![UserInputAnswer {
            id: "Layout?".into(),
            answers: vec!["Masonry".into()],
            attachments: Vec::new(),
        }];
        assert!(validate_answers(&questions, &unknown).is_some());

        let two = vec![UserInputAnswer {
            id: "Layout?".into(),
            answers: vec!["Grid".into(), "List".into()],
            attachments: Vec::new(),
        }];
        assert!(validate_answers(&questions, &two).is_some());

        let custom = vec![question("Layout?", false, true)];
        assert_eq!(validate_answers(&custom, &unknown), None);
    }

    #[test]
    fn progress_decodes_with_unknowns() {
        let progress: RequestProgress = serde_json::from_value(serde_json::json!({
            "approval_id": "a1",
            "thread_id": "t1",
            "kind": "login",
            "phase": "paste_code",
            "user_code": "123456",
            "updated_at": "2026-12-10T00:00:00Z"
        }))
        .unwrap();
        assert_eq!(progress.kind, RequestKind::Login);
        assert_eq!(progress.phase, RequestPhase::PasteCode);
    }

    #[test]
    fn single_choice_may_carry_a_note() {
        let questions = vec![question("Layout?", false, true)];
        let noted = vec![UserInputAnswer {
            id: "Layout?".into(),
            answers: vec!["Grid".into(), "denser on mobile".into()],
            attachments: Vec::new(),
        }];
        assert_eq!(validate_answers(&questions, &noted), None);

        // Note-first and exact (no custom) questions stay invalid.
        let reversed = vec![UserInputAnswer {
            id: "Layout?".into(),
            answers: vec!["denser on mobile".into(), "Grid".into()],
            attachments: Vec::new(),
        }];
        assert!(validate_answers(&questions, &reversed).is_some());
        let exact = vec![question("Layout?", false, false)];
        assert!(validate_answers(&exact, &noted).is_some());
    }

    #[test]
    fn progress_preserves_terminal_problem_and_callback() {
        let progress: RequestProgress = serde_json::from_value(serde_json::json!({
            "approval_id": "a1",
            "thread_id": "t1",
            "kind": "login",
            "phase": "waiting",
            "terminal": {"id": "term1"},
            "problem": {"kind": "offline"},
            "callback": {"port": 4317, "path": "/callback"},
            "updated_at": "2026-12-19T00:00:00Z"
        }))
        .unwrap();
        assert_eq!(progress.terminal.unwrap()["id"], "term1");
        assert_eq!(progress.problem.unwrap()["kind"], "offline");
        assert_eq!(progress.callback.unwrap()["port"], 4317);
    }

    fn approval(tool: &str, input: Value, summary: &str) -> ApprovalRequest {
        ApprovalRequest {
            id: "a1".into(),
            tool_name: tool.into(),
            input,
            summary: summary.into(),
            ..Default::default()
        }
    }

    #[test]
    fn only_the_exact_plan_approval_form_counts() {
        let exit = |options: Value| {
            approval(
                "AskUserQuestion",
                serde_json::json!({
                    "questions": [{ "question": "Proceed?", "options": [{ "label": "Proceed" }, { "label": "Refine" }] }],
                    "koko_plan_exit": { "approve_option_id": "proceed", "options": options }
                }),
                "Proceed?",
            )
        };
        let answer = |value: Value| ApprovalDecision::Submit {
            response: serde_json::json!({ "answers": { "Proceed?": value } }),
        };
        let good = exit(
            serde_json::json!([{ "id": "proceed", "label": "Proceed" }, { "id": "refine", "label": "Refine" }]),
        );
        assert!(is_plan_approval(&good, &answer("Proceed".into())));
        assert!(is_plan_approval(&good, &answer("proceed".into())));
        assert!(
            !is_plan_approval(&good, &answer("Refine".into())),
            "refining keeps Plan"
        );
        assert!(
            !is_plan_approval(
                &good,
                &answer(serde_json::json!(["Proceed", "but smaller"]))
            ),
            "a note beside the approval is not the exact form"
        );
        assert!(!is_plan_approval(
            &good,
            &ApprovalDecision::Deny { reason: None }
        ));
        // Normalized answers (what this client sends) count too, alone.
        let normalized = ApprovalDecision::Submit {
            response: normalized_submit(&[UserInputAnswer {
                id: "Proceed?".into(),
                answers: vec!["Proceed".into()],
                attachments: Vec::new(),
            }]),
        };
        assert!(is_plan_approval(&good, &normalized));
        let noted = ApprovalDecision::Submit {
            response: normalized_submit(&[UserInputAnswer {
                id: "Proceed?".into(),
                answers: vec!["Proceed".into(), "but smaller".into()],
                attachments: Vec::new(),
            }]),
        };
        assert!(!is_plan_approval(&good, &noted));
        let duplicate = exit(
            serde_json::json!([{ "id": "proceed", "label": "Proceed" }, { "id": "proceed", "label": "Refine" }]),
        );
        assert!(!is_plan_approval(&duplicate, &answer("Proceed".into())));
        assert!(plan_exit_form(&duplicate).is_none());
        let unmarked = approval(
            "AskUserQuestion",
            serde_json::json!({ "questions": [] }),
            "",
        );
        assert!(!is_plan_approval(&unmarked, &answer("Proceed".into())));
        let plan_card = approval(
            "ExitPlanMode",
            serde_json::json!({ "plan": "1. Do it" }),
            "",
        );
        assert!(is_plan_approval(&plan_card, &ApprovalDecision::AllowOnce));
        assert!(!is_plan_approval(
            &plan_card,
            &ApprovalDecision::Deny {
                reason: Some("Refine".into())
            }
        ));
    }

    #[test]
    fn consent_floor_and_catastrophic_target_are_exact() {
        let consent = approval(
            COMPUTER_CONSENT_TOOL,
            serde_json::json!({"app": "Safari"}),
            "",
        );
        assert!(is_computer_consent(&consent));
        assert_eq!(answer_floor_ms(&consent), 750);
        let bash = approval("Bash", serde_json::json!({"command": "ls"}), "bash: ls");
        assert_eq!(answer_floor_ms(&bash), 0);
        assert_eq!(catastrophic_delete_target(&bash), None);

        let reason = catastrophic_confirmation_reason("/srv/data");
        let card = approval(
            "Bash",
            serde_json::json!({"command": "rm -rf /srv/data"}),
            &reason,
        );
        assert_eq!(catastrophic_delete_target(&card), Some("/srv/data"));
        let lookalike = approval(
            "Bash",
            serde_json::json!({"command": "rm -rf /tmp/x"}),
            "This command recursively deletes /tmp/x. Be careful.",
        );
        assert_eq!(catastrophic_delete_target(&lookalike), None);
    }

    #[test]
    fn expired_question_needs_restart_deny_and_questions() {
        let mut request = approval("AskUserQuestion", serde_json::json!({}), "");
        request.questions = vec![question("Layout?", false, true)];
        let restarted = ApprovalDecision::Deny {
            reason: Some("daemon restarted".into()),
        };
        assert!(expired_question(&request, Some(&restarted)));
        assert!(!expired_question(
            &request,
            Some(&ApprovalDecision::Deny { reason: None })
        ));
        assert!(!expired_question(&request, None));
        let plain = approval("Bash", serde_json::json!({}), "");
        assert!(!expired_question(&plain, Some(&restarted)));
    }
}
