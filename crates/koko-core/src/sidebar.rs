//! Sidebar view state: the thread panel as one flat list of rows.
//!
//! Pure and deterministic: the shell folds daemon lists + events into
//! thread/project state, then [`build_rows`] derives the exact rows
//! the UI renders (virtualized list). Ordering and grouping mirror
//! the reference sidebar: projects in the user's order (unranked
//! ones alphabetical after), coordinator first, pinned then most
//! recent, at most [`MAX_PROJECT_THREADS`] top rows until "Show N
//! more", inactive threads in each project's Older group, an
//! Archived row when the project has archived threads, then Recents
//! (free chats). Child threads (subagent mirrors, delegated
//! children) nest under their parents while they work, while they
//! are open, and for a brief hold after they settle.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use koko_protocol::model::{
    ProjectSummary, ThreadActivitySummary, ThreadStatus, ThreadSummary, is_free_chat_project,
};
use koko_protocol::projects::ThreadOrg;
use serde_json::Value;

/// A thread row decoded whole: the M2 [`ThreadSummary`] plus the
/// M8 organization overlay ([`ThreadOrg`]: tags, snooze, side-chat
/// lineage, archived-with) from the *same* daemon JSON object.
///
/// The link currently folds only the summary out of
/// `threads.list` / `thread_created` / `thread_updated` payloads,
/// which drops the org fields on the floor. This pair is the
/// mounting point for that slice: decode with
/// [`ThreadWithOrg::decode`] where the raw payload is still in
/// hand, keep summaries in the existing list, and fold `org`
/// into the map [`SidebarInput::org`] reads.
#[derive(Debug, Clone)]
pub struct ThreadWithOrg {
    /// The M2 summary subset.
    pub summary: ThreadSummary,
    /// The M8 organization overlay (defaults when absent).
    pub org: ThreadOrg,
}

impl ThreadWithOrg {
    /// Decodes both halves from one thread JSON object. `None`
    /// only when the summary itself does not decode (no id/title);
    /// a malformed org overlay never loses the row — it falls
    /// back to unorganized, keyed by the summary id. Pre-M8
    /// payloads decode as unorganized.
    #[must_use]
    pub fn decode(value: &Value) -> Option<Self> {
        let summary: ThreadSummary = serde_json::from_value(value.clone()).ok()?;
        let mut org: ThreadOrg = serde_json::from_value(value.clone()).unwrap_or_default();
        if org.id.is_empty() {
            org.id.clone_from(&summary.id);
        }
        Some(Self { summary, org })
    }

    /// Decodes a `threads.list`-shaped result (`{"threads": [...]}`)
    /// or a bare thread array, skipping rows that do not decode.
    #[must_use]
    pub fn decode_list(value: &Value) -> Vec<Self> {
        let rows = value
            .get("threads")
            .and_then(Value::as_array)
            .or_else(|| value.as_array());
        rows.map_or_else(Vec::new, |rows| {
            rows.iter().filter_map(Self::decode).collect()
        })
    }
}

/// Org overlay map from decoded pairs, keyed by thread id (the
/// shape [`SidebarInput::org`] and `koko_core::projects` read).
#[must_use]
pub fn org_map(pairs: &[ThreadWithOrg]) -> HashMap<String, ThreadOrg> {
    pairs
        .iter()
        .map(|pair| (pair.summary.id.clone(), pair.org.clone()))
        .collect()
}

/// Whether a snooze is in force at `now_ms`. Canonical home:
/// `koko_core::projects::is_snoozed` delegates here so the
/// sidebar and Activity views can never disagree. A timed
/// snooze whose deadline passed has woken (the daemon also
/// clears it and stamps `snooze_woke_at`).
#[must_use]
pub fn is_snoozed(org: Option<&ThreadOrg>, now_ms: i64) -> bool {
    let Some(org) = org else { return false };
    if org.snoozed_indefinitely {
        return true;
    }
    org.snoozed_until
        .as_deref()
        .and_then(parse_rfc3339_ms)
        .is_some_and(|until| until > now_ms)
}

/// Top-level thread rows shown per project before "Show N more".
pub const MAX_PROJECT_THREADS: usize = 8;

/// How long a settled child row holds its result before leaving.
pub const SUBAGENT_SIDEBAR_HOLD_MS: i64 = 600;

/// A child settled longer ago than this never appears in the sidebar.
pub const SUBAGENT_SIDEBAR_RECENT_MS: i64 = 1500;

/// Deepest indentation level drawn for nested child rows.
pub const MAX_CHILD_DEPTH: usize = 3;

/// Which threads the sidebar filter shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThreadFilterKind {
    /// All threads.
    #[default]
    All,
    /// Pinned threads only.
    Pinned,
    /// Threads working or waiting on the user.
    Working,
}

/// The sidebar's thread filter (the filter menu in the Projects
/// header).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SidebarFilter {
    /// Thread subset.
    pub threads: ThreadFilterKind,
    /// Only threads run by this provider kind, when set.
    pub agent: Option<String>,
    /// The bell's attention filter is on.
    pub attention: bool,
}

impl SidebarFilter {
    /// Whether the thread/agent filter narrows the list.
    pub fn is_filtering(&self) -> bool {
        self.threads != ThreadFilterKind::All || self.agent.is_some()
    }

    /// Whether any sidebar narrowing (filter, search aside) is on.
    pub fn is_narrowing(&self) -> bool {
        self.is_filtering() || self.attention
    }
}

/// The trailing status glyph of a thread row, in priority order:
/// pending, working, failed, monitoring, unread, then the pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlyphState {
    /// Waiting on the user (amber dot + pending badge).
    Pending,
    /// A turn or background work is running (loader).
    Working,
    /// The last turn failed (red dot).
    Failed,
    /// Background monitors/processes only (clock).
    Monitoring,
    /// New reply since last seen (link dot).
    Unread,
    /// Pinned, otherwise quiet (pin).
    Pinned,
    /// Nothing to show.
    None,
}

/// Why a top-level thread asks for the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttentionKind {
    /// A request waits on the user (own status or a delegated child).
    Blocked,
    /// The last turn failed.
    Failed,
    /// A finished turn has not been seen yet.
    Done,
}

impl AttentionKind {
    /// Sort rank: lower is more urgent.
    #[must_use]
    pub fn rank(self) -> u8 {
        match self {
            Self::Blocked => 0,
            Self::Failed => 1,
            Self::Done => 2,
        }
    }

    /// Stable wire/UI name (`blocked` / `failed` / `done`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Blocked => "blocked",
            Self::Failed => "failed",
            Self::Done => "done",
        }
    }
}

/// What a waiting request asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingKind {
    /// A tool/permission approval.
    Approval,
    /// A question for the user.
    Question,
}

impl PendingKind {
    /// Parses an activity pending string (`approval` / `question`).
    #[must_use]
    pub fn parse(value: Option<&str>) -> Option<Self> {
        match value {
            Some("question") => Some(Self::Question),
            Some(_) => Some(Self::Approval),
            None => None,
        }
    }
}

/// One thread that needs attention, in bell order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttentionItem {
    /// Thread id.
    pub thread_id: String,
    /// Owning project id.
    pub project_id: String,
    /// Why it needs attention.
    pub kind: AttentionKind,
    /// Last update (RFC 3339), the within-rank sort key.
    pub updated_at: String,
    /// Last event seq, recorded by dismiss-all.
    pub last_seq: i64,
}

/// Everything a thread row shows about needing the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreadAttention {
    /// Attention kind, when the thread asks for the reader.
    pub kind: Option<AttentionKind>,
    /// Pending badge text, when a request waits.
    pub badge: Option<&'static str>,
    /// A finished turn the reader has not seen.
    pub unread: bool,
}

/// Whether the reader has seen a thread's latest turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadState {
    /// Latest turn seen (or nothing new to see).
    Read,
    /// A finished turn the reader has not seen.
    Unread,
}

impl ReadState {
    const fn is_unread(self) -> bool {
        matches!(self, Self::Unread)
    }
}

/// The attention kind of one thread. Children, subagents and
/// archived threads never ask. A dismissal suppresses blocked and
/// failed until a newer event arrives; done is cleared by reading,
/// never by a dismissal.
#[must_use]
pub fn attention_kind(
    thread: &ThreadSummary,
    activity: Option<&ThreadActivitySummary>,
    read: ReadState,
    dismissal: Option<i64>,
) -> Option<AttentionKind> {
    if thread.parent_thread_id.is_some()
        || thread.subagent.is_some()
        || thread.status == ThreadStatus::Archived
    {
        return None;
    }
    let kind = if thread.status == ThreadStatus::AwaitingApproval
        || activity.is_some_and(|a| a.pending_child_request.is_some())
    {
        AttentionKind::Blocked
    } else if thread.status == ThreadStatus::Failed {
        AttentionKind::Failed
    } else if thread.status == ThreadStatus::Idle && read.is_unread() {
        AttentionKind::Done
    } else {
        return None;
    };
    if kind != AttentionKind::Done
        && dismissal.is_some_and(|dismissed| thread.last_seq <= dismissed)
    {
        return None;
    }
    Some(kind)
}

