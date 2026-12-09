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
//! children) are not top-level rows; nesting lands with the
//! milestone that loads children.

use std::collections::{HashMap, HashSet};

use koko_protocol::model::{
    ProjectSummary, ThreadActivitySummary, ThreadStatus, ThreadSummary, is_free_chat_project,
};

/// Top-level thread rows shown per project before "Show N more".
pub const MAX_PROJECT_THREADS: usize = 8;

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
}

impl SidebarFilter {
    /// Whether the filter narrows the list at all.
    pub fn is_filtering(&self) -> bool {
        self.threads != ThreadFilterKind::All || self.agent.is_some()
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

/// Derives a thread row's glyph from status + activity + unread.
pub fn glyph_state(
    thread: &ThreadSummary,
    activity: Option<&ThreadActivitySummary>,
    unread: bool,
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
    if unread {
        return GlyphState::Unread;
    }
    if thread.pinned {
        return GlyphState::Pinned;
    }
    GlyphState::None
}

/// The pending badge text for a waiting thread ("Pending" unless a
/// child request names something more specific later).
pub fn pending_badge(
    thread: &ThreadSummary,
    activity: Option<&ThreadActivitySummary>,
) -> Option<&'static str> {
    let waiting = thread.status == ThreadStatus::AwaitingApproval
        || activity
            .is_some_and(|a| a.pending_request.is_some() || a.pending_child_request.is_some());
    waiting.then_some("Pending")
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
        .map(|k| format!("{} ", provider_label(k)))
        .unwrap_or_default();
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
pub fn build_rows(input: &SidebarInput) -> Vec<SidebarRow> {
    let searching = !input.search.trim().is_empty();
    let filtering = input.filter.is_filtering() || searching;

    let visible = |t: &ThreadSummary| -> bool {
        t.status != ThreadStatus::Archived
            && !t.is_child()
            && thread_matches_filter(t, input.filter, input.activity.get(&t.id))
            && thread_matches_search(t, input.search)
    };

    let mut by_project: HashMap<&str, Vec<&ThreadSummary>> = HashMap::new();
    let mut free: Vec<&ThreadSummary> = Vec::new();
    for t in input.threads.iter().filter(|t| visible(t)) {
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
    let visible_projects: Vec<&ProjectSummary> = if filtering {
        ordered
            .into_iter()
            .filter(|p| by_project.get(p.id.as_str()).is_some_and(|v| !v.is_empty()))
            .collect()
    } else {
        ordered
    };

    let mut rows = vec![SidebarRow::Label {
        space_name: input.space_name.map(str::to_string),
    }];

    if projects.is_empty() {
        rows.push(SidebarRow::Message {
            text: "No projects yet. Add a folder to see its threads here.".to_string(),
            clear_filter: false,
        });
    } else if filtering && visible_projects.is_empty() && free.is_empty() {
        let text = if searching {
            format!("No threads match \u{201c}{}\u{201d}.", input.search.trim())
        } else {
            format!("{}.", filter_empty_text(input.filter))
        };
        rows.push(SidebarRow::Message {
            text,
            clear_filter: true,
        });
    } else if filtering && visible_projects.is_empty() {
        rows.push(SidebarRow::Message {
            text: format!("{} in projects.", filter_empty_text(input.filter)),
            clear_filter: true,
        });
    } else {
        for (index, project) in visible_projects.iter().enumerate() {
            let threads = by_project
                .get(project.id.as_str())
                .cloned()
                .unwrap_or_default();
            project_rows(&mut rows, input, project, threads, index == 0, filtering);
        }
    }

    if !free.is_empty() {
        recents_rows(&mut rows, input, free, filtering);
    }

    rows
}

/// Rows for one project: header, coordinator affordance, capped
/// recent threads, Older group, empty/archived rows.
fn project_rows(
    rows: &mut Vec<SidebarRow>,
    input: &SidebarInput,
    project: &ProjectSummary,
    mut threads: Vec<&ThreadSummary>,
    first: bool,
    filtering: bool,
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
    let open = filtering || !input.collapsed.contains(&project.id);
    rows.push(SidebarRow::Project {
        id: project.id.clone(),
        name: project.name.clone(),
        first,
        open,
        active: input.selected_id.is_none() && input.draft_project_id == Some(project.id.as_str()),
        glyph: project_glyph(&threads, input.activity),
    });
    if !open {
        return;
    }

    let has_coordinator = threads.iter().any(|t| t.is_coordinator_of(&project.id));
    if !filtering && !has_coordinator {
        rows.push(SidebarRow::CreateCoordinator {
            project_id: project.id.clone(),
        });
    }
    let (recent, older): (Vec<&ThreadSummary>, Vec<&ThreadSummary>) = if filtering {
        (threads.clone(), Vec::new())
    } else {
        threads.iter().copied().partition(|t| t.older_at.is_none())
    };
    let show_all = filtering || input.show_all.contains(&project.id);
    let omitted = input.omitted.get(&project.id).copied().unwrap_or(0);
    let omitted_in_older = if older.is_empty() { 0 } else { omitted };
    let omitted_here = omitted - omitted_in_older;

    let visible_recent = if show_all {
        recent.len()
    } else {
        recent.len().min(MAX_PROJECT_THREADS)
    };
    for t in recent.iter().take(visible_recent) {
        rows.push(thread_row(t, input));
    }
    if !filtering && (recent.len() > MAX_PROJECT_THREADS || omitted_here > 0) {
        let expanded = show_all && omitted_here == 0;
        let count = if show_all && omitted_here > 0 {
            omitted_here
        } else {
            u32::try_from(recent.len() - MAX_PROJECT_THREADS.min(recent.len())).unwrap_or(u32::MAX)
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
            for t in &older {
                rows.push(thread_row(t, input));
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
    if !filtering && input.archived_counts.get(&project.id).copied().unwrap_or(0) > 0 {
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
    filtering: bool,
) {
    let open = filtering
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
            rows.push(thread_row(t, input));
        }
    }
}

fn thread_row(t: &ThreadSummary, input: &SidebarInput) -> SidebarRow {
    let activity = input.activity.get(&t.id);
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
        glyph: glyph_state(t, activity, input.unread.contains(&t.id)),
        badge: pending_badge(t, activity),
        selected: input.selected_id == Some(t.id.as_str()),
        pinned: t.pinned,
    }
}

fn project_glyph(
    threads: &[&ThreadSummary],
    activity: &HashMap<String, ThreadActivitySummary>,
) -> GlyphState {
    let mut monitoring = false;
    for t in threads {
        match glyph_state(t, activity.get(&t.id), false) {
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

    #[allow(clippy::too_many_arguments)]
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
        }
    }

    fn kinds(rows: &[SidebarRow]) -> Vec<&'static str> {
        rows.iter()
            .map(|r| match r {
                SidebarRow::Label { .. } => "label",
                SidebarRow::Message { .. } => "message",
                SidebarRow::Project { .. } => "project",
                SidebarRow::Thread { .. } => "thread",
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
        assert_eq!(glyph_state(&t, None, true), GlyphState::Working);
        t.status = ThreadStatus::AwaitingApproval;
        assert_eq!(glyph_state(&t, None, true), GlyphState::Pending);
        t.status = ThreadStatus::Failed;
        assert_eq!(glyph_state(&t, None, true), GlyphState::Failed);
        t.status = ThreadStatus::Idle;
        assert_eq!(glyph_state(&t, None, true), GlyphState::Unread);
        assert_eq!(glyph_state(&t, None, false), GlyphState::Pinned);

        let working = SidebarFilter {
            threads: ThreadFilterKind::Working,
            agent: None,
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
}
