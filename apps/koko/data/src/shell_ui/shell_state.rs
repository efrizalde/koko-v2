//! Terminal, usage, find, add-project, and fork state; the `ShellUi` root.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

/// One terminal in the dock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalUi {
    /// Terminal id.
    pub id: String,
    /// Owning thread.
    pub thread_id: String,
    /// Tab title.
    pub title: String,
    /// Output lines (capped).
    pub lines: Vec<String>,
    /// Partial last line (no newline yet).
    pub partial: String,
    /// The process is alive.
    pub running: bool,
    /// A subscribe ask was issued and has not since
    /// been refused or lost with the socket: output is
    /// expected to arrive. Cleared on a refused
    /// subscribe and on disconnect, so the next list
    /// re-asks instead of leaving a silent tab.
    pub subscribed: bool,
    /// Input line text.
    pub input: String,
}

/// Appends terminal output text to the line buffer. Pure.
pub fn terminal_append(lines: &mut Vec<String>, partial: &mut String, text: &str) {
    let mut rest = text;
    while let Some(at) = rest.find('\n') {
        let (head, tail) = rest.split_at(at);
        partial.push_str(head.strip_suffix('\r').unwrap_or(head));
        lines.push(std::mem::take(partial));
        rest = &tail[1..];
    }
    partial.push_str(rest);
    if lines.len() > MAX_TERMINAL_LINES {
        let drop = lines.len() - MAX_TERMINAL_LINES;
        lines.drain(..drop);
    }
}

/// The usage page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsageUi {
    /// Period id: `7d`, `30d` or `all`.
    pub period: String,
    /// Summary buckets.
    pub buckets: Vec<UsageBucket>,
    /// Raw `usage.limits` result.
    pub limits: Json,
    /// A fetch is in flight.
    pub loading: bool,
    /// Last failure line.
    pub error: String,
}

/// Usage totals over buckets. Pure.
#[must_use]
pub fn usage_totals(buckets: &[UsageBucket]) -> (u64, u64, u64, u64, f64) {
    buckets.iter().fold((0, 0, 0, 0, 0.0), |acc, bucket| {
        (
            acc.0 + bucket.turns,
            acc.1 + bucket.input_tokens,
            acc.2 + bucket.output_tokens,
            acc.3 + bucket.cache_tokens,
            acc.4 + bucket.cost_usd,
        )
    })
}

/// Flattens a raw limits payload into label/value rows. Pure.
#[must_use]
pub fn limits_rows(limits: &Json) -> Vec<(String, String)> {
    pub(crate) fn render(value: &Json) -> Option<String> {
        match value {
            Json::String(text) => Some(text.clone()),
            Json::Bool(flag) => Some(if *flag { "On" } else { "Off" }.to_string()),
            Json::Number(number) => Some(number.to_string()),
            _ => None,
        }
    }
    pub(crate) fn entry_row(entry: &serde_json::Map<String, Json>) -> Option<(String, String)> {
        let label = entry.get("label").and_then(Json::as_str)?;
        let value = render(entry.get("value")?)?;
        Some((label.to_string(), value))
    }
    let mut rows: Vec<(String, String)> = Vec::new();
    match limits {
        Json::Object(map) => {
            for (key, value) in map {
                match value {
                    Json::Object(inner) => {
                        for (inner_key, inner_value) in inner {
                            if let Some(rendered) = render(inner_value) {
                                rows.push((format!("{key} \u{b7} {inner_key}"), rendered));
                            }
                        }
                    }
                    Json::Array(items) => {
                        for item in items {
                            if let Json::Object(entry) = item
                                && let Some(row) = entry_row(entry)
                            {
                                rows.push(row);
                            }
                        }
                    }
                    other => {
                        if let Some(rendered) = render(other) {
                            rows.push((key.clone(), rendered));
                        }
                    }
                }
            }
        }
        Json::Array(items) => {
            for item in items {
                if let Json::Object(entry) = item
                    && let Some(row) = entry_row(entry)
                {
                    rows.push(row);
                }
            }
        }
        _ => {}
    }
    rows
}

