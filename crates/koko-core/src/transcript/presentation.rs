//! Visual, pull-request, and approval presentation rows.
//! Split from `transcript.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::rows::{TranscriptRow, row};
use super::summary::upper_first;
use super::tool_line::{ToolCompletion, tool_line};
use super::{
    ApprovalDecision, ApprovalOrigin, ApprovalRequest, Block, HtmlVisual, ToolCall, Value,
};

/// Static-fallback presentation for an HTML visual (the live
/// sandboxed surface is a platform capability; the picture +
/// open-in-browser fallback is always available).
#[derive(Debug, Clone, PartialEq)]
pub struct VisualPresentation {
    /// Display title.
    pub title: String,
    /// Status word (`Live visual` / `Static preview`).
    pub status: String,
    /// Render mode (`live` / `static`).
    pub mode: &'static str,
    /// Height cap in CSS px (0 = auto).
    pub height: u32,
    /// Whether "Open in browser" is offered.
    pub can_open_browser: bool,
}

/// Whether the shell can render a visual live, or only as a
/// static preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualSupport {
    /// Live rendering is available.
    Live,
    /// Static preview only.
    StaticOnly,
}

/// Presentation data for one visual.
#[must_use]
pub fn visual_presentation(visual: &HtmlVisual, support: VisualSupport) -> VisualPresentation {
    let live_supported = support == VisualSupport::Live;
    VisualPresentation {
        title: if visual.title.trim().is_empty() {
            "Visual".to_string()
        } else {
            visual.title.clone()
        },
        status: if live_supported {
            "Live visual".to_string()
        } else {
            "Static preview".to_string()
        },
        mode: if live_supported { "live" } else { "static" },
        height: visual.height,
        can_open_browser: true,
    }
}

pub(super) fn visual_row(block: &Block, visual: &HtmlVisual) -> TranscriptRow {
    let presentation = visual_presentation(visual, VisualSupport::StaticOnly);
    let mut r = row("visual", block.id());
    r.text = presentation.title;
    r.detail = presentation.status;
    r.meta = if presentation.height > 0 {
        format!("{}px", presentation.height)
    } else {
        String::new()
    };
    r.extra = presentation.mode.to_string();
    r.action_id = "open-browser".to_string();
    r.action_params.clone_from(&visual.id);
    r.toggle.clone_from(&visual.id);
    r.icon = "visual";
    r
}

/// Pull-request presentation derived from `github.pr.detail`.
#[derive(Debug, Clone, PartialEq)]
pub struct PullRequestPresentation {
    /// PR number.
    pub number: u64,
    /// Display title.
    pub title: String,
    /// State word (`Open`/`Draft`/`Has conflicts`/`Merged`/`Closed`).
    pub state_word: String,
    /// Checks summary label.
    pub checks_label: String,
    /// Review summary label.
    pub review_label: String,
    /// `+adds -dels` (hyphen-minus).
    pub diffstat: String,
    /// Head branch.
    pub head: String,
    /// Base branch.
    pub base: String,
    /// `head → base` when both are known.
    pub branch_label: String,
    /// Whether merge is currently offered.
    pub can_merge: bool,
    /// Why merge is unavailable (empty when it is).
    pub merge_block_reason: String,
    /// Web URL.
    pub url: String,
}

/// Wire words compare trimmed + lowercased: a padded
/// `" merged "` must not read as an unknown (mergeable) state.
fn wire_word(text: &str) -> String {
    text.trim().to_lowercase()
}

fn pr_state_word(detail: &koko_protocol::surfaces::PullRequestDetail) -> String {
    match wire_word(&detail.state).as_str() {
        "merged" => "Merged".to_string(),
        "closed" => "Closed".to_string(),
        "open" => {
            let merge_state = wire_word(&detail.merge_state_status);
            if merge_state == "dirty" || merge_state == "conflicting" {
                "Has conflicts".to_string()
            } else if detail.draft {
                "Draft".to_string()
            } else {
                "Open".to_string()
            }
        }
        "" => "Open".to_string(),
        other => upper_first(other),
    }
}