/// Every thread that needs attention, most urgent first, then most
/// recently updated.
#[must_use]
#[allow(clippy::implicit_hasher, reason = "callers pass the default hasher")]
pub fn attention_items(
    threads: &[ThreadSummary],
    activity: &HashMap<String, ThreadActivitySummary>,
    unread: &HashSet<String>,
    dismissals: &HashMap<String, i64>,
) -> Vec<AttentionItem> {
    let mut items: Vec<AttentionItem> = threads
        .iter()
        .filter_map(|thread| {
            attention_kind(
                thread,
                activity.get(&thread.id),
                if unread.contains(&thread.id) {
                    ReadState::Unread
                } else {
                    ReadState::Read
                },
                dismissals.get(&thread.id).copied(),
            )
            .map(|kind| AttentionItem {
                thread_id: thread.id.clone(),
                project_id: thread.project_id.clone(),
                kind,
                updated_at: thread.updated_at.clone(),
                last_seq: thread.last_seq,
            })
        })
        .collect();
    items.sort_by(|a, b| {
        a.kind
            .rank()
            .cmp(&b.kind.rank())
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    items
}

/// The bell dot kind: the most urgent attention present.
#[must_use]
pub fn bell_kind(items: &[AttentionItem]) -> Option<AttentionKind> {
    items.iter().map(|item| item.kind).min_by_key(|k| k.rank())
}

/// The next attention thread after `current_id`, wrapping around.
#[must_use]
pub fn next_attention_thread_id<'a>(
    items: &'a [AttentionItem],
    current_id: Option<&str>,
) -> Option<&'a str> {
    if items.is_empty() {
        return None;
    }
    let at = current_id.and_then(|id| items.iter().position(|item| item.thread_id == id));
    let next = match at {
        Some(index) => (index + 1) % items.len(),
        None => 0,
    };
    Some(items[next].thread_id.as_str())
}

/// Signals after marking a thread unread: the mark is set and any
/// dismissal for it is lifted, so it asks again.
#[must_use]
#[allow(clippy::implicit_hasher, reason = "callers pass the default hasher")]
pub fn mark_unread_signals(
    unread: &HashSet<String>,
    dismissals: &HashMap<String, i64>,
    thread_id: &str,
) -> (HashSet<String>, HashMap<String, i64>) {
    let mut unread = unread.clone();
    unread.insert(thread_id.to_string());
    let mut dismissals = dismissals.clone();
    dismissals.remove(thread_id);
    (unread, dismissals)
}

/// Signals after dismiss-all: each item's `last_seq` is recorded
/// and every unread mark is cleared.
#[must_use]
#[allow(clippy::implicit_hasher, reason = "callers pass the default hasher")]
pub fn dismiss_attention_signals(
    items: &[AttentionItem],
    dismissals: &HashMap<String, i64>,
) -> (HashSet<String>, HashMap<String, i64>) {
    let mut dismissals = dismissals.clone();
    for item in items {
        dismissals.insert(item.thread_id.clone(), item.last_seq);
    }
    (HashSet::new(), dismissals)
}

/// Everything a thread row shows about needing the reader.
#[must_use]
pub fn thread_attention(
    thread: &ThreadSummary,
    activity: Option<&ThreadActivitySummary>,
    read: ReadState,
    dismissal: Option<i64>,
) -> ThreadAttention {
    ThreadAttention {
        kind: attention_kind(thread, activity, read, dismissal),
        badge: pending_badge(thread, activity),
        unread: thread.status != ThreadStatus::Archived && read.is_unread(),
    }
}

/// Whether a thread belongs in its project's Older group. A thread
/// that asks for the reader stays in the main list until dealt with.
#[must_use]
pub fn in_older(
    thread: &ThreadSummary,
    activity: Option<&ThreadActivitySummary>,
    read: ReadState,
    dismissal: Option<i64>,
) -> bool {
    if thread.older_at.is_none() || thread.pinned || thread.keep_out_of_older {
        return false;
    }
    if !matches!(thread.status, ThreadStatus::Idle | ThreadStatus::Failed) {
        return false;
    }
    if activity.is_some_and(|a| a.pending_request.is_some() || a.pending_child_request.is_some()) {
        return false;
    }
    attention_kind(thread, activity, read, dismissal).is_none()
}

/// Derives a thread row's glyph from status + activity + unread.
pub fn glyph_state(
    thread: &ThreadSummary,
    activity: Option<&ThreadActivitySummary>,
    read: ReadState,
) -> GlyphState {
    let pending = thread.status == ThreadStatus::AwaitingApproval
        || activity
            .is_some_and(|a| a.pending_request.is_some() || a.pending_child_request.is_some());
    if pending {
        return GlyphState::Pending;
    }
    let working = thread.status == ThreadStatus::Running
        || activity.is_some_and(|a| a.state.as_deref() == Some("working"));
    if working {
        return GlyphState::Working;
    }
    if thread.status == ThreadStatus::Failed {
        return GlyphState::Failed;
    }
    if activity.is_some_and(|a| a.state.as_deref() == Some("monitoring")) {
        return GlyphState::Monitoring;
    }
    if read.is_unread() {
        return GlyphState::Unread;
    }
    if thread.pinned {
        return GlyphState::Pinned;
    }
    GlyphState::None
}

/// The pending badge text for a waiting thread: "Needs input" for
/// a question, "Pending approval" for an approval, and "Pending"
/// when an older daemon reports no kind. A thread's own request
/// outranks its child's.
pub fn pending_badge(
    thread: &ThreadSummary,
    activity: Option<&ThreadActivitySummary>,
) -> Option<&'static str> {
    let own = activity.and_then(|a| PendingKind::parse(a.pending_request.as_deref()));
    let child = activity.and_then(|a| PendingKind::parse(a.pending_child_request.as_deref()));
    if thread.status == ThreadStatus::AwaitingApproval {
        return Some(match own {
            Some(PendingKind::Question) => "Needs input",
            Some(PendingKind::Approval) => "Pending approval",
            None => "Pending",
        });
    }
    match child {
        Some(PendingKind::Question) => Some("Needs input"),
        Some(PendingKind::Approval) => Some("Pending approval"),
        None => None,
    }
}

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

fn child_value_str<'a>(thread: &'a ThreadSummary, key: &str) -> Option<&'a str> {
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

fn order_project_refs<'a>(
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

/// Client-side signals the row builder folds in: attention
/// dismissals, child expansion/dismissal, draft projects, and the
/// clock child recency is measured against.
#[derive(Debug, Clone, Copy)]
pub struct SidebarSignals<'a> {
    /// Attention dismissals: thread id to dismissed `last_seq`.
    pub attention_dismissals: &'a HashMap<String, i64>,
    /// Explicit child-branch expansion by parent thread id.
    pub children_expanded: &'a HashMap<String, bool>,
    /// Child ids the reader dismissed from the sidebar.
    pub dismissed_children: &'a HashSet<String>,
    /// Projects holding a composer draft.
    pub draft_projects: &'a HashSet<String>,
    /// Now, unix milliseconds.
    pub now_ms: i64,
}

impl Default for SidebarSignals<'_> {
    fn default() -> Self {
        static DISMISSALS: LazyLock<HashMap<String, i64>> = LazyLock::new(HashMap::new);
        static EXPANDED: LazyLock<HashMap<String, bool>> = LazyLock::new(HashMap::new);
        static CHILDREN: LazyLock<HashSet<String>> = LazyLock::new(HashSet::new);
        static DRAFTS: LazyLock<HashSet<String>> = LazyLock::new(HashSet::new);
        Self {
            attention_dismissals: &DISMISSALS,
            children_expanded: &EXPANDED,
            dismissed_children: &CHILDREN,
            draft_projects: &DRAFTS,
            now_ms: 0,
        }
    }
}

/// Everything [`build_rows`] needs. The shell owns this state; the
/// builder is pure.
pub struct SidebarInput<'a> {
    /// All projects (any order; ordering applied here).
    pub projects: &'a [ProjectSummary],
    /// Top-level threads (archived and children filtered here too).
    pub threads: &'a [ThreadSummary],
    /// Activity by thread id.
    pub activity: &'a HashMap<String, ThreadActivitySummary>,
    /// Currently open thread, when one is.
    pub selected_id: Option<&'a str>,
    /// Project of the active draft (no thread selected), when drafting.
    pub draft_project_id: Option<&'a str>,
    /// Collapsed project ids (Recents uses the free-chat id).
    pub collapsed: &'a HashSet<String>,
    /// Projects expanded past the row cap.
    pub show_all: &'a HashSet<String>,
    /// Projects whose Older group is open.
    pub older_open: &'a HashSet<String>,
    /// User project order.
    pub project_order: &'a [String],
    /// Sidebar filter.
    pub filter: &'a SidebarFilter,
    /// Sidebar search text (empty = not searching).
    pub search: &'a str,
    /// Threads with unread replies.
    pub unread: &'a HashSet<String>,
    /// Archived thread counts per project.
    pub archived_counts: &'a HashMap<String, u32>,
    /// Settled threads per project the bounded list left out.
    pub omitted: &'a HashMap<String, u32>,
    /// Active space name when there are two or more spaces.
    pub space_name: Option<&'a str>,
    /// Attention/child/draft signals (see [`SidebarSignals`]).
    pub signals: SidebarSignals<'a>,
    /// Organization overlay by thread id (tags/snooze/side chat).
    /// Empty until the link folds [`ThreadWithOrg`] pairs; rows
    /// then simply carry no tags and never read as snoozed.
    pub org: &'a HashMap<String, ThreadOrg>,
    /// Clock for snooze deadlines (0 = nothing timed is snoozed).
    pub now_ms: i64,
}

