//! M8 domain state: Projects/Activity sidebar views, settle /
//! reopen, side chats, multi-folder projects, tags/snooze,
//! history search + find paging, commit graph rows, schedules,
//! notes, and tasks.
//!
//! Pure and deterministic like [`crate::sidebar`]: the shell
//! folds daemon lists + `*.changed` notifications into
//! [`ProjectsState`], derives rows here, and executes the
//! [`Effect`]s (one RPC each) the intent builders return. No
//! socket, no clock: `now_ms` is an argument wherever snooze or
//! relative labels need it.
//!
//! Honesty boundary: this module never invents daemon state.
//! Settle/snooze/tag edits are optimistic only through the
//! returned effect; local state changes when the daemon's
//! `thread_updated` / `*.changed` payload folds back in.

use std::collections::{HashMap, HashSet};

use koko_protocol::model::{
    ThreadActivitySummary, ThreadSearchHit, ThreadStatus, ThreadSummary, is_free_chat_project,
};
use koko_protocol::projects::{
    GitLogEntry, GitLogParams, GitLogResult, HistorySearchParams, MemberStatus, NoteScope,
    NoteSummary, NotesChangedNotification, ProjectDetail, ProjectKind, ProjectsAddParams,
    ProjectsScanReposResult, RootAccess, RootDraft, RootProblem, RootProblemKind, Schedule,
    ScheduleDraft, ScheduleRepoState, ScheduleTiming, SchedulesChangedNotification, TaskItem,
    TaskItemsChangedNotification, TaskStatus, ThreadFindHit, ThreadOrg, ThreadsFindParams,
    ThreadsFindResult, normalize_thread_tags,
};
use serde_json::Value;

use crate::sidebar::{GlyphState, ReadState, glyph_state, parse_rfc3339_ms};

/// One RPC the shell must issue: method name + JSON params.
/// The data crate forwards it through the link's raw call path
/// until typed link events land for this surface.
#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    /// Wire method name.
    pub method: &'static str,
    /// JSON params object.
    pub params: Value,
}

fn effect(method: &'static str, params: Value) -> Effect {
    Effect { method, params }
}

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
        .is_some_and(|woke| Some(woke) != seen_woke_at)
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
        .map(|p| (p.id.as_str(), p.name.as_str()))
        .collect();
    let mut grouped: HashMap<ActivityGroupKey, Vec<&ThreadSummary>> = HashMap::new();
    for t in input.threads {
        if t.status == ThreadStatus::Archived || t.is_child() {
            continue;
        }
        let org = input.org.get(&t.id);
        if let Some(tag) = input.tag {
            let has = org.is_some_and(|o| o.tags.iter().any(|x| x.eq_ignore_ascii_case(tag)));
            if !has {
                continue;
            }
        }
        let group = activity_group(
            t,
            org,
            input.activity.get(&t.id),
            if input.unread.contains(&t.id) {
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
                    input
                        .org
                        .get(&t.id)
                        .and_then(|o| o.snoozed_until.as_deref())
                        .and_then(parse_rfc3339_ms)
                        .unwrap_or(i64::MAX)
                };
                wake(a).cmp(&wake(b)).then_with(|| a.id.cmp(&b.id))
            }),
            _ => threads.sort_by(|a, b| {
                b.pinned
                    .cmp(&a.pinned)
                    .then_with(|| b.updated_at.cmp(&a.updated_at))
                    .then_with(|| b.last_seq.cmp(&a.last_seq))
                    .then_with(|| a.id.cmp(&b.id))
            }),
        }
        rows.push(ActivityRow::Group {
            group,
            count: threads.len(),
        });
        for t in threads {
            let org = input.org.get(&t.id);
            rows.push(ActivityRow::Thread {
                id: t.id.clone(),
                project_id: t.project_id.clone(),
                project_name: if is_free_chat_project(&t.project_id) {
                    String::new()
                } else {
                    names
                        .get(t.project_id.as_str())
                        .copied()
                        .unwrap_or_default()
                        .to_string()
                },
                title: if t.title.is_empty() {
                    "Untitled".to_string()
                } else {
                    t.title.clone()
                },
                provider_kind: t.provider.kind.clone(),
                glyph: glyph_state(
                    t,
                    input.activity.get(&t.id),
                    if input.unread.contains(&t.id) {
                        ReadState::Unread
                    } else {
                        ReadState::Read
                    },
                ),
                selected: input.selected_id == Some(t.id.as_str()),
                tags: org.map_or_default(|o| o.tags.clone()),
                side_chat: org.is_some_and(ThreadOrg::is_side_chat),
                snoozed_until: org.and_then(|o| o.snoozed_until.clone()),
            });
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
        .map(|t| t.project_id.as_str())
        .collect();
    projects
        .iter()
        .filter(|p| !is_free_chat_project(&p.id) && !busy.contains(p.id.as_str()))
        .map(|p| p.id.clone())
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
    for o in ids.into_iter().filter_map(|id| org.get(id)) {
        for tag in &o.tags {
            let entry = counts
                .entry(tag.to_lowercase())
                .or_insert_with(|| (tag.clone(), 0));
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

// ---- thread organization intents ----

/// Why settle is unavailable, mirroring the daemon's refusals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettleRefusal {
    /// A turn is running.
    Running,
    /// Waiting on the person.
    Waiting,
    /// Archived threads are already settled.
    Archived,
    /// The project Coordinator never settles.
    Coordinator,
    /// Already settled.
    AlreadySettled,
}

/// Whether `threads.update {settle: true}` will be accepted.
///
/// # Errors
/// Returns the refusal the daemon would give, so the menu can
/// disable Settle with the reason instead of failing on click.
pub fn settle_refusal(
    thread: &ThreadSummary,
    activity: Option<&ThreadActivitySummary>,
) -> Result<(), SettleRefusal> {
    if thread.status == ThreadStatus::Archived {
        return Err(SettleRefusal::Archived);
    }
    if thread.coordinator_project_id.is_some() {
        return Err(SettleRefusal::Coordinator);
    }
    if thread.status == ThreadStatus::Running
        || activity.is_some_and(|a| a.state.as_deref() == Some("working"))
    {
        return Err(SettleRefusal::Running);
    }
    if thread.status == ThreadStatus::AwaitingApproval
        || activity.is_some_and(|a| a.pending_request.is_some())
    {
        return Err(SettleRefusal::Waiting);
    }
    if thread.older_at.is_some() {
        return Err(SettleRefusal::AlreadySettled);
    }
    Ok(())
}

/// Snooze choices the menu offers; the client computes the
/// deadline instant in local time and passes RFC 3339.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnoozeChoice {
    /// One hour from now.
    Hour,
    /// Tomorrow morning (caller supplies the instant).
    Tomorrow,
    /// No deadline; manual Wake only.
    Indefinitely,
}

/// Builds the `threads.update` effect for one organization
/// action. `deadline_rfc3339` is required for timed snoozes.
#[must_use]
pub fn org_effect(
    thread_id: &str,
    action: OrgAction,
    deadline_rfc3339: Option<&str>,
) -> Option<Effect> {
    use koko_protocol::projects::{ThreadsUpdateOrgParams, methods};
    let mut params = ThreadsUpdateOrgParams::new(thread_id);
    match action {
        OrgAction::Settle => params.settle = true,
        OrgAction::Reopen => params.move_out_of_older = true,
        OrgAction::NeverAutoSettle(on) => params.keep_out_of_older = Some(on),
        OrgAction::SetTags(tags) => params.tags = Some(normalize_thread_tags(&tags)),
        OrgAction::SnoozeUntil => {
            params.snoozed_until = Some(Some(deadline_rfc3339?.to_string()));
        }
        OrgAction::SnoozeIndefinitely => params.snooze_indefinitely = Some(true),
        OrgAction::Wake => {
            params.snoozed_until = Some(None);
            params.snooze_indefinitely = Some(false);
        }
        OrgAction::PromoteSideChat => {
            params.permission_mode = Some(koko_protocol::composer::PermissionMode::AcceptEdits);
        }
    }
    Some(effect(
        methods::THREADS_UPDATE,
        serde_json::to_value(&params).ok()?,
    ))
}

/// One organization action on a thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrgAction {
    /// Settle now.
    Settle,
    /// Reopen a settled thread.
    Reopen,
    /// Toggle "Never auto-settle".
    NeverAutoSettle(bool),
    /// Replace tags (normalized before sending).
    SetTags(Vec<String>),
    /// Snooze until the supplied deadline.
    SnoozeUntil,
    /// Snooze with no deadline.
    SnoozeIndefinitely,
    /// Wake from any snooze (Undo uses this too).
    Wake,
    /// Promote a side chat: it started `supervised`, promotion
    /// raises it to accept-edits like a normal thread.
    PromoteSideChat,
}

/// Side chats nested under their source thread, for the
/// per-thread dock / Thread details card.
#[must_use]
pub fn side_chats_of<'a, S: std::hash::BuildHasher>(
    source_id: &str,
    threads: &'a [ThreadSummary],
    org: &HashMap<String, ThreadOrg, S>,
) -> Vec<&'a ThreadSummary> {
    let mut out: Vec<&ThreadSummary> = threads
        .iter()
        .filter(|t| {
            org.get(&t.id).is_some_and(|o| {
                o.is_side_chat()
                    && o.forked_from
                        .as_ref()
                        .is_some_and(|f| f.thread_id == source_id)
            })
        })
        .collect();
    out.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

