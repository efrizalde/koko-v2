//! Right-dock panels, tabs, changes, and git/PR decoding helpers.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

/// Right-dock panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShellPanel {
    /// Helper agents.
    Agents,
    /// Coordinator project pane.
    Project,
    /// Project/thread map.
    Map,
    /// Agents and background processes.
    Activity,
    /// Changed files / diff.
    Changes,
    /// Visuals and files the thread produced.
    Artifacts,
    /// Project file explorer.
    Explorer,
    /// Notes.
    Notes,
    /// Tasks.
    Tasks,
}

impl ShellPanel {
    /// All panels in add-menu order.
    pub const ALL: [Self; 9] = [
        Self::Agents,
        Self::Project,
        Self::Map,
        Self::Activity,
        Self::Changes,
        Self::Artifacts,
        Self::Explorer,
        Self::Notes,
        Self::Tasks,
    ];

    /// Stable panel id.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Agents => "agents",
            Self::Project => "project",
            Self::Map => "map",
            Self::Activity => "activity",
            Self::Changes => "changes",
            Self::Artifacts => "artifacts",
            Self::Explorer => "explorer",
            Self::Notes => "notes",
            Self::Tasks => "tasks",
        }
    }

    /// Panel label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Agents => "Agents",
            Self::Project => "Project",
            Self::Map => "Map",
            Self::Activity => "Activity",
            Self::Changes => "Changes",
            Self::Artifacts => "Artifacts",
            Self::Explorer => "Explorer",
            Self::Notes => "Notes",
            Self::Tasks => "Tasks",
        }
    }

    /// Parses a panel id.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|panel| panel.id() == id)
    }

    /// Maps a core slash-command dock panel.
    #[must_use]
    pub fn from_core(panel: CoreDockPanel) -> Self {
        match panel {
            CoreDockPanel::Activity => Self::Activity,
            CoreDockPanel::Agents => Self::Agents,
            CoreDockPanel::Changes => Self::Changes,
            CoreDockPanel::Explorer => Self::Explorer,
        }
    }
}

/// Viewer tab kinds in the dock tab strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TabKind {
    /// The thread chat (unclosable).
    Chat,
    /// A file viewer.
    File,
    /// A diff viewer.
    Diff,
    /// A terminal.
    Terminal,
    /// A web preview (one at a time).
    Preview,
    /// A review surface.
    Review,
    /// A pull request.
    Pr,
    /// A note.
    Note,
    /// A task.
    Task,
    /// An HTML visual.
    Visual,
    /// An artifact.
    Artifact,
    /// A mermaid diagram.
    Mermaid,
    /// An image.
    Image,
    /// A pinned child thread.
    Thread,
}

impl TabKind {
    /// Stable kind id.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::File => "file",
            Self::Diff => "diff",
            Self::Terminal => "terminal",
            Self::Preview => "preview",
            Self::Review => "review",
            Self::Pr => "pr",
            Self::Note => "note",
            Self::Task => "task",
            Self::Visual => "visual",
            Self::Artifact => "artifact",
            Self::Mermaid => "mermaid",
            Self::Image => "image",
            Self::Thread => "thread",
        }
    }

    /// Parses a kind id.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        [
            Self::Chat,
            Self::File,
            Self::Diff,
            Self::Terminal,
            Self::Preview,
            Self::Review,
            Self::Pr,
            Self::Note,
            Self::Task,
            Self::Visual,
            Self::Artifact,
            Self::Mermaid,
            Self::Image,
            Self::Thread,
        ]
        .into_iter()
        .find(|kind| kind.id() == id)
    }
}

/// One dock viewer tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockTab {
    /// Tab key (`{kind}:{ref}`).
    pub key: String,
    /// Tab kind.
    pub kind: TabKind,
    /// Tab title.
    pub title: String,
    /// Owning thread.
    pub thread_id: String,
    /// Referenced id (path, terminal id, PR number, …).
    pub ref_id: String,
}

