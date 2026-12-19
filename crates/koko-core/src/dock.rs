//! Dock state (M7): files/editor, changes/Git, terminal, preview, pulls.
//!
//! Pure, deterministic state plus intent reduction, mirroring the other
//! core surfaces: the shell/data layer executes [`DockEffect`]s (daemon
//! calls) and feeds results back as [`DockIntent`]s. No socket, no clock:
//! autosave debounce and notification throttling are driven by explicit
//! tick intents so transitions stay unit-testable.
//!
//! Behavior ported from koko main v0.3.2: per-file stage/discard/stash
//! (#616/#617, discard confirms naming each file, writes pause during a
//! git operation), diff line comments queued to the composer (#616),
//! editor autosave with version-guarded writes and legacy-encoding
//! preservation (#360/#1006), searchable terminal history with masked
//! secret-like commands and finish/fail notifications (#184/#327/#613),
//! PR merge-method choice / header approve / merge-queue position
//! (#503/#515/#524/#805), preview zoom/appearance/find controls (#509).

use std::collections::BTreeSet;

use koko_protocol::dock::{
    CommandHistoryEntry, FileEntry, GitFileStatus, GitStash, GitStatus, PrActionKind,
    PreviewServer, PullRequest, TerminalActivityKind, TerminalActivityNotification, TerminalInfo,
};

/// Which dock panel is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DockTab {
    /// File explorer + editor.
    #[default]
    Files,
    /// Changes / Git.
    Changes,
    /// Terminals.
    Terminal,
    /// In-app preview.
    Preview,
    /// Pull requests.
    Pulls,
}

/// A diff line comment queued for the composer (#616).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffComment {
    /// Repository-relative path.
    pub path: String,
    /// 1-based line in the diff side named by `side`.
    pub line: u32,
    /// `RIGHT` (new) or `LEFT` (removed).
    pub side: String,
    /// Comment text.
    pub body: String,
}

impl DiffComment {
    /// Composer-ready rendering: location header plus body.
    #[must_use]
    pub fn composer_text(&self) -> String {
        // Line 0 is a file-level comment: no fake line number.
        if self.line == 0 {
            format!("{}\n{}", self.path, self.body)
        } else {
            format!("{}:{} ({})\n{}", self.path, self.line, self.side, self.body)
        }
    }
}

/// Editor tab save state (#360: file-tab save states).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SaveState {
    /// Buffer matches disk.
    #[default]
    Clean,
    /// Edited, autosave pending.
    Dirty,
    /// Write in flight.
    Saving,
    /// Disk changed under the buffer; user must choose.
    Conflict,
    /// Last write failed; buffer kept.
    Failed,
}

/// One open editor tab.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditorTab {
    /// Project-relative path.
    pub path: String,
    /// Current buffer.
    pub content: String,
    /// On-disk version the buffer is based on.
    pub version: Option<String>,
    /// Legacy encoding to preserve on save, when read decoded one.
    pub encoding: Option<String>,
    /// Read-only (outside-workspace grant / binary / truncated).
    pub read_only: bool,
    /// Save state.
    pub save: SaveState,
    /// Ticks since the last edit (autosave debounce counter).
    pub idle_ticks: u32,
}

/// Terminal tab plus its notification badge.
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalTab {
    /// Daemon terminal info.
    pub info: TerminalInfo,
    /// Unseen finish/fail badge.
    pub badge: Option<TerminalBadge>,
}

/// What a background terminal wants to announce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalBadge {
    /// Command finished successfully.
    Finished,
    /// Command or program failed (non-zero exit).
    Failed,
    /// Program exited cleanly.
    Exited,
}

/// Preview controls (#509): zoom, appearance, find. Client-side only.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewControls {
    /// Zoom percent, clamped 25..=400.
    pub zoom_percent: u32,
    /// Force dark appearance on the page.
    pub dark: bool,
    /// Find-in-page query.
    pub find_query: String,
    /// Current find match (0-based) and total, as the page reports.
    pub find_index: u32,
    /// Total find matches.
    pub find_total: u32,
}

impl Default for PreviewControls {
    fn default() -> Self {
        Self {
            zoom_percent: 100,
            dark: false,
            find_query: String::new(),
            find_index: 0,
            find_total: 0,
        }
    }
}

/// Direction of a preview zoom step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoomDirection {
    /// One ladder step larger.
    In,
    /// One ladder step smaller.
    Out,
}

/// Direction of a preview find step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindDirection {
    /// Next match, wrapping.
    Forward,
    /// Previous match, wrapping.
    Backward,
}

impl PreviewControls {
    /// Step zoom through the usual ladder, clamped.
    pub fn zoom_step(&mut self, direction: ZoomDirection) {
        const LADDER: [u32; 9] = [25, 50, 75, 100, 125, 150, 200, 300, 400];
        let cur = LADDER
            .iter()
            .position(|z| *z >= self.zoom_percent)
            .unwrap_or(3);
        let next = if direction == ZoomDirection::In {
            (cur + 1).min(LADDER.len() - 1)
        } else {
            cur.saturating_sub(1)
        };
        self.zoom_percent = LADDER[next];
    }

    /// Advance find selection, wrapping.
    pub fn find_next(&mut self, direction: FindDirection) {
        if self.find_total == 0 {
            self.find_index = 0;
            return;
        }
        self.find_index = if direction == FindDirection::Forward {
            (self.find_index + 1) % self.find_total
        } else {
            (self.find_index + self.find_total - 1) % self.find_total
        };
    }
}