/// Children archived with a parent (#457): restoring the parent
/// brings back exactly these.
#[must_use]
pub fn archived_with_children<'a, S: std::hash::BuildHasher>(
    parent_id: &str,
    org: &'a HashMap<String, ThreadOrg, S>,
) -> Vec<&'a str> {
    let mut out: Vec<&str> = org
        .iter()
        .filter(|(_, o)| o.archived_with.as_deref() == Some(parent_id))
        .map(|(id, _)| id.as_str())
        .collect();
    out.sort_unstable();
    out
}

// ---- multi-folder projects ----

/// One folder a project reaches, for the folders editor and
/// per-folder Git scoping labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFolder {
    /// Display alias (project name for main, member path, root alias).
    pub alias: String,
    /// Absolute path when known (member paths are relative).
    pub path: String,
    /// Access new threads get here.
    pub access: RootAccess,
    /// Live state.
    pub status: MemberStatus,
    /// Main folder, group member, or additional root.
    pub kind: FolderKind,
}

/// Which kind of project folder a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderKind {
    /// The project's main folder (identity + default cwd).
    Main,
    /// A group member repository.
    Member,
    /// An additional folder (#997).
    Root,
}

/// Every folder of a project: main first, then group members,
/// then additional roots in display order.
#[must_use]
pub fn project_folders(project: &ProjectDetail) -> Vec<ProjectFolder> {
    let mut out = vec![ProjectFolder {
        alias: project.name.clone(),
        path: project.path.clone(),
        access: RootAccess::ReadWrite,
        status: MemberStatus::Ok,
        kind: FolderKind::Main,
    }];
    if project.kind == ProjectKind::Group {
        for m in &project.members {
            if m.path == "." {
                continue; // the group folder is the main row
            }
            out.push(ProjectFolder {
                alias: m.name.clone(),
                path: format!("{}/{}", project.path.trim_end_matches('/'), m.path),
                access: RootAccess::ReadWrite,
                status: m.status,
                kind: FolderKind::Member,
            });
        }
    }
    for r in &project.roots {
        out.push(ProjectFolder {
            alias: r.alias.clone(),
            path: r.path.clone(),
            access: r.access,
            status: r.status,
            kind: FolderKind::Root,
        });
    }
    out
}

/// Scan candidates the user selected as group members, in scan
/// order (primary first). Submodules are never selectable and
/// stale selections the scan did not list drop out.
#[must_use]
pub fn scan_group_members(scan: &ProjectsScanReposResult, selected: &[String]) -> Vec<String> {
    scan.candidates
        .iter()
        .filter(|c| c.submodule_of.is_none() && selected.contains(&c.path))
        .map(|c| c.path.clone())
        .collect()
}

/// Whether a scan can become a new group project: the folder is
/// not already a project and at least two member candidates
/// exist. Converting an existing single project is not offered:
/// `projects.update` has no kind field and replaces members for
/// groups only, so there is no wire call for it.
#[must_use]
pub fn scan_can_create_group(scan: &ProjectsScanReposResult) -> bool {
    scan.existing_project_id.is_none()
        && scan
            .candidates
            .iter()
            .filter(|c| c.submodule_of.is_none())
            .count()
            >= 2
}

/// `projects.add {kind: group, members}` params for creating a
/// group project from a scan, or `None` when the folder is
/// already a project or fewer than two members are selected.
#[must_use]
pub fn group_add_params(
    scan: &ProjectsScanReposResult,
    selected: &[String],
) -> Option<ProjectsAddParams> {
    if scan.existing_project_id.is_some() {
        return None;
    }
    let members = scan_group_members(scan, selected);
    if members.len() < 2 {
        return None;
    }
    Some(ProjectsAddParams {
        path: scan.path.clone(),
        name: None,
        space_id: None,
        kind: Some(ProjectKind::Group),
        members: Some(members),
    })
}

/// Client-side checks the folders editor can do before asking
/// the daemon to preview: count, alias shape/uniqueness. Path
/// existence/overlap stay daemon checks (`roots.preview`).
#[must_use]
pub fn root_draft_problems(drafts: &[RootDraft]) -> Vec<(usize, RootProblem)> {
    let mut problems = Vec::new();
    let mut aliases: HashMap<String, usize> = HashMap::new();
    for (i, draft) in drafts.iter().enumerate() {
        if i >= koko_protocol::projects::PROJECT_ROOTS_MAX {
            problems.push((
                i,
                RootProblem {
                    kind: RootProblemKind::TooMany,
                    message: format!(
                        "A project can have at most {} additional folders.",
                        koko_protocol::projects::PROJECT_ROOTS_MAX
                    ),
                    conflict_path: None,
                },
            ));
        }
        if let Some(alias) = draft.alias.as_deref().map(str::trim) {
            if alias.is_empty() || alias.len() > 64 || alias.contains(['/', '\\']) {
                problems.push((
                    i,
                    RootProblem {
                        kind: RootProblemKind::AliasInvalid,
                        message: "Folder names cannot be empty or contain a path separator."
                            .to_string(),
                        conflict_path: None,
                    },
                ));
            } else if let Some(first) = aliases.insert(alias.to_lowercase(), i) {
                problems.push((
                    i,
                    RootProblem {
                        kind: RootProblemKind::AliasTaken,
                        message: format!("\"{alias}\" is already used by another folder."),
                        conflict_path: Some(drafts[first].path.clone()),
                    },
                ));
            }
        }
        if !draft.path.starts_with('/') && !draft.path.contains(":\\") {
            problems.push((
                i,
                RootProblem {
                    kind: RootProblemKind::NotAbsolute,
                    message: "Choose a folder with its full path.".to_string(),
                    conflict_path: None,
                },
            ));
        }
    }
    problems
}

/// Access a resumed thread effectively gets in a root: the
/// narrower of what it started with and the project's current
/// grant. A project edit can only narrow, never widen.
#[must_use]
pub fn effective_root_access(
    thread_access: RootAccess,
    project: &ProjectDetail,
    root_id: &str,
) -> RootAccess {
    match project.roots.iter().find(|r| r.id == root_id) {
        Some(root) => thread_access.narrowest(root.access),
        // Root removed from the project: history keeps the alias,
        // access falls to read-only.
        None => RootAccess::ReadOnly,
    }
}

// ---- search: palette tabs, history paging, find paging ----

/// Command-palette thread tabs (0.2.3 #512).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PaletteTab {
    /// Active threads only.
    #[default]
    Active,
    /// Archived threads only.
    Archived,
    /// Both.
    All,
}

/// History-search params for a palette tab + query. Dates and
/// `has_changes` are set by the caller after.
#[must_use]
pub fn palette_params(tab: PaletteTab, query: &str) -> HistorySearchParams {
    HistorySearchParams {
        all_projects: true,
        query: (!query.trim().is_empty()).then(|| query.trim().to_string()),
        include_archived: tab == PaletteTab::All,
        archived_only: tab == PaletteTab::Archived,
        ..Default::default()
    }
}

/// Paging state for history search: hits accumulate across
/// cursor pages, duplicates (a thread updated mid-paging) drop.
#[derive(Debug, Default)]
pub struct HistorySearchState {
    /// Params of the current search (cursor advances).
    pub params: HistorySearchParams,
    /// Hit thread ids in display order.
    pub hit_ids: Vec<String>,
    /// Cursor for the next page.
    pub next_cursor: Option<String>,
    /// A page request is in flight.
    pub loading: bool,
}

impl HistorySearchState {
    /// Starts a fresh search; returns its effect.
    pub fn start(&mut self, params: HistorySearchParams) -> Option<Effect> {
        self.params = params;
        self.params.cursor = None;
        self.hit_ids.clear();
        self.next_cursor = None;
        self.loading = true;
        Some(effect(
            koko_protocol::projects::methods::THREADS_SEARCH,
            serde_json::to_value(&self.params).ok()?,
        ))
    }
    /// Folds one result page; returns newly added hit ids. A
    /// page arriving with no request in flight (duplicate or
    /// late answer the link did not already drop as stale) is
    /// ignored, so it cannot rewind the cursor.
    pub fn fold_page(
        &mut self,
        result: &koko_protocol::projects::HistorySearchResult,
    ) -> Vec<String> {
        if !self.loading {
            return Vec::new();
        }
        self.loading = false;
        self.next_cursor.clone_from(&result.next_cursor);
        let seen: HashSet<&str> = self.hit_ids.iter().map(String::as_str).collect();
        let mut added = Vec::new();
        for hit in &result.threads {
            if !seen.contains(hit.thread.id.as_str()) {
                added.push(hit.thread.id.clone());
            }
        }
        self.hit_ids.extend(added.iter().cloned());
        added
    }
    /// Next page effect, when a cursor remains and none loads.
    pub fn next_page(&mut self) -> Option<Effect> {
        if self.loading {
            return None;
        }
        self.params.cursor = Some(self.next_cursor.clone()?);
        self.loading = true;
        Some(effect(
            koko_protocol::projects::methods::THREADS_SEARCH,
            serde_json::to_value(&self.params).ok()?,
        ))
    }
    /// Records a failed page request: the cursor is kept, so
    /// [`Self::next_page`] can retry the same page.
    pub fn fail(&mut self) {
        self.loading = false;
    }
}