/// One rendered sidebar row.
#[derive(Debug, Clone, PartialEq)]
pub enum SidebarRow {
    /// Section label ("Projects", or the active space's name).
    Label {
        /// Space name to show instead of "Projects".
        space_name: Option<String>,
    },
    /// An explanatory message row (empty states).
    Message {
        /// Message text.
        text: String,
        /// Whether to offer clearing the filter.
        clear_filter: bool,
    },
    /// A project header row.
    Project {
        /// Project id.
        id: String,
        /// Display name.
        name: String,
        /// First project (no top padding).
        first: bool,
        /// Expanded.
        open: bool,
        /// The active draft targets this project.
        active: bool,
        /// Aggregate glyph (shown while collapsed).
        glyph: GlyphState,
        /// A composer draft exists for this project.
        has_draft: bool,
        /// The project can move up in the visible order.
        can_move_up: bool,
        /// The project can move down in the visible order.
        can_move_down: bool,
        /// Aggregate status (`awaiting-approval` / `running` /
        /// `idle` with background activity), when any.
        status: Option<ThreadStatus>,
        /// Aggregate activity (`working` / `monitoring`), when any.
        activity_state: Option<&'static str>,
    },
    /// A thread row.
    Thread {
        /// Thread id.
        id: String,
        /// Owning project id.
        project_id: String,
        /// Display title ("Open coordinator" for coordinators).
        title: String,
        /// Provider kind (leading mark).
        provider_kind: String,
        /// Trailing glyph.
        glyph: GlyphState,
        /// Pending badge text, when waiting.
        badge: Option<&'static str>,
        /// This thread is open.
        selected: bool,
        /// Pinned (hover action state).
        pinned: bool,
        /// Tags to chip on the row (from the org overlay).
        tags: Vec<String>,
        /// Side chat under its source thread.
        side_chat: bool,
        /// Snoozed at the input clock (deadline or indefinite).
        snoozed: bool,
        /// Unread (menu state; the glyph already encodes it).
        unread: bool,
        /// Attention kind, when the thread asks for the reader.
        attention: Option<AttentionKind>,
        /// The thread is its project's Coordinator.
        coordinator: bool,
        /// The thread sits in its project's Older group.
        older: bool,
        /// "Never move to Older" is set.
        keep_out_of_older: bool,
        /// Worktree branch, when the thread runs in a worktree.
        worktree_branch: Option<String>,
        /// Nesting depth (0 = top level).
        depth: usize,
        /// Indentation level, capped at [`MAX_CHILD_DEPTH`].
        indent_depth: usize,
        /// Direct nested children shown under this row.
        child_count: usize,
        /// The child branch is open.
        children_open: bool,
        /// The row participates in the project tree (Recents rows do not).
        nested: bool,
        /// Last among its siblings (tree connector fact).
        last: bool,
        /// Bit per outer level whose tree stem runs on past this row.
        rails: u64,
    },
    /// A nested child row (subagent mirror or delegated child).
    Child {
        /// Child thread id.
        id: String,
        /// Owning project id.
        project_id: String,
        /// Parent thread id, when known.
        parent_id: Option<String>,
        /// Display title.
        title: String,
        /// Provider kind (leading mark).
        provider_kind: String,
        /// Trailing glyph.
        glyph: GlyphState,
        /// Pending badge text, when waiting.
        badge: Option<&'static str>,
        /// This child is open.
        selected: bool,
        /// Delegated child (vs subagent mirror).
        delegated: bool,
        /// Phase the row shows.
        phase: ChildPhase,
        /// Phase word ("Working", "Done", ...).
        phase_word: &'static str,
        /// Stop route (`tasks.stop` / `threads.interrupt`), when stoppable.
        stop_route: Option<&'static str>,
        /// Settled past the hold: the row is leaving.
        leaving: bool,
        /// Nesting depth (1 = direct child of a top-level thread).
        depth: usize,
        /// Indentation level, capped at [`MAX_CHILD_DEPTH`].
        indent_depth: usize,
        /// Direct nested children shown under this row.
        child_count: usize,
        /// The child branch is open.
        children_open: bool,
        /// Last among its siblings (tree connector fact).
        last: bool,
        /// Bit per outer level whose tree stem runs on past this row.
        rails: u64,
    },
    /// "Show N more" / "Show less" disclosure.
    More {
        /// Project the row expands.
        project_id: String,
        /// Hidden thread count.
        count: u32,
        /// Expanded with nothing left on the daemon ("Show less").
        expanded: bool,
        /// This disclosure belongs to the Older group.
        older: bool,
    },
    /// The Older group disclosure.
    Older {
        /// Project the group belongs to.
        project_id: String,
        /// Group open.
        open: bool,
    },
    /// Opens the project's archived threads.
    Archived {
        /// Project with archived threads.
        project_id: String,
    },
    /// "No threads yet" inside an empty project.
    NoThreads {
        /// Empty project.
        project_id: String,
    },
    /// "Create coordinator" affordance for a project without one.
    CreateCoordinator {
        /// Project lacking a coordinator.
        project_id: String,
    },
    /// The Recents disclosure (free chats).
    Recents {
        /// Section open.
        open: bool,
    },
}

/// Builds the flat sidebar row list.
#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)]
pub fn build_rows(input: &SidebarInput) -> Vec<SidebarRow> {
    let searching = !input.search.trim().is_empty();
    let filtering = input.filter.is_filtering() || searching;
    let narrowing = filtering || input.filter.attention;
    let dismissals = input.signals.attention_dismissals;

    let attention_ids: Option<HashSet<&str>> = input.filter.attention.then(|| {
        attention_items(input.threads, input.activity, input.unread, dismissals)
            .iter()
            .map(|item| {
                // Leak-free: ids are borrowed from the input threads.
                input
                    .threads
                    .iter()
                    .find(|t| t.id == item.thread_id)
                    .map_or("", |t| t.id.as_str())
            })
            .collect()
    });

    let top_visible = |t: &ThreadSummary| -> bool {
        t.status != ThreadStatus::Archived
            && !t.is_child()
            && attention_ids
                .as_ref()
                .is_none_or(|ids| ids.contains(t.id.as_str()))
            && thread_matches_filter(t, input.filter, input.activity.get(&t.id))
            && (thread_matches_search(t, input.search)
                || org_matches_search(input.org.get(&t.id), input.search))
    };

    let mut by_project: HashMap<&str, Vec<&ThreadSummary>> = HashMap::new();
    let mut free: Vec<&ThreadSummary> = Vec::new();
    for t in input.threads.iter().filter(|t| top_visible(t)) {
        if is_free_chat_project(&t.project_id) {
            free.push(t);
        } else {
            by_project.entry(t.project_id.as_str()).or_default().push(t);
        }
    }

    let projects: Vec<&ProjectSummary> = input
        .projects
        .iter()
        .filter(|p| !is_free_chat_project(&p.id))
        .collect();
    let ordered = order_project_refs(&projects, input.project_order);
    let visible_projects: Vec<&ProjectSummary> = if narrowing {
        ordered
            .into_iter()
            .filter(|p| by_project.get(p.id.as_str()).is_some_and(|v| !v.is_empty()))
            .collect()
    } else {
        ordered
    };

    let shown_children = visible_child_threads(input);
    let mut rows = vec![SidebarRow::Label {
        space_name: input.space_name.map(str::to_string),
    }];

    if projects.is_empty() {
        rows.push(SidebarRow::Message {
            text: "No projects yet. Add a folder to see its threads here.".to_string(),
            clear_filter: false,
        });
    } else if narrowing && visible_projects.is_empty() && free.is_empty() {
        let (text, clear_filter) = if input.filter.attention && !filtering {
            (
                "You're all caught up. No threads need attention.".to_string(),
                false,
            )
        } else if searching {
            (
                format!("No threads match \u{201c}{}\u{201d}.", input.search.trim()),
                true,
            )
        } else {
            (format!("{}.", filter_empty_text(input.filter)), true)
        };
        rows.push(SidebarRow::Message { text, clear_filter });
    } else if narrowing && visible_projects.is_empty() {
        rows.push(SidebarRow::Message {
            text: format!("{} in projects.", filter_empty_text(input.filter)),
            clear_filter: true,
        });
    } else {
        let total = visible_projects.len();
        for (index, project) in visible_projects.iter().enumerate() {
            let threads = by_project
                .get(project.id.as_str())
                .cloned()
                .unwrap_or_default();
            let children: Vec<&ThreadSummary> = shown_children
                .iter()
                .copied()
                .filter(|c| c.project_id == project.id)
                .collect();
            project_rows(
                &mut rows,
                input,
                project,
                threads,
                &children,
                if index == 0 {
                    ProjectOrder::First
                } else {
                    ProjectOrder::Following
                },
                index,
                total,
                if narrowing {
                    SidebarScope::Narrowing
                } else {
                    SidebarScope::Browsing
                },
            );
        }
    }

    if !free.is_empty() {
        recents_rows(
            &mut rows,
            input,
            free,
            if narrowing {
                SidebarScope::Narrowing
            } else {
                SidebarScope::Browsing
            },
        );
    }

    apply_tree_facts(&mut rows);
    rows
}