/// Sort order for linked pull requests (#524: sort by readiness).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PullSort {
    /// Ready first (clean, approved), then blocked, then draft.
    #[default]
    Readiness,
    /// Most recently updated first (wire order tiebreak).
    Updated,
    /// Lowest number first.
    Number,
}

/// All dock state for one thread/project context.
#[derive(Debug, Clone, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct DockState {
    /// Visible panel.
    pub tab: DockTab,
    /// Whether the dock is open at all.
    pub open: bool,
    /// Latest git status, when loaded.
    pub git: Option<GitStatus>,
    /// Paths checked in the changes view (bulk stage/discard/stash).
    pub checked: BTreeSet<String>,
    /// Paths awaiting discard confirmation (names each file).
    pub discard_confirm: Option<Vec<String>>,
    /// Stash entries, newest first.
    pub stashes: Vec<GitStash>,
    /// Commit message draft.
    pub commit_draft: String,
    /// Word-level diff highlighting toggle (#1028).
    pub word_diff: bool,
    /// Diff comments queued to the composer.
    pub diff_comments: Vec<DiffComment>,
    /// Directory listing for the explorer (current folder).
    pub entries: Vec<FileEntry>,
    /// Explorer folder (empty = root).
    pub folder: String,
    /// Open editor tabs.
    pub editor_tabs: Vec<EditorTab>,
    /// Active editor tab index.
    pub active_editor: usize,
    /// Terminal tabs.
    pub terminals: Vec<TerminalTab>,
    /// Active terminal id.
    pub active_terminal: Option<String>,
    /// Command history rows (masked display form is what renders).
    pub history: Vec<CommandHistoryEntry>,
    /// History search query.
    pub history_query: String,
    /// History failures-only filter.
    pub history_failures_only: bool,
    /// Detected preview dev servers.
    pub preview_servers: Vec<PreviewServer>,
    /// Current preview target URL/path, when open.
    pub preview_target: Option<String>,
    /// Preview controls.
    pub preview: PreviewControls,
    /// Pull requests for the project.
    pub pulls: Vec<PullRequest>,
    /// Pull sort order.
    pub pull_sort: PullSort,
    /// Chosen merge method (`squash` default, `merge`, `rebase`).
    pub merge_method: String,
    /// Last dock error, shown inline; cleared on next success.
    pub error: Option<String>,
}

/// Inputs to the dock reducer.
#[derive(Debug, Clone, PartialEq)]
pub enum DockIntent {
    /// Open/close the dock, optionally to a tab.
    SetOpen(bool, Option<DockTab>),
    /// Switch panel.
    SelectTab(DockTab),
    /// Fresh git status arrived (also answers stage/discard/stash).
    GitStatusLoaded(Box<GitStatus>),
    /// Toggle a changes checkbox.
    ToggleChecked(String),
    /// Stage one file, or the checked set when `None`.
    Stage(Option<String>),
    /// Unstage one file, or the checked set when `None`.
    Unstage(Option<String>),
    /// Ask to discard (opens confirmation naming the files).
    RequestDiscard(Option<String>),
    /// Confirm the pending discard.
    ConfirmDiscard,
    /// Cancel the pending discard.
    CancelDiscard,
    /// Stash checked files (or everything when none checked).
    StashChecked {
        /// `include_untracked`.
        include_untracked: bool,
    },
    /// Stash list arrived.
    StashesLoaded(Vec<GitStash>),
    /// Apply/pop/drop a stash by index.
    StashAction {
        /// `index`.
        index: u32,
        /// `action`.
        action: StashAction,
    },
    /// Edit the commit draft.
    EditCommitDraft(String),
    /// Commit staged (or all when `include_unstaged`).
    Commit {
        /// `include_unstaged`.
        include_unstaged: bool,
    },
    /// Push; force carries its confirmation fields.
    Push {
        /// `force`.
        force: bool,
    },
    /// Toggle word-level diff.
    ToggleWordDiff,
    /// Queue a diff line comment for the composer.
    QueueDiffComment(DiffComment),
    /// Remove a queued diff comment by index.
    RemoveDiffComment(usize),
    /// Directory listing arrived.
    EntriesLoaded {
        /// `folder`.
        folder: String,
        /// `entries`.
        entries: Vec<FileEntry>,
    },
    /// Open (or focus) an editor tab with read content.
    EditorOpened(EditorTab),
    /// Edit the active buffer.
    EditorEdited(String),
    /// Autosave debounce tick (shell timer).
    EditorTick,
    /// Write succeeded with the new version.
    EditorSaved {
        /// `path`.
        path: String,
        /// `version`.
        version: String,
    },
    /// Write conflicted with a disk change.
    EditorConflict {
        /// `path`.
        path: String,
    },
    /// Write failed.
    EditorSaveFailed {
        /// `path`.
        path: String,
        /// `error`.
        error: String,
    },
    /// Close an editor tab.
    EditorClosed(String),
    /// Terminal list arrived.
    TerminalsLoaded(Vec<TerminalInfo>),
    /// Focus a terminal (clears its badge).
    SelectTerminal(String),
    /// A `terminal.activity` notification arrived.
    TerminalActivity(TerminalActivityNotification),
    /// History rows arrived.
    HistoryLoaded(Vec<CommandHistoryEntry>),
    /// Edit history search/filter.
    SetHistoryFilter {
        /// `query`.
        query: String,
        /// `failures_only`.
        failures_only: bool,
    },
    /// Preview servers arrived.
    PreviewServersLoaded(Vec<PreviewServer>),
    /// Preview opened on a target.
    PreviewOpened(String),
    /// Zoom step.
    PreviewZoom(bool),
    /// Toggle preview dark appearance.
    PreviewToggleDark,
    /// Set find query / reported match count.
    PreviewFind {
        /// `query`.
        query: String,
        /// `total`.
        total: u32,
    },
    /// Next/previous find match.
    PreviewFindStep(bool),
    /// Pull list arrived.
    PullsLoaded(Vec<PullRequest>),
    /// Change pull sort.
    SetPullSort(PullSort),
    /// Choose merge method (validated against the repo's allowed set by caller).
    SetMergeMethod(String),
    /// Act on a pull request (merge/approve/enqueue/...).
    PullAction {
        /// `number`.
        /// `number`.
        number: u64,
        /// `action`.
        /// `action`.
        action: PrActionKind,
    },
    /// Navigate the explorer to a folder (empty = root).
    OpenFolder(String),
    /// Open a file in the editor (focuses its tab when already open).
    OpenFile(String),
    /// Ask the daemon to draft a commit message.
    RequestCommitDraft,
    /// A dock daemon call failed.
    Failed(String),
}

