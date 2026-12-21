//! Projects/Activity sidebar views: activity grouping, tag
//! counts, and snooze state. Split from `projects.rs`
//! verbatim; public paths are re-exported by the parent module.

use crate::sidebar::{GlyphState, ReadState, glyph_state, parse_rfc3339_ms};
use koko_protocol::model::{
    ThreadActivitySummary, ThreadStatus, ThreadSummary, is_free_chat_project,
};
use koko_protocol::projects::{ProjectDetail, ThreadOrg};
use std::collections::{HashMap, HashSet};

// ---- sidebar views ----

/// Which sidebar the person is looking at (0.2.0 #453).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SidebarView {
    /// Threads grouped under their projects (M2).
    #[default]
    Projects,
    /// Threads grouped by what needs the person.
    Activity,
}

/// Activity groups, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityGroup {
    /// Waiting on the person, failed, or unread.
    NeedsAttention,
    /// A turn or background work is running.
    Working,
    /// Quiet and recent.
    Recent,
    /// Snoozed (out of active lists until wake).
    Snoozed,
    /// Settled (Older group equivalent).
    Settled,
}

impl ActivityGroup {
    /// Section label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsAttention => "Needs attention",
            Self::Working => "Working",
            Self::Recent => "Recent",
            Self::Snoozed => "Snoozed",
            Self::Settled => "Settled",
        }
    }
    /// All groups in display order.
    pub const ALL: [Self; 5] = [
        Self::NeedsAttention,
        Self::Working,
        Self::Recent,
        Self::Snoozed,
        Self::Settled,
    ];
}

/// Whether a snooze is in force at `now_ms`. A timed snooze
/// whose deadline passed has woken (the daemon also clears it
/// and stamps `snooze_woke_at`).
#[must_use]
pub fn is_snoozed(org: Option<&ThreadOrg>, now_ms: i64) -> bool {
    crate::sidebar::is_snoozed(org, now_ms)
}

/// Whether the thread just woke from a timed snooze the client
/// has not shown a reminder for yet. `seen_woke_at` is what the
/// client last recorded; at most one reminder per snooze.
#[must_use]
pub fn snooze_woke_unseen(org: Option<&ThreadOrg>, seen_woke_at: Option<&str>) -> bool {
    org.and_then(|o| o.snooze_woke_at.as_deref())
        .map(str::trim)
        .filter(|woke| !woke.is_empty())
        .is_some_and(|woke| seen_woke_at.map(str::trim) != Some(woke))
}

/// The Activity group one thread belongs to. Snoozed threads
/// leave Needs attention/Working even while busy (main wakes
/// them early on approval/question/failure/new message, which
/// arrives as a fresh thread payload with the snooze cleared).
#[must_use]
pub fn activity_group(
    thread: &ThreadSummary,
    org: Option<&ThreadOrg>,
    activity: Option<&ThreadActivitySummary>,
    read: ReadState,
    now_ms: i64,
) -> ActivityGroup {
    if is_snoozed(org, now_ms) {
        return ActivityGroup::Snoozed;
    }
    match glyph_state(thread, activity, read) {
        GlyphState::Pending | GlyphState::Failed | GlyphState::Unread => {
            ActivityGroup::NeedsAttention
        }
        GlyphState::Working | GlyphState::Monitoring => ActivityGroup::Working,
        _ if thread.older_at.is_some() => ActivityGroup::Settled,
        _ => ActivityGroup::Recent,
    }
}

/// One Activity-view row.
#[derive(Debug, Clone, PartialEq)]
pub enum ActivityRow {
    /// Group section label with its thread count.
    Group {
        /// The group.
        group: ActivityGroup,
        /// Threads in it.
        count: usize,
    },
    /// A thread row (project name shown: Activity mixes projects).
    Thread {
        /// Thread id.
        id: String,
        /// Owning project id.
        project_id: String,
        /// Project display name (empty for free chats).
        project_name: String,
        /// Display title.
        title: String,
        /// Provider kind (leading mark).
        provider_kind: String,
        /// Trailing glyph.
        glyph: GlyphState,
        /// This thread is open.
        selected: bool,
        /// Tags to chip on the row.
        tags: Vec<String>,
        /// Side chat under its source thread.
        side_chat: bool,
        /// Snooze deadline label source (RFC 3339), when snoozed.
        snoozed_until: Option<String>,
    },
}