impl DockTab {
    /// Builds a tab with its canonical key.
    #[must_use]
    pub fn new(kind: TabKind, title: String, thread_id: String, ref_id: String) -> Self {
        Self {
            key: format!("{}:{}", kind.id(), ref_id),
            kind,
            title,
            thread_id,
            ref_id,
        }
    }

    /// Chat tabs never close.
    #[must_use]
    pub fn closable(&self) -> bool {
        self.kind != TabKind::Chat
    }
}

/// Opens (or focuses) a tab: one tab per key; a preview tab
/// replaces the current preview tab. Pure.
pub fn dock_tab_open(tabs: &mut Vec<DockTab>, tab: DockTab) -> String {
    if tab.kind == TabKind::Preview {
        tabs.retain(|open| open.kind != TabKind::Preview);
    }
    if let Some(open) = tabs.iter_mut().find(|open| open.key == tab.key) {
        open.title = tab.title;
        return open.key.clone();
    }
    let key = tab.key.clone();
    tabs.push(tab);
    key
}

/// Per-thread dock memory.
#[derive(Debug, Clone, PartialEq)]
pub struct DockThreadState {
    /// The dock is open for this thread.
    pub open: bool,
    /// Open panels.
    pub panels: Vec<ShellPanel>,
    /// Active panel.
    pub active_panel: ShellPanel,
    /// Viewer tabs.
    pub tabs: Vec<DockTab>,
    /// Active tab key.
    pub active_tab: String,
}

impl Default for DockThreadState {
    fn default() -> Self {
        Self {
            open: false,
            panels: Vec::new(),
            active_panel: ShellPanel::Agents,
            tabs: Vec::new(),
            active_tab: String::new(),
        }
    }
}

/// The right dock (`right-dock`).
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct DockUi {
    /// The dock is open.
    pub open: bool,
    /// Dock width in px (clamped 416..=1600).
    pub width: f64,
    /// Open panels (panel tabs).
    pub panels: Vec<ShellPanel>,
    /// Active panel.
    pub active_panel: ShellPanel,
    /// Viewer tabs for the selected thread.
    pub tabs: Vec<DockTab>,
    /// Active tab key.
    pub active_tab: String,
    /// The environment overlay is open.
    pub env_open: bool,
    /// Per-thread memory (≤80 threads).
    pub per_thread: HashMap<String, DockThreadState>,
    /// Per-thread memory insertion order (eviction).
    pub per_thread_order: Vec<String>,
}

impl Default for DockUi {
    fn default() -> Self {
        Self {
            open: false,
            width: DOCK_DEFAULT_WIDTH,
            panels: Vec::new(),
            active_panel: ShellPanel::Agents,
            tabs: Vec::new(),
            active_tab: String::new(),
            env_open: false,
            per_thread: HashMap::new(),
            per_thread_order: Vec::new(),
        }
    }
}

impl DockUi {
    /// Opens the dock on a panel (appending it when absent).
    pub fn choose_panel(&mut self, panel: ShellPanel) {
        self.open = true;
        if !self.panels.contains(&panel) {
            self.panels.push(panel);
        }
        self.active_panel = panel;
    }

    /// Closes a panel tab (closing the dock when none remain).
    pub fn close_panel(&mut self, panel: ShellPanel) {
        self.panels.retain(|open| *open != panel);
        if self.panels.is_empty() {
            self.open = false;
        } else if self.active_panel == panel
            && let Some(last) = self.panels.last()
        {
            self.active_panel = *last;
        }
    }