/// Stash verbs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StashAction {
    /// Apply, keep entry.
    Apply,
    /// Apply and drop when clean.
    Pop,
    /// Drop without applying.
    Drop,
}

/// Side effects for the shell/data layer. Each maps 1:1 to a daemon
/// method in `koko_protocol::methods`; params are built by the data
/// layer from state (thread/project ids live there).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockEffect {
    /// `git.status`
    RefreshGitStatus,
    /// `git.stage` these paths.
    Stage(Vec<String>),
    /// `git.unstage` these paths.
    Unstage(Vec<String>),
    /// `git.discard` these paths (already confirmed).
    Discard(Vec<String>),
    /// `git.stash_create`.
    StashCreate {
        /// `include_untracked`.
        include_untracked: bool,
    },
    /// `git.stash_list`
    RefreshStashes,
    /// `git.stash_apply`/`pop`/`drop`.
    StashAction {
        /// `index`.
        index: u32,
        /// `action`.
        action: StashAction,
    },
    /// `git.commit` with the draft (empty = generate).
    Commit {
        /// `include_unstaged`.
        include_unstaged: bool,
    },
    /// `git.push`.
    Push {
        /// `force`.
        force: bool,
    },
    /// Hand queued diff comments to the composer, then clear them.
    SendDiffCommentsToComposer(Vec<DiffComment>),
    /// `files.write` for this tab (version + encoding preserved).
    SaveEditor {
        /// `path`.
        path: String,
    },
    /// `terminals.history.list` with current filter.
    RefreshHistory,
    /// `github.pr.action`.
    PullAction {
        /// `number`.
        number: u64,
        /// `action`.
        action: PrActionKind,
        /// `merge_method`.
        merge_method: Option<String>,
    },
    /// `files.list` this folder.
    ListFiles(String),
    /// `files.read` this path.
    ReadFile(String),
    /// `terminals.list`
    ListTerminals,
    /// `previews.servers.list`
    ListPreviewServers,
    /// `github.pr.list`
    ListPulls,
    /// `git.commit_draft`
    CommitDraft,
    /// Announce a background terminal finish/fail to the user.
    NotifyTerminal {
        /// `terminal_id`.
        terminal_id: String,
        /// `badge`.
        badge: TerminalBadge,
    },
}

/// Ticks of edit-idle before autosave fires.
pub const AUTOSAVE_IDLE_TICKS: u32 = 2;

impl DockState {
    /// Files shown in the changes view, conflicts first then by path.
    #[must_use]
    pub fn change_rows(&self) -> Vec<&GitFileStatus> {
        let mut rows: Vec<_> = self
            .git
            .as_ref()
            .map_or_default(|g| g.files.iter().collect());
        rows.sort_by(|a, b| b.conflicted.cmp(&a.conflicted).then(a.path.cmp(&b.path)));
        rows
    }

    /// Whether git writes are currently allowed.
    #[must_use]
    pub fn git_writes_allowed(&self) -> bool {
        self.git
            .as_ref()
            .is_some_and(|g| g.is_git && !g.writes_paused())
    }

    /// Checked paths that still exist in status, in path order.
    #[must_use]
    pub fn checked_paths(&self) -> Vec<String> {
        let Some(git) = &self.git else {
            return Vec::new();
        };
        self.checked
            .iter()
            .filter(|p| git.files.iter().any(|f| &f.path == *p))
            .cloned()
            .collect()
    }

    /// History rows after the local filter (daemon also filters; this
    /// keeps the view truthful between refreshes). Secret-like rows
    /// match on their masked display form only.
    #[must_use]
    pub fn history_rows(&self) -> Vec<&CommandHistoryEntry> {
        let q = self.history_query.to_lowercase();
        self.history
            .iter()
            .filter(|e| !self.history_failures_only || e.exit_code.is_some_and(|c| c != 0))
            .filter(|e| {
                q.is_empty()
                    || e.display_command.to_lowercase().contains(&q)
                    || e.cwd.to_lowercase().contains(&q)
            })
            .collect()
    }

