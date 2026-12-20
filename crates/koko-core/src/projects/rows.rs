//! Mountable flat rows for the projects, schedules, and
//! search surfaces. Split from `projects.rs` verbatim;
//! public paths are re-exported by the parent module.

use super::{
    ActivityGroup, ProjectsState, ScheduleStatus, activity_group, project_folders, schedule_status,
    sort_schedules, timing_label,
};
use crate::sidebar::ReadState;
use koko_protocol::model::{
    ThreadActivitySummary, ThreadSearchHit, ThreadStatus, ThreadSummary, is_free_chat_project,
};
use koko_protocol::projects::{ProjectDetail, Schedule, ThreadOrg};
use std::collections::{HashMap, HashSet};

// ---- mountable rows: projects / schedules / search ----
//
// Flat, render-ready rows for the surfaces the rail already
// switches to (schedules) and the palette already renders
// (search). The data crate maps these 1:1 to Contract shapes;
// nothing here needs a socket or a clock beyond `now_ms` where
// a label is relative. Until typed link events fold schedules /
// history pages into `ProjectsState`, these builders are fed
// from state the shell already holds — they never invent rows.

/// Map lookup by id: padding is not identity, so the
/// trimmed spelling is tried first, verbatim second.
fn by_id<'a, V, S: std::hash::BuildHasher>(
    map: &'a HashMap<String, V, S>,
    id: &str,
) -> Option<&'a V> {
    map.get(id.trim()).or_else(|| map.get(id))
}

/// One project row for a projects surface / folders editor
/// header: identity plus the counts the header badges show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRow {
    /// Project id (row key).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Main folder path.
    pub path: String,
    /// `single` / `group` (wire label).
    pub kind: &'static str,
    /// Folders reached: main + group members + additional roots.
    pub folder_count: usize,
    /// Additional roots only (the folders-editor count).
    pub root_count: usize,
    /// Revision a roots edit must present back on apply.
    pub roots_revision: u64,
    /// Visible top-level threads (non-archived, non-child).
    pub thread_count: usize,
    /// Threads needing the person (pending/failed/unread,
    /// not snoozed) — the collapsed-project badge count.
    pub attention_count: usize,
    /// No visible threads (hide-empty candidate).
    pub empty: bool,
}

/// Project rows in the given (already ordered) project order;
/// the free-chat pseudo project is excluded.
#[must_use]
pub fn project_rows<
    S: std::hash::BuildHasher,
    T: std::hash::BuildHasher,
    U: std::hash::BuildHasher,
>(
    projects: &[ProjectDetail],
    threads: &[ThreadSummary],
    org: &HashMap<String, ThreadOrg, S>,
    activity: &HashMap<String, ThreadActivitySummary, T>,
    unread: &HashSet<String, U>,
    now_ms: i64,
) -> Vec<ProjectRow> {
    projects
        .iter()
        // A blank id names no project and the padded
        // free-chat id is still the pseudo-project.
        .filter(|p| !p.id.trim().is_empty() && !is_free_chat_project(p.id.trim()))
        .map(|p| {
            let mut thread_count = 0;
            let mut attention_count = 0;
            // One count per thread: a padded duplicate row
            // is the same thread, a blank id names none.
            let mut seen: HashSet<&str> = HashSet::new();
            for t in threads.iter().filter(|t| {
                t.project_id.trim() == p.id.trim()
                    && t.status != ThreadStatus::Archived
                    && !t.is_child()
                    && !t.id.trim().is_empty()
                    && seen.insert(t.id.trim())
            }) {
                thread_count += 1;
                if activity_group(
                    t,
                    by_id(org, &t.id),
                    by_id(activity, &t.id),
                    if unread.contains(t.id.trim()) || unread.contains(&t.id) {
                        ReadState::Unread
                    } else {
                        ReadState::Read
                    },
                    now_ms,
                ) == ActivityGroup::NeedsAttention
                {
                    attention_count += 1;
                }
            }
            ProjectRow {
                id: p.id.clone(),
                name: p.name.clone(),
                path: p.path.clone(),
                kind: p.kind.as_str(),
                folder_count: project_folders(p).len(),
                root_count: p.roots.len(),
                roots_revision: p.roots_revision,
                thread_count,
                attention_count,
                empty: thread_count == 0,
            }
        })
        .collect()
}

/// One schedule row for the schedules surface, in
/// [`sort_schedules`] display order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleRow {
    /// Schedule id (row key).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Owning project id.
    pub project_id: String,
    /// Owning project display name (empty when unknown).
    pub project_name: String,
    /// Display status.
    pub status: ScheduleStatus,
    /// Human timing label.
    pub timing: String,
    /// IANA time zone.
    pub time_zone: String,
    /// Enabled flag as stored (paused keeps `true`).
    pub enabled: bool,
    /// Next due time, when computed.
    pub next_run_at: Option<String>,
    /// Why it is paused / waiting, whichever applies.
    pub reason: Option<String>,
    /// Failed runs nobody has seen.
    pub unseen_failed_runs: u32,
    /// Whether Run-now / pause-resume apply (not retired/invalid
    /// / awaiting approval).
    pub actionable: bool,
}