/// Paging state for find-in-thread.
///
/// Dedupe note (integration with PR #5): this is the canonical
/// find paging state. PR #5 adds `core/src/find.rs` for the
/// transcript find surface; at merge, that module should
/// re-export this type (or fold its UI fields around it) rather
/// than keep a second loaded/total/truncated triple that can
/// drift from the `threads.find` paging rules tested here.
#[derive(Debug, Default)]
pub struct FindState {
    /// Params of the current search (offset advances), when
    /// started through [`Self::start`]. Without them the state
    /// only counts pages folded through [`Self::fold`] and
    /// cannot issue the next page itself.
    pub params: Option<ThreadsFindParams>,
    /// Hits accumulated across pages, deduped on append (a
    /// match written between pages shifts offsets, so a page
    /// can repeat the tail of the previous one).
    pub hits: Vec<ThreadFindHit>,
    /// Raw hits fetched so far (before dedupe): the offset
    /// the next page must ask for.
    pub loaded: u32,
    /// Total matches, when the daemon counted.
    pub total: Option<u32>,
    /// More matches beyond the loaded page.
    pub truncated: bool,
    /// A page request is in flight.
    pub loading: bool,
    /// Offset of the page answer still expected; a page
    /// folded at any other offset is stale and drops.
    expect_offset: Option<u32>,
    /// The last page came back empty: offsets cannot advance
    /// past it, so paging stops even if the daemon still
    /// claims truncation.
    exhausted: bool,
}

impl FindState {
    /// Starts a fresh search; returns its effect. Previous
    /// hits clear only when the first page folds, so the
    /// count does not flicker while it loads.
    pub fn start(&mut self, params: ThreadsFindParams) -> Option<Effect> {
        let mut params = params;
        params.offset = None;
        self.params = Some(params);
        self.loading = true;
        // The new search has not proven more pages yet: a
        // failed first page must not offer a next page at the
        // previous search's offset under the new query.
        self.truncated = false;
        self.expect_offset = Some(0);
        self.exhausted = false;
        Some(effect(
            koko_protocol::projects::methods::THREADS_FIND,
            serde_json::to_value(self.params.as_ref()?).ok()?,
        ))
    }
    /// Folds one find page at `offset`; returns whether it
    /// was accepted. Offset 0 replaces, later offsets append
    /// with dedupe. A page whose offset is not the expected
    /// one (stale query, duplicate, out of order) drops
    /// whole — its hits never mix into this search.
    pub fn fold_page(&mut self, result: &ThreadsFindResult, offset: u32) -> bool {
        if self.params.is_some() && self.expect_offset != Some(offset) {
            return false;
        }
        self.loading = false;
        self.expect_offset = None;
        if offset == 0 {
            self.hits.clear();
        }
        let seen: HashSet<(i64, &str, u32)> = self
            .hits
            .iter()
            .map(|h| (h.seq, h.item_id.as_str(), h.offset))
            .collect();
        let fresh: Vec<ThreadFindHit> = result
            .hits
            .iter()
            .filter(|h| !seen.contains(&(h.seq, h.item_id.as_str(), h.offset)))
            .cloned()
            .collect();
        self.hits.extend(fresh);
        self.loaded = offset.saturating_add(u32::try_from(result.hits.len()).unwrap_or(u32::MAX));
        self.total = result.total;
        self.truncated = result.truncated;
        self.exhausted = result.hits.is_empty();
        true
    }
    /// Folds one find page; offset validation applies only
    /// to searches started through [`Self::start`] (the
    /// counting-only path for callers that page elsewhere).
    pub fn fold(&mut self, result: &ThreadsFindResult, offset: u32) {
        self.fold_page(result, offset);
    }
    /// Offset for the next page, when more exist.
    #[must_use]
    pub fn next_offset(&self) -> Option<u32> {
        let more =
            !self.exhausted && (self.truncated || self.total.is_some_and(|t| self.loaded < t));
        more.then_some(self.loaded)
    }
    /// Next page effect, when more matches exist, the search
    /// params are known, and no page is already in flight.
    pub fn next_page(&mut self) -> Option<Effect> {
        if self.loading {
            return None;
        }
        let offset = self.next_offset()?;
        let params = self.params.as_mut()?;
        params.offset = Some(offset);
        self.loading = true;
        self.expect_offset = Some(offset);
        Some(effect(
            koko_protocol::projects::methods::THREADS_FIND,
            serde_json::to_value(params).ok()?,
        ))
    }
    /// Records a failed page request: loaded hits and the
    /// next offset are kept, so [`Self::next_page`] retries
    /// the same page. A failed first page keeps the previous
    /// search's hits visible.
    pub fn fail(&mut self) {
        self.loading = false;
        self.expect_offset = None;
    }
    /// "3 of 900" style label source.
    #[must_use]
    pub fn count_label(&self) -> String {
        match self.total {
            Some(total) => format!("{} of {total}", self.loaded),
            None if self.truncated => format!("{}+", self.loaded),
            None => format!("{}", self.loaded),
        }
    }
}

/// Commits per `git.log` graph page.
pub const GIT_LOG_PAGE_LIMIT: u32 = 100;

/// Paging state for the `git.log` commit graph: commits
/// accumulate across offset pages, deduped by hash (a commit
/// landing between pages shifts offsets, so a page can repeat
/// the previous page's tail).
#[derive(Debug, Default)]
pub struct GitLogState {
    /// Params of the current graph (offset advances), when
    /// started through [`Self::start`]. Without them — e.g. a
    /// first page folded through the legacy replace path,
    /// whose query is unknown — no next page is issued,
    /// rather than fetching an unfiltered page into a
    /// searched graph.
    pub params: Option<GitLogParams>,
    /// Commits accumulated across pages, newest first.
    pub commits: Vec<GitLogEntry>,
    /// Current branch from the latest accepted page.
    pub branch: Option<String>,
    /// More commits exist beyond the loaded pages.
    pub has_more: bool,
    /// A page request is in flight.
    pub loading: bool,
    /// Raw commits fetched so far (before dedupe): the
    /// offset the next page must ask for.
    fetched: u32,
    /// Offset of the page answer still expected; a page
    /// folded at any other offset is stale and drops.
    expect_offset: Option<u32>,
}

impl GitLogState {
    /// Starts a fresh graph fetch (first page); returns its
    /// effect. Loaded commits clear only when the first page
    /// folds, so the graph does not blank while it loads.
    pub fn start(&mut self, params: GitLogParams) -> Option<Effect> {
        let mut params = params;
        params.offset = None;
        if params.limit.is_none() {
            params.limit = Some(GIT_LOG_PAGE_LIMIT);
        }
        self.params = Some(params);
        self.loading = true;
        // The new search has not proven more pages yet: a
        // failed first page must not offer a next page at the
        // previous graph's offset under the new query.
        self.has_more = false;
        self.expect_offset = Some(0);
        Some(effect(
            koko_protocol::projects::methods::GIT_LOG,
            serde_json::to_value(self.params.as_ref()?).ok()?,
        ))
    }
    /// Thread the current graph belongs to, when started.
    #[must_use]
    pub fn thread_id(&self) -> Option<&str> {
        self.params.as_ref().map(|p| p.thread_id.as_str())
    }
    /// Folds one graph page at `offset`; returns whether it
    /// was accepted. Offset 0 replaces, later offsets append
    /// with hash dedupe. A page whose offset is not the
    /// expected one (stale search, duplicate, out of order)
    /// drops whole.
    pub fn fold_page(&mut self, result: GitLogResult, offset: u32) -> bool {
        if self.params.is_none() || self.expect_offset != Some(offset) {
            return false;
        }
        self.loading = false;
        self.expect_offset = None;
        if offset == 0 {
            self.commits.clear();
        }
        let seen: HashSet<&str> = self.commits.iter().map(|c| c.hash.as_str()).collect();
        let fresh: Vec<GitLogEntry> = result
            .commits
            .iter()
            .filter(|c| !seen.contains(c.hash.as_str()))
            .cloned()
            .collect();
        self.commits.extend(fresh);
        self.fetched =
            offset.saturating_add(u32::try_from(result.commits.len()).unwrap_or(u32::MAX));
        self.branch = result.branch;
        // An empty page cannot advance the offset; paging
        // stops even if the daemon still claims more.
        self.has_more = result.has_more && !result.commits.is_empty();
        true
    }
    /// Next page effect, when the daemon said more exist, the
    /// graph params are known, and no page is in flight. The
    /// offset is the raw fetched count, not the deduped row
    /// count, so overlapped commits are not refetched.
    pub fn next_page(&mut self) -> Option<Effect> {
        if self.loading || !self.has_more {
            return None;
        }
        let params = self.params.as_mut()?;
        params.offset = Some(self.fetched);
        self.loading = true;
        self.expect_offset = Some(self.fetched);
        Some(effect(
            koko_protocol::projects::methods::GIT_LOG,
            serde_json::to_value(params).ok()?,
        ))
    }
    /// Records a failed page request: loaded commits and
    /// `has_more` are kept, so [`Self::next_page`] retries
    /// the same page.
    pub fn fail(&mut self) {
        self.loading = false;
        self.expect_offset = None;
    }
    /// The accumulated graph as one result, for the existing
    /// replace-shaped rendering path.
    #[must_use]
    pub fn result(&self) -> GitLogResult {
        GitLogResult {
            commits: self.commits.clone(),
            branch: self.branch.clone(),
            has_more: self.has_more,
        }
    }
}