    /// Pulls in display order.
    #[must_use]
    pub fn pull_rows(&self) -> Vec<&PullRequest> {
        let mut rows: Vec<_> = self.pulls.iter().collect();
        match self.pull_sort {
            PullSort::Readiness => rows.sort_by_key(|p| readiness_rank(p)),
            PullSort::Updated => rows.sort_by(|a, b| b.updated_at.cmp(&a.updated_at)),
            PullSort::Number => rows.sort_by_key(|p| p.number),
        }
        rows
    }

    /// Merge-queue label for a pull, e.g. `Queued #2`.
    #[must_use]
    pub fn queue_label(pr: &PullRequest) -> Option<String> {
        pr.merge_queue
            .as_ref()
            .map(|q| format!("Queued #{} ({})", q.position, q.state.to_lowercase()))
    }
}

/// Readiness rank: queued, clean, blocked, draft, other (lower first).
fn readiness_rank(pr: &PullRequest) -> u8 {
    if pr.merge_queue.is_some() {
        0
    } else if pr.is_draft {
        4
    } else {
        match pr.merge_state_status.as_deref() {
            Some("CLEAN") => 1,
            Some("DIRTY") => 3,
            _ => 2,
        }
    }
}

/// Reduce one intent. Returns effects for the shell to execute.
#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)] // one match arm per intent, by design
pub fn reduce(state: &mut DockState, intent: DockIntent) -> Vec<DockEffect> {
    match intent {
        DockIntent::SetOpen(open, tab) => {
            state.open = open;
            if let Some(tab) = tab {
                state.tab = tab;
            }
            if open {
                vec![DockEffect::RefreshGitStatus]
            } else {
                Vec::new()
            }
        }
        DockIntent::SelectTab(tab) => {
            state.tab = tab;
            state.open = true;
            match tab {
                DockTab::Changes => vec![
                    DockEffect::RefreshGitStatus,
                    DockEffect::RefreshStashes,
                    DockEffect::ListPulls,
                    DockEffect::ListPreviewServers,
                ],
                DockTab::Files => vec![DockEffect::ListFiles(state.folder.clone())],
                DockTab::Terminal => {
                    vec![DockEffect::ListTerminals, DockEffect::RefreshHistory]
                }
                DockTab::Preview => vec![DockEffect::ListPreviewServers],
                DockTab::Pulls => vec![DockEffect::ListPulls],
            }
        }
        DockIntent::GitStatusLoaded(status) => {
            state.git = Some(*status);
            state.error = None;
            // Drop checks for files that left the status.
            let live: BTreeSet<String> = state
                .git
                .as_ref()
                .map_or_default(|g| g.files.iter().map(|f| f.path.clone()).collect());
            state.checked.retain(|p| live.contains(p));
            Vec::new()
        }
        DockIntent::ToggleChecked(path) => {
            if !state.checked.remove(&path) {
                state.checked.insert(path);
            }
            Vec::new()
        }
        DockIntent::Stage(path) => paths_effect(state, path, DockEffect::Stage),
        DockIntent::Unstage(path) => paths_effect(state, path, DockEffect::Unstage),
        DockIntent::RequestDiscard(path) => {
            let paths = resolve_paths(state, path);
            if !paths.is_empty() && state.git_writes_allowed() {
                state.discard_confirm = Some(paths);
            }
            Vec::new()
        }
        DockIntent::ConfirmDiscard => match state.discard_confirm.take() {
            Some(paths) if state.git_writes_allowed() => vec![DockEffect::Discard(paths)],
            _ => Vec::new(),
        },
        DockIntent::CancelDiscard => {
            state.discard_confirm = None;
            Vec::new()
        }
        DockIntent::StashChecked { include_untracked } => {
            if state.git_writes_allowed() {
                vec![DockEffect::StashCreate { include_untracked }]
            } else {
                Vec::new()
            }
        }
        DockIntent::StashesLoaded(stashes) => {
            state.stashes = stashes;
            Vec::new()
        }
        DockIntent::StashAction { index, action } => {
            if state.git_writes_allowed() {
                vec![DockEffect::StashAction { index, action }]
            } else {
                Vec::new()
            }
        }
        DockIntent::EditCommitDraft(draft) => {
            state.commit_draft = draft;
            Vec::new()
        }
        DockIntent::Commit { include_unstaged } => {
            if state.git_writes_allowed() {
                vec![DockEffect::Commit { include_unstaged }]
            } else {
                Vec::new()
            }
        }
        DockIntent::Push { force } => {
            if state.git.as_ref().is_some_and(|g| g.is_git) {
                vec![DockEffect::Push { force }]
            } else {
                Vec::new()
            }
        }
        DockIntent::ToggleWordDiff => {
            state.word_diff = !state.word_diff;
            Vec::new()
        }
        DockIntent::QueueDiffComment(comment) => {
            if !comment.body.trim().is_empty() {
                state.diff_comments.push(comment);
            }
            Vec::new()
        }
        DockIntent::RemoveDiffComment(index) => {
            if index < state.diff_comments.len() {
                state.diff_comments.remove(index);
            }
            Vec::new()
        }
        DockIntent::EntriesLoaded { folder, entries } => {
            state.folder = folder;
            state.entries = entries;
            Vec::new()
        }
        DockIntent::EditorOpened(tab) => {
            if let Some(i) = state.editor_tabs.iter().position(|t| t.path == tab.path) {
                state.active_editor = i;
            } else {
                state.editor_tabs.push(tab);
                state.active_editor = state.editor_tabs.len() - 1;
            }
            Vec::new()
        }
        DockIntent::EditorEdited(content) => {
            if let Some(tab) = state.editor_tabs.get_mut(state.active_editor)
                && !tab.read_only
                && tab.content != content
            {
                tab.content = content;
                tab.save = SaveState::Dirty;
                tab.idle_ticks = 0;
            }
            Vec::new()
        }
        DockIntent::EditorTick => {
            let mut fx = Vec::new();
            for tab in &mut state.editor_tabs {
                if tab.save == SaveState::Dirty {
                    tab.idle_ticks += 1;
                    if tab.idle_ticks >= AUTOSAVE_IDLE_TICKS {
                        tab.save = SaveState::Saving;
                        fx.push(DockEffect::SaveEditor {
                            path: tab.path.clone(),
                        });
                    }
                }
            }
            fx
        }
        DockIntent::EditorSaved { path, version } => {
            if let Some(tab) = state.editor_tabs.iter_mut().find(|t| t.path == path) {
                tab.version = Some(version);
                if tab.save == SaveState::Saving {
                    tab.save = SaveState::Clean;
                }
            }
            Vec::new()
        }
        DockIntent::EditorConflict { path } => {
            if let Some(tab) = state.editor_tabs.iter_mut().find(|t| t.path == path) {
                tab.save = SaveState::Conflict;
            }
            Vec::new()
        }
        DockIntent::EditorSaveFailed { path, error } => {
            if let Some(tab) = state.editor_tabs.iter_mut().find(|t| t.path == path) {
                tab.save = SaveState::Failed;
            }
            state.error = Some(error);
            Vec::new()
        }
        DockIntent::EditorClosed(path) => {
            state.editor_tabs.retain(|t| t.path != path);
            state.active_editor = state
                .active_editor
                .min(state.editor_tabs.len().saturating_sub(1));
            Vec::new()
        }
        DockIntent::TerminalsLoaded(infos) => {
            state.terminals = infos
                .into_iter()
                .map(|info| {
                    let badge = state
                        .terminals
                        .iter()
                        .find(|t| t.info.id == info.id)
                        .and_then(|t| t.badge);
                    TerminalTab { info, badge }
                })
                .collect();
            if state.active_terminal.is_none() {
                state.active_terminal = state.terminals.first().map(|t| t.info.id.clone());
            }
            Vec::new()
        }
        DockIntent::SelectTerminal(id) => {
            if let Some(tab) = state.terminals.iter_mut().find(|t| t.info.id == id) {
                tab.badge = None;
            }
            state.active_terminal = Some(id);
            Vec::new()
        }
        DockIntent::TerminalActivity(note) => {
            let badge = match note.kind {
                TerminalActivityKind::CommandFinished => Some(if note.exit_code == Some(0) {
                    TerminalBadge::Finished
                } else {
                    TerminalBadge::Failed
                }),
                TerminalActivityKind::Exited => Some(if note.exit_code.unwrap_or(0) == 0 {
                    TerminalBadge::Exited
                } else {
                    TerminalBadge::Failed
                }),
                _ => None,
            };
            let focused = state.open
                && state.tab == DockTab::Terminal
                && state.active_terminal.as_deref() == Some(note.terminal_id.as_str());
            match badge {
                Some(badge) if !focused => {
                    if let Some(tab) = state
                        .terminals
                        .iter_mut()
                        .find(|t| t.info.id == note.terminal_id)
                    {
                        tab.badge = Some(badge);
                    }
                    vec![DockEffect::NotifyTerminal {
                        terminal_id: note.terminal_id,
                        badge,
                    }]
                }
                _ => Vec::new(),
            }
        }
        DockIntent::HistoryLoaded(entries) => {
            state.history = entries;
            Vec::new()
        }
        DockIntent::SetHistoryFilter {
            query,
            failures_only,
        } => {
            state.history_query = query;
            state.history_failures_only = failures_only;
            vec![DockEffect::RefreshHistory]
        }
        DockIntent::PreviewServersLoaded(servers) => {
            state.preview_servers = servers;
            Vec::new()
        }
        DockIntent::PreviewOpened(target) => {
            state.preview_target = Some(target);
            state.tab = DockTab::Preview;
            state.open = true;
            Vec::new()
        }
        DockIntent::PreviewZoom(up) => {
            state.preview.zoom_step(if up {
                ZoomDirection::In
            } else {
                ZoomDirection::Out
            });
            Vec::new()
        }
        DockIntent::PreviewToggleDark => {
            state.preview.dark = !state.preview.dark;
            Vec::new()
        }
        DockIntent::PreviewFind { query, total } => {
            state.preview.find_query = query;
            state.preview.find_total = total;
            state.preview.find_index = 0;
            Vec::new()
        }
        DockIntent::PreviewFindStep(forward) => {
            state.preview.find_next(if forward {
                FindDirection::Forward
            } else {
                FindDirection::Backward
            });
            Vec::new()
        }
        DockIntent::PullsLoaded(pulls) => {
            state.pulls = pulls;
            Vec::new()
        }
        DockIntent::SetPullSort(sort) => {
            state.pull_sort = sort;
            Vec::new()
        }
        DockIntent::SetMergeMethod(method) => {
            if matches!(method.as_str(), "squash" | "merge" | "rebase") {
                state.merge_method = method;
            }
            Vec::new()
        }
        DockIntent::PullAction { number, action } => {
            let merge_method =
                matches!(action, PrActionKind::Merge | PrActionKind::EnableAutoMerge).then(|| {
                    if state.merge_method.is_empty() {
                        "squash".to_string()
                    } else {
                        state.merge_method.clone()
                    }
                });
            vec![DockEffect::PullAction {
                number,
                action,
                merge_method,
            }]
        }
        DockIntent::OpenFolder(folder) => {
            state.folder.clone_from(&folder);
            vec![DockEffect::ListFiles(folder)]
        }
        DockIntent::OpenFile(path) => {
            if let Some(i) = state.editor_tabs.iter().position(|t| t.path == path) {
                state.active_editor = i;
                Vec::new()
            } else {
                vec![DockEffect::ReadFile(path)]
            }
        }
        DockIntent::RequestCommitDraft => vec![DockEffect::CommitDraft],
        DockIntent::Failed(error) => {
            state.error = Some(error);
            Vec::new()
        }
    }
}

