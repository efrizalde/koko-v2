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
    // Delegation first, matching `child_phase`/`child_stop_route`:
    // a malformed payload carrying both overlays must read its
    // status, timestamps, and stop route from the same one.
    let info = thread.delegation.as_ref().or(thread.subagent.as_ref())?;
    info.get(key).and_then(serde_json::Value::as_str)
}

fn child_value_bool(thread: &ThreadSummary, key: &str) -> bool {
    let Some(info) = thread.delegation.as_ref().or(thread.subagent.as_ref()) else {
        return false;
    };
    info.get(key)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

fn child_status(thread: &ThreadSummary) -> String {
    // Wire words are not case/padding-normalized by every
    // daemon build; a padded " Running " is still running,
    // or the child row reads idle and cannot be stopped.
    child_value_str(thread, "status")
        .unwrap_or_default()
        .trim()
        .to_lowercase()
}

/// Whether an activity summary reports `state`, with the
/// same wire-word normalization as child statuses.
pub(super) fn activity_state_is(activity: Option<&ThreadActivitySummary>, state: &str) -> bool {
    activity
        .and_then(|a| a.state.as_deref())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case(state))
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
        return match child_status(thread).as_str() {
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
        return match child_status(thread).as_str() {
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
    // A blank agent names no provider (no narrowing, like the
    // summary copy); kinds compare trimmed + lowercased.
    if filter.agent.as_ref().is_some_and(|agent| {
        let agent = agent.trim();
        !agent.is_empty() && !thread.provider.kind.trim().eq_ignore_ascii_case(agent)
    }) {
        return false;
    }
    match filter.threads {
        ThreadFilterKind::Pinned => thread.pinned,
        ThreadFilterKind::Working => {
            thread.status == ThreadStatus::Running
                || thread.status == ThreadStatus::AwaitingApproval
                || activity_state_is(activity, "working")
                || activity_state_is(activity, "monitoring")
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

/// Provider display label for filter summaries. Kinds compare
/// trimmed + lowercased (like the composer's label); unknown
/// kinds show trimmed.
pub fn provider_label(kind: &str) -> &str {
    let kind = kind.trim();
    let known = [
        ("claude-code", "Claude Code"),
        ("codex", "Codex"),
        ("opencode", "OpenCode"),
        ("pi", "pi"),
        ("omp", "Oh My Pi"),
        ("cursor", "Cursor"),
        ("antigravity", "Antigravity"),
        ("grok-build", "Grok Build"),
        ("acp", "ACP"),
    ];
    known
        .iter()
        .find(|(word, _)| kind.eq_ignore_ascii_case(word))
        .map_or(kind, |(_, label)| label)
}

/// "Pinned", "Codex", or "Pinned Codex" — the filter summary shown
/// in the Projects header while filtering.
pub fn filter_summary(filter: &SidebarFilter) -> String {
    let threads = match filter.threads {
        ThreadFilterKind::Pinned => Some("Pinned"),
        ThreadFilterKind::Working => Some("Working"),
        ThreadFilterKind::All => None,
    };
    // A blank agent filter names no provider; it must not
    // leave a dangling space in the summary.
    let agent = filter
        .agent
        .as_deref()
        .map(provider_label)
        .filter(|label| !label.is_empty());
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
        .map(provider_label)
        .filter(|label| !label.is_empty())
        .map_or_default(|label| format!("{label} "));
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
    // First mention wins: a duplicated id in a persisted order
    // must not demote the project to its last position.
    // Padding is not identity: a padded persisted order
    // still ranks its project; a blank entry ranks nothing.
    let mut rank: HashMap<&str, usize> = HashMap::new();
    for (i, id) in order.iter().enumerate() {
        let id = id.trim();
        if !id.is_empty() {
            rank.entry(id).or_insert(i);
        }
    }
    let mut sorted: Vec<&ProjectSummary> = projects.to_vec();
    sorted.sort_by(
        |a, b| match (rank.get(a.id.trim()), rank.get(b.id.trim())) {
            (Some(ra), Some(rb)) => ra.cmp(rb).then_with(|| a.id.trim().cmp(b.id.trim())),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a
                .name
                .trim()
                .to_lowercase()
                .cmp(&b.name.trim().to_lowercase())
                .then_with(|| a.id.trim().cmp(b.id.trim())),
        },
    );
    sorted
}

/// Sidebar thread ordering: pinned first, then most recently
/// updated, last-event seq as tiebreak, id last for stability.
/// Matches the reference client's ordering against the daemon's
/// thread list. Recency compares instants, not strings: a
/// fractional second or a numeric offset makes lexical order
/// lie (`...:00.500Z` sorts before `...:00Z`, and `+07:00`
/// stamps sort by their local wall time). Unparseable stamps
/// sort last within their pin group, then lexically, so the
/// order stays deterministic.
pub fn sort_threads(threads: &mut [&ThreadSummary]) {
    threads.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| {
                parse_rfc3339_ms(&b.updated_at)
                    .unwrap_or(i64::MIN)
                    .cmp(&parse_rfc3339_ms(&a.updated_at).unwrap_or(i64::MIN))
            })
            .then_with(|| b.updated_at.trim().cmp(a.updated_at.trim()))
            .then_with(|| b.last_seq.cmp(&a.last_seq))
            .then_with(|| a.id.trim().cmp(b.id.trim()))
    });
}

/// Compact relative-time label for thread timestamps ("30m", "2h",
/// "3d", "2w", then a short date). `updated_at` is RFC 3339 UTC;
/// unparseable input yields an empty label.
pub fn relative_label(updated_at: &str, now_ms: i64) -> String {
    let Some(then_ms) = parse_rfc3339_ms(updated_at) else {
        return String::new();
    };
    let diff_s = (now_ms.saturating_sub(then_ms) / 1000).max(0);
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
        // Extract from the trimmed spelling the parser accepted:
        // padding shifts every field offset in the raw string.
        let updated_at = updated_at.trim();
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
    // Padding around a wire timestamp is not part of the
    // instant; interior padding still fails the shape checks.
    let s = s.trim();
    let bytes = s.as_bytes();
    if bytes.len() < 20 {
        return None;
    }
    let num = |from: usize, len: usize| -> Option<i64> {
        let field = s.get(from..from + len)?;
        // Digits only: `parse` would also accept a leading sign.
        field.bytes().all(|b| b.is_ascii_digit()).then_some(())?;
        field.parse().ok()
    };
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || !matches!(bytes[10], b'T' | b't')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let year = num(0, 4)?;
    let month = num(5, 2)?;
    let day = num(8, 2)?;
    let hour = num(11, 2)?;
    let minute = num(14, 2)?;
    let second = num(17, 2)?;
    if !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    // Real calendar days only: Feb 31 must not roll into March.
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if day < 1 || day > days_in_month {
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
        // A bare '.' with no digits is not a fraction.
        if !bytes.get(idx).is_some_and(u8::is_ascii_digit) {
            return None;
        }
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
    // Offset: Z or ±HH:MM, and nothing after it.
    match bytes.get(idx) {
        Some(b'Z' | b'z') if idx + 1 == bytes.len() => Some(ms),
        Some(sign @ (b'+' | b'-')) if idx + 6 == bytes.len() && bytes[idx + 3] == b':' => {
            let oh = num(idx + 1, 2)?;
            let om = num(idx + 4, 2)?;
            if oh > 23 || om > 59 {
                return None;
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use koko_protocol::model::ProviderInstance;

    fn thread(id: &str) -> ThreadSummary {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "title": format!("Thread {id}"),
            "updated_at": "2026-12-09T00:00:00Z",
        }))
        .unwrap()
    }

    #[test]
    fn parse_rfc3339_fraction_and_offsets() {
        let base = parse_rfc3339_ms("2026-12-09T01:30:00Z").unwrap();
        assert_eq!(parse_rfc3339_ms("2026-12-09T01:30:00.5Z"), Some(base + 500));
        assert_eq!(parse_rfc3339_ms("2026-12-09T01:30:00.05Z"), Some(base + 50));
        // Sub-millisecond digits truncate, never round up.
        assert_eq!(
            parse_rfc3339_ms("2026-12-09T01:30:00.1239Z"),
            Some(base + 123)
        );
        assert_eq!(parse_rfc3339_ms("2026-12-08T20:30:00-05:00"), Some(base));
        assert_eq!(parse_rfc3339_ms("2026-12-09t01:30:00z"), Some(base));
        assert_eq!(parse_rfc3339_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_rfc3339_ms("1969-12-31T23:59:59Z"), Some(-1000));
        // Leap day is real in 2024.
        assert!(parse_rfc3339_ms("2024-02-29T00:00:00Z").is_some());
    }

    #[test]
    fn parse_rfc3339_rejects_impossible_fields() {
        for bad in [
            "2026-13-09T01:30:00Z", // month
            "2026-00-09T01:30:00Z",
            "2026-12-00T01:30:00Z", // day
            "2026-12-32T01:30:00Z",
            "2026-02-29T01:30:00Z", // 2026 is not a leap year
            "2026-04-31T01:30:00Z", // April has 30 days
            "2026-12-09T24:00:00Z", // hour
            "2026-12-09T01:60:00Z", // minute
            "2026-12-09T01:30:61Z", // second
            "2026/12/09T01:30:00Z", // separators
            "2026-12-09 01:30:00Z",
            "2026-12-09T01-30-00Z",
            "2026-12-09T01:30:00",   // offset required
            "2026-12-09T01:30:00.Z", // empty fraction
            "2026-12-09T01:30:00Zjunk",
            "2026-12-09T01:30:00+07", // truncated offset
            "2026-12-09T01:30:00+0700",
            "2026-12-09T01:30:00+24:00",
            "2026-12-09T01:30:00+07:60",
            "2026-12-09T01:30:00+07:00junk",
            "abcd-12-09T01:30:00Z",
            "",
        ] {
            assert_eq!(parse_rfc3339_ms(bad), None, "{bad}");
        }
    }

    #[test]
    fn relative_label_boundaries_and_future() {
        let now = parse_rfc3339_ms("2026-12-09T12:00:00Z").unwrap();
        assert_eq!(relative_label("2026-12-09T11:59:01Z", now), "Now");
        assert_eq!(relative_label("2026-12-09T11:59:00Z", now), "1m");
        assert_eq!(relative_label("2026-12-09T11:00:01Z", now), "59m");
        assert_eq!(relative_label("2026-12-09T11:00:00Z", now), "1h");
        assert_eq!(relative_label("2026-12-08T12:00:01Z", now), "23h");
        assert_eq!(relative_label("2026-12-08T12:00:00Z", now), "1d");
        assert_eq!(relative_label("2026-12-02T12:00:00Z", now), "1w");
        assert_eq!(relative_label("2026-11-09T12:00:00Z", now), "Nov 9");
        // Padding the parser trims must not shift the
        // month/day extraction into an empty label.
        assert_eq!(relative_label(" 2026-11-09T12:00:00Z ", now), "Nov 9");
        // Clock skew into the future reads as Now, not negative.
        assert_eq!(relative_label("2026-12-09T13:00:00Z", now), "Now");
    }

    #[test]
    fn child_phase_delegation_states() {
        let mut t = thread("c1");
        t.delegation = Some(serde_json::json!({"status": "running"}));
        assert_eq!(child_phase(&t, None), (ChildPhase::Working, "Working"));
        t.status = ThreadStatus::AwaitingApproval;
        assert_eq!(
            child_phase(&t, None),
            (ChildPhase::Waiting, "Needs approval")
        );
        for (status, phase, word) in [
            ("completed", ChildPhase::Done, "Done"),
            ("failed", ChildPhase::Failed, "Failed"),
            ("cancelled", ChildPhase::Stopped, "Stopped"),
            ("interrupted", ChildPhase::Stopped, "Interrupted"),
            ("mystery", ChildPhase::Idle, "Idle"),
        ] {
            t.delegation = Some(serde_json::json!({"status": status}));
            assert_eq!(child_phase(&t, None), (phase, word), "{status}");
        }
        // Only a running delegation can be interrupted.
        t.delegation = Some(serde_json::json!({"status": "running"}));
        assert_eq!(child_stop_route(&t), Some("threads.interrupt"));
        t.delegation = Some(serde_json::json!({"status": "completed"}));
        assert_eq!(child_stop_route(&t), None);
    }

    #[test]
    fn child_phase_subagent_states_and_stop_capability() {
        let mut t = thread("c1");
        t.subagent = Some(serde_json::json!({"status": "pending"}));
        assert_eq!(child_phase(&t, None), (ChildPhase::Working, "Starting"));
        t.subagent = Some(serde_json::json!({"status": "running", "backgrounded": true}));
        assert_eq!(
            child_phase(&t, None),
            (ChildPhase::Working, "In background")
        );
        // Unknown subagent status still counts as working.
        t.subagent = Some(serde_json::json!({"status": "mystery"}));
        assert!(is_child_working(&t));
        assert_eq!(child_stop_route(&t), Some("tasks.stop"));
        // An explicit stop:false capability removes the route.
        t.subagent = Some(serde_json::json!({
            "status": "running",
            "capabilities": {"stop": false},
        }));
        assert_eq!(child_stop_route(&t), None);
        // Finished subagents cannot be stopped either.
        t.subagent = Some(serde_json::json!({"status": "completed"}));
        assert_eq!(child_stop_route(&t), None);
        assert!(!is_child_working(&t));
    }

    #[test]
    fn child_phase_plain_thread_follows_status() {
        let mut t = thread("c1");
        assert_eq!(child_phase(&t, None), (ChildPhase::Idle, "Idle"));
        t.status = ThreadStatus::Running;
        assert_eq!(child_phase(&t, None), (ChildPhase::Working, "Working"));
        t.status = ThreadStatus::AwaitingApproval;
        assert_eq!(
            child_phase(&t, None),
            (ChildPhase::Waiting, "Needs approval")
        );
        t.status = ThreadStatus::Failed;
        assert_eq!(child_phase(&t, None), (ChildPhase::Failed, "Failed"));
        assert_eq!(child_stop_route(&t), None);
    }

    #[test]
    fn filter_summary_and_empty_text() {
        let all = SidebarFilter::default();
        assert_eq!(filter_summary(&all), "");
        assert_eq!(filter_empty_text(&all), "No threads");
        let pinned_codex = SidebarFilter {
            threads: ThreadFilterKind::Pinned,
            agent: Some("codex".to_string()),
            attention: false,
        };
        assert_eq!(filter_summary(&pinned_codex), "Pinned Codex");
        assert_eq!(filter_empty_text(&pinned_codex), "No pinned Codex threads");
        let working = SidebarFilter {
            threads: ThreadFilterKind::Working,
            agent: Some("mystery-agent".to_string()),
            attention: false,
        };
        // Unknown provider kinds pass through verbatim.
        assert_eq!(filter_summary(&working), "Working mystery-agent");
        assert_eq!(
            filter_empty_text(&working),
            "No mystery-agent threads are working"
        );
        assert_eq!(provider_label("claude-code"), "Claude Code");
        assert_eq!(provider_label("pi"), "pi");
        // Padded/cased kinds label like the composer's, and
        // every known kind has a label here too.
        assert_eq!(provider_label(" Claude-Code "), "Claude Code");
        assert_eq!(provider_label("ANTIGRAVITY"), "Antigravity");
        assert_eq!(provider_label(" acp "), "ACP");
        assert_eq!(provider_label(" some-harness "), "some-harness");
        // A blank agent filter narrows nothing and leaves no
        // dangling space in the copy.
        let blank = SidebarFilter {
            threads: ThreadFilterKind::Pinned,
            agent: Some("  ".to_string()),
            attention: false,
        };
        assert_eq!(filter_summary(&blank), "Pinned");
        assert_eq!(filter_empty_text(&blank), "No pinned threads");
        assert!(
            !SidebarFilter {
                agent: Some(" ".to_string()),
                ..SidebarFilter::default()
            }
            .is_filtering()
        );
    }

    #[test]
    fn thread_matches_filter_and_search() {
        let mut t = thread("t1");
        t.provider = ProviderInstance {
            kind: "codex".to_string(),
            instance: "default".to_string(),
        };
        t.latest_reply_preview = Some("Fixed the Checkout bug".to_string());
        let pinned = SidebarFilter {
            threads: ThreadFilterKind::Pinned,
            agent: None,
            attention: false,
        };
        assert!(!thread_matches_filter(&t, &pinned, None));
        t.pinned = true;
        assert!(thread_matches_filter(&t, &pinned, None));
        let wrong_agent = SidebarFilter {
            threads: ThreadFilterKind::All,
            agent: Some("claude-code".to_string()),
            attention: false,
        };
        assert!(!thread_matches_filter(&t, &wrong_agent, None));
        // Agent kinds compare padded/cased-insensitively, and
        // a blank agent narrows nothing.
        for agent in [" Codex ", "CODEX", "  "] {
            let filter = SidebarFilter {
                threads: ThreadFilterKind::All,
                agent: Some(agent.to_string()),
                attention: false,
            };
            assert!(thread_matches_filter(&t, &filter, None), "{agent:?}");
        }
        // Search is trimmed, case-insensitive, title or preview.
        assert!(thread_matches_search(&t, "  thread T1 "));
        assert!(thread_matches_search(&t, "checkout"));
        assert!(thread_matches_search(&t, ""));
        assert!(!thread_matches_search(&t, "payments"));
    }

    #[test]
    fn order_projects_ranked_first_then_alphabetical() {
        let projects: Vec<ProjectSummary> = ["b", "a", "c", "d"]
            .iter()
            .map(|id| ProjectSummary {
                id: (*id).to_string(),
                name: format!("Name {id}"),
                path: format!("/tmp/{id}"),
                is_git: false,
                space_id: None,
            })
            .collect();
        let order = vec!["c".to_string(), "a".to_string(), "ghost".to_string()];
        let ids: Vec<&str> = order_projects(&projects, &order)
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(ids, ["c", "a", "b", "d"]);
        // Empty order is purely alphabetical.
        let ids: Vec<&str> = order_projects(&projects, &[])
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(ids, ["a", "b", "c", "d"]);
        // Padded order ranks; blank entry ranks nothing.
        let order = vec!["  ".to_string(), " d ".to_string()];
        let ids: Vec<&str> = order_projects(&projects, &order)
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(ids, ["d", "a", "b", "c"]);
    }

    #[test]
    fn sort_threads_pinned_then_recency_then_seq_then_id() {
        let mut a = thread("a");
        let mut b = thread("b");
        let mut c = thread("c");
        let mut d = thread("d");
        a.updated_at = "2026-12-09T00:00:00Z".to_string();
        b.updated_at = "2026-12-09T00:00:00Z".to_string();
        b.last_seq = 5;
        c.updated_at = "2026-12-08T00:00:00Z".to_string();
        c.pinned = true;
        d.updated_at = "2026-12-09T00:00:00Z".to_string();
        d.last_seq = 5;
        let mut threads = vec![&a, &b, &c, &d];
        sort_threads(&mut threads);
        let ids: Vec<&str> = threads.iter().map(|t| t.id.as_str()).collect();
        // Pinned c first despite age; b/d tie on time+seq, id breaks it.
        assert_eq!(ids, ["c", "b", "d", "a"]);
        // A padded timestamp still sorts by its instant.
        a.updated_at = " 2026-12-10T00:00:00Z ".to_string();
        let mut threads = vec![&b, &a];
        sort_threads(&mut threads);
        let ids: Vec<&str> = threads.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        // Fractional seconds and numeric offsets sort by
        // instant, not spelling: .500Z is newer than the
        // plain second (lexically it reads older), and
        // 15:00+07:00 is 08:00Z, older than both. An
        // unparseable stamp sorts last in its pin group.
        a.updated_at = "2026-12-09T09:00:00.500Z".to_string();
        b.updated_at = "2026-12-09T09:00:00Z".to_string();
        c.pinned = false;
        c.updated_at = "2026-12-09T15:00:00+07:00".to_string();
        d.updated_at = "not a stamp".to_string();
        let mut threads = vec![&d, &c, &b, &a];
        sort_threads(&mut threads);
        let ids: Vec<&str> = threads.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c", "d"]);
    }

    #[test]
    fn order_projects_duplicate_order_and_name_ties_are_stable() {
        let mk = |id: &str, name: &str| ProjectSummary {
            id: id.to_string(),
            name: name.to_string(),
            path: format!("/tmp/{id}"),
            is_git: false,
            space_id: None,
        };
        let projects = vec![mk("b", "beta"), mk("a", "Alpha"), mk("c", "alpha")];
        // A duplicated id keeps its first rank, not its last.
        let order = vec!["a".to_string(), "b".to_string(), "a".to_string()];
        let ids: Vec<&str> = order_projects(&projects, &order)
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(ids, ["a", "b", "c"]);
        // Unranked name ties (case-insensitive) break by id,
        // whatever the input order.
        let reversed: Vec<ProjectSummary> = projects.iter().rev().cloned().collect();
        let ids: Vec<&str> = order_projects(&reversed, &[])
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(ids, ["a", "c", "b"]);
    }

    #[test]
    fn relative_label_extreme_clocks_do_not_overflow() {
        // A pre-epoch timestamp against a far-future clock
        // saturates into the short-date branch.
        assert_eq!(relative_label("0001-01-01T00:00:00Z", i64::MAX), "Jan 1");
        assert_eq!(relative_label("2026-12-09T12:00:00Z", i64::MIN), "Now");
        assert_eq!(relative_label("not-a-date", i64::MAX), "");
    }

    #[test]
    fn child_with_both_overlays_reads_delegation_consistently() {
        // Malformed payload carrying both overlays: phase and
        // stop route follow the delegation, so its status must
        // come from there too, not the subagent mirror.
        let mut t = thread("c1");
        t.delegation = Some(serde_json::json!({"status": "completed"}));
        t.subagent = Some(serde_json::json!({"status": "running"}));
        assert_eq!(child_phase(&t, None), (ChildPhase::Done, "Done"));
        assert_eq!(child_stop_route(&t), None);
        assert!(!is_child_working(&t));
    }

    #[test]
    fn parse_rfc3339_padded_wire_timestamp() {
        // Padding around a wire timestamp is not part of
        // the instant: labels and ordering must not blank
        // or sink to i64::MIN over stray spaces.
        let base = parse_rfc3339_ms("2026-12-09T01:30:00Z").unwrap();
        assert_eq!(parse_rfc3339_ms(" 2026-12-09T01:30:00Z "), Some(base));
        assert_eq!(
            parse_rfc3339_ms("\t2026-12-09T01:30:00.5Z\n"),
            Some(base + 500)
        );
        assert_eq!(parse_rfc3339_ms(" 2026-12-08T20:30:00-05:00 "), Some(base));
        // Interior padding is still not a timestamp.
        assert_eq!(parse_rfc3339_ms("2026-12-09 T01:30:00Z"), None);
        assert_eq!(parse_rfc3339_ms("   "), None);
    }
}