// ---- commit graph ----

/// One commit-graph row with its lane geometry clamped to what
/// the daemon declared (a malformed lane never widens the UI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphRow {
    /// Full commit hash (row key).
    pub hash: String,
    /// Commit hash (short form for display).
    pub short_hash: String,
    /// Subject.
    pub subject: String,
    /// Author.
    pub author: String,
    /// Commit date as the daemon formats it.
    pub date: String,
    /// Ref labels.
    pub refs: Vec<String>,
    /// Own lane.
    pub lane: u32,
    /// Lanes to draw entering/through/leaving.
    pub incoming: Vec<u32>,
    /// Lanes passing through.
    pub through: Vec<u32>,
    /// Lanes leaving.
    pub outgoing: Vec<u32>,
    /// Total lanes (at least lane+1, at most 32 for display).
    pub lane_count: u32,
    /// HEAD commit.
    pub is_head: bool,
    /// Merge commit (2+ parents).
    pub is_merge: bool,
}

/// Most graph lanes the UI draws; beyond this rows still list.
pub const MAX_GRAPH_LANES: u32 = 32;

/// Maps daemon graph entries to display rows.
#[must_use]
pub fn graph_rows(entries: &[GitLogEntry]) -> Vec<GraphRow> {
    entries
        .iter()
        .map(|e| {
            // Declared lane count wins: a malformed own lane is
            // clamped into it, never widens the graph. A daemon
            // that declares no lanes (0) gets just the own lane.
            let declared = if e.lane_count == 0 {
                e.lane + 1
            } else {
                e.lane_count
            };
            let lane_count = declared.clamp(1, MAX_GRAPH_LANES);
            let clamp = |lanes: &[u32]| {
                let mut out: Vec<u32> = lanes.iter().copied().filter(|l| *l < lane_count).collect();
                out.sort_unstable();
                out.dedup();
                out
            };
            GraphRow {
                hash: e.hash.clone(),
                short_hash: e.hash.chars().take(8).collect(),
                subject: e.subject.clone(),
                author: e.author.clone(),
                date: e.date.clone(),
                refs: e.refs.clone(),
                lane: e.lane.min(lane_count - 1),
                incoming: clamp(&e.incoming),
                through: clamp(&e.through),
                outgoing: clamp(&e.outgoing),
                lane_count,
                is_head: e.is_head,
                is_merge: e.parents.len() > 1,
            }
        })
        .collect()
}

/// Monospace lane strip for one graph row: `●` on the commit's
/// own lane, `│` on every other lane the daemon says crosses
/// the row (incoming, through, or outgoing), blank elsewhere.
/// Branch/merge diagonals are not drawn — the strip shows lane
/// occupancy only, never invented geometry.
#[must_use]
pub fn graph_lane_glyphs(row: &GraphRow) -> String {
    let mut out = String::new();
    for lane in 0..row.lane_count {
        if lane > 0 {
            out.push(' ');
        }
        out.push(if lane == row.lane {
            '●'
        } else if row.incoming.contains(&lane)
            || row.through.contains(&lane)
            || row.outgoing.contains(&lane)
        {
            '│'
        } else {
            ' '
        });
    }
    out.trim_end().to_string()
}

// ---- schedules ----

/// Display status of a schedule, most-actionable first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleStatus {
    /// Repository entry retired; history only.
    Retired,
    /// Repository entry invalid.
    Invalid,
    /// Needs approval (repo or chat proposal) before it runs.
    NeedsApproval,
    /// Auto-paused with a reason.
    Paused,
    /// Disabled by the person.
    Off,
    /// Waiting (busy kept thread, moved thread...).
    Waiting,
    /// Enabled and scheduled.
    Active,
}

impl ScheduleStatus {
    /// Wire/UI label (`needs-approval`, ...).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Waiting => "waiting",
            Self::Paused => "paused",
            Self::Off => "off",
            Self::NeedsApproval => "needs-approval",
            Self::Invalid => "invalid",
            Self::Retired => "retired",
        }
    }
}

/// Derives display status. Approval gates beat enabled: an
/// unapproved shared/proposed schedule never runs.
#[must_use]
pub fn schedule_status(schedule: &Schedule) -> ScheduleStatus {
    if let Some(repo) = &schedule.repo {
        match repo.state() {
            ScheduleRepoState::Retired => return ScheduleStatus::Retired,
            ScheduleRepoState::Invalid => return ScheduleStatus::Invalid,
            ScheduleRepoState::Pending | ScheduleRepoState::Changed => {
                return ScheduleStatus::NeedsApproval;
            }
            ScheduleRepoState::Approved => {}
        }
    }
    if schedule.proposal.as_ref().is_some_and(|p| !p.approved()) {
        return ScheduleStatus::NeedsApproval;
    }
    if schedule.paused_reason.is_some() {
        return ScheduleStatus::Paused;
    }
    if !schedule.enabled {
        return ScheduleStatus::Off;
    }
    if schedule.waiting_reason.is_some() || schedule.moved_thread.is_some() {
        return ScheduleStatus::Waiting;
    }
    ScheduleStatus::Active
}

/// Schedules in list order: needs-approval and paused first
/// (they want a decision), then active by next run, waiting,
/// off, retired last. Name breaks ties.
pub fn sort_schedules(schedules: &mut [&Schedule]) {
    fn rank(s: &Schedule) -> u8 {
        match schedule_status(s) {
            ScheduleStatus::NeedsApproval | ScheduleStatus::Invalid => 0,
            ScheduleStatus::Paused => 1,
            ScheduleStatus::Active => 2,
            ScheduleStatus::Waiting => 3,
            ScheduleStatus::Off => 4,
            ScheduleStatus::Retired => 5,
        }
    }
    schedules.sort_by(|a, b| {
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.next_run_at.cmp(&b.next_run_at))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Human timing label ("Daily 09:00", "Mon Wed 08:30", ...).
#[must_use]
pub fn timing_label(timing: &ScheduleTiming) -> String {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    match timing {
        ScheduleTiming::Once { at } => format!("Once {at}"),
        ScheduleTiming::EveryHours { hours, .. } => {
            if *hours == 1 {
                "Every hour".to_string()
            } else {
                format!("Every {hours} hours")
            }
        }
        ScheduleTiming::AfterFinish { minutes } => {
            format!("{minutes} min after each run finishes")
        }
        ScheduleTiming::Daily { time } => format!("Daily {time}"),
        ScheduleTiming::Weekly { days, time } => {
            let names: Vec<&str> = days
                .iter()
                .filter_map(|d| DAYS.get(usize::from(*d)).copied())
                .collect();
            format!("{} {time}", names.join(" "))
        }
        ScheduleTiming::Cron { expr } => format!("Cron {expr}"),
        ScheduleTiming::Unknown => "Schedule".to_string(),
    }
}

/// Client-side draft checks the editor shows before saving.
/// The daemon remains the authority (preview validates timing).
#[must_use]
pub fn schedule_draft_problems(draft: &ScheduleDraft) -> Vec<String> {
    let mut problems = Vec::new();
    if draft.name.trim().is_empty() {
        problems.push("Give the schedule a name.".to_string());
    }
    if draft.prompt.trim().is_empty() && draft.script.as_deref().is_none_or(|s| s.trim().is_empty())
    {
        problems.push("Write the prompt each run sends.".to_string());
    }
    if draft.project_id.is_empty() {
        problems.push("Choose a project.".to_string());
    }
    match &draft.timing {
        ScheduleTiming::EveryHours { hours, .. } if *hours == 0 => {
            problems.push("Run at most once an hour.".to_string());
        }
        ScheduleTiming::AfterFinish { minutes } if *minutes == 0 => {
            problems.push("Wait at least a minute after each run.".to_string());
        }
        ScheduleTiming::Daily { time } if !valid_hhmm(time) => {
            problems.push("Use a 24-hour time like 09:00.".to_string());
        }
        ScheduleTiming::Weekly { days, time } => {
            if days.is_empty() || days.iter().any(|d| *d > 6) {
                problems.push("Choose at least one weekday.".to_string());
            }
            if !valid_hhmm(time) {
                problems.push("Use a 24-hour time like 09:00.".to_string());
            }
        }
        ScheduleTiming::Cron { expr } if expr.split_whitespace().count() != 5 => {
            problems.push("Cron needs five fields: minute hour day month weekday.".to_string());
        }
        ScheduleTiming::Unknown => {
            problems.push("This timing needs a newer app to edit.".to_string());
        }
        _ => {}
    }
    problems
}

fn valid_hhmm(time: &str) -> bool {
    let Some((h, m)) = time.split_once(':') else {
        return false;
    };
    h.len() == 2
        && m.len() == 2
        && h.parse::<u32>().is_ok_and(|h| h < 24)
        && m.parse::<u32>().is_ok_and(|m| m < 60)
}

/// A starter template the editor offers (0.2.5 #665). Applying
/// one only fills the draft; nothing is created until save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleTemplate {
    /// Template name.
    pub name: &'static str,
    /// Prompt it fills.
    pub prompt: &'static str,
    /// Timing it fills.
    pub timing: ScheduleTiming,
}

/// Built-in starter templates.
#[must_use]
pub fn schedule_templates() -> Vec<ScheduleTemplate> {
    vec![
        ScheduleTemplate {
            name: "Morning check",
            prompt: "Check the project: failing tests, open TODOs, and anything that changed since yesterday. Summarize briefly.",
            timing: ScheduleTiming::Daily {
                time: "09:00".to_string(),
            },
        },
        ScheduleTemplate {
            name: "Weekly review",
            prompt: "Review this week's changes in the project and summarize what landed, what is risky, and what to do next.",
            timing: ScheduleTiming::Weekly {
                days: vec![1],
                time: "09:00".to_string(),
            },
        },
        ScheduleTemplate {
            name: "Hourly watch",
            prompt: "Check whether anything in the project needs attention right now. Only report real problems.",
            timing: ScheduleTiming::AfterFinish { minutes: 60 },
        },
    ]
}

// ---- notes / tasks ----

/// Notes for the pinned gallery + list: pinned first, then most
/// recently updated; soft-deleted only when asked.
pub fn sort_notes(notes: &mut Vec<&NoteSummary>, include_deleted: bool) {
    notes.retain(|n| include_deleted || n.deleted_at.is_none());
    notes.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Notes of one scope (and project, for project scope).
#[must_use]
pub fn notes_in_scope<'a>(
    notes: &'a [NoteSummary],
    scope: NoteScope,
    project_id: Option<&str>,
) -> Vec<&'a NoteSummary> {
    notes
        .iter()
        .filter(|n| {
            n.scope == scope
                && n.deleted_at.is_none()
                && (scope != NoteScope::Project || n.project_id.as_deref() == project_id)
        })
        .collect()
}

