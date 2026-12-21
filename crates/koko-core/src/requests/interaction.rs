//! Question/async interaction state and transcript record copy.
//! Split from `requests.rs` verbatim; public paths are re-exported
//! by the parent module.

use koko_protocol::requests::{
    AsyncQuestionRequest, RequestAnswerer, UserInputAnswer, UserInputAttachment, UserInputQuestion,
    validate_answers,
};
use koko_protocol::transcript::{ApprovalDecision, ApprovalRequest};

use super::{CardKind, agent_name, card_kind};

// ---------------------------------------------------------------------------
// Question state machine
// ---------------------------------------------------------------------------

/// Interaction state for one blocking question request.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct QuestionState {
    /// Current step (0-based); `questions.len()` = review.
    pub step: usize,
    /// Picked option labels per question.
    pub picked: Vec<Vec<String>>,
    /// Custom text per question.
    pub custom: Vec<String>,
    /// Attachments per question.
    pub attachments: Vec<Vec<UserInputAttachment>>,
    /// Keyboard cursor row (options + custom row last).
    pub cursor: usize,
    /// Whether the custom field is open on the current step.
    pub custom_open: bool,
    /// A send is in flight.
    pub sending: bool,
    /// The user picked or typed something per question. A pre-picked
    /// default is not touched, so it is never restored as the
    /// user's own words after the question expires.
    pub touched: Vec<bool>,
}

impl QuestionState {
    /// Fresh state for a question set; single-select pre-picks the
    /// first option so Return can send immediately.
    #[must_use]
    pub fn new(questions: &[UserInputQuestion]) -> Self {
        let picked = questions
            .iter()
            .map(|q| {
                if q.multi_select {
                    Vec::new()
                } else {
                    q.options.first().map_or_default(|o| vec![o.label.clone()])
                }
            })
            .collect();
        let custom_open = questions
            .first()
            .is_some_and(|q| q.options.is_empty() && q.allow_custom && !q.secret);
        Self {
            step: 0,
            picked,
            custom: vec![String::new(); questions.len()],
            attachments: vec![Vec::new(); questions.len()],
            cursor: 0,
            custom_open,
            sending: false,
            touched: vec![false; questions.len()],
        }
    }

    /// Whether step `i` currently has an answer.
    #[must_use]
    pub fn answered(&self, questions: &[UserInputQuestion], i: usize) -> bool {
        let Some(question) = questions.get(i) else {
            return false;
        };
        // A blank picked label is no answer, like blank
        // custom text: advancing would only fail validation.
        let has_text = self
            .picked
            .get(i)
            .is_some_and(|p| p.iter().any(|label| !label.trim().is_empty()))
            || self.custom.get(i).is_some_and(|c| !c.trim().is_empty());
        has_text
            || (question.allow_custom && self.attachments.get(i).is_some_and(|a| !a.is_empty()))
    }

    /// Whether the current step (or review) can advance/send.
    #[must_use]
    pub fn can_advance(&self, questions: &[UserInputQuestion]) -> bool {
        if self.sending {
            return false;
        }
        if self.step >= questions.len() {
            return (0..questions.len()).all(|i| self.answered(questions, i));
        }
        self.answered(questions, self.step)
    }

    /// Primary button label.
    #[must_use]
    pub fn primary_label(&self, questions: &[UserInputQuestion]) -> &'static str {
        if self.sending {
            "Sending…"
        } else if questions.len() <= 1 || self.step >= questions.len() {
            "Send"
        } else if self.step + 1 == questions.len() {
            "Review"
        } else {
            "Next"
        }
    }

    /// Builds normalized answers.
    ///
    /// # Errors
    ///
    /// Returns the daemon mismatch copy when the answers do not
    /// satisfy the questions.
    pub fn answers(
        &self,
        questions: &[UserInputQuestion],
    ) -> Result<Vec<UserInputAnswer>, &'static str> {
        let answers: Vec<UserInputAnswer> = questions
            .iter()
            .enumerate()
            .map(|(i, q)| {
                let mut texts = self.picked.get(i).cloned().unwrap_or_default();
                let custom = self.custom.get(i).map_or_default(|c| c.trim().to_string());
                if !custom.is_empty() {
                    if q.multi_select {
                        texts.push(custom);
                    } else if texts.is_empty() || q.secret || !q.allow_custom {
                        // No picked option (or an exact/secret
                        // question): the written text is the answer.
                        texts = vec![custom];
                    } else {
                        // Single choice plus a note: [option, note],
                        // the shape the daemon accepts since 0.2.9.
                        texts.truncate(1);
                        texts.push(custom);
                    }
                }
                UserInputAnswer {
                    id: q.id.clone(),
                    answers: texts,
                    attachments: self.attachments.get(i).cloned().unwrap_or_default(),
                }
            })
            .collect();
        if let Some(error) = validate_answers(questions, &answers) {
            Err(error)
        } else {
            Ok(answers)
        }
    }
}