    /// Saves the live dock state under a thread id.
    pub fn save_thread(&mut self, thread_id: &str) {
        if thread_id.is_empty() {
            return;
        }
        if !self.per_thread.contains_key(thread_id) {
            self.per_thread_order.push(thread_id.to_string());
            while self.per_thread_order.len() > MAX_DOCK_THREAD_STATES {
                let oldest = self.per_thread_order.remove(0);
                self.per_thread.remove(&oldest);
            }
        }
        self.per_thread.insert(
            thread_id.to_string(),
            DockThreadState {
                open: self.open,
                panels: self.panels.clone(),
                active_panel: self.active_panel,
                tabs: self.tabs.clone(),
                active_tab: self.active_tab.clone(),
            },
        );
    }

    /// Loads a thread's remembered dock state (or a fresh one).
    pub fn load_thread(&mut self, thread_id: &str) {
        let state = self.per_thread.get(thread_id).cloned().unwrap_or_default();
        self.open = state.open;
        self.panels = state.panels;
        self.active_panel = state.active_panel;
        self.tabs = state.tabs;
        self.active_tab = state.active_tab;
        if !thread_id.is_empty() {
            let chat = DockTab::new(
                TabKind::Chat,
                "Chat".to_string(),
                thread_id.to_string(),
                thread_id.to_string(),
            );
            let key = dock_tab_open(&mut self.tabs, chat);
            if self.active_tab.is_empty() {
                self.active_tab = key;
            }
        }
    }
}

/// One dock content row (agents/activity/changes/explorer/…).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockRow {
    /// Row id.
    pub id: String,
    /// Reference test id.
    pub test_id: String,
    /// Row title.
    pub title: String,
    /// Secondary text.
    pub detail: String,
    /// Badge text (phase, counts).
    pub badge: String,
    /// Row kind (`agent`, `task`, `file`, `project`, `setting`, …).
    pub kind: &'static str,
    /// Tree depth (map panel).
    pub depth: u32,
    /// Action id dispatched by `dockContentAction`.
    pub action: String,
    /// Control value for setting rows.
    pub value: String,
}

/// Diff scope of the Changes panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChangesScope {
    /// Everything since the thread started.
    #[default]
    Thread,
    /// One checkpointed turn.
    Turn,
    /// Working tree against HEAD.
    Uncommitted,
    /// Branch against its base.
    Branch,
    /// One commit against its parent.
    Commit,
}

impl ChangesScope {
    /// Stable scope id for the Contract.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Thread => "thread",
            Self::Turn => "turn",
            Self::Uncommitted => "uncommitted",
            Self::Branch => "branch",
            Self::Commit => "commit",
        }
    }

    /// Parses a scope id.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "thread" => Some(Self::Thread),
            "turn" => Some(Self::Turn),
            "uncommitted" => Some(Self::Uncommitted),
            "branch" => Some(Self::Branch),
            "commit" => Some(Self::Commit),
            _ => None,
        }
    }

    /// The `threads.diff` source for the current picker state
    /// (`None` while a turn/commit pick is still missing).
    #[must_use]
    pub fn source(self, turn_id: &str, commit: &str) -> Option<DiffSource> {
        match self {
            Self::Thread => Some(DiffSource::Thread),
            Self::Turn => {
                if turn_id.is_empty() {
                    None
                } else {
                    Some(DiffSource::Turn {
                        turn_id: turn_id.to_string(),
                    })
                }
            }
            Self::Uncommitted => Some(DiffSource::Uncommitted),
            Self::Branch => Some(DiffSource::Branch { base: None }),
            Self::Commit => {
                if commit.is_empty() {
                    None
                } else {
                    Some(DiffSource::Commit {
                        commit: commit.to_string(),
                    })
                }
            }
        }
    }
}