/// In-thread find (`threads.find`).
#[derive(Debug, Clone, Default)]
pub struct FindUi {
    /// The find bar is open.
    pub open: bool,
    /// Core find state.
    pub state: FindState,
    /// Thread the state answers.
    pub thread_id: String,
    /// Row key (or block-id prefix) to scroll to.
    pub jump_key: String,
    /// Bumps on every jump (Contract scroll trigger).
    pub jump_rev: u64,
    /// A jump waits for an older page.
    pub pending_jump: bool,
    /// Bumps when the bar should take focus.
    pub focus_rev: u64,
    /// Reading position `(seq, offset)` captured when the
    /// search started: the first hit at/after it becomes
    /// current.
    pub reading: Option<(i64, u32)>,
    /// The query was cleared with an answer still in
    /// flight: clearing issues no new ask for the link to
    /// stale-drop against, so the next find answer (or
    /// failure) is the cleared query's and drops here.
    /// Any new ask clears this first.
    pub stale_answer: bool,
}

/// The jump target for a hit: the holding block's id (row keys
/// are the block id or `{block id}:{index}` for prose rows, so
/// the Contract scrolls to the first row whose key equals or
/// starts with this). Pure.
#[must_use]
pub fn find_jump_key(hit: &koko_protocol::surfaces::ThreadFindHit, blocks: &[Block]) -> String {
    if let Some(block) = blocks.iter().find(|block| block.seq() == hit.seq) {
        return block.id();
    }
    match hit.part.as_str() {
        "input" | "output" => format!("tool:{}", hit.item_id),
        "message" => format!("user:{}", hit.item_id),
        _ => hit.item_id.clone(),
    }
}

/// The concrete row key holding a hit: walks the hit block's
/// text rows (matched by seq, so settled-answer `answer:`
/// rows count) with the same char cursor the highlight
/// segments use and returns the row whose span covers the
/// hit offset. Falls back to the block's first row, then the
/// block key itself. Pure.
#[must_use]
pub fn find_jump_row_key(
    rows: &[koko_core::transcript::TranscriptRow],
    hit: &koko_protocol::surfaces::ThreadFindHit,
    blocks: &[Block],
) -> String {
    let offset = hit.offset as usize;
    let mut first: Option<String> = None;
    let mut cursor = 0usize;
    for r in rows {
        if find_row_seq(r, blocks) != Some(hit.seq) {
            continue;
        }
        if first.is_none() {
            first = Some(r.key.clone());
        }
        if matches!(r.kind, "prose" | "user" | "thinking") {
            let len = r.text.chars().count();
            if offset < cursor + len {
                return r.key.clone();
            }
            cursor += len;
        }
    }
    first.unwrap_or_else(|| find_jump_key(hit, blocks))
}

