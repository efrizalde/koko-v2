//! Child-thread phases, filter/search matching, project and
//! thread ordering, and relative-time labels. Split from
//! `sidebar.rs` verbatim; public paths are re-exported by
//! the parent module.

use super::{PendingKind, SidebarFilter, ThreadFilterKind};
use koko_protocol::model::{ProjectSummary, ThreadActivitySummary, ThreadStatus, ThreadSummary};
use std::collections::HashMap;

/// The phase a child (subagent/delegated) row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildPhase {
    /// Still moving.
    Working,
    /// Waiting on the user.
    Waiting,
    /// Finished successfully.
    Done,
    /// Finished with a failure.
    Failed,
    /// Stopped or interrupted.
    Stopped,
    /// Settled with nothing to report.
    Idle,
}

impl ChildPhase {
    /// Stable wire/UI name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Waiting => "waiting",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::Idle => "idle",
        }
    }
}

pub(super) fn child_value_str<'a>(thread: &'a ThreadSummary, key: &str) -> Option<&'a str> {
    let info = thread.subagent.as_ref().or(thread.delegation.as_ref())?;
    info.get(key).and_then(serde_json::Value::as_str)
}

fn child_value_bool(thread: &ThreadSummary, key: &str) -> bool {
    let Some(info) = thread.subagent.as_ref().or(thread.delegation.as_ref()) else {
        return false;
    };
    info.get(key)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

fn child_status(thread: &ThreadSummary) -> &str {
    child_value_str(thread, "status").unwrap_or_default()
}

/// Whether a child thread is still moving (working or waiting).
#[must_use]
pub fn is_child_working(thread: &ThreadSummary) -> bool {
    matches!(
        child_phase(thread, None).0,
        ChildPhase::Working | ChildPhase::Waiting
    )
}

/// A child row's phase and word. `activity` supplies the child's
/// own pending kind for the waiting word.
#[must_use]
pub fn child_phase(
    thread: &ThreadSummary,
    activity: Option<&ThreadActivitySummary>,
) -> (ChildPhase, &'static str) {
    let waiting_word = match activity.and_then(|a| PendingKind::parse(a.pending_request.as_deref()))
    {
        Some(PendingKind::Question) => "Needs input",
        _ => "Needs approval",
    };
    if thread.delegation.is_some() {
        return match child_status(thread) {
            "running" if thread.status == ThreadStatus::AwaitingApproval => {
                (ChildPhase::Waiting, waiting_word)
            }
            "running" => (ChildPhase::Working, "Working"),
            "completed" => (ChildPhase::Done, "Done"),
            "failed" => (ChildPhase::Failed, "Failed"),
            "cancelled" => (ChildPhase::Stopped, "Stopped"),
            "interrupted" => (ChildPhase::Stopped, "Interrupted"),
            _ => (ChildPhase::Idle, "Idle"),
        };
    }
    if thread.subagent.is_some() {
        return match child_status(thread) {
            "pending" => (ChildPhase::Working, "Starting"),
            "completed" => (ChildPhase::Done, "Done"),
            "failed" => (ChildPhase::Failed, "Failed"),
            "stopped" => (ChildPhase::Stopped, "Stopped"),
            "interrupted" => (ChildPhase::Stopped, "Interrupted"),
            _ if child_value_bool(thread, "backgrounded") => (ChildPhase::Working, "In background"),
            _ => (ChildPhase::Working, "Working"),
        };
    }
    match thread.status {
        ThreadStatus::Running => (ChildPhase::Working, "Working"),
        ThreadStatus::AwaitingApproval => (ChildPhase::Waiting, waiting_word),
        ThreadStatus::Failed => (ChildPhase::Failed, "Failed"),
        _ => (ChildPhase::Idle, "Idle"),
    }
}

/// Whether a child can be stopped, and by which route: subagents
/// stop through `tasks.stop`, delegated children through
/// `threads.interrupt`.
#[must_use]
pub fn child_stop_route(thread: &ThreadSummary) -> Option<&'static str> {
    if thread.delegation.is_some() {
        return (child_status(thread) == "running").then_some("threads.interrupt");
    }
    if thread.subagent.is_some() {
        let stoppable = thread
            .subagent
            .as_ref()
            .and_then(|info| info.get("capabilities"))
            .and_then(|caps| caps.get("stop"))
            .and_then(serde_json::Value::as_bool)
            != Some(false);
        return (is_child_working(thread) && stoppable).then_some("tasks.stop");
    }
    None
}

/// Whether a thread passes the sidebar filter.
pub fn thread_matches_filter(
    thread: &ThreadSummary,
    filter: &SidebarFilter,
    activity: Option<&ThreadActivitySummary>,
) -> bool {
    if filter
        .agent
        .as_ref()
        .is_some_and(|agent| thread.provider.kind != *agent)
    {
        return false;
    }
    match filter.threads {
        ThreadFilterKind::Pinned => thread.pinned,
        ThreadFilterKind::Working => {
            thread.status == ThreadStatus::Running
                || thread.status == ThreadStatus::AwaitingApproval
                || activity
                    .is_some_and(|a| matches!(a.state.as_deref(), Some("working" | "monitoring")))
        }
        ThreadFilterKind::All => true,
    }
}

/// Whether a thread matches the sidebar search text (title or latest
/// reply preview, case-insensitive substring).
pub fn thread_matches_search(thread: &ThreadSummary, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    thread.title.to_lowercase().contains(&q)
        || thread
            .latest_reply_preview
            .as_deref()
            .is_some_and(|p| p.to_lowercase().contains(&q))
}