fn pr_checks_label(detail: &koko_protocol::surfaces::PullRequestDetail) -> String {
    fn counts_label(passed: u64, failed: u64, pending: u64, total: u64) -> String {
        if total == 0 {
            return "No checks".to_string();
        }
        if failed > 0 {
            return format!("{failed} failing");
        }
        if pending > 0 {
            return format!("{pending} pending");
        }
        // A malformed summary can claim more passed than the
        // total; never print "7/5 checks passing".
        format!("{}/{total} checks passing", passed.min(total))
    }
    match &detail.checks {
        Value::String(text) => match wire_word(text).as_str() {
            "success" | "passing" | "passed" => "Checks passing".to_string(),
            "failure" | "failing" | "failed" => "Checks failing".to_string(),
            "pending" | "running" => "Checks pending".to_string(),
            "" => "No checks".to_string(),
            _ => text.trim().to_string(),
        },
        Value::Object(map) => {
            // Integral floats are the same count spelled the
            // other way; fractional/negative values are not
            // counts and fall through to the next key.
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "guarded finite integral float in u64 range"
            )]
            let num = |keys: &[&str]| -> u64 {
                keys.iter()
                    .find_map(|k| {
                        map.get(*k).and_then(|value| {
                            value.as_u64().or_else(|| {
                                value
                                    .as_f64()
                                    .filter(|n| {
                                        n.is_finite()
                                            && n.fract() == 0.0
                                            && *n >= 0.0
                                            && *n < 18_446_744_073_709_551_616.0
                                    })
                                    .map(|n| n as u64)
                            })
                        })
                    })
                    .unwrap_or(0)
            };
            let passed = num(&["passed", "success", "successful", "succeeded"]);
            let failed = num(&["failed", "failure", "failures"]);
            let pending = num(&["pending", "running", "queued"]);
            let total = num(&["total"]).max(passed.saturating_add(failed).saturating_add(pending));
            // A total with no breakdown says nothing about the
            // outcome; fall through to the state word instead of
            // printing "0/N checks passing".
            if total > 0 && (passed > 0 || failed > 0 || pending > 0) {
                return counts_label(passed, failed, pending, total);
            }
            // A blank state word is no word: it must not
            // shadow a real status beside it.
            match ["state", "status"]
                .iter()
                .filter_map(|key| map.get(*key).and_then(Value::as_str))
                .map(wire_word)
                .find(|word| !word.is_empty())
                .unwrap_or_default()
                .as_str()
            {
                "success" | "passing" => "Checks passing".to_string(),
                "failure" | "failing" => "Checks failing".to_string(),
                "pending" | "running" => "Checks pending".to_string(),
                _ => "No checks".to_string(),
            }
        }
        Value::Array(items) => {
            let mut passed = 0u64;
            let mut failed = 0u64;
            let mut pending = 0u64;
            for item in items {
                // Blank words fall through like absent ones:
                // a blank conclusion must not hide a success
                // status and read as pending forever.
                let word = ["conclusion", "status", "state"]
                    .iter()
                    .filter_map(|key| item.get(*key).and_then(Value::as_str))
                    .map(wire_word)
                    .find(|word| !word.is_empty())
                    .unwrap_or_default();
                match word.as_str() {
                    "success" | "passed" | "passing" => passed += 1,
                    "failure" | "failed" | "cancelled" | "canceled" | "timed_out" => failed += 1,
                    // Settled without a verdict: not pending
                    // forever, and not a pass either.
                    "skipped" | "neutral" | "stale" => {}
                    _ => pending += 1,
                }
            }
            counts_label(passed, failed, pending, items.len() as u64)
        }
        _ => "No checks".to_string(),
    }
}

fn pr_review_label(detail: &koko_protocol::surfaces::PullRequestDetail) -> String {
    match wire_word(&detail.review_decision).as_str() {
        "approved" => "Approved".to_string(),
        "changes_requested" => "Changes requested".to_string(),
        "commented" => "Commented".to_string(),
        "dismissed" => "Review dismissed".to_string(),
        "review_required" | "needs_review" => "Needs review".to_string(),
        "" => {
            if wire_word(&detail.state) == "open" {
                "Needs review".to_string()
            } else {
                String::new()
            }
        }
        other => upper_first(&other.replace('_', " ")),
    }
}