/// The seq a rendered row belongs to, for find's reading
/// position: the longest block id the row key extends, else
/// the turn a turn-keyed row names. Pure.
#[must_use]
pub fn find_row_seq(row: &koko_core::transcript::TranscriptRow, blocks: &[Block]) -> Option<i64> {
    let turn_seq = |turn: &str, last: bool| {
        let seqs = blocks
            .iter()
            .filter(|block| block.turn_id() == turn)
            .map(|block| block.seq());
        if last { seqs.max() } else { seqs.min() }
    };
    if let Some(rest) = row.key.strip_prefix("answer:") {
        let message_id = rest.split(':').next().unwrap_or(rest);
        if let Some(block) = blocks.iter().find(|block| match block {
            Block::Assistant { id, .. } => id == message_id,
            _ => false,
        }) {
            return Some(block.seq());
        }
    }
    if let Some(message_id) = row.key.strip_prefix("thinking:")
        && let Some(block) = blocks.iter().find(|block| match block {
            Block::Assistant { id, .. } => id == message_id,
            _ => false,
        })
    {
        return Some(block.seq());
    }
    match row.kind {
        "work" | "thinking" if row.key.starts_with("thinking-live:") => {
            return turn_seq(row.key.trim_start_matches("thinking-live:"), false);
        }
        "work" => return turn_seq(row.key.trim_start_matches("work:"), false),
        "failure" => return turn_seq(row.key.trim_start_matches("failure:"), true),
        "stopped" => return turn_seq(row.key.trim_start_matches("stopped:"), true),
        "footer" => return turn_seq(row.key.trim_start_matches("footer:"), true),
        "files" => return turn_seq(row.key.trim_start_matches("files:"), true),
        "file" => {
            let rest = row.key.trim_start_matches("file:");
            let turn = rest.rsplit_once(':').map_or(rest, |(turn, _)| turn);
            return turn_seq(turn, true);
        }
        "result" | "diffrun" => {
            let rest = row.key.trim_start_matches("result:");
            let call = rest.split('r').next().unwrap_or(rest);
            if let Some(block) = blocks
                .iter()
                .find(|block| block.id() == format!("tool:{call}"))
            {
                return Some(block.seq());
            }
        }
        _ => {}
    }
    let mut best: Option<(usize, i64)> = None;
    for block in blocks {
        let id = block.id();
        if row.key == id {
            return Some(block.seq());
        }
        let extends = row.key.strip_prefix(&id).is_some_and(|rest| {
            rest.starts_with(':')
                || rest.starts_with('p')
                || rest.starts_with('t')
                || rest.starts_with('c')
                || rest.starts_with('i')
                || rest.starts_with('r')
                || rest.starts_with('l')
        });
        if extends && best.is_none_or(|(len, _)| id.len() > len) {
            best = Option::from((id.len(), block.seq()));
        }
    }
    best.map(|(_, seq)| seq)
}

/// Wrapped line count estimate for `text` at `chars_per_line`.
#[must_use]
pub fn find_wrapped_lines(text: &str, chars_per_line: usize) -> usize {
    let mut lines = 0usize;
    for part in text.split('\n') {
        let len = part.chars().count();
        lines += len.div_ceil(chars_per_line.max(1)).max(1);
    }
    lines.max(1)
}

/// Estimated rendered height (CSS px) of a transcript row,
/// for find's reading-position centre. Pure.
#[must_use]
pub fn find_row_height(row: &koko_core::transcript::TranscriptRow) -> f64 {
    let lines = |text: &str, cpl: usize| find_wrapped_lines(text, cpl) as f64;
    match row.kind {
        "spacer" => 188.0,
        "earlier" => 48.0,
        "date" => 49.0,
        "empty" => 60.0,
        // Bubble wrap 2 + 14 around a 6 + 6 padded bubble at
        // 23px line-height; the hover footer overlays the gap,
        // no height of its own.
        "user" | "pendinguser" => 28.0 + lines(&row.text, 78) * 23.0,
        "userimage" => 74.0,
        "prompttoggle" => 24.0,
        "prose" => 4.0 + lines(&row.text, 92) * 23.0,
        "thinking" => {
            if row.expanded {
                6.0 + lines(&row.text, 92) * 20.0
            } else {
                28.0
            }
        }
        "code" => 24.0 + lines(&row.text, 88) * 18.0,
        "diff" => 16.0 + lines(&row.detail_text, 88) * 18.0,
        "tablerow" | "caption" => 28.0,
        "work" => 36.0,
        "tool" | "run" | "launchgroup" | "launchmember" => 30.0,
        "result" | "diffrun" => {
            if row.expanded {
                12.0 + lines(&row.detail_text, 88) * 18.0
            } else {
                28.0
            }
        }
        "failure" => 96.0 + lines(&row.detail, 88) * 18.0,
        "footer" => 34.0,
        "stopped" | "waiting" | "sendfailed" => 28.0,
        "files" => 36.0,
        "file" => 28.0,
        "image" => 190.0,
        "visual" => 260.0,
        "approval" => 64.0,
        "task" | "marker" | "notice" | "system" | "pr" => 40.0,
        _ => 28.0,
    }
}