/// Everything [`build_activity_rows`] needs.
pub struct ActivityInput<'a> {
    /// Projects (for names; free chat excluded by id).
    pub projects: &'a [ProjectDetail],
    /// Top-level threads (archived/children filtered here).
    pub threads: &'a [ThreadSummary],
    /// Organization overlay by thread id.
    pub org: &'a HashMap<String, ThreadOrg>,
    /// Activity by thread id.
    pub activity: &'a HashMap<String, ThreadActivitySummary>,
    /// Currently open thread.
    pub selected_id: Option<&'a str>,
    /// Threads with unread replies.
    pub unread: &'a HashSet<String>,
    /// Only threads carrying this tag, when set.
    pub tag: Option<&'a str>,
    /// Clock for snooze deadlines.
    pub now_ms: i64,
}

/// Row tags: trimmed, blank dropped, duplicates (any
/// casing) listed once, first spelling wins.
fn clean_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        let tag = tag.trim();
        if !tag.is_empty() && !out.iter().any(|known| known.eq_ignore_ascii_case(tag)) {
            out.push(tag.to_string());
        }
    }
    out
}

/// Map lookup by thread id: padding on the summary's id is
/// not identity, so the trimmed spelling is tried first and
/// the verbatim spelling second (matching attention items).
fn by_thread_id<'a, V>(map: &'a HashMap<String, V>, id: &str) -> Option<&'a V> {
    map.get(id.trim()).or_else(|| map.get(id))
}

/// Whether a thread id is in the unread set, either spelling.
fn is_unread(unread: &HashSet<String>, id: &str) -> bool {
    unread.contains(id.trim()) || unread.contains(id)
}

/// One Activity thread row from its summary + org overlay.
fn activity_thread_row(
    input: &ActivityInput,
    names: &HashMap<&str, &str>,
    t: &ThreadSummary,
) -> ActivityRow {
    let org = by_thread_id(input.org, &t.id);
    ActivityRow::Thread {
        id: t.id.trim().to_string(),
        project_id: t.project_id.trim().to_string(),
        project_name: if is_free_chat_project(t.project_id.trim()) {
            String::new()
        } else {
            names
                .get(t.project_id.trim())
                .copied()
                .unwrap_or_default()
                .trim()
                .to_string()
        },
        title: if t.title.trim().is_empty() {
            "Untitled".to_string()
        } else {
            t.title.clone()
        },
        provider_kind: t.provider.kind.trim().to_string(),
        glyph: glyph_state(
            t,
            by_thread_id(input.activity, &t.id),
            if is_unread(input.unread, &t.id) {
                ReadState::Unread
            } else {
                ReadState::Read
            },
        ),
        selected: input
            .selected_id
            .map(str::trim)
            .is_some_and(|id| !id.is_empty() && id == t.id.trim()),
        tags: org.map_or_default(|o| clean_tags(&o.tags)),
        side_chat: org.is_some_and(ThreadOrg::is_side_chat),
        snoozed_until: org
            .and_then(|o| o.snoozed_until.as_deref())
            .map(str::trim)
            .filter(|until| !until.is_empty())
            .map(str::to_string),
    }
}

