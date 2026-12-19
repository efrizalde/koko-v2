//! Command palette rows and the resume-sessions dialog state.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

/// The person's decision on a coordinator proposal card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProposalDecision {
    /// Accept the proposal.
    Accept,
    /// Decline the proposal.
    Reject,
}

/// One command-palette row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteRow {
    /// Row id (`cmd:…`, `thread:…`, `project:…`, `space:…`).
    pub id: String,
    /// Group label (`Suggested`, `Threads`, `Projects`, `Spaces`).
    pub group: &'static str,
    /// Row title.
    pub title: String,
    /// Secondary text.
    pub detail: String,
    /// Icon name.
    pub icon: &'static str,
    /// Shortcut label (`Ctrl N`, `Alt ←`, …; "" = none).
    pub shortcut: &'static str,
    /// The thread is archived (chip).
    pub archived: bool,
}

/// The command palette (`palette`).
#[derive(Debug, Clone, Default)]
pub struct PaletteUi {
    /// The palette is open.
    pub open: bool,
    /// Search text.
    pub query: String,
    /// Highlighted row index over the flattened rows.
    pub selected: usize,
    /// Archived-inclusive search hits for the query.
    pub hits: Vec<koko_protocol::model::ThreadSearchHit>,
    /// The archived search is in flight.
    pub searching: bool,
}

/// Suggested palette commands: (id, label, icon, shortcut).
pub const PALETTE_COMMANDS: [(&str, &str, &str, &str); 14] = [
    ("resume-session", "Resume session", "symbol:history", ""),
    ("new-thread", "New thread", "symbol:compose", "Ctrl N"),
    (
        "toggle-dock",
        "Toggle right sidebar",
        "symbol:layers",
        "Ctrl J",
    ),
    ("split-right", "Split right", "symbol:layers", "Ctrl \\"),
    ("go-back", "Go back", "symbol:back", "Alt \u{2190}"),
    (
        "mark-unread",
        "Mark thread unread",
        "symbol:notifications",
        "Ctrl Shift U",
    ),
    (
        "next-attention",
        "Next thread needing attention",
        "symbol:notifications",
        "Ctrl Shift A",
    ),
    ("rename-space", "Rename space\u{2026}", "symbol:pencil", ""),
    ("new-space", "New space\u{2026}", "symbol:add", ""),
    (
        "rename-project",
        "Rename project\u{2026}",
        "symbol:pencil",
        "",
    ),
    (
        "add-secret",
        "Add a secret to this workspace",
        "symbol:lock",
        "",
    ),
    ("add-project", "Add project\u{2026}", "symbol:add", ""),
    ("close-pane", "Close pane", "symbol:close", ""),
    ("settings", "Settings", "symbol:settings", ""),
];

/// Builds palette rows from local lists plus search hits. Pure:
/// notes/tasks groups are omitted until the daemon grows those
/// surfaces in v2 (no `notes.*` / cross-thread task list yet).
#[must_use]
/// Palette command gating context.
#[derive(Debug, Clone, Copy, Default)]
pub struct PaletteContext {
    /// A thread is selected (mark-unread / rename-project).
    pub has_selected_thread: bool,
    /// A previous selection exists (go-back).
    pub has_prev_thread: bool,
    /// At least one space exists (rename-space).
    pub has_space: bool,
}

pub fn palette_rows_build(
    threads: &[ThreadSummary],
    projects: &[ProjectSummary],
    hits: &[koko_protocol::model::ThreadSearchHit],
    spaces: &[Space],
    query: &str,
    ctx: PaletteContext,
) -> Vec<PaletteRow> {
    let needle = query.trim().to_lowercase();
    let matches = |text: &str| needle.is_empty() || text.to_lowercase().contains(&needle);
    let mut rows: Vec<PaletteRow> = Vec::new();
    for (id, label, icon, shortcut) in PALETTE_COMMANDS {
        let gated = match id {
            "mark-unread" | "rename-project" => !ctx.has_selected_thread,
            "go-back" => !ctx.has_prev_thread,
            "rename-space" => !ctx.has_space,
            _ => false,
        };
        if gated {
            continue;
        }
        if matches(label) {
            rows.push(PaletteRow {
                id: format!("cmd:{id}"),
                group: "Suggested",
                title: label.to_string(),
                detail: String::new(),
                icon,
                shortcut,
                archived: false,
            });
        }
    }
    for space in spaces {
        let label = format!("Switch to {}", space.name);
        if matches(&label) {
            rows.push(PaletteRow {
                id: format!("space:{}", space.id),
                group: "Spaces",
                title: label,
                detail: String::new(),
                icon: "symbol:circle",
                shortcut: "",
                archived: false,
            });
        }
    }
    if needle.is_empty() {
        let mut recent: Vec<&ThreadSummary> = threads
            .iter()
            .filter(|thread| !thread.is_child() && thread.status != ThreadStatus::Archived)
            .collect();
        recent.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
        for thread in recent.into_iter().take(40) {
            rows.push(PaletteRow {
                id: format!("thread:{}", thread.id),
                group: "Threads",
                title: thread_title(thread),
                detail: project_name_of(projects, &thread.project_id),
                icon: "symbol:sparkles",
                shortcut: "",
                archived: false,
            });
        }
    } else {
        let mut seen: HashSet<&str> = HashSet::new();
        for hit in hits.iter().take(40) {
            if !seen.insert(hit.thread.id.as_str()) {
                continue;
            }
            rows.push(PaletteRow {
                id: format!("thread:{}", hit.thread.id),
                group: "Threads",
                title: thread_title(&hit.thread),
                detail: hit
                    .snippet
                    .clone()
                    .unwrap_or_else(|| project_name_of(projects, &hit.thread.project_id)),
                icon: "symbol:sparkles",
                shortcut: "",
                archived: hit.thread.status == ThreadStatus::Archived,
            });
        }
        for project in projects {
            if matches(&project.name) {
                rows.push(PaletteRow {
                    id: format!("project:{}", project.id),
                    group: "Projects",
                    title: project.name.clone(),
                    detail: project.path.clone(),
                    icon: "symbol:document",
                    shortcut: "",
                    archived: false,
                });
            }
        }
    }
    rows
}