/// The fork / move-to-machine sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct ForkUi {
    /// `fork` or `move`.
    pub mode: &'static str,
    /// Source thread id.
    pub thread_id: String,
    /// Chosen target machine.
    pub machine_id: Option<String>,
    /// Chosen harness kind.
    pub provider_kind: String,
    /// Hand-off note for the receiving agent.
    pub note: String,
    /// The note fetch is in flight.
    pub note_loading: bool,
    /// Push the branch to origin first.
    pub push_origin: bool,
    /// Provision the project on the target (move).
    pub provision: bool,
    /// A confirm call is in flight.
    pub sending: bool,
    /// Last failure line.
    pub error: String,
}

/// All shell-surface state (the parent adds one field to `Koko`).
#[derive(Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct ShellUi {
    /// Toast stack (newest last).
    pub toasts: Vec<Toast>,
    /// Next toast id.
    pub toast_seq: u64,
    /// Agent-toast dedupe keys (`{thread}:{seq}:{kind}`).
    pub announced: BTreeSet<String>,
    /// The daemon `notifications` gate for agent toasts.
    pub notifications_enabled: bool,
    /// The app window is focused (toast suppression + OS path).
    pub window_focused: bool,
    /// OS notification awaiting the platform layer.
    pub os_notice: Option<OsNotice>,
    /// Open menu, when one is open.
    pub menu: Option<OpenMenu>,
    /// Inline rename in progress.
    pub rename: Option<RenameState>,
    /// Open confirmation dialog.
    pub confirm: Option<Confirm>,
    /// Open hand-off dialog.
    pub handoff: Option<HandoffUi>,
    /// Open new-space entry.
    pub new_space: Option<NewSpaceUi>,
    /// Open worktree cleanup dialog.
    pub worktree: Option<WorktreeUi>,
    /// Archived dialog state.
    pub archived: ArchivedUi,
    /// The selected archived thread's snapshot (bar + read-only page).
    pub archived_selected: Option<ThreadSummary>,
    /// Command palette state.
    pub palette: PaletteUi,
    /// Previously selected thread (`Go back` target).
    pub prev_selected_id: Option<String>,
    /// Draft purpose (thread vs coordinator) + picked project.
    pub draft: CoordinatorDraft,
    /// A `coordinator.open` in flight.
    pub coord_pending: Option<CoordPending>,
    /// A context refresh is in flight.
    pub coord_refreshing: bool,
    /// Tokens the coordinator's context has used.
    pub coord_context_tokens: Option<u64>,
    /// Local coordinator overrides by project id.
    pub coord_overrides: HashMap<String, CoordinatorOverrides>,
    /// Last coordinator failure line.
    pub coord_error: String,
    /// Sessions dialog state.
    pub sessions: SessionsUi,
    /// Right dock state.
    pub dock: DockUi,
    /// Dock terminals.
    pub terminals: Vec<TerminalUi>,
    /// Terminal input lines in flight, by ask tag
    /// (`terminals.input:<seq>` -> terminal id + line).
    /// The line clears from the input box at send time,
    /// so a refused send restores it from here instead
    /// of losing the typed command silently. Each send
    /// is its own ask: a later send supersedes nothing.
    pub terminal_pending_inputs: HashMap<String, (String, String)>,
    /// Next terminal-input ask sequence.
    pub terminal_input_seq: u64,
    /// Dock tasks for `tasks_thread`.
    pub tasks: Vec<TaskSummary>,
    /// Thread the task list answers.
    pub tasks_thread: String,
    /// A tasks fetch is in flight.
    pub tasks_loading: bool,
    /// Changes (Diff) panel state.
    pub changes: DockChangesUi,
    /// Explorer search results.
    pub explorer_files: Vec<String>,
    /// Explorer query the results answer.
    pub explorer_query: String,
    /// An explorer search is in flight.
    pub explorer_loading: bool,
    /// Usage page state.
    pub usage: UsageUi,
    /// Find state.
    pub find: FindUi,
    /// Spaces from `spaces.list`.
    pub spaces: Vec<Space>,
    /// `spaces.list` has answered.
    pub spaces_loaded: bool,
    /// Active space filter (`None` = all spaces).
    pub active_space: Option<String>,
    /// Machines from `network.status` (empty = single machine).
    pub machines: Vec<MachineChoice>,
    /// Machine filter (`None` = all machines).
    pub machine_filter: Option<String>,
    /// Split panes (thread ids; empty = single pane).
    pub panes: Vec<String>,
    /// Active pane index.
    pub active_pane: usize,
    /// Split direction (`right` / `down`).
    pub split_dir: &'static str,
    /// Rail page (`home`, `notes`, `tasks`, `schedules`, `pulls`, `usage`).
    pub rail_page: String,
    /// Interface zoom (runtime mirror of the local pref).
    pub zoom: f64,
    /// Bumps when zoom changes (parent persists + applies).
    pub zoom_rev: u64,
    /// Agent providers are being re-checked.
    pub agents_checking: bool,
    /// Add-project browser state.
    /// Open fork/move sheet.
    pub fork: Option<ForkUi>,
    /// Hand-off create awaiting its thread event.
    pub pending_handoff_thread: Option<String>,
    /// A `threads.release` awaits its toast.
    pub pending_release: bool,
    /// UI state changed; the parent should persist.
    pub persist_dirty: bool,
    /// Latest issued generation per repeated surface call
    /// (palette/archived/explorer search, tasks, usage,
    /// coordinator refresh, fork note, worktree, dock
    /// changes reads, sessions list). Answers carry their
    /// generation in the tag; an answer older than the
    /// latest issue is stale and drops instead of folding
    /// over the current query/thread/dialog.
    pub surface_generations: HashMap<String, u64>,
}