/// Child threads the sidebar shows: working, open, or settled
/// within the recency window, plus the ancestors that keep them
/// reachable. Dismissed children stay gone until they work again
/// (or are opened).
fn visible_child_threads<'a>(input: &SidebarInput<'a>) -> Vec<&'a ThreadSummary> {
    let candidates: Vec<&ThreadSummary> = input
        .threads
        .iter()
        .filter(|t| t.is_child() && t.status != ThreadStatus::Archived)
        .collect();
    let by_id: HashMap<&str, &ThreadSummary> =
        candidates.iter().map(|t| (t.id.as_str(), *t)).collect();
    let dismissed = |t: &ThreadSummary| {
        input.signals.dismissed_children.contains(&t.id)
            && input.selected_id != Some(t.id.as_str())
            && !is_child_working(t)
    };
    let recent = |t: &ThreadSummary| {
        child_value_str(t, "completed_at")
            .and_then(parse_rfc3339_ms)
            .is_some_and(|settled| input.signals.now_ms - settled < SUBAGENT_SIDEBAR_RECENT_MS)
    };
    let mut keep: HashSet<&str> = HashSet::new();
    for t in &candidates {
        if dismissed(t) {
            continue;
        }
        if is_child_working(t) || input.selected_id == Some(t.id.as_str()) || recent(t) {
            keep.insert(t.id.as_str());
        }
    }
    // Keep ancestors of kept children so the branch stays reachable.
    let kept: Vec<&str> = keep.iter().copied().collect();
    for id in kept {
        let mut current = by_id.get(id).copied();
        for _ in 0..16 {
            let Some(parent_id) = current.and_then(|t| t.parent_thread_id.as_deref()) else {
                break;
            };
            let Some(parent) = by_id.get(parent_id) else {
                break;
            };
            if dismissed(parent) || !keep.insert(parent.id.as_str()) {
                break;
            }
            current = Some(parent);
        }
    }
    let mut shown: Vec<&ThreadSummary> = candidates
        .into_iter()
        .filter(|t| keep.contains(t.id.as_str()))
        .collect();
    shown.sort_by(|a, b| {
        let started = |t: &ThreadSummary| {
            child_value_str(t, "started_at")
                .and_then(parse_rfc3339_ms)
                .unwrap_or(0)
        };
        started(a).cmp(&started(b)).then_with(|| a.id.cmp(&b.id))
    });
    shown
}

/// One flattened nested row: a thread plus its tree position.
struct NestedRow<'a> {
    thread: &'a ThreadSummary,
    depth: usize,
    child_count: usize,
    open: bool,
}

/// Whether a flattened row itself shows, or only its open
/// descendants can.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowVisibility {
    Visible,
    Hidden,
}

/// Whether the sidebar list is narrowed by search/filter, which
/// forces groups open and skips the Older split.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SidebarScope {
    Browsing,
    Narrowing,
}

impl SidebarScope {
    const fn is_narrowing(self) -> bool {
        matches!(self, Self::Narrowing)
    }
}

/// A project header's place in the visible project list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProjectOrder {
    First,
    Following,
}

/// Whether a thread row sits inside the nested tree or at the
/// top level (Recents).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowNesting {
    Nested,
    TopLevel,
}

impl RowNesting {
    const fn is_nested(self) -> bool {
        matches!(self, Self::Nested)
    }
}

fn append_nested_row<'a>(
    out: &mut Vec<NestedRow<'a>>,
    visited: &mut HashSet<&'a str>,
    children: &HashMap<&str, Vec<&'a ThreadSummary>>,
    open_of: &dyn Fn(&ThreadSummary) -> bool,
    thread: &'a ThreadSummary,
    depth: usize,
    visibility: RowVisibility,
) {
    if !visited.insert(thread.id.as_str()) {
        return;
    }
    let kids: &[&ThreadSummary] = children.get(thread.id.as_str()).map_or(&[], Vec::as_slice);
    let open = open_of(thread);
    if visibility == RowVisibility::Visible {
        out.push(NestedRow {
            thread,
            depth,
            child_count: kids.len(),
            open,
        });
    }
    for kid in kids {
        append_nested_row(
            out,
            visited,
            children,
            open_of,
            kid,
            depth + 1,
            if visibility == RowVisibility::Visible && open {
                RowVisibility::Visible
            } else {
                RowVisibility::Hidden
            },
        );
    }
}

/// Flattens threads into nested rows: children under their parents,
/// collapsed branches hidden, orphans and cycles still reachable,
/// the open thread's ancestors forced open unless explicitly closed.
fn nested_thread_rows<'a>(
    threads: &[&'a ThreadSummary],
    expanded: &HashMap<String, bool>,
    selected_id: Option<&str>,
    default_open: &HashSet<&str>,
) -> Vec<NestedRow<'a>> {
    let mut by_id: HashMap<&str, &ThreadSummary> = HashMap::new();
    for t in threads {
        by_id.entry(t.id.as_str()).or_insert(t);
    }
    let mut children: HashMap<&str, Vec<&ThreadSummary>> = HashMap::new();
    for t in threads {
        if let Some(parent) = t.parent_thread_id.as_deref()
            && parent != t.id
            && by_id.contains_key(parent)
        {
            children.entry(parent).or_default().push(t);
        }
    }
    let mut ancestors: HashSet<&str> = HashSet::new();
    let mut current = selected_id.and_then(|id| by_id.get(id).copied());
    for _ in 0..16 {
        let Some(parent_id) = current.and_then(|t| t.parent_thread_id.as_deref()) else {
            break;
        };
        let Some(parent) = by_id.get(parent_id) else {
            break;
        };
        if !ancestors.insert(parent.id.as_str()) {
            break;
        }
        current = Some(parent);
    }
    let open_of = |t: &ThreadSummary| {
        expanded.get(&t.id).copied().unwrap_or_else(|| {
            ancestors.contains(t.id.as_str()) || default_open.contains(t.id.as_str())
        })
    };

    let mut out: Vec<NestedRow> = Vec::new();
    let mut visited: HashSet<&str> = HashSet::new();
    for t in threads {
        let is_root = t
            .parent_thread_id
            .as_deref()
            .is_none_or(|parent| parent == t.id || !by_id.contains_key(parent));
        if is_root {
            append_nested_row(
                &mut out,
                &mut visited,
                &children,
                &open_of,
                t,
                0,
                RowVisibility::Visible,
            );
        }
    }
    // Cycles: anything unreachable from a root still shows.
    for t in threads {
        if !visited.contains(t.id.as_str()) {
            append_nested_row(
                &mut out,
                &mut visited,
                &children,
                &open_of,
                t,
                0,
                RowVisibility::Visible,
            );
        }
    }
    out
}

/// Whether a shown child's root thread sits in the Older group.
fn child_root_in_older(
    child: &ThreadSummary,
    by_id: &HashMap<&str, &ThreadSummary>,
    older_ids: &HashSet<&str>,
) -> bool {
    let mut current = Some(child);
    for _ in 0..16 {
        let Some(t) = current else { break };
        if older_ids.contains(t.id.as_str()) {
            return true;
        }
        current = t
            .parent_thread_id
            .as_deref()
            .and_then(|id| by_id.get(id).copied());
    }
    false
}