/// Changes (Diff) panel state for the selected thread.
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct DockChangesUi {
    /// Thread the state answers.
    pub thread_id: String,
    /// Active diff scope.
    pub scope: ChangesScope,
    /// Picked turn (Turn scope).
    pub turn_id: String,
    /// Picked commit hash (Commit scope).
    pub commit: String,
    /// Last `git.status` result.
    pub status: Option<GitStatus>,
    /// Files of the current diff.
    pub files: Vec<DiffFile>,
    /// Base ref of the current diff (`from`).
    pub diff_from: String,
    /// Turn checkpoints (oldest first).
    pub checkpoints: Vec<Checkpoint>,
    /// Recent commits (newest first).
    pub commits: Vec<GitLogEntry>,
    /// A diff fetch is in flight.
    pub loading: bool,
    /// A diff fetch has answered (success or failure).
    pub loaded: bool,
    /// Last `git.status` failure line.
    pub status_error: String,
    /// Last diff failure line.
    pub diff_error: String,
    /// File whose patch is expanded ("" = none).
    pub expanded_path: String,
    /// Expanded patch text.
    pub patch_text: String,
    /// Patch state: "", `loading`, `ready`, `binary`, `failed`.
    pub patch_state: &'static str,
    /// The expanded patch was truncated by the daemon.
    pub patch_truncated: bool,
    /// A `git.commit` is in flight.
    pub commit_busy: bool,
    /// A `github.pr.create` is in flight.
    pub pr_busy: bool,
}

impl Default for DockChangesUi {
    fn default() -> Self {
        Self {
            thread_id: String::new(),
            scope: ChangesScope::Thread,
            turn_id: String::new(),
            commit: String::new(),
            status: None,
            files: Vec::new(),
            diff_from: String::new(),
            checkpoints: Vec::new(),
            commits: Vec::new(),
            loading: false,
            loaded: false,
            status_error: String::new(),
            diff_error: String::new(),
            expanded_path: String::new(),
            patch_text: String::new(),
            patch_state: "",
            patch_truncated: false,
            commit_busy: false,
            pr_busy: false,
        }
    }
}

impl DockChangesUi {
    /// Resets per-thread data for a new thread (scope is kept).
    pub fn reset_for_thread(&mut self, thread_id: &str) {
        let scope = self.scope;
        *self = Self {
            thread_id: thread_id.to_string(),
            scope,
            ..Self::default()
        };
    }

    /// The current `threads.diff` source, when pickable.
    #[must_use]
    pub fn source(&self) -> Option<DiffSource> {
        self.scope.source(&self.turn_id, &self.commit)
    }

    /// Caption line under the scope control.
    #[must_use]
    pub fn caption(&self) -> String {
        changes_caption(
            self.scope,
            &self.checkpoints,
            &self.turn_id,
            &self.diff_from,
            &self.commits,
            &self.commit,
        )
    }

    /// Centered empty-state copy ("" while files show or a
    /// fetch/error owns the surface).
    #[must_use]
    pub fn empty_text(&self) -> String {
        if self.loaded && !self.loading && self.files.is_empty() && self.diff_error.is_empty() {
            changes_empty_text(self.scope, &self.caption())
        } else {
            String::new()
        }
    }

    /// Visible error line (diff failures win over status ones).
    #[must_use]
    pub fn error(&self) -> String {
        if self.diff_error.is_empty() {
            self.status_error.clone()
        } else {
            self.diff_error.clone()
        }
    }
}

/// Short commit hash (first 7 chars). Pure.
#[must_use]
pub fn hash7(hash: &str) -> String {
    hash.chars().take(7).collect()
}

