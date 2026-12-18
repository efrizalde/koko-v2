//! Interactive request wire types (M5): normalized questions,
//! async questions, request progress, and the RPC params/results
//! for approvals, answers, request actions and revert.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::transcript::ApprovalDecision;

/// Most attachments on one answer.
pub const MAX_ANSWER_ATTACHMENTS: usize = 6;

/// One question of a request, whatever harness asked it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[allow(clippy::struct_excessive_bools)]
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
}