/// Builds Activity rows. Ordering: Needs attention and Recent
/// by recency; Working keeps the daemon list's stable order so
/// running rows do not jump as they update (#806); Snoozed by
/// wake time (indefinite last); Settled by recency. Empty
/// groups are omitted.
#[must_use]
pub fn build_activity_rows(input: &ActivityInput) -> Vec<ActivityRow> {
    let names: HashMap<&str, &str> = input
        .projects
        .iter()
        .map(|p| (p.id.trim(), p.name.as_str()))
        .collect();
    let mut grouped: HashMap<ActivityGroupKey, Vec<&ThreadSummary>> = HashMap::new();
    // One row per thread: blank ids name no thread and a
    // padded duplicate is the same row listed twice.
    let mut seen: HashSet<String> = HashSet::new();
    for t in input.threads {
        let id = t.id.trim();
        if id.is_empty() || !seen.insert(id.to_string()) {
            continue;
        }
        if t.status == ThreadStatus::Archived || t.is_child() {
            continue;
        }
        let org = by_thread_id(input.org, &t.id);
        if let Some(tag) = input.tag.map(str::trim).filter(|tag| !tag.is_empty()) {
            let has =
                org.is_some_and(|o| o.tags.iter().any(|x| x.trim().eq_ignore_ascii_case(tag)));
            if !has {
                continue;
            }
        }
        let group = activity_group(
            t,
            org,
            by_thread_id(input.activity, &t.id),
            if is_unread(input.unread, &t.id) {
                ReadState::Unread
            } else {
                ReadState::Read
            },
            input.now_ms,
        );
        grouped.entry(group.key()).or_default().push(t);
    }

    let mut rows = Vec::new();
    for group in ActivityGroup::ALL {
        let Some(mut threads) = grouped.remove(&group.key()) else {
            continue;
        };
        match group {
            // Stable running order: daemon list order stands.
            ActivityGroup::Working => {}
            ActivityGroup::Snoozed => threads.sort_by(|a, b| {
                let wake = |t: &ThreadSummary| {
                    by_thread_id(input.org, &t.id)
                        .and_then(|o| o.snoozed_until.as_deref())
                        .and_then(parse_rfc3339_ms)
                        .unwrap_or(i64::MAX)
                };
                wake(a).cmp(&wake(b)).then_with(|| a.id.cmp(&b.id))
            }),
            // Recency by instant, not string: fractional
            // seconds and numeric offsets make lexical order
            // lie. Unparseable stamps sort last in their pin
            // group, then lexically (as in `sort_threads`).
            _ => threads.sort_by(|a, b| {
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
            }),
        }
        rows.push(ActivityRow::Group {
            group,
            count: threads.len(),
        });
        for t in threads {
            rows.push(activity_thread_row(input, &names, t));
        }
    }
    rows
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ActivityGroupKey {
    NeedsAttention,
    Working,
    Recent,
    Snoozed,
    Settled,
}

impl ActivityGroup {
    fn key(self) -> ActivityGroupKey {
        match self {
            Self::NeedsAttention => ActivityGroupKey::NeedsAttention,
            Self::Working => ActivityGroupKey::Working,
            Self::Recent => ActivityGroupKey::Recent,
            Self::Snoozed => ActivityGroupKey::Snoozed,
            Self::Settled => ActivityGroupKey::Settled,
        }
    }
}

/// Projects with no visible threads, for "hide empty projects"
/// (#662). A project counts as empty when no top-level,
/// non-archived thread belongs to it; the free-chat pseudo
/// project is never returned.
#[must_use]
pub fn empty_project_ids(projects: &[ProjectDetail], threads: &[ThreadSummary]) -> HashSet<String> {
    let busy: HashSet<&str> = threads
        .iter()
        .filter(|t| t.status != ThreadStatus::Archived && !t.is_child())
        .map(|t| t.project_id.trim())
        .collect();
    projects
        .iter()
        .filter(|p| {
            let id = p.id.trim();
            !id.is_empty() && !is_free_chat_project(id) && !busy.contains(id)
        })
        .map(|p| p.id.trim().to_string())
        .collect()
}

/// Every tag in use, most-used first then alphabetical, for the
/// tag filter menu.
#[must_use]
pub fn tag_counts<S: std::hash::BuildHasher>(
    org: &HashMap<String, ThreadOrg, S>,
) -> Vec<(String, usize)> {
    let mut counts: HashMap<String, (String, usize)> = HashMap::new();
    // Sorted thread order: the display spelling is deterministic.
    let mut ids: Vec<&String> = org.keys().collect();
    ids.sort();
    // One count per thread: a padded duplicate key is the
    // same thread, and a blank key names none.
    let mut seen_threads: HashSet<&str> = HashSet::new();
    for o in ids.into_iter().filter_map(|id| {
        let key = id.trim();
        (!key.is_empty() && seen_threads.insert(key)).then(|| org.get(id))?
    }) {
        // Count threads carrying the tag, not spellings:
        // blank tags name nothing and one thread listing a
        // tag twice (padded/cased) still counts once.
        let mut counted: HashSet<String> = HashSet::new();
        for tag in &o.tags {
            let tag = tag.trim();
            if tag.is_empty() || !counted.insert(tag.to_lowercase()) {
                continue;
            }
            let entry = counts
                .entry(tag.to_lowercase())
                .or_insert_with(|| (tag.to_string(), 0));
            entry.1 += 1;
        }
    }
    let mut out: Vec<(String, usize)> = counts.into_values().collect();
    out.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });
    out
}