/// Caption line for a Changes scope. Pure.
#[must_use]
pub fn changes_caption(
    scope: ChangesScope,
    checkpoints: &[Checkpoint],
    turn_id: &str,
    diff_from: &str,
    commits: &[GitLogEntry],
    commit: &str,
) -> String {
    match scope {
        ChangesScope::Thread => {
            "Thread changes \u{2014} everything since this thread started".to_string()
        }
        ChangesScope::Turn => {
            match checkpoints
                .iter()
                .position(|entry| entry.turn_id == turn_id)
            {
                Some(index) => format!("Turn {} \u{2014} only what that turn changed", index + 1),
                None => "One turn \u{2014} only what that turn changed".to_string(),
            }
        }
        ChangesScope::Uncommitted => {
            "Uncommitted \u{2014} working tree against HEAD, untracked files included".to_string()
        }
        ChangesScope::Branch => {
            let base = diff_from.trim();
            let base = if base.is_empty() {
                "the base branch"
            } else {
                base
            };
            format!("Branch against {base} \u{2014} merge-base to working tree")
        }
        ChangesScope::Commit => {
            if let Some(entry) = commits.iter().find(|entry| entry.hash == commit) {
                format!(
                    "{} {} \u{2014} that commit against its parent",
                    hash7(&entry.hash),
                    entry.subject
                )
            } else if commit.is_empty() {
                "One commit against its parent".to_string()
            } else {
                format!("{} \u{2014} that commit against its parent", hash7(commit))
            }
        }
    }
}

/// Empty-state copy for a Changes scope. Pure.
#[must_use]
pub fn changes_empty_text(scope: ChangesScope, caption: &str) -> String {
    match scope {
        ChangesScope::Thread => {
            "No changes yet. Files the agent edits in this thread show up here with their diff."
                .to_string()
        }
        _ => format!("No changes in this source. {caption}."),
    }
}

/// `threads.diff` params for the Changes panel. Pure.
#[must_use]
pub fn changes_diff_params(
    thread_id: &str,
    source: DiffSource,
    patch: PatchInclusion,
    path: Option<&str>,
) -> Json {
    let params = ThreadsDiffParams {
        thread_id: thread_id.to_string(),
        turn_id: None,
        source: Some(source),
        include_patch: Some(patch == PatchInclusion::Include),
        path: path.map(str::to_string),
    };
    serde_json::to_value(&params).unwrap_or(Json::Null)
}

/// Ahead/behind detail for the branch row (`\u{2191}2 \u{2193}1`). Pure.
#[must_use]
pub fn changes_branch_detail(status: &GitStatus) -> String {
    let mut parts: Vec<String> = Vec::new();
    if status.ahead != 0 {
        parts.push(format!("\u{2191}{}", status.ahead));
    }
    if status.behind != 0 {
        parts.push(format!("\u{2193}{}", status.behind));
    }
    parts.join(" ")
}

/// Commit message out of a `git.commit` result, tolerating the
/// plausible result shapes (`{message}`, `{commit:{message}}`,
/// `{notice: "Committed \u{b7} ..."}`). Pure.
#[must_use]
pub fn commit_message_from_json(result: &Json) -> String {
    pub(crate) fn pick(value: &Json) -> Option<String> {
        for key in ["message", "commit_message", "summary", "subject", "title"] {
            if let Some(text) = value.get(key).and_then(Json::as_str) {
                let text = text.trim();
                if !text.is_empty() {
                    return Some(text.to_string());
                }
            }
        }
        None
    }
    if let Some(message) = pick(result) {
        return message;
    }
    if let Some(commit) = result.get("commit")
        && let Some(message) = pick(commit)
    {
        return message;
    }
    if let Some(notice) = result.get("notice").and_then(Json::as_str) {
        let notice = notice.trim();
        if let Some(rest) = notice.strip_prefix("Committed \u{b7} ") {
            return rest.trim().to_string();
        }
        if !notice.is_empty() && notice != "Committed" {
            return notice.to_string();
        }
    }
    String::new()
}

/// Pull-request number out of a create/status payload. Pure.
#[must_use]
pub fn pr_number_from_json(result: &Json) -> Option<u64> {
    result
        .get("number")
        .and_then(Json::as_u64)
        .or_else(|| {
            result
                .get("pull_request")
                .and_then(|pr| pr.get("number"))
                .and_then(Json::as_u64)
        })
        .or_else(|| {
            result
                .get("pr")
                .and_then(|pr| pr.get("number"))
                .and_then(Json::as_u64)
        })
        // Zero names no PR: opening a "#0" tab fetches nothing.
        .filter(|number| *number > 0)
}