fn resolve_paths(state: &DockState, path: Option<String>) -> Vec<String> {
    match path {
        Some(p) => vec![p],
        None => state.checked_paths(),
    }
}

fn paths_effect(
    state: &DockState,
    path: Option<String>,
    make: fn(Vec<String>) -> DockEffect,
) -> Vec<DockEffect> {
    let paths = resolve_paths(state, path);
    if paths.is_empty() || !state.git_writes_allowed() {
        Vec::new()
    } else {
        vec![make(paths)]
    }
}

/// One rendered patch line with its real diff coordinates.
/// `line` is 0 for headers/hunks (not commentable).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchLine {
    /// 1-based line in `side` (0 = header/hunk).
    pub line: u32,
    /// `RIGHT`, `LEFT`, or empty for headers/hunks.
    pub side: String,
    /// `added`, `removed`, `context`, `hunk`, or `header`.
    pub kind: String,
    /// Line text without the diff prefix.
    pub text: String,
}

/// Parse unified-diff patch text into commentable lines.
/// Hunk headers reset old/new counters; `+` lines take the new
/// counter (RIGHT), `-` the old (LEFT), context advances both.
#[must_use]
pub fn parse_patch_lines(patch: &str) -> Vec<PatchLine> {
    let mut out = Vec::new();
    let (mut old_line, mut new_line) = (0u32, 0u32);
    let mut in_hunk = false;
    for raw in patch.lines() {
        if let Some(rest) = raw.strip_prefix("@@ ") {
            // @@ -old[,n] +new[,n] @@
            let mut parts = rest.split_whitespace();
            let parse_start = |tok: Option<&str>, sign: char| {
                tok.and_then(|t| t.strip_prefix(sign))
                    .and_then(|t| t.split(',').next())
                    .and_then(|t| t.parse::<u32>().ok())
                    .unwrap_or(0)
            };
            old_line = parse_start(parts.next(), '-');
            new_line = parse_start(parts.next(), '+');
            in_hunk = true;
            out.push(PatchLine {
                line: 0,
                side: String::new(),
                kind: "hunk".into(),
                text: raw.into(),
            });
        } else if !in_hunk
            || raw.starts_with("diff ")
            || raw.starts_with("index ")
            || raw.starts_with("--- ")
            || raw.starts_with("+++ ")
        {
            out.push(PatchLine {
                line: 0,
                side: String::new(),
                kind: "header".into(),
                text: raw.into(),
            });
        } else if let Some(text) = raw.strip_prefix('+') {
            out.push(PatchLine {
                line: new_line,
                side: "RIGHT".into(),
                kind: "added".into(),
                text: text.into(),
            });
            new_line += 1;
        } else if let Some(text) = raw.strip_prefix('-') {
            out.push(PatchLine {
                line: old_line,
                side: "LEFT".into(),
                kind: "removed".into(),
                text: text.into(),
            });
            old_line += 1;
        } else {
            let text = raw.strip_prefix(' ').unwrap_or(raw);
            out.push(PatchLine {
                line: new_line,
                side: "RIGHT".into(),
                kind: "context".into(),
                text: text.into(),
            });
            old_line += 1;
            new_line += 1;
        }
    }
    out
}