/// Presentation data for one pull request.
#[must_use]
pub fn pull_request_presentation(
    detail: &koko_protocol::surfaces::PullRequestDetail,
) -> PullRequestPresentation {
    let state_word = pr_state_word(detail);
    let merge_state = wire_word(&detail.merge_state_status);
    let merge_block_reason = if state_word == "Merged" {
        "Already merged".to_string()
    } else if state_word == "Closed" {
        "Closed".to_string()
    } else if detail.draft {
        "Draft pull request".to_string()
    } else if merge_state == "dirty" || merge_state == "conflicting" {
        "Has conflicts".to_string()
    } else if merge_state == "blocked" {
        "Blocked by branch protection".to_string()
    } else if merge_state == "behind" {
        "Branch is behind base".to_string()
    } else if merge_state == "unknown" {
        // GitHub's UNKNOWN means mergeability is still being
        // computed; offering merge on it is fail-open.
        "Mergeability unknown".to_string()
    } else {
        String::new()
    };
    PullRequestPresentation {
        number: detail.number,
        title: if detail.title.trim().is_empty() {
            format!("#{}", detail.number)
        } else {
            detail.title.clone()
        },
        state_word,
        checks_label: pr_checks_label(detail),
        review_label: pr_review_label(detail),
        diffstat: format!("+{} -{}", detail.additions, detail.deletions),
        head: detail.head.trim().to_string(),
        base: detail.base.trim().to_string(),
        branch_label: if !detail.head.trim().is_empty() && !detail.base.trim().is_empty() {
            format!("{} → {}", detail.head.trim(), detail.base.trim())
        } else {
            String::new()
        },
        can_merge: merge_block_reason.is_empty(),
        merge_block_reason,
        url: detail.url.clone(),
    }
}

/// A transcript row for a fetched pull-request detail.
#[must_use]
pub fn pull_request_detail_row(
    detail: &koko_protocol::surfaces::PullRequestDetail,
) -> TranscriptRow {
    let p = pull_request_presentation(detail);
    let mut r = row("pr", format!("pr:{}", p.number));
    r.text.clone_from(&p.title);
    r.detail.clone_from(&p.state_word);
    r.meta.clone_from(&p.diffstat);
    r.extra.clone_from(&p.url);
    r.detail_text = [
        p.checks_label.clone(),
        p.review_label.clone(),
        p.branch_label.clone(),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    r.action_params = p.number.to_string();
    r.secondary_id = "open-pr".to_string();
    if p.can_merge {
        r.action_id = "merge".to_string();
    } else {
        r.tone = "neutral";
    }
    r.error = p.state_word == "Has conflicts" || p.checks_label.ends_with("failing");
    r.icon = "pr";
    r
}

/// One-line settled approval record text.
#[must_use]
pub fn approval_row_text(
    approval: &ApprovalRequest,
    decision: Option<&ApprovalDecision>,
    origin: ApprovalOrigin,
) -> String {
    let summary = if approval.summary.trim().is_empty() {
        tool_line(
            &ToolCall {
                id: approval.tool_call_id.clone().unwrap_or_default(),
                name: approval.tool_name.clone(),
                input: approval.input.clone(),
                parent_id: None,
            },
            ToolCompletion::Complete,
        )
        .detail
    } else {
        approval.summary.trim().to_string()
    };
    match decision {
        Some(ApprovalDecision::AllowOnce) => {
            if origin == ApprovalOrigin::FullAccess {
                format!("Allowed {summary} (auto)")
            } else {
                format!("Allowed {summary}")
            }
        }
        Some(ApprovalDecision::AllowAlways) => format!("Always allowed {summary}"),
        Some(ApprovalDecision::Deny { .. }) => format!("Denied {summary}"),
        Some(ApprovalDecision::Submit { .. }) => format!("Answered: {summary}"),
        _ => format!("Waiting to approve {summary}"),
    }
}
