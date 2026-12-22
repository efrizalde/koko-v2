//! Failure-card copy for tool and access errors.
//! Split from `transcript.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{Problem, Value};

// ---------------------------------------------------------------------------
// Failure card copy
// ---------------------------------------------------------------------------

/// One failure-card action.
#[derive(Debug, Clone, PartialEq)]
pub struct FailureAction {
    /// Action id (`retry`, `sign_in`, ...).
    pub id: String,
    /// Button label.
    pub label: String,
    /// Action params (daemon-supplied, when any).
    pub params: Option<Value>,
}

#[allow(clippy::unnecessary_wraps, reason = "uniform handler signature")]
pub(super) fn action(id: &str, label: impl Into<String>) -> Option<FailureAction> {
    Some(FailureAction {
        id: id.to_string(),
        label: label.into(),
        params: None,
    })
}

/// A rendered failure card.
#[derive(Debug, Clone, PartialEq)]
pub struct FailureCard {
    /// Card title.
    pub title: String,
    /// Card body.
    pub body: String,
    /// Primary action (id, label, params).
    pub primary: Option<FailureAction>,
    /// Secondary action.
    pub secondary: Option<FailureAction>,
    /// Technical detail for "Show details".
    pub detail: String,
    /// Card tone (`info`/`warning`/`neutral`/`danger`).
    pub tone: &'static str,
}

fn tool_label(subject: &str) -> String {
    match subject {
        "claude" => "Claude Code".to_string(),
        "codex" => "Codex".to_string(),
        "opencode" => "OpenCode".to_string(),
        "pi" => "pi".to_string(),
        "omp" => "Oh My Pi".to_string(),
        "cursor" => "Cursor".to_string(),
        "grok" => "Grok Build".to_string(),
        "gh" => "GitHub CLI".to_string(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => other.to_string(),
            }
        }
    }
}