/// Provider display label for filter summaries.
pub fn provider_label(kind: &str) -> &str {
    match kind {
        "claude-code" => "Claude Code",
        "codex" => "Codex",
        "opencode" => "OpenCode",
        "pi" => "pi",
        "omp" => "Oh My Pi",
        "cursor" => "Cursor",
        "grok-build" => "Grok Build",
        other => other,
    }
}

/// "Pinned", "Codex", or "Pinned Codex" — the filter summary shown
/// in the Projects header while filtering.
pub fn filter_summary(filter: &SidebarFilter) -> String {
    let threads = match filter.threads {
        ThreadFilterKind::Pinned => Some("Pinned"),
        ThreadFilterKind::Working => Some("Working"),
        ThreadFilterKind::All => None,
    };
    let agent = filter.agent.as_deref().map(provider_label);
    [threads, agent]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Empty-state copy for a filter that matches nothing.
pub fn filter_empty_text(filter: &SidebarFilter) -> String {
    let agent = filter
        .agent
        .as_deref()
        .map_or_default(|k| format!("{} ", provider_label(k)));
    match filter.threads {
        ThreadFilterKind::Pinned => format!("No pinned {agent}threads"),
        ThreadFilterKind::Working => format!("No {agent}threads are working"),
        ThreadFilterKind::All => format!("No {agent}threads"),
    }
}

/// Projects in the user's order; projects the order does not mention
/// follow it alphabetically.
pub fn order_projects<'a>(
    projects: &'a [ProjectSummary],
    order: &[String],
) -> Vec<&'a ProjectSummary> {
    order_project_refs(&projects.iter().collect::<Vec<_>>(), order)
}

pub(super) fn order_project_refs<'a>(
    projects: &[&'a ProjectSummary],
    order: &[String],
) -> Vec<&'a ProjectSummary> {
    let rank: HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let mut sorted: Vec<&ProjectSummary> = projects.to_vec();
    sorted.sort_by(
        |a, b| match (rank.get(a.id.as_str()), rank.get(b.id.as_str())) {
            (Some(ra), Some(rb)) => ra.cmp(rb),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        },
    );
    sorted
}

/// Sidebar thread ordering: pinned first, then most recently updated
/// (RFC 3339 UTC strings sort lexicographically), last-event seq as
/// tiebreak, id last for stability. Matches the reference client's
/// ordering against the daemon's thread list.
pub fn sort_threads(threads: &mut [&ThreadSummary]) {
    threads.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
            .then_with(|| b.last_seq.cmp(&a.last_seq))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Compact relative-time label for thread timestamps ("30m", "2h",
/// "3d", "2w", then a short date). `updated_at` is RFC 3339 UTC;
/// unparseable input yields an empty label.
pub fn relative_label(updated_at: &str, now_ms: i64) -> String {
    let Some(then_ms) = parse_rfc3339_ms(updated_at) else {
        return String::new();
    };
    let diff_s = ((now_ms - then_ms) / 1000).max(0);
    if diff_s < 60 {
        "Now".to_string()
    } else if diff_s < 3600 {
        format!("{}m", diff_s / 60)
    } else if diff_s < 86_400 {
        format!("{}h", diff_s / 3600)
    } else if diff_s < 7 * 86_400 {
        format!("{}d", diff_s / 86_400)
    } else if diff_s < 30 * 86_400 {
        format!("{}w", diff_s / (7 * 86_400))
    } else {
        // Short date from the timestamp itself (YYYY-MM-DD -> "Dec 3").
        let month = updated_at.get(5..7).and_then(|m| m.parse::<usize>().ok());
        let day = updated_at.get(8..10).and_then(|d| d.parse::<u32>().ok());
        match (month, day) {
            (Some(m), Some(d)) if (1..=12).contains(&m) => {
                format!("{} {}", MONTHS[m - 1], d)
            }
            _ => String::new(),
        }
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Parses an RFC 3339 UTC timestamp (`2026-12-09T01:02:03Z`, optional
/// fractional seconds and numeric offset) to unix milliseconds.
pub fn parse_rfc3339_ms(s: &str) -> Option<i64> {
    let bytes = s.as_bytes();
    if bytes.len() < 20 {
        return None;
    }
    let num = |from: usize, len: usize| -> Option<i64> { s.get(from..from + len)?.parse().ok() };
    let year = num(0, 4)?;
    let month = num(5, 2)?;
    let day = num(8, 2)?;
    let hour = num(11, 2)?;
    let minute = num(14, 2)?;
    let second = num(17, 2)?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Days from civil (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let mut ms = (((days * 24 + hour) * 60 + minute) * 60 + second) * 1000;
    // Fractional seconds.
    let mut idx = 19;
    if bytes.get(idx) == Some(&b'.') {
        let mut frac: i64 = 0;
        let mut digits = 0;
        idx += 1;
        while let Some(&b) = bytes.get(idx) {
            if !b.is_ascii_digit() || digits >= 3 {
                break;
            }
            frac = frac * 10 + i64::from(b - b'0');
            digits += 1;
            idx += 1;
        }
        while digits < 3 {
            frac *= 10;
            digits += 1;
        }
        ms += frac;
        while bytes.get(idx).is_some_and(u8::is_ascii_digit) {
            idx += 1;
        }
    }
    // Offset: Z or ±HH:MM.
    match bytes.get(idx) {
        Some(b'Z' | b'z') | None => Some(ms),
        Some(sign @ (b'+' | b'-')) => {
            let oh = num(idx + 1, 2)?;
            let om = num(idx + 4, 2)?;
            let offset = (oh * 60 + om) * 60_000;
            Some(if *sign == b'+' {
                ms - offset
            } else {
                ms + offset
            })
        }
        _ => None,
    }
}