/// Checklist label ("2/5"), empty when the note has no checklist.
#[must_use]
pub fn checklist_label(note: &NoteSummary) -> String {
    if note.checklist.total == 0 {
        String::new()
    } else {
        format!("{}/{}", note.checklist.done, note.checklist.total)
    }
}

/// Board columns in display order.
pub const TASK_COLUMNS: [TaskStatus; 6] = [
    TaskStatus::Inbox,
    TaskStatus::Todo,
    TaskStatus::Running,
    TaskStatus::NeedsReview,
    TaskStatus::Done,
    TaskStatus::Canceled,
];

/// Tasks of one column, by rank then key.
#[must_use]
pub fn tasks_in_column(tasks: &[TaskItem], status: TaskStatus) -> Vec<&TaskItem> {
    let mut out: Vec<&TaskItem> = tasks.iter().filter(|t| t.status == status).collect();
    out.sort_by(|a, b| {
        a.rank
            .partial_cmp(&b.rank)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.key.cmp(&b.key))
    });
    out
}

/// Whether a task has a live run.
#[must_use]
pub fn task_is_live(task: &TaskItem) -> bool {
    task.runs.iter().any(|r| r.state.is_live())
}

// ---- folded state ----

/// M8 state the shell folds daemon payloads into.
#[derive(Debug, Default)]
pub struct ProjectsState {
    /// Full project rows (replace on list/changed).
    pub projects: Vec<ProjectDetail>,
    /// Organization overlay by thread id.
    pub org: HashMap<String, ThreadOrg>,
    /// Schedules by id.
    pub schedules: Vec<Schedule>,
    /// Notes by id (summaries).
    pub notes: Vec<NoteSummary>,
    /// Tasks.
    pub tasks: Vec<TaskItem>,
    /// Last schedules.changed attention wording.
    pub schedule_attention: Option<String>,
    /// Accumulated `git.log` graph and the thread it belongs
    /// to (all pages folded so far, not just the last one).
    pub git_log: Option<(String, GitLogResult)>,
    /// `git.log` paging state behind `git_log`.
    pub git_log_paging: GitLogState,
}

impl ProjectsState {
    /// Folds `projects.list` / `projects.changed` (replace).
    pub fn fold_projects(&mut self, projects: Vec<ProjectDetail>) {
        self.projects = projects;
    }
    /// Begins a `git.log` graph fetch: records the params
    /// (thread, query, limit) paging needs and returns the
    /// first-page effect. The previous graph stays visible
    /// until the first page folds.
    pub fn begin_git_log(&mut self, params: GitLogParams) -> Option<Effect> {
        self.git_log_paging.start(params)
    }
    /// Folds a `git.log` first page for one thread (replace).
    /// When the fetch began through [`Self::begin_git_log`]
    /// for the same thread, this also seeds paging, so
    /// [`Self::git_log_next_page`] can continue the same
    /// search; without recorded params the query is unknown
    /// and no next page is offered.
    pub fn fold_git_log(&mut self, thread_id: String, result: GitLogResult) {
        if self.git_log_paging.thread_id() == Some(thread_id.as_str())
            && self.git_log_paging.fold_page(result.clone(), 0)
        {
            self.git_log = Some((thread_id, self.git_log_paging.result()));
            return;
        }
        self.git_log_paging = GitLogState::default();
        self.git_log = Some((thread_id, result));
    }
    /// Folds a `git.log` page at `offset` (0 replaces, later
    /// offsets append deduped). Returns whether it was
    /// accepted; stale pages (wrong thread, unexpected
    /// offset) drop and leave the graph untouched.
    pub fn fold_git_log_page(
        &mut self,
        thread_id: String,
        offset: u32,
        result: GitLogResult,
    ) -> bool {
        if self.git_log_paging.thread_id() != Some(thread_id.as_str())
            || !self.git_log_paging.fold_page(result, offset)
        {
            return false;
        }
        self.git_log = Some((thread_id, self.git_log_paging.result()));
        true
    }
    /// Next `git.log` page effect, when more commits exist
    /// and no page is in flight.
    pub fn git_log_next_page(&mut self) -> Option<Effect> {
        self.git_log_paging.next_page()
    }
    /// Records a failed `git.log` page request so the same
    /// page can be retried.
    pub fn git_log_page_failed(&mut self) {
        self.git_log_paging.fail();
    }
    /// Folds one thread payload's organization fields.
    pub fn fold_thread_org(&mut self, org: ThreadOrg) {
        if !org.id.is_empty() {
            self.org.insert(org.id.clone(), org);
        }
    }
    /// Folds `schedules.list` (replace).
    pub fn fold_schedules(&mut self, schedules: Vec<Schedule>) {
        self.schedules = schedules;
    }
    /// Folds one `schedules.changed` notification (upsert/delete).
    pub fn fold_schedule_changed(&mut self, note: SchedulesChangedNotification) {
        if let Some(id) = &note.deleted_id {
            self.schedules.retain(|s| &s.id != id);
        }
        if let Some(schedule) = note.schedule {
            match self.schedules.iter_mut().find(|s| s.id == schedule.id) {
                Some(slot) => *slot = schedule,
                None => self.schedules.push(schedule),
            }
        }
        if note.attention.is_some() {
            self.schedule_attention = note.attention;
        }
    }
    /// Folds `notes.list` (replace).
    pub fn fold_notes(&mut self, notes: Vec<NoteSummary>) {
        self.notes = notes;
    }
    /// Folds one `notes.changed` notification (upsert/purge).
    pub fn fold_note_changed(&mut self, note: NotesChangedNotification) {
        if let Some(id) = &note.purged_id {
            self.notes.retain(|n| &n.id != id);
        }
        if let Some(summary) = note.note {
            match self.notes.iter_mut().find(|n| n.id == summary.id) {
                Some(slot) => *slot = summary,
                None => self.notes.push(summary),
            }
        }
    }
    /// Folds `tasks.items.list` (replace).
    pub fn fold_tasks(&mut self, tasks: Vec<TaskItem>) {
        self.tasks = tasks;
    }
    /// Folds one `tasks.items.changed` notification.
    pub fn fold_task_changed(&mut self, note: TaskItemsChangedNotification) {
        if let Some(id) = &note.deleted_id {
            self.tasks.retain(|t| &t.id != id);
        }
        if let Some(task) = note.task {
            match self.tasks.iter_mut().find(|t| t.id == task.id) {
                Some(slot) => *slot = task,
                None => self.tasks.push(task),
            }
        }
    }
}