/// Interaction state for one async question request.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AsyncState {
    /// Picked option per question (single-select).
    pub picked: Vec<Option<String>>,
    /// Custom text per question.
    pub custom: Vec<String>,
    /// A send is in flight.
    pub sending: bool,
    /// The user picked or typed something per question.
    pub touched: Vec<bool>,
}

impl AsyncState {
    /// Fresh state sized to the request.
    #[must_use]
    pub fn new(request: &AsyncQuestionRequest) -> Self {
        Self {
            picked: vec![None; request.questions.len()],
            custom: vec![String::new(); request.questions.len()],
            sending: false,
            touched: vec![false; request.questions.len()],
        }
    }

    /// Joined answers (`', '` per question), or None when incomplete.
    #[must_use]
    pub fn joined(&self, request: &AsyncQuestionRequest) -> Option<Vec<String>> {
        let mut out = Vec::new();
        for (i, _) in request.questions.iter().enumerate() {
            let custom = self.custom.get(i).map_or_default(|c| c.trim());
            if !custom.is_empty() {
                out.push(custom.to_string());
            } else if let Some(Some(pick)) = self.picked.get(i)
                && !pick.trim().is_empty()
            {
                // Padding is not part of the answer, like the
                // custom text above.
                out.push(pick.trim().to_string());
            } else {
                return None;
            }
        }
        Some(out)
    }
}

// ---------------------------------------------------------------------------
// Expired-question restore
// ---------------------------------------------------------------------------

/// The composer line one restored answer takes, the way "Reply in
/// chat" formats it: the question collapsed to one line, then the
/// answer. Nothing here sends anything.
#[must_use]
pub fn reply_in_chat_message(question: &str, answer: &str) -> String {
    let title = question.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("For \u{201c}{title}\u{201d}: {answer}")
}

/// The composer lines a question draft restores after the question
/// expires (daemon restart): touched answers only, in question
/// order, secret questions never. A pre-picked default the user
/// never touched contributes nothing.
#[must_use]
pub fn question_restore_lines(
    questions: &[UserInputQuestion],
    state: &QuestionState,
) -> Vec<String> {
    questions
        .iter()
        .enumerate()
        .filter_map(|(i, question)| {
            if question.secret || !state.touched.get(i).copied().unwrap_or(false) {
                return None;
            }
            // Blank picks restore nothing (a blank label is
            // no answer, as `answered` already reads it), and
            // a custom note repeating a pick is one value.
            let mut values: Vec<String> = Vec::new();
            for value in state
                .picked
                .get(i)
                .into_iter()
                .flatten()
                .map(|label| label.trim().to_string())
                .chain(state.custom.get(i).map(|text| text.trim().to_string()))
            {
                if !value.is_empty() && !values.contains(&value) {
                    values.push(value);
                }
            }
            if values.is_empty() {
                return None;
            }
            // A whitespace-only question names nothing; fall
            // back to the id, then to a generic title, rather
            // than restoring `For "": …`.
            let title = [question.question.as_str(), question.id.as_str()]
                .into_iter()
                .find(|title| !title.trim().is_empty())
                .unwrap_or("Question");
            Some(reply_in_chat_message(title, &values.join(", ")))
        })
        .collect()
}

/// The composer lines an async-question draft restores after it
/// expires: touched answers only, in question order.
#[must_use]
pub fn async_restore_lines(request: &AsyncQuestionRequest, state: &AsyncState) -> Vec<String> {
    request
        .questions
        .iter()
        .enumerate()
        .filter_map(|(i, question)| {
            if !state.touched.get(i).copied().unwrap_or(false) {
                return None;
            }
            let custom = state
                .custom
                .get(i)
                .map_or_default(|text| text.trim().to_string());
            let value = if custom.is_empty() {
                // A blank pick is no answer to restore.
                let pick = state.picked.get(i).cloned().flatten()?;
                let pick = pick.trim().to_string();
                if pick.is_empty() {
                    return None;
                }
                pick
            } else {
                custom
            };
            let title = if question.title.trim().is_empty() {
                "Question"
            } else {
                &question.title
            };
            Some(reply_in_chat_message(title, &value))
        })
        .collect()
}

