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
    PreviewServer, PullRequest, TerminalActivityNotification, TerminalInfo,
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
        // Padding is not part of the location: a padded
        // path/side/body must not leak into the draft, and
        // a blank side names no side to parenthesize.
        let (path, side, body) = (self.path.trim(), self.side.trim(), self.body.trim());
        // Line 0 is a file-level comment: no fake line number.
        if self.line == 0 {
            format!("{path}\n{body}")
        } else if side.is_empty() {
            format!("{path}:{}\n{body}", self.line)
        } else {
            format!("{path}:{} ({side})\n{body}", self.line)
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
        // Off-ladder values step to the nearest rung in the
        // pressed direction (90 -> 100 in, 75 out); values past
        // either end clamp to that end instead of resetting.
        self.zoom_percent = if direction == ZoomDirection::In {
            LADDER
                .iter()
                .copied()
                .find(|z| *z > self.zoom_percent)
                .unwrap_or(LADDER[LADDER.len() - 1])
        } else {
            LADDER
                .iter()
                .copied()
                .rev()
                .find(|z| *z < self.zoom_percent)
                .unwrap_or(LADDER[0])
        };
    }

    /// Advance find selection, wrapping.
    pub fn find_next(&mut self, direction: FindDirection) {
        if self.find_total == 0 {
            self.find_index = 0;
            return;
        }
        // Widen before stepping: a stale index at u32::MAX must
        // wrap into range, not overflow.
        let total = u64::from(self.find_total);
        let index = u64::from(self.find_index) % total;
        self.find_index = if direction == FindDirection::Forward {
            u32::try_from((index + 1) % total).unwrap_or(0)
        } else {
            u32::try_from((index + total - 1) % total).unwrap_or(0)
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
        // One row per file: a padded duplicate is the same
        // change listed twice, and a blank path names no
        // file to stage or discard.
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut rows: Vec<_> = self
            .git
            .as_ref()
            .map_or_default(|g| g.files.iter().collect::<Vec<_>>())
            .into_iter()
            .filter(|f| {
                let path = f.path.trim();
                !path.is_empty() && seen.insert(path)
            })
            .collect();
        rows.sort_by(|a, b| {
            b.conflicted
                .cmp(&a.conflicted)
                .then(a.path.trim().cmp(b.path.trim()))
        });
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
        // Padding is not identity on either side: a padded
        // check of a padded status row is that file, listed
        // once under its canonical spelling.
        let mut out: Vec<String> = Vec::new();
        for path in &self.checked {
            let path = path.trim();
            if !path.is_empty()
                && git.files.iter().any(|f| f.path.trim() == path)
                && !out.iter().any(|kept| kept == path)
            {
                out.push(path.to_string());
            }
        }
        out.sort();
        out
    }

    /// History rows after the local filter (daemon also filters; this
    /// keeps the view truthful between refreshes). Secret-like rows
    /// match on their masked display form only.
    #[must_use]
    pub fn history_rows(&self) -> Vec<&CommandHistoryEntry> {
        let q = self.history_query.trim().to_lowercase();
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
        // One row per pull: numbers start at 1, so a zero
        // or repeated number is a corrupt duplicate, not a
        // second pull to act on.
        let mut seen: BTreeSet<u64> = BTreeSet::new();
        let mut rows: Vec<_> = self
            .pulls
            .iter()
            .filter(|p| p.number != 0 && seen.insert(p.number))
            .collect();
        match self.pull_sort {
            // Queue position is the merge order within the
            // queued rank; other readiness ties break by
            // number so tied rows cannot flip with daemon
            // order between reads.
            PullSort::Readiness => rows.sort_by_key(|p| {
                (
                    readiness_rank(p),
                    p.merge_queue.as_ref().map_or(0, |q| q.position),
                    p.number,
                )
            }),
            // Recency by instant, not string: GitHub stamps
            // with fractional seconds or offsets sort
            // lexically wrong. Unparseable stamps last.
            PullSort::Updated => rows.sort_by(|a, b| {
                crate::sidebar::parse_rfc3339_ms(&b.updated_at)
                    .unwrap_or(i64::MIN)
                    .cmp(&crate::sidebar::parse_rfc3339_ms(&a.updated_at).unwrap_or(i64::MIN))
                    .then_with(|| b.updated_at.trim().cmp(a.updated_at.trim()))
                    .then(a.number.cmp(&b.number))
            }),
            PullSort::Number => rows.sort_by_key(|p| p.number),
        }
        rows
    }

    /// Merge-queue label for a pull, e.g. `Queued #2`.
    #[must_use]
    pub fn queue_label(pr: &PullRequest) -> Option<String> {
        pr.merge_queue
            .as_ref()
            .filter(|q| q.position != 0)
            .map(|q| {
                // A blank state names nothing: no empty parens,
                // and padding is not part of the state word.
                let state = q.state.trim().to_lowercase();
                if state.is_empty() {
                    format!("Queued #{}", q.position)
                } else {
                    format!("Queued #{} ({state})", q.position)
                }
            })
    }
}