/// Icon for a palette row at view build (M6): project rows are
/// folders, so they carry the selected pack's folder glyph
/// (filled here so a pack pick re-skins rows already listed).
/// Command/thread/space rows depict no file, so they keep their
/// `symbol:` role; search-palette hits are threads only and
/// likewise keep the provider-tinted symbol.
pub(crate) fn palette_row_icon(pack: &str, row: &PaletteRow) -> String {
    if row.id.starts_with("project:") {
        koko_core::icons::icon_data_url(pack, koko_core::icons::IconKind::Folder)
    } else {
        row.icon.to_string()
    }
}

pub(crate) fn thread_title(thread: &ThreadSummary) -> String {
    let title = thread.title.trim();
    if title.is_empty() {
        "Thread".to_string()
    } else {
        title.to_string()
    }
}

pub(crate) fn project_name_of(projects: &[ProjectSummary], project_id: &str) -> String {
    if is_free_chat_project(project_id) {
        return "Free chat".to_string();
    }
    projects
        .iter()
        .find(|project| project.id == project_id)
        .map(|project| project.name.clone())
        .unwrap_or_default()
}

/// A `coordinator.open` awaiting its result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoordPending {
    /// Project being coordinated.
    pub project_id: String,
    /// Client-chosen optimistic thread id.
    pub optimistic_id: String,
    /// Client message id for the opening message.
    pub message_id: String,
    /// The opening words (resent to a race winner).
    pub opening_text: String,
}

/// The resume-sessions dialog (`sessions-dialog`).
#[derive(Debug, Clone, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct SessionsUi {
    /// The dialog is open.
    pub open: bool,
    /// Core dialog state (rows are the current page).
    pub dialog: SessionsDialog,
    /// Agent filter kind (`None` = All agents).
    pub agent: Option<String>,
    /// Project filter (`None` = all projects).
    pub project: Option<String>,
    /// The dialog opened scoped to a project (project filter shows).
    pub scoped: bool,
    /// Full merged + filtered list behind the paging.
    pub all: Vec<SavedSession>,
    /// Page offset into `all`.
    pub page_offset: usize,
    /// Per-provider lists collected so far.
    pub partial: HashMap<String, Vec<SavedSession>>,
    /// Provider queries still outstanding.
    pub outstanding: usize,
    /// Per-provider failure lines (`{provider}: {error}`).
    pub errors: Vec<String>,
    /// Last resume failure line.
    pub error: String,
}

impl SessionsUi {
    /// The fetch scope for the current filters.
    #[must_use]
    pub fn scope(&self) -> SessionScope {
        match (&self.agent, &self.project) {
            (Some(provider), Some(project_id)) => SessionScope::ProviderInProject {
                provider: provider.clone(),
                project_id: project_id.clone(),
            },
            (Some(provider), None) => SessionScope::Provider(provider.clone()),
            (None, Some(project_id)) => SessionScope::Project {
                project_id: project_id.clone(),
            },
            (None, None) => SessionScope::AllAgents,
        }
    }

    /// Slices `all` into the dialog page at `offset`.
    pub fn page_to(&mut self, offset: usize) {
        self.page_offset = offset.min(self.all.len());
        let page: Vec<SavedSession> = self
            .all
            .iter()
            .skip(self.page_offset)
            .take(SESSIONS_PAGE_SIZE)
            .cloned()
            .collect();
        let next = if self.page_offset + SESSIONS_PAGE_SIZE < self.all.len() {
            Some((self.page_offset + SESSIONS_PAGE_SIZE).to_string())
        } else {
            None
        };
        self.dialog.set_rows(page, next);
    }
}

/// Finishes a sessions fetch: merges per-provider lists (dedupe
/// by `provider:id`, newest first) and applies the visible-
/// project + query filter. Pure.
#[must_use]
pub fn sessions_finish_fetch(
    partial: &HashMap<String, Vec<SavedSession>>,
    project_paths: &[String],
    query: &str,
) -> Vec<SavedSession> {
    let lists: Vec<Vec<SavedSession>> = SESSION_PROVIDER_KINDS
        .iter()
        .filter_map(|kind| partial.get(*kind).cloned())
        .collect();
    let merged = merge_sessions(&lists);
    filter_sessions(&merged, project_paths, query)
}