// ---- mountable rows: projects / schedules / search ----
//
// Flat, render-ready rows for the surfaces the rail already
// switches to (schedules) and the palette already renders
// (search). The data crate maps these 1:1 to Contract shapes;
// nothing here needs a socket or a clock beyond `now_ms` where
// a label is relative. Until typed link events fold schedules /
// history pages into `ProjectsState`, these builders are fed
// from state the shell already holds — they never invent rows.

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
        .filter(|p| !is_free_chat_project(&p.id))
        .map(|p| {
            let mut thread_count = 0;
            let mut attention_count = 0;
            for t in threads.iter().filter(|t| {
                t.project_id == p.id && t.status != ThreadStatus::Archived && !t.is_child()
            }) {
                thread_count += 1;
                if activity_group(
                    t,
                    org.get(&t.id),
                    activity.get(&t.id),
                    if unread.contains(&t.id) {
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
    let names: HashMap<&str, &str> = state
        .projects
        .iter()
        .map(|p| (p.id.as_str(), p.name.as_str()))
        .collect();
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
                    .get(s.project_id.as_str())
                    .copied()
                    .unwrap_or_default()
                    .to_string(),
                status,
                timing: timing_label(&s.timing),
                time_zone: s.time_zone.clone(),
                enabled: s.enabled,
                next_run_at: s.next_run_at.clone(),
                reason: s.paused_reason.clone().or_else(|| s.waiting_reason.clone()),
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
    let names: HashMap<&str, &str> = projects
        .iter()
        .map(|p| (p.id.as_str(), p.name.as_str()))
        .collect();
    hits.iter()
        .enumerate()
        .map(|(index, hit)| {
            let t = &hit.thread;
            SearchRow {
                id: t.id.clone(),
                title: if t.title.is_empty() {
                    "Untitled".to_string()
                } else {
                    t.title.clone()
                },
                project_id: t.project_id.clone(),
                project_name: if is_free_chat_project(&t.project_id) {
                    String::new()
                } else {
                    names
                        .get(t.project_id.as_str())
                        .copied()
                        .unwrap_or_default()
                        .to_string()
                },
                provider_kind: t.provider.kind.clone(),
                snippet: hit.snippet.clone(),
                matched_at: hit.matched_at.clone(),
                updated_at: t.updated_at.clone(),
                archived: t.status == ThreadStatus::Archived,
                tags: org.get(&t.id).map_or_default(|o| o.tags.clone()),
                selected: index == selected,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use koko_protocol::model::ProviderInstance;
    use koko_protocol::projects::{
        ProjectMember, ProjectRoot, ScheduleMachine, ScheduleMissed, ScheduleThreadPolicy,
    };

    fn thread(id: &str, project: &str, updated: &str) -> ThreadSummary {
        ThreadSummary {
            id: id.to_string(),
            project_id: project.to_string(),
            title: format!("Thread {id}"),
            provider: ProviderInstance {
                kind: "codex".to_string(),
                instance: "default".to_string(),
            },
            model: None,
            effort: None,
            permission_mode: koko_protocol::composer::PermissionMode::Supervised,
            cwd: String::new(),
            worktree: None,
            provider_session_id: None,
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
        }
    }

    fn project(id: &str, name: &str) -> ProjectDetail {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": name, "path": format!("/{id}"), "is_git": true
        }))
        .unwrap()
    }

    #[test]
    fn activity_groups_snooze_settle_and_stable_working() {
        let now = parse_rfc3339_ms("2026-12-19T12:00:00Z").unwrap();
        let projects = vec![project("p1", "Alpha")];
        let mut waiting = thread("t-wait", "p1", "2026-12-19T11:00:00Z");
        waiting.status = ThreadStatus::AwaitingApproval;
        let mut run_a = thread("t-run-a", "p1", "2026-12-19T10:00:00Z");
        run_a.status = ThreadStatus::Running;
        let mut run_b = thread("t-run-b", "p1", "2026-12-19T11:30:00Z");
        run_b.status = ThreadStatus::Running;
        let mut snoozed = thread("t-snooze", "p1", "2026-12-19T11:45:00Z");
        snoozed.status = ThreadStatus::Running;
        let mut settled = thread("t-old", "p1", "2026-12-01T00:00:00Z");
        settled.older_at = Some("2026-12-10T00:00:00Z".to_string());
        let recent = thread("t-recent", "p1", "2026-12-19T09:00:00Z");
        // Daemon order: run_a before run_b despite run_b newer.
        let threads = vec![waiting, run_a, run_b, snoozed, settled, recent];
        let mut org = HashMap::new();
        org.insert(
            "t-snooze".to_string(),
            ThreadOrg {
                id: "t-snooze".to_string(),
                snoozed_until: Some("2026-12-20T09:00:00Z".to_string()),
                ..Default::default()
            },
        );
        let (activity, unread) = (HashMap::new(), HashSet::new());
        let rows = build_activity_rows(&ActivityInput {
            projects: &projects,
            threads: &threads,
            org: &org,
            activity: &activity,
            selected_id: None,
            unread: &unread,
            tag: None,
            now_ms: now,
        });
        let labels: Vec<String> = rows
            .iter()
            .map(|r| match r {
                ActivityRow::Group { group, .. } => group.label().to_string(),
                ActivityRow::Thread { id, .. } => id.clone(),
            })
            .collect();
        assert_eq!(
            labels,
            [
                "Needs attention",
                "t-wait",
                "Working",
                "t-run-a",
                "t-run-b",
                "Recent",
                "t-recent",
                "Snoozed",
                "t-snooze",
                "Settled",
                "t-old",
            ]
        );
        // Past-deadline snooze has woken.
        let mut woke = org["t-snooze"].clone();
        woke.snoozed_until = Some("2026-12-19T11:00:00Z".to_string());
        assert!(!is_snoozed(Some(&woke), now));
    }

    #[test]
    fn settle_refusals_and_org_effects() {
        let mut t = thread("t1", "p1", "2026-12-19T00:00:00Z");
        assert!(settle_refusal(&t, None).is_ok());
        t.status = ThreadStatus::Running;
        assert_eq!(settle_refusal(&t, None), Err(SettleRefusal::Running));
        t.status = ThreadStatus::Idle;
        t.coordinator_project_id = Some("p1".to_string());
        assert_eq!(settle_refusal(&t, None), Err(SettleRefusal::Coordinator));

        let settle = org_effect("t1", OrgAction::Settle, None).unwrap();
        assert_eq!(settle.method, "threads.update");
        assert_eq!(settle.params["settle"], true);
        let wake = org_effect("t1", OrgAction::Wake, None).unwrap();
        assert_eq!(wake.params["snoozed_until"], Value::Null);
        assert_eq!(wake.params["snooze_indefinitely"], false);
        let tags = org_effect(
            "t1",
            OrgAction::SetTags(vec![" Urgent ".to_string(), "urgent".to_string()]),
            None,
        )
        .unwrap();
        assert_eq!(tags.params["tags"], serde_json::json!(["Urgent"]));
        assert!(org_effect("t1", OrgAction::SnoozeUntil, None).is_none());
    }

    #[test]
    fn multi_folder_listing_and_draft_problems() {
        let mut p = project("p1", "Group");
        p.kind = ProjectKind::Group;
        p.members = vec![
            ProjectMember {
                path: ".".to_string(),
                name: "Group".to_string(),
                status: MemberStatus::Ok,
            },
            ProjectMember {
                path: "api".to_string(),
                name: "api".to_string(),
                status: MemberStatus::Ok,
            },
        ];
        p.roots = vec![ProjectRoot {
            id: "r1".to_string(),
            alias: "docs".to_string(),
            path: "/docs".to_string(),
            is_git: false,
            git_top_level: None,
            access: RootAccess::ReadOnly,
            status: MemberStatus::Ok,
        }];
        let folders = project_folders(&p);
        assert_eq!(folders.len(), 3);
        assert_eq!(folders[1].path, "/p1/api");
        assert_eq!(folders[2].kind, FolderKind::Root);
        // Narrowing: project grant caps thread access; removed
        // root falls to read-only.
        assert_eq!(
            effective_root_access(RootAccess::ReadWrite, &p, "r1"),
            RootAccess::ReadOnly
        );
        assert_eq!(
            effective_root_access(RootAccess::ReadWrite, &p, "gone"),
            RootAccess::ReadOnly
        );

        let drafts = vec![
            RootDraft {
                id: None,
                path: "/a".to_string(),
                alias: Some("Docs".to_string()),
                access: RootAccess::ReadOnly,
            },
            RootDraft {
                id: None,
                path: "relative".to_string(),
                alias: Some("docs".to_string()),
                access: RootAccess::ReadOnly,
            },
        ];
        let kinds: Vec<RootProblemKind> = root_draft_problems(&drafts)
            .into_iter()
            .map(|(_, p)| p.kind)
            .collect();
        assert!(kinds.contains(&RootProblemKind::AliasTaken));
        assert!(kinds.contains(&RootProblemKind::NotAbsolute));
    }

    #[test]
    fn group_from_scan_needs_new_folder_and_two_members() {
        let scan: ProjectsScanReposResult = serde_json::from_value(serde_json::json!({
            "path": "/home/u/group", "name": "group", "is_git": false,
            "candidates": [
                {"path": "web", "name": "web"},
                {"path": "api", "name": "api"},
                {"path": "api/vendor", "name": "vendor", "submodule_of": "api"}
            ]
        }))
        .unwrap();
        assert!(scan_can_create_group(&scan));
        // Scan order wins (primary first); submodules and stale
        // selections never become members.
        let selected = vec![
            "api".to_string(),
            "api/vendor".to_string(),
            "gone".to_string(),
            "web".to_string(),
        ];
        let params = group_add_params(&scan, &selected).unwrap();
        assert_eq!(params.path, "/home/u/group");
        assert_eq!(params.kind, Some(ProjectKind::Group));
        assert_eq!(params.members, Some(vec!["web".into(), "api".into()]));
        // Fewer than two members cannot create a group.
        assert!(group_add_params(&scan, &["web".to_string()]).is_none());
        // An existing project folder cannot be converted: the
        // wire has no kind change for it.
        let mut existing = scan.clone();
        existing.existing_project_id = Some("p1".to_string());
        assert!(!scan_can_create_group(&existing));
        assert!(group_add_params(&existing, &selected).is_none());
    }

    #[test]
    fn palette_tabs_and_history_paging_dedupe() {
        assert!(palette_params(PaletteTab::Archived, " x ").archived_only);
        assert!(palette_params(PaletteTab::All, "").include_archived);
        assert!(!palette_params(PaletteTab::Active, "").include_archived);

        let mut state = HistorySearchState::default();
        let first = state.start(palette_params(PaletteTab::All, "bug")).unwrap();
        assert_eq!(first.method, "threads.search");
        let page =
            |ids: &[&str], cursor: Option<&str>| koko_protocol::projects::HistorySearchResult {
                threads: ids
                    .iter()
                    .map(|id| koko_protocol::model::ThreadSearchHit {
                        thread: thread(id, "p1", "2026-12-19T00:00:00Z"),
                        snippet: None,
                        matched_at: None,
                    })
                    .collect(),
                next_cursor: cursor.map(str::to_string),
            };
        assert_eq!(state.fold_page(&page(&["a", "b"], Some("c1"))), ["a", "b"]);
        let next = state.next_page().unwrap();
        assert_eq!(next.params["cursor"], "c1");
        assert!(state.next_page().is_none(), "one page in flight");
        assert_eq!(state.fold_page(&page(&["b", "c"], None)), ["c"]);
        assert!(state.next_page().is_none(), "no cursor, no page");
    }

    #[test]
    fn git_log_paging_appends_dedupes_and_drops_stale() {
        let page = |hashes: &[&str], has_more: bool| GitLogResult {
            commits: hashes
                .iter()
                .map(|h| GitLogEntry {
                    hash: (*h).to_string(),
                    ..GitLogEntry::default()
                })
                .collect(),
            branch: Some("main".to_string()),
            has_more,
        };
        let mut state = ProjectsState::default();
        // No recorded params: a legacy first page offers no
        // next page rather than fetching the wrong query.
        state.fold_git_log("t1".to_string(), page(&["a", "b"], true));
        assert!(state.git_log_next_page().is_none());

        let first = state
            .begin_git_log(GitLogParams {
                thread_id: "t1".to_string(),
                limit: Some(2),
                offset: None,
                all_branches: true,
                query: Some("fix".to_string()),
            })
            .unwrap();
        assert_eq!(first.method, "git.log");
        assert!(first.params.get("offset").is_none());
        assert!(state.git_log_next_page().is_none(), "page in flight");
        // Legacy first-page fold seeds paging for the same
        // thread; the graph keeps the query for page two.
        state.fold_git_log("t1".to_string(), page(&["a", "b"], true));
        let next = state.git_log_next_page().unwrap();
        assert_eq!(next.params["offset"], 2);
        assert_eq!(next.params["query"], "fix");
        assert!(state.git_log_next_page().is_none(), "one page in flight");
        // A commit landed between pages: offset shifted, the
        // page repeats "b"; dedupe keeps one copy, and the
        // next offset advances by the raw page size.
        assert!(state.fold_git_log_page("t1".to_string(), 2, page(&["b", "c"], true)));
        let hashes: Vec<&str> = state
            .git_log
            .as_ref()
            .unwrap()
            .1
            .commits
            .iter()
            .map(|c| c.hash.as_str())
            .collect();
        assert_eq!(hashes, ["a", "b", "c"]);
        // Stale pages drop: wrong offset, wrong thread.
        assert!(!state.fold_git_log_page("t1".to_string(), 2, page(&["x"], true)));
        assert!(!state.fold_git_log_page("t2".to_string(), 4, page(&["x"], true)));
        // Failure keeps has_more so the same page retries.
        let retry = state.git_log_next_page().unwrap();
        assert_eq!(retry.params["offset"], 4);
        state.git_log_page_failed();
        assert_eq!(state.git_log_next_page().unwrap().params["offset"], 4);
        // Last page: has_more clears, no further page.
        assert!(state.fold_git_log_page("t1".to_string(), 4, page(&["d"], false)));
        assert!(state.git_log_next_page().is_none());
        assert!(!state.git_log.as_ref().unwrap().1.has_more);
        // Empty page claiming more stops paging (no spin).
        let mut graph = GitLogState::default();
        graph
            .start(GitLogParams {
                thread_id: "t1".to_string(),
                limit: None,
                offset: None,
                all_branches: false,
                query: None,
            })
            .unwrap();
        assert!(graph.fold_page(page(&[], true), 0));
        assert!(graph.next_page().is_none());
        // A restarted search clears has_more until its first
        // page folds: failing that page offers no next page at
        // the previous graph's offset under the new query.
        assert!(!graph.fold_page(page(&["a"], true), 0));
        graph
            .start(GitLogParams {
                thread_id: "t1".to_string(),
                limit: None,
                offset: None,
                all_branches: false,
                query: Some("new".to_string()),
            })
            .unwrap();
        assert!(graph.fold_page(page(&["a", "b"], true), 0));
        assert!(graph.has_more);
        graph
            .start(GitLogParams {
                thread_id: "t1".to_string(),
                limit: None,
                offset: None,
                all_branches: false,
                query: Some("other".to_string()),
            })
            .unwrap();
        assert!(!graph.has_more);
        graph.fail();
        assert!(graph.next_page().is_none());
    }

    #[test]
    fn find_paging_appends_dedupes_and_drops_stale() {
        let hit = |seq: i64| {
            serde_json::json!({"seq": seq, "part": "message",
                "item_id": format!("m{seq}"), "offset": 0, "length": 1,
                "snippet": "x"})
        };
        let page = |seqs: &[i64], truncated: bool| -> ThreadsFindResult {
            serde_json::from_value(serde_json::json!({
                "hits": seqs.iter().map(|s| hit(*s)).collect::<Vec<_>>(),
                "truncated": truncated, "total": 5, "through_seq": 9
            }))
            .unwrap()
        };
        let mut find = FindState::default();
        assert!(find.next_page().is_none(), "no search started");
        let first = find
            .start(ThreadsFindParams {
                thread_id: "t1".to_string(),
                query: "x".to_string(),
                case_sensitive: None,
                limit: Some(2),
                offset: None,
                from_at: None,
                to_at: None,
            })
            .unwrap();
        assert_eq!(first.method, "threads.find");
        assert!(first.params.get("offset").is_none());
        assert!(find.fold_page(&page(&[1, 2], true), 0));
        let next = find.next_page().unwrap();
        assert_eq!(next.params["offset"], 2);
        assert_eq!(next.params["query"], "x");
        assert!(find.next_page().is_none(), "one page in flight");
        // Offset shift repeats hit 2; dedupe on append.
        assert!(find.fold_page(&page(&[2, 3], true), 2));
        let seqs: Vec<i64> = find.hits.iter().map(|h| h.seq).collect();
        assert_eq!(seqs, [1, 2, 3]);
        assert_eq!(find.loaded, 4, "raw count drives the offset");
        // Duplicate/stale page at an old offset drops whole.
        assert!(!find.fold_page(&page(&[4, 5], false), 2));
        assert_eq!(find.hits.len(), 3);
        // Failure retries the same offset.
        find.next_page().unwrap();
        find.fail();
        assert_eq!(find.next_page().unwrap().params["offset"], 4);
        assert!(find.fold_page(&page(&[5], false), 4));
        assert!(find.next_page().is_none(), "total reached");
        // A restarted search expects offset 0 again; a late
        // page from the old search drops.
        find.start(ThreadsFindParams {
            thread_id: "t1".to_string(),
            query: "y".to_string(),
            case_sensitive: None,
            limit: Some(2),
            offset: None,
            from_at: None,
            to_at: None,
        })
        .unwrap();
        assert!(!find.fold_page(&page(&[7], false), 4));
        assert!(find.fold_page(&page(&[7], false), 0));
        assert_eq!(find.hits.len(), 1, "first page replaces");
    }

    #[test]
    fn history_paging_ignores_late_page_and_retries_after_failure() {
        let mut state = HistorySearchState::default();
        state.start(palette_params(PaletteTab::All, "bug")).unwrap();
        let page =
            |ids: &[&str], cursor: Option<&str>| koko_protocol::projects::HistorySearchResult {
                threads: ids
                    .iter()
                    .map(|id| koko_protocol::model::ThreadSearchHit {
                        thread: thread(id, "p1", "2026-12-19T00:00:00Z"),
                        snippet: None,
                        matched_at: None,
                    })
                    .collect(),
                next_cursor: cursor.map(str::to_string),
            };
        assert_eq!(state.fold_page(&page(&["a"], Some("c1"))), ["a"]);
        // Duplicate answer with nothing in flight: cursor and
        // hits do not rewind.
        assert_eq!(
            state.fold_page(&page(&["z"], Some("c0"))),
            Vec::<String>::new()
        );
        assert_eq!(state.next_cursor.as_deref(), Some("c1"));
        // Failed page keeps the cursor for retry.
        state.next_page().unwrap();
        state.fail();
        assert_eq!(state.next_page().unwrap().params["cursor"], "c1");
        assert_eq!(state.fold_page(&page(&["a", "b"], None)), ["b"]);
        assert!(state.next_page().is_none());
    }

    #[test]
    fn find_paging_and_graph_clamps() {
        let mut find = FindState::default();
        let hit = |seq: i64| {
            serde_json::json!({"seq": seq, "part": "message",
                "item_id": format!("m{seq}"), "offset": 0, "length": 1,
                "snippet": "x"})
        };
        let result: ThreadsFindResult = serde_json::from_value(serde_json::json!({
            "hits": [hit(1), hit(2)], "truncated": true, "total": 900,
            "through_seq": 1
        }))
        .unwrap();
        find.fold(&result, 498);
        assert_eq!(find.next_offset(), Some(500));
        assert_eq!(find.count_label(), "500 of 900");
        // An empty page cannot advance the offset: paging
        // stops instead of refetching it forever.
        let empty: ThreadsFindResult = serde_json::from_value(serde_json::json!({
            "hits": [], "truncated": true, "total": 900, "through_seq": 1
        }))
        .unwrap();
        find.fold(&empty, 500);
        assert_eq!(find.next_offset(), None);

        let entries: Vec<GitLogEntry> = serde_json::from_value(serde_json::json!([
            {"hash": "abcdef012345", "subject": "merge", "author": "Ada",
             "date": "2026-12-19", "parents": ["a", "b"],
             "lane": 99, "incoming": [0, 99], "lane_count": 2, "is_head": true},
            {"hash": "1234567890ab", "subject": "side", "lane": 1,
             "through": [0], "lane_count": 3}
        ]))
        .unwrap();
        let rows = graph_rows(&entries);
        assert_eq!(rows[0].hash, "abcdef012345");
        assert_eq!(rows[0].short_hash, "abcdef01");
        assert_eq!(rows[0].date, "2026-12-19");
        assert!(rows[0].is_merge && rows[0].is_head);
        assert_eq!(rows[0].lane_count, 2, "malformed lane must not widen");
        assert!(rows[0].lane < rows[0].lane_count);
        assert_eq!(rows[0].incoming, [0]);
        // Lane strip: own lane dotted, crossing lanes ruled,
        // untouched lanes blank (trailing blanks trimmed).
        assert_eq!(graph_lane_glyphs(&rows[0]), "│ ●");
        assert_eq!(graph_lane_glyphs(&rows[1]), "│ ●");
        let solo = graph_rows(&[GitLogEntry {
            hash: "abc".to_string(),
            ..GitLogEntry::default()
        }]);
        assert_eq!(graph_lane_glyphs(&solo[0]), "●");
    }

    fn schedule(id: &str, name: &str) -> Schedule {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": name, "prompt": "p", "project_id": "p1",
            "provider": {"kind": "codex", "instance": "default"},
            "machine": {"kind": "home"},
            "timing": {"kind": "daily", "time": "09:00"},
            "enabled": true, "next_run_at": "2026-12-20T09:00:00Z"
        }))
        .unwrap()
    }

    #[test]
    fn schedule_status_order_labels_and_draft_checks() {
        let active = schedule("s1", "Active");
        let mut paused = schedule("s2", "Paused");
        paused.paused_reason = Some("permission blocks".to_string());
        let mut repo = schedule("s3", "Shared");
        repo.repo = Some(koko_protocol::projects::ScheduleRepoSource {
            key: "k".to_string(),
            content_hash: "h".to_string(),
            approved_hash: None,
            retired_at: None,
            problem: None,
        });
        let mut off = schedule("s4", "Off");
        off.enabled = false;
        assert_eq!(schedule_status(&repo), ScheduleStatus::NeedsApproval);
        let all = [active, paused, repo, off];
        let mut refs: Vec<&Schedule> = all.iter().collect();
        sort_schedules(&mut refs);
        let ids: Vec<&str> = refs.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["s3", "s2", "s1", "s4"]);

        assert_eq!(
            timing_label(&ScheduleTiming::Weekly {
                days: vec![1, 3],
                time: "08:30".to_string()
            }),
            "Mon Wed 08:30"
        );
        let draft = ScheduleDraft {
            name: String::new(),
            prompt: String::new(),
            pre_run_check: None,
            script: None,
            project_id: String::new(),
            provider: ProviderInstance::default(),
            model: None,
            effort: None,
            permission_mode: None,
            machine: ScheduleMachine::Home,
            timing: ScheduleTiming::Weekly {
                days: vec![],
                time: "25:00".to_string(),
            },
            time_zone: String::new(),
            thread_policy: ScheduleThreadPolicy::NewEach,
            delivery: koko_protocol::projects::ScheduleDelivery::Queue,
            missed: ScheduleMissed::RunOnce,
            enabled: true,
        };
        assert_eq!(schedule_draft_problems(&draft).len(), 5);
        assert_eq!(schedule_templates().len(), 3);
    }

    #[test]
    fn notes_tasks_sorting_and_state_folds() {
        let note = |id: &str, pinned: bool, updated: &str| -> NoteSummary {
            serde_json::from_value(serde_json::json!({
                "id": id, "scope": "global", "title": id, "preview": "",
                "pinned": pinned, "updated_at": updated
            }))
            .unwrap()
        };
        let notes = [
            note("n1", false, "2026-12-19T00:00:00Z"),
            note("n2", true, "2026-12-01T00:00:00Z"),
        ];
        let mut refs: Vec<&NoteSummary> = notes.iter().collect();
        sort_notes(&mut refs, false);
        assert_eq!(refs[0].id, "n2", "pinned gallery first");

        let mut state = ProjectsState::default();
        state.fold_schedules(vec![schedule("s1", "One")]);
        state.fold_schedule_changed(SchedulesChangedNotification {
            schedule: Some(schedule("s1", "Renamed")),
            deleted_id: None,
            attention: Some("paused".to_string()),
        });
        assert_eq!(state.schedules.len(), 1);
        assert_eq!(state.schedules[0].name, "Renamed");
        state.fold_schedule_changed(SchedulesChangedNotification {
            schedule: None,
            deleted_id: Some("s1".to_string()),
            attention: None,
        });
        assert_eq!(state.schedules.len(), 0);

        let task: TaskItem = serde_json::from_value(serde_json::json!({
            "id": "k1", "key": "ADE-1", "scope": "global", "title": "Do",
            "status": "todo", "rank": 2.0
        }))
        .unwrap();
        state.fold_tasks(vec![task]);
        assert_eq!(tasks_in_column(&state.tasks, TaskStatus::Todo).len(), 1);
        assert!(!task_is_live(&state.tasks[0]));
    }

    #[test]
    fn empty_projects_and_tag_counts() {
        let projects = vec![project("p1", "Alpha"), project("p2", "Beta")];
        let threads = vec![thread("t1", "p1", "2026-12-19T00:00:00Z")];
        assert_eq!(
            empty_project_ids(&projects, &threads),
            HashSet::from(["p2".to_string()])
        );

        let mut org = HashMap::new();
        org.insert(
            "t1".to_string(),
            ThreadOrg {
                tags: vec!["Urgent".to_string(), "bug".to_string()],
                ..Default::default()
            },
        );
        org.insert(
            "t2".to_string(),
            ThreadOrg {
                tags: vec!["urgent".to_string()],
                ..Default::default()
            },
        );
        assert_eq!(tag_counts(&org)[0], ("Urgent".to_string(), 2));
    }

    #[test]
    fn mountable_project_schedule_search_rows() {
        let now = parse_rfc3339_ms("2026-12-19T12:00:00Z").unwrap();
        let projects = vec![project("p1", "Alpha"), project("p2", "Beta")];
        let mut waiting = thread("t1", "p1", "2026-12-19T11:00:00Z");
        waiting.status = ThreadStatus::AwaitingApproval;
        let mut archived = thread("t2", "p1", "2026-12-01T00:00:00Z");
        archived.status = ThreadStatus::Archived;
        let threads = vec![waiting.clone(), archived.clone()];
        let mut org = HashMap::new();
        org.insert(
            "t1".to_string(),
            ThreadOrg {
                id: "t1".to_string(),
                tags: vec!["urgent".to_string()],
                ..Default::default()
            },
        );
        let rows = project_rows(
            &projects,
            &threads,
            &org,
            &HashMap::new(),
            &HashSet::new(),
            now,
        );
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].thread_count, rows[0].attention_count), (1, 1));
        assert!(rows[1].empty);

        let mut state = ProjectsState::default();
        state.fold_projects(projects.clone());
        let mut paused = schedule("s2", "Paused");
        paused.paused_reason = Some("permission blocks".to_string());
        state.fold_schedules(vec![schedule("s1", "Active"), paused]);
        let srows = schedule_rows(&state);
        assert_eq!(srows[0].id, "s2", "paused wants a decision first");
        assert_eq!(srows[0].project_name, "Alpha");
        assert_eq!(srows[0].reason.as_deref(), Some("permission blocks"));
        assert!(srows.iter().all(|r| r.actionable));

        let hits = vec![
            ThreadSearchHit {
                thread: waiting,
                snippet: Some("..hit..".to_string()),
                matched_at: Some("2026-12-19T11:00:00Z".to_string()),
            },
            ThreadSearchHit {
                thread: archived,
                snippet: None,
                matched_at: None,
            },
        ];
        let qrows = search_rows(&hits, &projects, &org, 0);
        assert_eq!(qrows[0].project_name, "Alpha");
        assert_eq!(qrows[0].tags, vec!["urgent"]);
        assert!(qrows[0].selected && !qrows[0].archived);
        assert!(qrows[1].archived && !qrows[1].selected);
        assert!(
            search_rows(&hits, &projects, &org, 99)
                .iter()
                .all(|r| !r.selected)
        );
    }
}