impl Default for ShellUi {
    fn default() -> Self {
        Self {
            toasts: Vec::new(),
            toast_seq: 0,
            announced: BTreeSet::new(),
            notifications_enabled: true,
            window_focused: true,
            os_notice: None,
            menu: None,
            rename: None,
            confirm: None,
            handoff: None,
            new_space: None,
            worktree: None,
            archived: ArchivedUi {
                date_range: "all".to_string(),
                ..ArchivedUi::default()
            },
            archived_selected: None,
            palette: PaletteUi::default(),
            prev_selected_id: None,
            draft: CoordinatorDraft {
                purpose: DraftPurpose::Thread,
                project_id: None,
                project_name: None,
            },
            coord_pending: None,
            coord_refreshing: false,
            coord_context_tokens: None,
            coord_overrides: HashMap::new(),
            coord_error: String::new(),
            sessions: SessionsUi::default(),
            dock: DockUi::default(),
            changes: DockChangesUi::default(),
            terminals: Vec::new(),
            terminal_pending_inputs: HashMap::new(),
            terminal_input_seq: 0,
            tasks: Vec::new(),
            tasks_thread: String::new(),
            tasks_loading: false,
            explorer_files: Vec::new(),
            explorer_query: String::new(),
            explorer_loading: false,
            usage: UsageUi {
                period: "30d".to_string(),
                ..UsageUi::default()
            },
            find: FindUi::default(),
            spaces: Vec::new(),
            spaces_loaded: false,
            active_space: None,
            machines: Vec::new(),
            machine_filter: None,
            panes: Vec::new(),
            active_pane: 0,
            split_dir: "right",
            rail_page: "home".to_string(),
            zoom: 1.0,
            zoom_rev: 0,
            agents_checking: false,
            fork: None,
            pending_handoff_thread: None,
            pending_release: false,
            persist_dirty: false,
            surface_generations: HashMap::new(),
        }
    }
}