/// Schedule rows from folded state, names resolved against the
/// folded projects.
#[must_use]
pub fn schedule_rows(state: &ProjectsState) -> Vec<ScheduleRow> {
    let mut names: HashMap<&str, &str> = HashMap::new();
    for p in &state.projects {
        // Padding is not identity; a blank id names no
        // project, and the first spelling wins.
        if !p.id.trim().is_empty() {
            names.entry(p.id.trim()).or_insert(p.name.as_str());
        }
    }
    let mut schedules: Vec<&Schedule> = state.schedules.iter().collect();
    sort_schedules(&mut schedules);
    schedules
        .into_iter()
        .map(|s| {
            let status = schedule_status(s);
            ScheduleRow {
                id: s.id.clone(),
                name: s.name.clone(),
                project_id: s.project_id.clone(),
                project_name: names
                    .get(s.project_id.trim())
                    .copied()
                    .unwrap_or_default()
                    .to_string(),
                status,
                timing: timing_label(&s.timing),
                time_zone: s.time_zone.clone(),
                enabled: s.enabled,
                next_run_at: s.next_run_at.clone(),
                // A blank reason names nothing: fall through
                // to the waiting reason instead of showing
                // an empty line (status still reads paused).
                reason: s
                    .paused_reason
                    .clone()
                    .filter(|reason| !reason.trim().is_empty())
                    .or_else(|| {
                        s.waiting_reason
                            .clone()
                            .filter(|reason| !reason.trim().is_empty())
                    }),
                unseen_failed_runs: s.unseen_failed_runs,
                actionable: matches!(
                    status,
                    ScheduleStatus::Active
                        | ScheduleStatus::Waiting
                        | ScheduleStatus::Paused
                        | ScheduleStatus::Off
                ),
            }
        })
        .collect()
}

/// One history-search / palette row. Superset of the M2
/// `SearchHit` shape: archived flag, matched-at, and tags ride
/// along so the Active/Archived/All tabs and tag chips mount
/// without a second lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchRow {
    /// Thread id (row key).
    pub id: String,
    /// Display title ("Untitled" when empty).
    pub title: String,
    /// Owning project id.
    pub project_id: String,
    /// Project display name (empty for free chats / unknown).
    pub project_name: String,
    /// Provider kind (leading mark).
    pub provider_kind: String,
    /// Matching excerpt, when the match is in a message.
    pub snippet: Option<String>,
    /// When the matching message was written.
    pub matched_at: Option<String>,
    /// Thread last-update timestamp (relative-label source).
    pub updated_at: String,
    /// Archived hit (Archived/All palette tabs).
    pub archived: bool,
    /// Tags to chip on the row.
    pub tags: Vec<String>,
    /// Keyboard-selected row (first hit by convention).
    pub selected: bool,
}

/// Search rows from one history page (or accumulated pages, in
/// display order). `selected` is the index to highlight;
/// out-of-range selects nothing.
#[must_use]
pub fn search_rows<S: std::hash::BuildHasher>(
    hits: &[ThreadSearchHit],
    projects: &[ProjectDetail],
    org: &HashMap<String, ThreadOrg, S>,
    selected: usize,
) -> Vec<SearchRow> {
    let mut names: HashMap<&str, &str> = HashMap::new();
    for p in projects {
        if !p.id.trim().is_empty() {
            names.entry(p.id.trim()).or_insert(p.name.as_str());
        }
    }
    hits.iter()
        .enumerate()
        .map(|(index, hit)| {
            let t = &hit.thread;
            SearchRow {
                id: t.id.clone(),
                title: if t.title.trim().is_empty() {
                    "Untitled".to_string()
                } else {
                    t.title.clone()
                },
                project_id: t.project_id.clone(),
                project_name: if is_free_chat_project(t.project_id.trim()) {
                    String::new()
                } else {
                    names
                        .get(t.project_id.trim())
                        .copied()
                        .unwrap_or_default()
                        .to_string()
                },
                provider_kind: t.provider.kind.clone(),
                snippet: hit.snippet.clone(),
                matched_at: hit.matched_at.clone(),
                updated_at: t.updated_at.clone(),
                archived: t.status == ThreadStatus::Archived,
                tags: by_id(org, &t.id).map_or_default(|o| o.tags.clone()),
                selected: index == selected,
            }
        })
        .collect()
}
