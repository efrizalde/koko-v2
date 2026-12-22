//! Attention state: glyph/pending classification and the
//! signals behind the sidebar bell. Split from `sidebar.rs`
//! verbatim; public paths are re-exported by the parent module.

use super::classify::{activity_state_is, parse_rfc3339_ms};
use koko_protocol::model::{ThreadActivitySummary, ThreadStatus, ThreadSummary};
use std::collections::{HashMap, HashSet};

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
        // Kind spellings are not case-normalized on the wire,
        // and a blank report is no report at all (the badge
        // layer still names a present-but-blank request).
        match value.map(str::trim) {
            Some(value) if value.eq_ignore_ascii_case("question") => Some(Self::Question),
            Some(value) if !value.is_empty() => Some(Self::Approval),
            _ => None,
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
    // A blank parent names no parent (nesting reads it as a
    // root); only a real parent suppresses attention.
    if thread
        .parent_thread_id
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty())
        || thread.is_child()
        || thread.status == ThreadStatus::Archived
    {
        return None;
    }
    // An own pending request blocks even before the status
    // flips to awaiting-approval: the glyph, the Older
    // exclusion, and settle refusal all read it that way, so
    // the bell must not be the one surface that misses it.
    let kind = if thread.status == ThreadStatus::AwaitingApproval
        || activity
            .is_some_and(|a| a.pending_request.is_some() || a.pending_child_request.is_some())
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

/// Sortable instant of an RFC 3339 stamp; unparseable stamps
/// sort before every real one (last, newest-first).
fn instant(at: &str) -> i64 {
    parse_rfc3339_ms(at).unwrap_or(i64::MIN)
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
    // One item per thread: a duplicated row (or a padded
    // copy) must not ring the bell twice, and a blank id
    // names no thread to open. Dedupe after classifying, not
    // before: a quiet stale copy listed first must not
    // suppress the blocked copy of the same thread behind
    // it — the most urgent copy (then the newest) wins.
    let mut items: Vec<AttentionItem> = Vec::new();
    for thread in threads {
        let id = thread.id.trim();
        if id.is_empty() {
            continue;
        }
        let Some(kind) = attention_kind(
            thread,
            activity.get(id).or_else(|| activity.get(&thread.id)),
            if unread.contains(id) || unread.contains(&thread.id) {
                ReadState::Unread
            } else {
                ReadState::Read
            },
            dismissals
                .get(id)
                .or_else(|| dismissals.get(&thread.id))
                .copied(),
        ) else {
            continue;
        };
        let item = AttentionItem {
            thread_id: id.to_string(),
            project_id: thread.project_id.trim().to_string(),
            kind,
            updated_at: thread.updated_at.clone(),
            last_seq: thread.last_seq,
        };
        match items
            .iter_mut()
            .find(|kept| kept.thread_id == item.thread_id)
        {
            Some(kept) => {
                // Same rank and instant: the copy that has
                // seen more events is the live one, whichever
                // order the daemon listed the copies in.
                let wins = item.kind.rank() < kept.kind.rank()
                    || (item.kind.rank() == kept.kind.rank()
                        && (instant(&item.updated_at), item.last_seq)
                            > (instant(&kept.updated_at), kept.last_seq));
                if wins {
                    *kept = item;
                }
            }
            None => items.push(item),
        }
    }
    // Most recently updated first by instant, not by string:
    // RFC 3339 offsets make lexical order lie
    // ("12:00+09:00" is earlier than "04:00Z"). Unparseable
    // stamps sort last within their rank, then lexically,
    // so the order stays deterministic.
    items.sort_by(|a, b| {
        a.kind
            .rank()
            .cmp(&b.kind.rank())
            .then_with(|| instant(&b.updated_at).cmp(&instant(&a.updated_at)))
            .then_with(|| b.updated_at.trim().cmp(a.updated_at.trim()))
            .then_with(|| b.last_seq.cmp(&a.last_seq))
            .then_with(|| a.thread_id.cmp(&b.thread_id))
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
    let at = current_id
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .and_then(|id| items.iter().position(|item| item.thread_id.trim() == id));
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
    let mut dismissals = dismissals.clone();
    // A blank id marks nothing; padding is not identity.
    let thread_id = thread_id.trim();
    if !thread_id.is_empty() {
        unread.insert(thread_id.to_string());
        dismissals.remove(thread_id);
    }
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
        // Dismissals only move forward: a duplicate/stale item
        // (or an older recorded dismissal) must not rewind the
        // cursor and resurrect an already-dismissed thread.
        let entry = dismissals
            .entry(item.thread_id.clone())
            .or_insert(item.last_seq);
        *entry = (*entry).max(item.last_seq);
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
    // A blank older stamp settles nothing, like a blank
    // parent names no parent.
    if thread
        .older_at
        .as_deref()
        .is_none_or(|at| at.trim().is_empty())
        || thread.pinned
        || thread.keep_out_of_older
    {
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
    let working = thread.status == ThreadStatus::Running || activity_state_is(activity, "working");
    if working {
        return GlyphState::Working;
    }
    if thread.status == ThreadStatus::Failed {
        return GlyphState::Failed;
    }
    if activity_state_is(activity, "monitoring") {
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
    // An own request badges even before the status flips to
    // awaiting-approval (the glyph and bell read it the same
    // way); a present-but-blank own kind is still "Pending".
    if thread.status == ThreadStatus::AwaitingApproval
        || activity.is_some_and(|a| a.pending_request.is_some())
    {
        return Some(match own {
            Some(PendingKind::Question) => "Needs input",
            Some(PendingKind::Approval) => "Pending approval",
            None => "Pending",
        });
    }
    match child {
        Some(PendingKind::Question) => Some("Needs input"),
        Some(PendingKind::Approval) => Some("Pending approval"),
        // A child request reported with a blank kind still
        // waits on the reader; it just has no named kind.
        None if activity.is_some_and(|a| a.pending_child_request.is_some()) => Some("Pending"),
        None => None,
    }
}