/// Rows for one project: header, coordinator affordance, capped
/// recent threads with nested children, Older group, empty and
/// archived rows.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "mirrors wire params"
)]
fn project_rows(
    rows: &mut Vec<SidebarRow>,
    input: &SidebarInput,
    project: &ProjectSummary,
    mut threads: Vec<&ThreadSummary>,
    children: &[&ThreadSummary],
    place: ProjectOrder,
    index: usize,
    total: usize,
    scope: SidebarScope,
) {
    sort_threads(&mut threads);
    // Coordinator first.
    if let Some(pos) = threads
        .iter()
        .position(|t| t.is_coordinator_of(&project.id))
    {
        let coord = threads.remove(pos);
        threads.insert(0, coord);
    }
    let open = scope.is_narrowing() || !input.collapsed.contains(&project.id);
    let (status, activity_state) = project_status(&threads, input.activity);
    rows.push(SidebarRow::Project {
        id: project.id.clone(),
        name: project.name.clone(),
        first: place == ProjectOrder::First,
        open,
        active: input.selected_id.is_none() && input.draft_project_id == Some(project.id.as_str()),
        glyph: project_glyph(&threads, input.activity),
        has_draft: input.signals.draft_projects.contains(&project.id)
            || input.draft_project_id == Some(project.id.as_str()),
        can_move_up: index > 0,
        can_move_down: index + 1 < total,
        status,
        activity_state,
    });
    if !open {
        return;
    }

    let has_coordinator = threads.iter().any(|t| t.is_coordinator_of(&project.id));
    if !scope.is_narrowing() && !has_coordinator {
        rows.push(SidebarRow::CreateCoordinator {
            project_id: project.id.clone(),
        });
    }

    let dismissals = input.signals.attention_dismissals;
    let (recent, older): (Vec<&ThreadSummary>, Vec<&ThreadSummary>) = if scope.is_narrowing() {
        (threads.clone(), Vec::new())
    } else {
        threads.iter().copied().partition(|t| {
            !in_older(
                t,
                input.activity.get(&t.id),
                if input.unread.contains(&t.id) {
                    ReadState::Unread
                } else {
                    ReadState::Read
                },
                dismissals.get(&t.id).copied(),
            )
        })
    };
    let older_ids: HashSet<&str> = older.iter().map(|t| t.id.as_str()).collect();
    let mut combined_by_id: HashMap<&str, &ThreadSummary> = HashMap::new();
    for t in threads.iter().chain(children.iter()) {
        combined_by_id.entry(t.id.as_str()).or_insert(t);
    }

    // Children follow their root thread's group. While scope.is_narrowing(),
    // only descendants of shown threads appear.
    let shown_top: HashSet<&str> = threads.iter().map(|t| t.id.as_str()).collect();
    let mut allowed: HashSet<&str> = shown_top.clone();
    if scope.is_narrowing() {
        loop {
            let before = allowed.len();
            for child in children {
                if child
                    .parent_thread_id
                    .as_deref()
                    .is_some_and(|parent| allowed.contains(parent))
                {
                    allowed.insert(child.id.as_str());
                }
            }
            if allowed.len() == before {
                break;
            }
        }
    }
    let (recent_children, older_children): (Vec<&ThreadSummary>, Vec<&ThreadSummary>) = children
        .iter()
        .copied()
        .filter(|c| !scope.is_narrowing() || allowed.contains(c.id.as_str()))
        .partition(|c| !child_root_in_older(c, &combined_by_id, &older_ids));

    let default_open: HashSet<&str> = children
        .iter()
        .filter_map(|c| c.parent_thread_id.as_deref())
        .collect();

    let show_all = scope.is_narrowing() || input.show_all.contains(&project.id);
    let omitted = input.omitted.get(&project.id).copied().unwrap_or(0);
    let omitted_in_older = if older.is_empty() { 0 } else { omitted };
    let omitted_here = omitted - omitted_in_older;

    let mut recent_all: Vec<&ThreadSummary> = recent.clone();
    recent_all.extend(recent_children.iter().copied());
    let nested = nested_thread_rows(
        &recent_all,
        input.signals.children_expanded,
        input.selected_id,
        &default_open,
    );
    let top_rows = nested.iter().filter(|n| !n.thread.is_child()).count();
    let mut counted = 0usize;
    let mut cutting = false;
    for n in &nested {
        if !show_all {
            if n.thread.is_child() {
                if cutting {
                    continue;
                }
            } else {
                cutting = counted >= MAX_PROJECT_THREADS;
                if cutting {
                    continue;
                }
                counted += 1;
            }
        }
        rows.push(nested_row(n, input, RowNesting::Nested));
    }
    if !scope.is_narrowing() && (top_rows > MAX_PROJECT_THREADS || omitted_here > 0) {
        let expanded = show_all && omitted_here == 0;
        let count = if show_all && omitted_here > 0 {
            omitted_here
        } else {
            u32::try_from(top_rows - MAX_PROJECT_THREADS.min(top_rows)).unwrap_or(u32::MAX)
                + omitted_here
        };
        rows.push(SidebarRow::More {
            project_id: project.id.clone(),
            count,
            expanded,
            older: false,
        });
    }
    if !older.is_empty() {
        let older_open = input.older_open.contains(&project.id);
        rows.push(SidebarRow::Older {
            project_id: project.id.clone(),
            open: older_open,
        });
        if older_open {
            let mut older_all: Vec<&ThreadSummary> = older.clone();
            older_all.extend(older_children.iter().copied());
            let nested_older = nested_thread_rows(
                &older_all,
                input.signals.children_expanded,
                input.selected_id,
                &default_open,
            );
            for n in &nested_older {
                rows.push(nested_row(n, input, RowNesting::Nested));
            }
            if omitted_in_older > 0 {
                rows.push(SidebarRow::More {
                    project_id: project.id.clone(),
                    count: omitted_in_older,
                    expanded: false,
                    older: true,
                });
            }
        }
    }
    if threads.is_empty() {
        rows.push(SidebarRow::NoThreads {
            project_id: project.id.clone(),
        });
    }
    if !scope.is_narrowing() && input.archived_counts.get(&project.id).copied().unwrap_or(0) > 0 {
        rows.push(SidebarRow::Archived {
            project_id: project.id.clone(),
        });
    }
}

/// The Recents section: free chats, most recent first, capped.
fn recents_rows(
    rows: &mut Vec<SidebarRow>,
    input: &SidebarInput,
    mut free: Vec<&ThreadSummary>,
    scope: SidebarScope,
) {
    let open = scope.is_narrowing()
        || !input
            .collapsed
            .contains(koko_protocol::model::FREE_CHAT_PROJECT_ID);
    rows.push(SidebarRow::Recents { open });
    if open {
        free.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| b.last_seq.cmp(&a.last_seq))
                .then_with(|| a.id.cmp(&b.id))
        });
        for t in free.iter().take(MAX_PROJECT_THREADS) {
            rows.push(thread_row(t, input, None, RowNesting::TopLevel));
        }
    }
}

/// Sidebar search also matches a thread's tags (case-insensitive
/// substring, like title/preview in [`thread_matches_search`]).
fn org_matches_search(org: Option<&ThreadOrg>, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    !q.is_empty() && org.is_some_and(|o| o.tags.iter().any(|tag| tag.to_lowercase().contains(&q)))
}

fn nested_row(n: &NestedRow, input: &SidebarInput, nesting: RowNesting) -> SidebarRow {
    if n.thread.is_child() {
        child_row(n, input)
    } else {
        thread_row(n.thread, input, Some(n), nesting)
    }
}