/// Merge restored lines into composer text: lines already present
/// are skipped, the rest append after the existing draft. The
/// existing text is never rewritten.
#[must_use]
pub fn merge_restore_text(existing: &str, lines: &[String]) -> String {
    let mut fresh: Vec<&str> = Vec::new();
    for line in lines.iter().map(String::as_str) {
        // Skip lines already in the draft, and duplicates
        // within the restore batch itself.
        if !line.is_empty() && !existing.contains(line) && !fresh.contains(&line) {
            fresh.push(line);
        }
    }
    if fresh.is_empty() {
        return existing.to_string();
    }
    let joined = fresh.join("\n\n");
    if existing.trim().is_empty() {
        joined
    } else {
        format!("{}\n\n{joined}", existing.trim_end())
    }
}

// ---------------------------------------------------------------------------
// Transcript record copy
// ---------------------------------------------------------------------------

/// How an approval was settled: by the reader, or automatically
/// under Full access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalOrigin {
    /// Allowed automatically by Full access.
    FullAccess,
    /// Settled by the reader (or still waiting on them).
    Manual,
}

/// One-line transcript record for an approval block.
#[must_use]
pub fn record_text(
    request: &ApprovalRequest,
    decision: Option<&ApprovalDecision>,
    origin: ApprovalOrigin,
    answered_by: Option<&RequestAnswerer>,
) -> String {
    let kind = card_kind(request);
    if let Some(answerer) = answered_by {
        // A whitespace-only title names no agent either.
        let title = match answerer.title.trim() {
            "" => "an agent",
            trimmed => trimmed,
        };
        return format!("Answered by {title}");
    }
    if origin == ApprovalOrigin::FullAccess {
        return format!("Allowed by Full access — {}", summary_or_tool(request));
    }
    let user_input = kind == CardKind::Question
        || matches!(
            kind,
            CardKind::Confirm | CardKind::Select | CardKind::TextForm
        );
    match decision {
        None => {
            if user_input {
                "Waiting for your input".to_string()
            } else {
                format!("Waiting to approve {}", summary_or_tool(request))
            }
        }
        Some(ApprovalDecision::AllowOnce | ApprovalDecision::AllowAlways) => {
            if user_input {
                "Answers submitted".to_string()
            } else {
                format!("Approved {}", summary_or_tool(request))
            }
        }
        Some(ApprovalDecision::Submit { .. }) => "Answers submitted".to_string(),
        Some(ApprovalDecision::Deny { reason }) => {
            if reason.as_deref() == Some("daemon restarted") && user_input {
                "This question expired when Koko restarted.".to_string()
            } else if user_input {
                "Input request declined".to_string()
            } else {
                format!("Declined {}", summary_or_tool(request))
            }
        }
        Some(ApprovalDecision::Unknown) => {
            format!("Waiting to approve {}", summary_or_tool(request))
        }
    }
}

fn summary_or_tool(request: &ApprovalRequest) -> String {
    // Whitespace-only copy names nothing: fall through to
    // the tool, then to a generic noun, instead of a record
    // line ending in blanks ("Approved   ").
    for candidate in [&request.summary, &request.tool_name] {
        let candidate = candidate.trim();
        if !candidate.is_empty() {
            return candidate.to_string();
        }
    }
    "the tool".to_string()
}

/// Composer placeholder while a request is pending (reference
/// priority order).
#[must_use]
pub fn pending_placeholder(request: &ApprovalRequest) -> &'static str {
    match card_kind(request) {
        CardKind::Question
        | CardKind::Confirm
        | CardKind::Select
        | CardKind::TextForm
        | CardKind::Elicitation => "Answer the questions above",
        CardKind::Secret
        | CardKind::Askpass
        | CardKind::CoordinatorBrief
        | CardKind::CoordinatorSettings
        | CardKind::CoordinatorNotes
        | CardKind::Pick
        | CardKind::Login
        | CardKind::Permission => "Choose above to continue",
        _ => "Resolve this approval request to continue",
    }
}

/// Typing-hint copy while a blocking card is held behind typing.
#[must_use]
pub fn typing_hint(request: &ApprovalRequest, provider_kind: &str) -> String {
    let agent = agent_name(provider_kind);
    let cap = {
        let mut chars = agent.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => agent.to_string(),
        }
    };
    let lead = match card_kind(request) {
        CardKind::Question | CardKind::Confirm | CardKind::Select | CardKind::TextForm => {
            format!("{cap} has a question")
        }
        CardKind::Askpass => format!("{cap} needs a password"),
        CardKind::Secret => format!("{cap} needs a key"),
        CardKind::Login => format!("{cap} needs a sign-in code"),
        CardKind::CoordinatorBrief | CardKind::CoordinatorSettings | CardKind::CoordinatorNotes => {
            format!("{cap} has a proposal")
        }
        _ => format!("{cap} needs your input"),
    };
    format!("{lead} · it opens when you pause")
}