/// A daemon-supplied copy field, trimmed; blank counts as
/// absent so it cannot blank out the fallback copy.
fn nonblank(value: Option<&String>) -> Option<String> {
    value
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

/// Builds the failure card for a failed turn, mirroring the
/// reference client's turn-failure copy. `provider_label` names
/// the thread's agent ("Claude Code"); `machine` names the
/// daemon machine when remote.
#[must_use]
pub fn failure_card(
    problem: Option<&Problem>,
    error: &str,
    provider_label: &str,
    machine: Option<&str>,
) -> FailureCard {
    let detail = problem
        .and_then(|p| nonblank(p.detail.as_ref()))
        .unwrap_or_else(|| error.to_string());
    let Some(problem) = problem else {
        // No daemon problem: the reference sorts the agent's own
        // text with the goal "finish this reply" and offers no
        // fix button, only the details.
        return FailureCard {
            title: "Couldn't finish this reply".to_string(),
            body: "Try again. If it keeps happening, copy the details and report them.".to_string(),
            primary: None,
            secondary: None,
            detail,
            tone: "danger",
        };
    };
    // Padded wire words still name their kind/subject; a
    // padded subject would otherwise label the card with a
    // leading blank (" Claude is signed out").
    let kind = problem.kind.trim();
    let subject = problem.subject.as_deref().unwrap_or_default().trim();
    // A daemon action with a blank id or label would replace
    // a working button with a dead blank one; keep the
    // built-in action instead.
    let daemon_action = |a: &koko_protocol::model::ProblemAction| {
        let id = a.id.trim();
        let label = a.label.trim();
        (!id.is_empty() && !label.is_empty()).then(|| FailureAction {
            id: id.to_string(),
            label: label.to_string(),
            params: a.params.clone(),
        })
    };
    let daemon_primary = problem.action.as_ref().and_then(daemon_action);
    let daemon_secondary = problem.secondary.as_ref().and_then(daemon_action);
    let machine = machine.map(str::trim).filter(|m| !m.is_empty());
    let where_ = machine.unwrap_or("this computer");
    let on_machine = machine.map_or_else(String::new, |m| format!(" on {m}"));
    let provider_label = match provider_label.trim() {
        "" => "Your agent",
        trimmed => trimmed,
    };
    // No subject: name the thread's provider instead of leaving a
    // blank label (" is signed out"). The other label users guard
    // the empty subject themselves, so this only fills that gap.
    let label = if subject.is_empty() {
        provider_label.to_string()
    } else {
        tool_label(subject)
    };
    let mut card = match kind {
        "tool_missing" => tool_missing_card(problem, subject, &label, where_, detail),
        "signed_out" | "permission" | "offline" | "update_needed" | "not_found" => {
            access_failure_card(
                problem,
                kind,
                &label,
                provider_label,
                where_,
                &on_machine,
                detail,
            )
        }
        "invalid_input" => FailureCard {
            title: "Couldn't send your message".to_string(),
            body: nonblank(problem.hint.as_ref()).unwrap_or_else(|| {
                "Koko didn't accept that. Check what you entered, then try again.".to_string()
            }),
            primary: None,
            secondary: None,
            detail,
            tone: "warning",
        },
        "conflict" => FailureCard {
            title: nonblank(problem.title.as_ref())
                .unwrap_or_else(|| "Couldn't send your message".to_string()),
            body: nonblank(problem.hint.as_ref()).unwrap_or_else(|| {
                "Something changed at the same time. Refresh, then try again.".to_string()
            }),
            primary: action("retry", "Try again".to_string()),
            secondary: None,
            detail,
            tone: "warning",
        },
        _ => FailureCard {
            title: nonblank(problem.title.as_ref())
                .unwrap_or_else(|| format!("{provider_label} stopped before it could answer")),
            body: nonblank(problem.hint.as_ref()).unwrap_or_else(|| {
                "Send your message again. If it keeps happening, copy the details and report them."
                    .to_string()
            }),
            primary: action("retry", "Try again".to_string()),
            secondary: None,
            detail,
            tone: "danger",
        },
    };
    if daemon_primary.is_some() {
        card.primary = daemon_primary;
    }
    if daemon_secondary.is_some() {
        card.secondary = daemon_secondary;
    }
    card
}

/// Tool-missing failure card (install the agent's CLI).
fn tool_missing_card(
    problem: &Problem,
    subject: &str,
    label: &str,
    where_: &str,
    detail: String,
) -> FailureCard {
    if subject.is_empty() {
        FailureCard {
            title: nonblank(problem.title.as_ref())
                .unwrap_or_else(|| "Couldn't send your message".to_string()),
            body: nonblank(problem.hint.as_ref()).unwrap_or_else(|| {
                format!(
                    "A program Koko needs isn't installed on {where_}. Install it, then try again."
                )
            }),
            primary: None,
            secondary: action("retry", "Check again"),
            detail,
            tone: "info",
        }
    } else {
        FailureCard {
            title: format!("Install {label} to send your message"),
            body: format!("{label} isn't installed on {where_}, or Koko can't find it."),
            primary: action("install_tool", format!("Install {label}")),
            secondary: action("retry", "Check again"),
            detail,
            tone: "info",
        }
    }
}

/// Sign-in/limit/offline/update/model access failure cards.
fn access_failure_card(
    problem: &Problem,
    kind: &str,
    label: &str,
    provider_label: &str,
    where_: &str,
    on_machine: &str,
    detail: String,
) -> FailureCard {
    let subject = problem.subject.as_deref().unwrap_or_default().trim();
    match kind {
        "signed_out" => FailureCard {
            title: format!("{label} is signed out{on_machine}"),
            body: "Sign in, then send your message again.".to_string(),
            primary: action("sign_in", "Sign in".to_string()),
            secondary: action("use_another_account", "Use another account"),
            detail,
            tone: "warning",
        },
        "permission" => permission_card(problem, subject, provider_label, detail),
        "offline" => FailureCard {
            title: format!("Couldn't reach {provider_label}{on_machine}"),
            body: "Check the connection, then send your message again.".to_string(),
            primary: action("retry", "Try again".to_string()),
            secondary: None,
            detail,
            tone: "neutral",
        },
        "update_needed" if !subject.is_empty() => FailureCard {
            title: format!("Update {label}"),
            body: format!(
                "The installed {label} is older than Koko needs. Update it, then send your message again."
            ),
            primary: action("update_agent", format!("Update {label}")),
            secondary: action("retry", "Check again"),
            detail,
            tone: "info",
        },
        "update_needed" => FailureCard {
            title: "Update Koko to send your message".to_string(),
            body: nonblank(problem.hint.as_ref())
                .unwrap_or_else(|| format!("This needs a newer Koko on {where_}.")),
            primary: action("update", "Update".to_string()),
            secondary: None,
            detail,
            tone: "info",
        },
        "not_found"
            if !subject.is_empty() && !matches!(subject, "attachment" | "github_remote" | "gh") =>
        {
            FailureCard {
                title: format!("{label} couldn't use this model"),
                body: "Choose another model, then send your message again.".to_string(),
                primary: action("choose_model", "Choose another model"),
                secondary: None,
                detail,
                tone: "neutral",
            }
        }
        "not_found" => FailureCard {
            title: "Couldn't send your message".to_string(),
            body: nonblank(problem.hint.as_ref())
                .unwrap_or_else(|| "Koko couldn't find that.".to_string()),
            primary: action("retry", "Refresh".to_string()),
            secondary: None,
            detail,
            tone: "neutral",
        },
        _ => FailureCard {
            title: "Couldn't send your message".to_string(),
            body: nonblank(problem.hint.as_ref()).unwrap_or_else(|| {
                "Try again. If it keeps happening, copy the details and report them.".to_string()
            }),
            primary: action("retry", "Try again".to_string()),
            secondary: None,
            detail,
            tone: "danger",
        },
    }
}

/// Permission and usage-limit failure cards.
fn permission_card(
    problem: &Problem,
    subject: &str,
    provider_label: &str,
    detail: String,
) -> FailureCard {
    match subject {
        "rate_limit" => {
            let reset = problem
                .hint
                .as_deref()
                .map(str::trim)
                .filter(|hint| hint.starts_with("Your limit resets"))
                .map(|hint| {
                    // The reset sentence ends at ". ", not at
                    // the first dot: "resets at 3.30 PM" and
                    // "resets in 2.5 hours" carry decimals a
                    // naive split would cut mid-time.
                    let first = match hint.find(". ") {
                        Some(end) => &hint[..=end],
                        None => hint,
                    };
                    format!("{first} ")
                });
            FailureCard {
                title: format!("{provider_label} reached its usage limit"),
                body: format!(
                    "{}Wait for the limit to reset, or use another account or model, then send your message again.",
                    reset.unwrap_or_default()
                ),
                primary: action("use_another_account", "Use another account"),
                secondary: None,
                detail,
                tone: "warning",
            }
        }
        _ => FailureCard {
            title: "Koko isn't allowed to send your message".to_string(),
            body: nonblank(problem.hint.as_ref()).unwrap_or_else(|| {
                "Access was refused. Check the permissions, then try again.".to_string()
            }),
            primary: action("retry", "Try again".to_string()),
            secondary: None,
            detail,
            tone: "warning",
        },
    }
}