/// Readiness rank: queued, clean, blocked, draft, other (lower first).
fn readiness_rank(pr: &PullRequest) -> u8 {
    // Queue positions are 1-based; a zero position is no
    // queue entry and must not outrank ready pulls.
    if pr.merge_queue.as_ref().is_some_and(|q| q.position != 0) {
        0
    } else if pr.is_draft {
        4
    } else {
        match pr
            .merge_state_status
            .as_deref()
            .map(|status| status.trim().to_ascii_uppercase())
            .as_deref()
        {
            Some("CLEAN") => 1,
            // Blocked/behind/conflicted pulls cannot merge:
            // they rank with dirty, never ahead of an
            // unknown state just because their word is not
            // "DIRTY".
            Some("DIRTY" | "BLOCKED" | "BEHIND") => 3,
            _ => 2,
        }
    }
}

mod reduce;

pub use reduce::reduce;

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
/// The hunk's declared line counts bound its content, so
/// `--- `/`+++ ` content lines stay content and the next
/// file's headers (or a `\ No newline` marker, which consumes
/// no line) are not mistaken for context.
#[must_use]
pub fn parse_patch_lines(patch: &str) -> Vec<PatchLine> {
    let mut out = Vec::new();
    let (mut old_line, mut new_line) = (0u32, 0u32);
    // Lines each side still owes the current hunk.
    let (mut old_left, mut new_left) = (0u32, 0u32);
    for raw in patch.lines() {
        if let Some(rest) = raw.strip_prefix("@@ ") {
            // @@ -old[,n] +new[,n] @@ (an omitted count is 1)
            let mut parts = rest.split_whitespace();
            // A range that does not parse makes the whole header
            // malformed: both counts drop to zero so following
            // lines render as headers, never as commentable
            // lines numbered 0 (which would attach to the file).
            let parse_range = |tok: Option<&str>, sign: char| -> Option<(u32, u32)> {
                let range = tok.and_then(|t| t.strip_prefix(sign))?;
                // Digits only: u32 parsing alone accepts a
                // leading '+', so `-+1` / `++2` would parse
                // as a real hunk range.
                let number = |text: &str| -> Option<u32> {
                    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
                        return None;
                    }
                    text.parse::<u32>().ok()
                };
                let (start, count) = match range.split_once(',') {
                    Some((start, count)) => (start, number(count)?),
                    None => (range, 1),
                };
                Some((number(start)?, count))
            };
            // A zero start is only real with a zero count
            // (new/deleted file: `-0,0` / `+0,0`); `-0,2`
            // would number content lines 0, the file-level
            // coordinate, so it is malformed like any other
            // unparseable range.
            let valid = |range: Option<(u32, u32)>| {
                range.filter(|(start, count)| *start > 0 || *count == 0)
            };
            // The closing `@@` is part of the header: without
            // it the line is not a hunk header at all, and
            // following lines must not take its coordinates.
            let old_range = valid(parse_range(parts.next(), '-'));
            let new_range = valid(parse_range(parts.next(), '+'));
            let closed = parts.next().is_some_and(|tok| tok.starts_with("@@"));
            match (old_range, new_range) {
                (Some(old), Some(new)) if closed => {
                    (old_line, old_left) = old;
                    (new_line, new_left) = new;
                }
                _ => {
                    (old_line, old_left, new_line, new_left) = (0, 0, 0, 0);
                }
            }
            out.push(PatchLine {
                line: 0,
                side: String::new(),
                kind: "hunk".into(),
                text: raw.into(),
            });
        } else if (old_left == 0 && new_left == 0)
            || raw.starts_with('\\')
            // Per-side bounds: a `+`/`-`/context line past
            // its side's declared count is the next file's
            // header (or malformed), never commentable
            // content numbered past the hunk.
            || (raw.starts_with('+') && new_left == 0)
            || (raw.starts_with('-') && old_left == 0)
            || (!raw.starts_with(['+', '-']) && (old_left == 0 || new_left == 0))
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
            new_line = new_line.saturating_add(1);
            new_left = new_left.saturating_sub(1);
        } else if let Some(text) = raw.strip_prefix('-') {
            out.push(PatchLine {
                line: old_line,
                side: "LEFT".into(),
                kind: "removed".into(),
                text: text.into(),
            });
            old_line = old_line.saturating_add(1);
            old_left = old_left.saturating_sub(1);
        } else {
            let text = raw.strip_prefix(' ').unwrap_or(raw);
            out.push(PatchLine {
                line: new_line,
                side: "RIGHT".into(),
                kind: "context".into(),
                text: text.into(),
            });
            old_line = old_line.saturating_add(1);
            new_line = new_line.saturating_add(1);
            old_left = old_left.saturating_sub(1);
            new_left = new_left.saturating_sub(1);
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
mod tests;