fn worktree_branch(t: &ThreadSummary) -> Option<String> {
    t.worktree
        .as_ref()
        .and_then(|w| w.get("branch"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

fn thread_row(
    t: &ThreadSummary,
    input: &SidebarInput,
    n: Option<&NestedRow>,
    nesting: RowNesting,
) -> SidebarRow {
    let activity = input.activity.get(&t.id);
    let attention = thread_attention(
        t,
        activity,
        if input.unread.contains(&t.id) {
            ReadState::Unread
        } else {
            ReadState::Read
        },
        input.signals.attention_dismissals.get(&t.id).copied(),
    );
    let depth = n.map_or(0, |n| n.depth);
    let org = input.org.get(&t.id);
    SidebarRow::Thread {
        id: t.id.clone(),
        project_id: t.project_id.clone(),
        title: if t.coordinator_project_id.is_some() {
            "Open coordinator".to_string()
        } else if t.title.is_empty() {
            "Untitled".to_string()
        } else {
            t.title.clone()
        },
        provider_kind: t.provider.kind.clone(),
        glyph: glyph_state(
            t,
            activity,
            if attention.unread {
                ReadState::Unread
            } else {
                ReadState::Read
            },
        ),
        badge: attention.badge,
        selected: input.selected_id == Some(t.id.as_str()),
        pinned: t.pinned,
        tags: org.map_or_default(|o| o.tags.clone()),
        side_chat: org.is_some_and(ThreadOrg::is_side_chat),
        snoozed: is_snoozed(org, input.now_ms),
        unread: attention.unread,
        attention: attention.kind,
        coordinator: t.coordinator_project_id.is_some(),
        older: in_older(
            t,
            activity,
            if attention.unread {
                ReadState::Unread
            } else {
                ReadState::Read
            },
            input.signals.attention_dismissals.get(&t.id).copied(),
        ),
        keep_out_of_older: t.keep_out_of_older,
        worktree_branch: worktree_branch(t),
        depth,
        indent_depth: depth.min(MAX_CHILD_DEPTH),
        child_count: n.map_or(0, |n| n.child_count),
        children_open: n.is_some_and(|n| n.open),
        nested: nesting.is_nested(),
        last: false,
        rails: 0,
    }
}

fn child_row(n: &NestedRow, input: &SidebarInput) -> SidebarRow {
    let t = n.thread;
    let activity = input.activity.get(&t.id);
    let (phase, phase_word) = child_phase(t, activity);
    let badge = pending_badge(t, activity);
    let glyph = if badge.is_some() {
        GlyphState::Pending
    } else {
        match phase {
            ChildPhase::Working | ChildPhase::Waiting => GlyphState::Working,
            ChildPhase::Failed => GlyphState::Failed,
            _ => GlyphState::None,
        }
    };
    let selected = input.selected_id == Some(t.id.as_str());
    let leaving = !selected
        && !matches!(phase, ChildPhase::Working | ChildPhase::Waiting)
        && child_value_str(t, "completed_at")
            .and_then(parse_rfc3339_ms)
            .is_some_and(|settled| input.signals.now_ms - settled >= SUBAGENT_SIDEBAR_HOLD_MS);
    SidebarRow::Child {
        id: t.id.clone(),
        project_id: t.project_id.clone(),
        parent_id: t.parent_thread_id.clone(),
        title: if t.title.is_empty() {
            if t.delegation.is_some() {
                "Agent".to_string()
            } else {
                "Subagent".to_string()
            }
        } else {
            t.title.clone()
        },
        provider_kind: t.provider.kind.clone(),
        glyph,
        badge,
        selected,
        delegated: t.delegation.is_some(),
        phase,
        phase_word,
        stop_route: child_stop_route(t),
        leaving,
        depth: n.depth,
        indent_depth: n.depth.min(MAX_CHILD_DEPTH),
        child_count: n.child_count,
        children_open: n.open,
        last: false,
        rails: 0,
    }
}

fn project_glyph(
    threads: &[&ThreadSummary],
    activity: &HashMap<String, ThreadActivitySummary>,
) -> GlyphState {
    let mut monitoring = false;
    for t in threads {
        match glyph_state(t, activity.get(&t.id), ReadState::Read) {
            GlyphState::Pending => return GlyphState::Pending,
            GlyphState::Working => return GlyphState::Working,
            GlyphState::Monitoring => monitoring = true,
            _ => {}
        }
    }
    if monitoring {
        GlyphState::Monitoring
    } else {
        GlyphState::None
    }
}

fn project_status(
    threads: &[&ThreadSummary],
    activity: &HashMap<String, ThreadActivitySummary>,
) -> (Option<ThreadStatus>, Option<&'static str>) {
    let mut waiting = false;
    let mut running = false;
    let mut working = false;
    let mut monitoring = false;
    for t in threads {
        waiting |= t.status == ThreadStatus::AwaitingApproval;
        running |= t.status == ThreadStatus::Running;
        if let Some(a) = activity.get(&t.id) {
            waiting |= a.pending_child_request.is_some();
            working |= a.state.as_deref() == Some("working");
            monitoring |= a.state.as_deref() == Some("monitoring");
        }
    }
    let activity_state = if working {
        Some("working")
    } else if monitoring {
        Some("monitoring")
    } else {
        None
    };
    let status = if waiting {
        Some(ThreadStatus::AwaitingApproval)
    } else if running {
        Some(ThreadStatus::Running)
    } else if activity_state.is_some() {
        Some(ThreadStatus::Idle)
    } else {
        None
    };
    (status, activity_state)
}

fn row_depth(row: &SidebarRow) -> usize {
    match row {
        SidebarRow::Thread { depth, nested, .. } if *nested => *depth,
        SidebarRow::Child { depth, .. } => *depth,
        _ => 0,
    }
}

fn is_tree_row(row: &SidebarRow) -> bool {
    matches!(row, SidebarRow::Child { .. })
        || matches!(row, SidebarRow::Thread { nested: true, .. })
}

/// Fills `last` and `rails` on tree rows: a row is last when no
/// sibling follows before the branch dedents, and each rail bit
/// marks an ancestor whose stem runs on past the row.
fn apply_tree_facts(rows: &mut [SidebarRow]) {
    let depths: Vec<usize> = rows.iter().map(row_depth).collect();
    let mut last: Vec<bool> = vec![false; rows.len()];
    for i in 0..rows.len() {
        if !is_tree_row(&rows[i]) {
            continue;
        }
        let depth = depths[i];
        let mut is_last = true;
        for depth_j in depths.iter().skip(i + 1) {
            if *depth_j == depth {
                is_last = false;
                break;
            }
            if *depth_j < depth {
                break;
            }
        }
        last[i] = is_last;
    }
    let mut stack: Vec<usize> = Vec::new();
    for i in 0..rows.len() {
        if !is_tree_row(&rows[i]) {
            stack.clear();
            continue;
        }
        let depth = depths[i];
        stack.truncate(depth);
        let mut rails = 0u64;
        for (level, ancestor) in stack.iter().enumerate() {
            if !last[*ancestor] && level < 64 {
                rails |= 1u64 << level;
            }
        }
        match &mut rows[i] {
            SidebarRow::Thread {
                last: row_last,
                rails: row_rails,
                ..
            }
            | SidebarRow::Child {
                last: row_last,
                rails: row_rails,
                ..
            } => {
                *row_last = last[i];
                *row_rails = rails;
            }
            _ => {}
        }
        if stack.len() == depth {
            stack.push(i);
        } else {
            stack[depth] = i;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koko_protocol::model::ProviderInstance;

    fn project(id: &str, name: &str) -> ProjectSummary {
        ProjectSummary {
            id: id.to_string(),
            name: name.to_string(),
            path: format!("/tmp/{id}"),
            is_git: true,
            space_id: None,
        }
    }

    fn thread(id: &str, project: &str, title: &str, updated: &str) -> ThreadSummary {
        ThreadSummary {
            id: id.to_string(),
            project_id: project.to_string(),
            title: title.to_string(),
            provider: ProviderInstance {
                kind: "claude-code".to_string(),
                instance: "default".to_string(),
            },
            model: None,
            effort: None,
            status: ThreadStatus::Idle,
            pinned: false,
            created_at: updated.to_string(),
            updated_at: updated.to_string(),
            last_seq: 0,
            parent_thread_id: None,
            coordinator_project_id: None,
            subagent: None,
            delegation: None,
            older_at: None,
            keep_out_of_older: false,
            latest_reply_preview: None,
            permission_mode: koko_protocol::composer::PermissionMode::Supervised,
            cwd: String::new(),
            worktree: None,
            provider_session_id: None,
        }
    }

    #[allow(clippy::too_many_arguments, reason = "mirrors wire params")]
    fn input<'a>(
        projects: &'a [ProjectSummary],
        threads: &'a [ThreadSummary],
        activity: &'a HashMap<String, ThreadActivitySummary>,
        collapsed: &'a HashSet<String>,
        show_all: &'a HashSet<String>,
        older_open: &'a HashSet<String>,
        filter: &'a SidebarFilter,
        unread: &'a HashSet<String>,
        archived: &'a HashMap<String, u32>,
        omitted: &'a HashMap<String, u32>,
    ) -> SidebarInput<'a> {
        SidebarInput {
            projects,
            threads,
            activity,
            selected_id: None,
            draft_project_id: None,
            collapsed,
            show_all,
            older_open,
            project_order: &[],
            filter,
            search: "",
            unread,
            archived_counts: archived,
            omitted,
            space_name: None,
            signals: SidebarSignals::default(),
            org: &EMPTY_ORG,
            now_ms: 0,
        }
    }

    fn child_thread(
        id: &str,
        parent: &str,
        status: &str,
        completed: Option<&str>,
    ) -> ThreadSummary {
        let mut t = thread(id, "p1", "Helper", "2026-12-09T00:00:00Z");
        t.parent_thread_id = Some(parent.to_string());
        t.subagent = Some(serde_json::json!({
            "status": status,
            "started_at": "2026-12-09T00:00:00Z",
            "completed_at": completed,
            "capabilities": {"stop": true},
        }));
        t
    }

    static EMPTY_ORG: std::sync::LazyLock<HashMap<String, ThreadOrg>> =
        std::sync::LazyLock::new(HashMap::new);

    fn kinds(rows: &[SidebarRow]) -> Vec<&'static str> {
        rows.iter()
            .map(|r| match r {
                SidebarRow::Label { .. } => "label",
                SidebarRow::Message { .. } => "message",
                SidebarRow::Project { .. } => "project",
                SidebarRow::Thread { .. } => "thread",
                SidebarRow::Child { .. } => "child",
                SidebarRow::More { .. } => "more",
                SidebarRow::Older { .. } => "older",
                SidebarRow::Archived { .. } => "archived",
                SidebarRow::NoThreads { .. } => "no-threads",
                SidebarRow::CreateCoordinator { .. } => "coordinator",
                SidebarRow::Recents { .. } => "recents",
            })
            .collect()
    }

    #[test]
    fn groups_projects_recents_and_caps_rows() {
        let projects = vec![project("p1", "Alpha"), project("p2", "Beta")];
        let mut threads: Vec<ThreadSummary> = (0..10)
            .map(|i| {
                thread(
                    &format!("t{i}"),
                    "p1",
                    &format!("Thread {i}"),
                    &format!("2026-12-09T00:{i:02}:00Z"),
                )
            })
            .collect();
        threads.push(thread(
            "f1",
            koko_protocol::model::FREE_CHAT_PROJECT_ID,
            "Free one",
            "2026-12-09T01:00:00Z",
        ));
        let (activity, collapsed, show_all, older_open, unread) = (
            HashMap::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
        );
        let (archived, omitted) = (HashMap::new(), HashMap::new());
        let filter = SidebarFilter::default();
        let rows = build_rows(&input(
            &projects,
            &threads,
            &activity,
            &collapsed,
            &show_all,
            &older_open,
            &filter,
            &unread,
            &archived,
            &omitted,
        ));
        assert_eq!(
            kinds(&rows),
            vec![
                "label",
                "project",
                "coordinator",
                "thread",
                "thread",
                "thread",
                "thread",
                "thread",
                "thread",
                "thread",
                "thread",
                "more",
                "project",
                "coordinator",
                "no-threads",
                "recents",
                "thread"
            ]
        );
        // Most recent first within the project.
        match &rows[3] {
            SidebarRow::Thread { title, .. } => assert_eq!(title, "Thread 9"),
            other => panic!("expected thread row, got {other:?}"),
        }
        match &rows[11] {
            SidebarRow::More {
                count, expanded, ..
            } => {
                assert_eq!(*count, 2);
                assert!(!expanded);
            }
            other => panic!("expected more row, got {other:?}"),
        }
    }

    #[test]
    fn pinned_and_coordinator_sort_first_and_older_splits() {
        let projects = vec![project("p1", "Alpha")];
        let mut pinned = thread("tp", "p1", "Pinned old", "2026-12-01T00:00:00Z");
        pinned.pinned = true;
        let mut coord = thread("tc", "p1", "Coordinator", "2026-12-02T00:00:00Z");
        coord.coordinator_project_id = Some("p1".to_string());
        let mut old = thread("to", "p1", "Ancient", "2026-11-01T00:00:00Z");
        old.older_at = Some("2026-12-01T00:00:00Z".to_string());
        let threads = vec![
            thread("t1", "p1", "Recent", "2026-12-09T00:00:00Z"),
            pinned,
            coord,
            old,
        ];
        let (activity, collapsed, show_all, unread) = (
            HashMap::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
        );
        let mut older_open = HashSet::new();
        older_open.insert("p1".to_string());
        let (archived, omitted) = (HashMap::new(), HashMap::new());
        let filter = SidebarFilter::default();
        let rows = build_rows(&input(
            &projects,
            &threads,
            &activity,
            &collapsed,
            &show_all,
            &older_open,
            &filter,
            &unread,
            &archived,
            &omitted,
        ));
        let titles: Vec<String> = rows
            .iter()
            .filter_map(|r| match r {
                SidebarRow::Thread { title, .. } => Some(title.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            titles,
            vec!["Open coordinator", "Pinned old", "Recent", "Ancient"]
        );
        assert_eq!(
            kinds(&rows),
            vec![
                "label", "project", "thread", "thread", "thread", "older", "thread"
            ]
        );
    }

    #[test]
    fn glyph_priority_and_filter_matching() {
        let mut t = thread("t1", "p1", "Work", "2026-12-09T00:00:00Z");
        t.status = ThreadStatus::Running;
        t.pinned = true;
        assert_eq!(
            glyph_state(&t, None, ReadState::Unread),
            GlyphState::Working
        );
        t.status = ThreadStatus::AwaitingApproval;
        assert_eq!(
            glyph_state(&t, None, ReadState::Unread),
            GlyphState::Pending
        );
        t.status = ThreadStatus::Failed;
        assert_eq!(glyph_state(&t, None, ReadState::Unread), GlyphState::Failed);
        t.status = ThreadStatus::Idle;
        assert_eq!(glyph_state(&t, None, ReadState::Unread), GlyphState::Unread);
        assert_eq!(glyph_state(&t, None, ReadState::Read), GlyphState::Pinned);

        let working = SidebarFilter {
            threads: ThreadFilterKind::Working,
            agent: None,
            attention: false,
        };
        assert!(!thread_matches_filter(&t, &working, None));
        t.status = ThreadStatus::Running;
        assert!(thread_matches_filter(&t, &working, None));
        assert!(thread_matches_search(&t, "wor"));
        assert!(!thread_matches_search(&t, "zzz"));
    }

    #[test]
    fn relative_labels() {
        let now = parse_rfc3339_ms("2026-12-09T01:30:00Z").unwrap();
        assert_eq!(relative_label("2026-12-09T01:29:30Z", now), "Now");
        assert_eq!(relative_label("2026-12-09T01:00:00Z", now), "30m");
        assert_eq!(relative_label("2026-12-08T23:30:00Z", now), "2h");
        assert_eq!(relative_label("2026-12-06T01:30:00Z", now), "3d");
        assert_eq!(relative_label("2026-11-25T01:30:00Z", now), "2w");
        assert_eq!(relative_label("2026-10-03T01:30:00Z", now), "Oct 3");
        assert_eq!(relative_label("garbage", now), "");
        // Offset timestamps parse to the same instant.
        assert_eq!(
            parse_rfc3339_ms("2026-12-09T08:30:00+07:00"),
            parse_rfc3339_ms("2026-12-09T01:30:00Z")
        );
    }

    #[test]
    fn search_filters_projects_and_reports_empty() {
        let projects = vec![project("p1", "Alpha"), project("p2", "Beta")];
        let threads = vec![
            thread("t1", "p1", "Fix latency", "2026-12-09T00:00:00Z"),
            thread("t2", "p2", "Other work", "2026-12-09T00:00:00Z"),
        ];
        let (activity, collapsed, show_all, older_open, unread) = (
            HashMap::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
        );
        let (archived, omitted) = (HashMap::new(), HashMap::new());
        let filter = SidebarFilter::default();
        let mut inp = input(
            &projects,
            &threads,
            &activity,
            &collapsed,
            &show_all,
            &older_open,
            &filter,
            &unread,
            &archived,
            &omitted,
        );
        inp.search = "latency";
        let rows = build_rows(&inp);
        assert_eq!(kinds(&rows), vec!["label", "project", "thread"]);
        inp.search = "nomatch";
        let rows = build_rows(&inp);
        assert_eq!(kinds(&rows), vec!["label", "message"]);
    }

    #[test]
    fn attention_kinds_badges_and_dismissals() {
        let mut blocked = thread("tb", "p1", "Blocked", "2026-12-09T02:00:00Z");
        blocked.status = ThreadStatus::AwaitingApproval;
        blocked.last_seq = 5;
        let mut activity = HashMap::new();
        activity.insert(
            "tb".to_string(),
            ThreadActivitySummary {
                thread_id: "tb".to_string(),
                state: None,
                active_agents: 0,
                active_processes: 0,
                active_monitors: 0,
                active_children: 0,
                pending_request: Some("question".to_string()),
                pending_child_request: Some("approval".to_string()),
            },
        );
        // Own question outranks the child's approval.
        assert_eq!(
            pending_badge(&blocked, activity.get("tb")),
            Some("Needs input")
        );
        assert_eq!(
            attention_kind(&blocked, activity.get("tb"), ReadState::Read, None),
            Some(AttentionKind::Blocked)
        );
        // A dismissal covering last_seq suppresses blocked; newer events revive it.
        assert_eq!(
            attention_kind(&blocked, activity.get("tb"), ReadState::Read, Some(5)),
            None
        );
        blocked.last_seq = 6;
        assert_eq!(
            attention_kind(&blocked, activity.get("tb"), ReadState::Read, Some(5)),
            Some(AttentionKind::Blocked)
        );

        let mut failed = thread("tf", "p1", "Failed", "2026-12-09T01:00:00Z");
        failed.status = ThreadStatus::Failed;
        let done = thread("td", "p1", "Done", "2026-12-09T03:00:00Z");
        let mut child = thread("tc", "p1", "Child", "2026-12-09T04:00:00Z");
        child.status = ThreadStatus::Failed;
        child.parent_thread_id = Some("tb".to_string());
        let mut unread = HashSet::new();
        unread.insert("td".to_string());
        // Done is never suppressed by a dismissal.
        assert_eq!(
            attention_kind(&done, None, ReadState::Unread, Some(99)),
            Some(AttentionKind::Done)
        );
        assert_eq!(attention_kind(&child, None, ReadState::Unread, None), None);

        let threads = vec![done.clone(), failed.clone(), blocked.clone(), child];
        let items = attention_items(&threads, &activity, &unread, &HashMap::new());
        let ids: Vec<&str> = items.iter().map(|i| i.thread_id.as_str()).collect();
        assert_eq!(ids, vec!["tb", "tf", "td"]);
        assert_eq!(bell_kind(&items), Some(AttentionKind::Blocked));
        assert_eq!(next_attention_thread_id(&items, Some("tf")), Some("td"));
        assert_eq!(next_attention_thread_id(&items, Some("td")), Some("tb"));
        assert_eq!(next_attention_thread_id(&items, None), Some("tb"));

        let (unread2, dismissals2) = mark_unread_signals(&unread, &HashMap::new(), "tf");
        assert!(unread2.contains("tf"));
        assert!(!dismissals2.contains_key("tf"));
        let (unread3, dismissals3) = dismiss_attention_signals(&items, &HashMap::new());
        assert_eq!(unread3.len(), 0);
        assert_eq!(dismissals3.get("tb"), Some(&6));
    }

    #[test]
    fn older_membership_uses_attention_and_pending() {
        let mut t = thread("t1", "p1", "Old", "2026-11-01T00:00:00Z");
        t.older_at = Some("2026-12-01T00:00:00Z".to_string());
        assert!(in_older(&t, None, ReadState::Read, None));
        // Unread done work stays out of Older.
        assert!(!in_older(&t, None, ReadState::Unread, None));
        t.pinned = true;
        assert!(!in_older(&t, None, ReadState::Read, None));
        t.pinned = false;
        t.keep_out_of_older = true;
        assert!(!in_older(&t, None, ReadState::Read, None));
        t.keep_out_of_older = false;
        t.status = ThreadStatus::Failed;
        t.last_seq = 3;
        assert!(!in_older(&t, None, ReadState::Read, None));
        assert!(in_older(&t, None, ReadState::Read, Some(3)));
    }

    #[test]
    fn attention_filter_ands_with_filter_and_reports_caught_up() {
        let projects = vec![project("p1", "Alpha")];
        let mut failed = thread("tf", "p1", "Failed codex", "2026-12-09T01:00:00Z");
        failed.status = ThreadStatus::Failed;
        failed.provider.kind = "codex".to_string();
        let mut blocked = thread("tb", "p1", "Blocked claude", "2026-12-09T02:00:00Z");
        blocked.status = ThreadStatus::AwaitingApproval;
        let threads = vec![failed, blocked];
        let (activity, collapsed, show_all, older_open, unread) = (
            HashMap::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
        );
        let (archived, omitted) = (HashMap::new(), HashMap::new());
        let mut filter = SidebarFilter {
            threads: ThreadFilterKind::All,
            agent: Some("codex".to_string()),
            attention: true,
        };
        let rows = build_rows(&input(
            &projects,
            &threads,
            &activity,
            &collapsed,
            &show_all,
            &older_open,
            &filter,
            &unread,
            &archived,
            &omitted,
        ));
        let titles: Vec<String> = rows
            .iter()
            .filter_map(|r| match r {
                SidebarRow::Thread { title, .. } => Some(title.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(titles, vec!["Failed codex"]);
        assert!(!kinds(&rows).contains(&"coordinator"));

        filter.agent = None;
        let quiet = vec![thread("tq", "p1", "Quiet", "2026-12-09T00:00:00Z")];
        let rows = build_rows(&input(
            &projects,
            &quiet,
            &activity,
            &collapsed,
            &show_all,
            &older_open,
            &filter,
            &unread,
            &archived,
            &omitted,
        ));
        match &rows[1] {
            SidebarRow::Message { text, clear_filter } => {
                assert_eq!(text, "You're all caught up. No threads need attention.");
                assert!(!clear_filter);
            }
            other => panic!("expected caught-up message, got {other:?}"),
        }
    }

    #[test]
    fn children_nest_cap_and_dismiss() {
        let projects = vec![project("p1", "Alpha"), project("p2", "Beta")];
        let mut threads: Vec<ThreadSummary> = (0..9)
            .map(|i| {
                thread(
                    &format!("t{i}"),
                    "p1",
                    &format!("Thread {i}"),
                    &format!("2026-12-09T00:{i:02}:00Z"),
                )
            })
            .collect();
        // t8 sorts first and has a working child; t0 is cut by the cap
        // and its working child must hide with it.
        threads.push(child_thread("c8", "t8", "running", None));
        threads.push(child_thread("c0", "t0", "running", None));
        threads.push(child_thread(
            "c8done",
            "t8",
            "completed",
            Some("2026-12-09T00:00:00.500Z"),
        ));
        let (activity, collapsed, show_all, older_open, unread) = (
            HashMap::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
        );
        let (archived, omitted) = (HashMap::new(), HashMap::new());
        let filter = SidebarFilter::default();
        let mut inp = input(
            &projects,
            &threads,
            &activity,
            &collapsed,
            &show_all,
            &older_open,
            &filter,
            &unread,
            &archived,
            &omitted,
        );
        let now = parse_rfc3339_ms("2026-12-09T00:00:01Z").unwrap();
        let dismissals = HashMap::new();
        let expanded = HashMap::new();
        let dismissed = HashSet::new();
        let drafts = HashSet::new();
        inp.signals = SidebarSignals {
            attention_dismissals: &dismissals,
            children_expanded: &expanded,
            dismissed_children: &dismissed,
            draft_projects: &drafts,
            now_ms: now,
        };
        let rows = build_rows(&inp);
        let child_ids: Vec<String> = rows
            .iter()
            .filter_map(|r| match r {
                SidebarRow::Child { id, .. } => Some(id.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(child_ids, vec!["c8", "c8done"]);
        // The cap counts top-level rows only: 8 threads + 2 children.
        assert_eq!(
            rows.iter()
                .filter(|r| matches!(r, SidebarRow::Thread { .. }))
                .count(),
            8
        );
        // Project move facts: p1 first of two.
        match &rows[1] {
            SidebarRow::Project {
                can_move_up,
                can_move_down,
                ..
            } => {
                assert!(!can_move_up);
                assert!(can_move_down);
            }
            other => panic!("expected project row, got {other:?}"),
        }
        // Tree facts: the first child is not last, the settled one is.
        let facts: Vec<(bool, u64)> = rows
            .iter()
            .filter_map(|r| match r {
                SidebarRow::Child { last, rails, .. } => Some((*last, *rails)),
                _ => None,
            })
            .collect();
        assert_eq!(facts, vec![(false, 1), (true, 1)]);

        // Dismissing the settled child hides it; the working one re-wakes.
        let mut dismissed2 = HashSet::new();
        dismissed2.insert("c8done".to_string());
        dismissed2.insert("c8".to_string());
        inp.signals.dismissed_children = &dismissed2;
        let rows = build_rows(&inp);
        let child_ids: Vec<String> = rows
            .iter()
            .filter_map(|r| match r {
                SidebarRow::Child { id, .. } => Some(id.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(child_ids, vec!["c8"]);
    }

    #[test]
    fn thread_with_org_decodes_beside_summary() {
        let pair = ThreadWithOrg::decode(&serde_json::json!({
            "id": "t1", "project_id": "p1", "title": "Work",
            "tags": ["urgent"], "snoozed_indefinitely": true,
            "forked_from": {"thread_id": "t0", "side_chat": true}
        }))
        .unwrap();
        assert_eq!(pair.summary.title, "Work");
        assert_eq!(pair.org.tags, vec!["urgent"]);
        assert!(pair.org.is_side_chat());
        assert!(is_snoozed(Some(&pair.org), 0));
        // Pre-M8 payload: unorganized, id backfilled from summary.
        let plain = ThreadWithOrg::decode(&serde_json::json!({
            "id": "t2", "title": "Old"
        }))
        .unwrap();
        assert_eq!(plain.org.id, "t2");
        assert_eq!(plain.org.tags, Vec::<String>::new());
        // Malformed org never loses the row; bad summary does.
        let bent = ThreadWithOrg::decode(&serde_json::json!({
            "id": "t3", "title": "Bent", "tags": "not-a-list"
        }))
        .unwrap();
        assert_eq!(bent.org.id, "t3");
        assert!(ThreadWithOrg::decode(&serde_json::json!({"id": "t4"})).is_none());
        // List wrapper and bare array both decode, bad rows skip.
        let wrapped = ThreadWithOrg::decode_list(&serde_json::json!({
            "threads": [{"id": "a", "title": "A"}, {"id": "b"}]
        }));
        assert_eq!(wrapped.len(), 1);
        assert_eq!(org_map(&wrapped)["a"].id, "a");
        assert_eq!(
            ThreadWithOrg::decode_list(&serde_json::json!([{"id": "a", "title": "A"}])).len(),
            1
        );
        assert_eq!(ThreadWithOrg::decode_list(&serde_json::json!({})).len(), 0);
    }

    #[test]
    fn org_enriches_rows_and_tag_search() {
        let projects = vec![project("p1", "Alpha")];
        let threads = vec![thread("t1", "p1", "Plain title", "2026-12-09T00:00:00Z")];
        let (activity, collapsed, show_all, older_open, unread) = (
            HashMap::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
        );
        let (archived, omitted) = (HashMap::new(), HashMap::new());
        let filter = SidebarFilter::default();
        let mut org = HashMap::new();
        org.insert(
            "t1".to_string(),
            ThreadOrg {
                id: "t1".to_string(),
                tags: vec!["billing".to_string()],
                snoozed_until: Some("2026-12-10T00:00:00Z".to_string()),
                ..Default::default()
            },
        );
        let mut inp = input(
            &projects,
            &threads,
            &activity,
            &collapsed,
            &show_all,
            &older_open,
            &filter,
            &unread,
            &archived,
            &omitted,
        );
        inp.org = &org;
        inp.now_ms = parse_rfc3339_ms("2026-12-09T00:00:00Z").unwrap();
        inp.search = "bill";
        let rows = build_rows(&inp);
        match rows.iter().find(|r| matches!(r, SidebarRow::Thread { .. })) {
            Some(SidebarRow::Thread { tags, snoozed, .. }) => {
                assert_eq!(tags, &vec!["billing".to_string()]);
                assert!(*snoozed);
            }
            other => panic!("expected thread row via tag search, got {other:?}"),
        }
        // Past the deadline the same row no longer reads snoozed.
        inp.now_ms = parse_rfc3339_ms("2026-12-11T00:00:00Z").unwrap();
        let rows = build_rows(&inp);
        assert!(
            rows.iter()
                .any(|r| matches!(r, SidebarRow::Thread { snoozed: false, .. }))
        );
    }
}