/// Drain queued diff comments into one composer payload.
pub fn take_diff_comments(state: &mut DockState) -> Option<DockEffect> {
    if state.diff_comments.is_empty() {
        None
    } else {
        Some(DockEffect::SendDiffCommentsToComposer(std::mem::take(
            &mut state.diff_comments,
        )))
    }
}

/// Append queued diff comments below the existing draft text:
/// each comment lands after a blank line, in queue order, with
/// a trailing newline so the caret rests on a fresh line. An
/// empty queue leaves the draft untouched. This is the pure
/// half of the composer's diff-comment intake; the data layer
/// owns draft lookup, caret restore, and persistence.
#[must_use]
pub fn append_diff_comments_text(existing: &str, comments: &[DiffComment]) -> String {
    let mut text = existing.to_string();
    for comment in comments {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&comment.composer_text());
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use koko_protocol::dock::{GitFileStatus, PrMergeQueue};

    fn status() -> GitStatus {
        GitStatus {
            is_git: true,
            branch: Some("feat/x".into()),
            dirty_files: 2,
            files: vec![
                GitFileStatus {
                    path: "b.rs".into(),
                    unstaged: true,
                    ..Default::default()
                },
                GitFileStatus {
                    path: "a.rs".into(),
                    staged: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn per_file_and_bulk_stage_and_discard_confirm() {
        let mut s = DockState::default();
        reduce(&mut s, DockIntent::GitStatusLoaded(Box::new(status())));
        assert_eq!(
            reduce(&mut s, DockIntent::Stage(Some("b.rs".into()))),
            vec![DockEffect::Stage(vec!["b.rs".into()])]
        );
        reduce(&mut s, DockIntent::ToggleChecked("a.rs".into()));
        reduce(&mut s, DockIntent::ToggleChecked("b.rs".into()));
        assert_eq!(
            reduce(&mut s, DockIntent::Unstage(None)),
            vec![DockEffect::Unstage(vec!["a.rs".into(), "b.rs".into()])]
        );
        // Discard never fires without confirmation naming the files.
        assert_eq!(
            reduce(&mut s, DockIntent::RequestDiscard(None)),
            Vec::<DockEffect>::new()
        );
        assert_eq!(
            s.discard_confirm.as_deref(),
            Some(&["a.rs".to_string(), "b.rs".into()][..])
        );
        assert_eq!(
            reduce(&mut s, DockIntent::ConfirmDiscard),
            vec![DockEffect::Discard(vec!["a.rs".into(), "b.rs".into()])]
        );
    }

    #[test]
    fn writes_pause_during_operation() {
        let mut s = DockState::default();
        let mut st = status();
        st.operation = Some("rebase".into());
        reduce(&mut s, DockIntent::GitStatusLoaded(Box::new(st)));
        assert_eq!(
            reduce(&mut s, DockIntent::Stage(Some("b.rs".into()))),
            Vec::<DockEffect>::new()
        );
        assert_eq!(
            reduce(
                &mut s,
                DockIntent::Commit {
                    include_unstaged: true
                }
            ),
            Vec::<DockEffect>::new()
        );
    }

    #[test]
    fn autosave_debounce_and_conflict() {
        let mut s = DockState::default();
        reduce(
            &mut s,
            DockIntent::EditorOpened(EditorTab {
                path: "a.rs".into(),
                content: "x".into(),
                version: Some("v1".into()),
                encoding: Some("Shift_JIS".into()),
                ..Default::default()
            }),
        );
        reduce(&mut s, DockIntent::EditorEdited("y".into()));
        assert_eq!(
            reduce(&mut s, DockIntent::EditorTick),
            Vec::<DockEffect>::new()
        );
        assert_eq!(
            reduce(&mut s, DockIntent::EditorTick),
            vec![DockEffect::SaveEditor {
                path: "a.rs".into()
            }]
        );
        reduce(
            &mut s,
            DockIntent::EditorConflict {
                path: "a.rs".into(),
            },
        );
        assert_eq!(s.editor_tabs[0].save, SaveState::Conflict);
        assert_eq!(s.editor_tabs[0].encoding.as_deref(), Some("Shift_JIS"));
    }

    #[test]
    fn terminal_badge_only_when_unfocused_and_history_mask() {
        let mut s = DockState::default();
        reduce(
            &mut s,
            DockIntent::TerminalsLoaded(vec![TerminalInfo {
                id: "t1".into(),
                alive: true,
                ..Default::default()
            }]),
        );
        let note = TerminalActivityNotification {
            terminal_id: "t1".into(),
            title: "zsh".into(),
            kind: TerminalActivityKind::CommandFinished,
            exit_code: Some(1),
            ..Default::default()
        };
        assert_eq!(
            reduce(&mut s, DockIntent::TerminalActivity(note.clone())),
            vec![DockEffect::NotifyTerminal {
                terminal_id: "t1".into(),
                badge: TerminalBadge::Failed
            }]
        );
        s.open = true;
        s.tab = DockTab::Terminal;
        assert_eq!(
            reduce(&mut s, DockIntent::TerminalActivity(note)),
            Vec::<DockEffect>::new()
        );
        s.history = vec![CommandHistoryEntry {
            command: "export K=secret".into(),
            display_command: "export K=***".into(),
            secret_like: true,
            exit_code: Some(1),
            ..Default::default()
        }];
        s.history_query = "secret".into();
        assert!(
            s.history_rows().is_empty(),
            "masked rows must not match the secret"
        );
        s.history_query = "export".into();
        s.history_failures_only = true;
        assert_eq!(s.history_rows().len(), 1);
    }

    #[test]
    fn pulls_sort_queue_and_merge_method() {
        let mut s = DockState::default();
        let pr = |n, draft, mss: &str| PullRequest {
            number: n,
            is_draft: draft,
            merge_state_status: Some(mss.into()),
            ..Default::default()
        };
        let mut queued = pr(3, false, "BLOCKED");
        queued.merge_queue = Some(PrMergeQueue {
            position: 2,
            state: "QUEUED".into(),
            ..Default::default()
        });
        reduce(
            &mut s,
            DockIntent::PullsLoaded(vec![pr(1, true, "DRAFT"), pr(2, false, "CLEAN"), queued]),
        );
        let order: Vec<u64> = s.pull_rows().iter().map(|p| p.number).collect();
        assert_eq!(order, vec![3, 2, 1]);
        assert_eq!(
            DockState::queue_label(&s.pulls[2]).as_deref(),
            Some("Queued #2 (queued)")
        );
        reduce(&mut s, DockIntent::SetMergeMethod("rebase".into()));
        reduce(&mut s, DockIntent::SetMergeMethod("bogus".into()));
        assert_eq!(
            reduce(
                &mut s,
                DockIntent::PullAction {
                    number: 2,
                    action: PrActionKind::Merge
                }
            ),
            vec![DockEffect::PullAction {
                number: 2,
                action: PrActionKind::Merge,
                merge_method: Some("rebase".into())
            }]
        );
    }

    #[test]
    fn preview_zoom_and_find_wrap() {
        let mut s = DockState::default();
        reduce(&mut s, DockIntent::PreviewZoom(true));
        assert_eq!(s.preview.zoom_percent, 125);
        reduce(
            &mut s,
            DockIntent::PreviewFind {
                query: "x".into(),
                total: 2,
            },
        );
        reduce(&mut s, DockIntent::PreviewFindStep(false));
        assert_eq!(s.preview.find_index, 1);
    }

    #[test]
    fn patch_lines_carry_real_line_numbers() {
        let patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -10,3 +20,3 @@ fn x\n ctx\n-old\n+new\n tail\n@@ -30 +40 @@\n+added";
        let lines = parse_patch_lines(patch);
        let coords: Vec<(u32, &str, &str)> = lines
            .iter()
            .map(|l| (l.line, l.side.as_str(), l.kind.as_str()))
            .collect();
        assert_eq!(
            coords,
            vec![
                (0, "", "header"),
                (0, "", "header"),
                (0, "", "header"),
                (0, "", "hunk"),
                (20, "RIGHT", "context"),
                (11, "LEFT", "removed"),
                (21, "RIGHT", "added"),
                (22, "RIGHT", "context"),
                (0, "", "hunk"),
                (40, "RIGHT", "added"),
            ]
        );
    }

    #[test]
    fn diff_comments_queue_to_composer() {
        let mut s = DockState::default();
        reduce(
            &mut s,
            DockIntent::QueueDiffComment(DiffComment {
                path: "a.rs".into(),
                line: 4,
                side: "RIGHT".into(),
                body: "why?".into(),
            }),
        );
        assert_eq!(s.diff_comments[0].composer_text(), "a.rs:4 (RIGHT)\nwhy?");
        let file_level = DiffComment {
            path: "b.rs".into(),
            line: 0,
            side: "RIGHT".into(),
            body: "split?".into(),
        };
        assert_eq!(file_level.composer_text(), "b.rs\nsplit?");
        assert!(take_diff_comments(&mut s).is_some());
        assert_eq!(s.diff_comments.len(), 0);
    }

    fn comment(path: &str, line: u32, side: &str, body: &str) -> DiffComment {
        DiffComment {
            path: path.into(),
            line,
            side: side.into(),
            body: body.into(),
        }
    }

    #[test]
    fn diff_comment_queue_rejects_blank_and_removes_by_index() {
        let mut s = DockState::default();
        // Blank bodies never queue (host submit with empty editor).
        reduce(
            &mut s,
            DockIntent::QueueDiffComment(comment("a.rs", 1, "RIGHT", "  \n")),
        );
        assert_eq!(s.diff_comments.len(), 0);
        for (path, line) in [("a.rs", 1), ("b.rs", 2), ("c.rs", 3)] {
            reduce(
                &mut s,
                DockIntent::QueueDiffComment(comment(path, line, "RIGHT", "note")),
            );
        }
        // Out-of-range removal is a no-op, not a panic.
        reduce(&mut s, DockIntent::RemoveDiffComment(9));
        assert_eq!(s.diff_comments.len(), 3);
        // Removing the middle keeps the rest in queue order.
        reduce(&mut s, DockIntent::RemoveDiffComment(1));
        let paths: Vec<&str> = s.diff_comments.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["a.rs", "c.rs"]);
    }

    #[test]
    fn diff_comments_drain_exactly_once_in_order() {
        let mut s = DockState::default();
        assert!(take_diff_comments(&mut s).is_none());
        for (path, line) in [("a.rs", 1), ("b.rs", 2)] {
            reduce(
                &mut s,
                DockIntent::QueueDiffComment(comment(path, line, "LEFT", "note")),
            );
        }
        let Some(DockEffect::SendDiffCommentsToComposer(comments)) = take_diff_comments(&mut s)
        else {
            panic!("expected composer payload");
        };
        assert_eq!(comments.len(), 2);
        assert_eq!(comments[0].path, "a.rs");
        assert_eq!(comments[1].path, "b.rs");
        // Single handling: a second drain finds nothing, so the
        // same comments cannot append to the composer twice.
        assert!(take_diff_comments(&mut s).is_none());
    }

    #[test]
    fn diff_comments_append_below_draft_text() {
        let comments = [
            comment("src/lib.rs", 42, "RIGHT", "why?"),
            comment("src/main.rs", 0, "RIGHT", "split this file"),
        ];
        // Empty draft: no leading blank line.
        assert_eq!(
            append_diff_comments_text("", &comments),
            "src/lib.rs:42 (RIGHT)\nwhy?\n\nsrc/main.rs\nsplit this file\n"
        );
        // Existing text gets a blank-line separator.
        assert_eq!(
            append_diff_comments_text("look at this", &comments),
            "look at this\n\nsrc/lib.rs:42 (RIGHT)\nwhy?\n\nsrc/main.rs\nsplit this file\n"
        );
        // Existing trailing newline: still exactly one blank line.
        assert_eq!(
            append_diff_comments_text("look at this\n", &comments[..1]),
            "look at this\n\nsrc/lib.rs:42 (RIGHT)\nwhy?\n"
        );
        // Empty queue leaves the draft byte-identical.
        assert_eq!(append_diff_comments_text("keep\n", &[]), "keep\n");
        assert_eq!(append_diff_comments_text("", &[]), "");
    }
}
