//! Contract view shapes: dock, changes, terminal, usage, find, fork, shell.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

/// Proposed Contract shape `DockState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DockView {
    /// The dock is open.
    pub open: bool,
    /// Dock width in px.
    pub width: f64,
    /// Active panel id.
    pub active_panel: String,
    /// Active tab key.
    pub active_tab: String,
    /// The environment overlay is open.
    pub environment_open: bool,
    /// Explorer search text.
    pub explorer_query: String,
    /// Empty-state copy when no panel is open.
    pub empty_text: String,
}

impl DockView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            num(self.width),
            text(&self.active_panel),
            text(&self.active_tab),
            flag(self.environment_open),
            text(&self.explorer_query),
            text(&self.empty_text),
        ])
    }
}

/// Proposed Contract shape `DockPanelRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DockPanelView {
    /// Panel id.
    pub id: String,
    /// Panel label.
    pub label: String,
    /// The panel is open (has a tab).
    pub open: bool,
    /// The panel is active.
    pub active: bool,
}

impl DockPanelView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.label),
            flag(self.open),
            flag(self.active),
        ])
    }
}

/// Proposed Contract shape `DockTabRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DockTabView {
    /// Tab key.
    pub key: String,
    /// Tab test id (`dock-tab-{key}`).
    pub test_id: String,
    /// Tab kind id.
    pub kind: String,
    /// Tab title.
    pub title: String,
    /// Active tab.
    pub active: bool,
    /// The tab can close.
    pub closable: bool,
}

impl DockTabView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.key),
            text(&self.test_id),
            text(&self.kind),
            text(&self.title),
            flag(self.active),
            flag(self.closable),
        ])
    }
}

/// Proposed Contract shape `DockContentRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DockRowView {
    /// Row id.
    pub id: String,
    /// Row test id.
    pub test_id: String,
    /// Title.
    pub title: String,
    /// Secondary text.
    pub detail: String,
    /// Badge text.
    pub badge: String,
    /// Row kind.
    pub kind: String,
    /// Tree depth.
    pub depth: f64,
    /// Action id for `dockContentAction`.
    pub action: String,
    /// Control value (setting rows).
    pub value: String,
}

impl DockRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.test_id),
            text(&self.title),
            text(&self.detail),
            text(&self.badge),
            text(&self.kind),
            num(self.depth),
            text(&self.action),
            text(&self.value),
        ])
    }
}

/// Proposed Contract shape `ChangesState`.
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct ChangesView {
    /// Active scope id.
    pub scope: String,
    /// Caption line under the scope control.
    pub caption: String,
    /// Centered empty-state copy ("" = hidden).
    pub empty_text: String,
    /// A diff fetch is in flight.
    pub loading: bool,
    /// Visible error line ("" = none).
    pub error: String,
    /// Selected thread's project name.
    pub project_name: String,
    /// `Local`, `Worktree`, or the remote machine name.
    pub running_in: String,
    /// Current branch.
    pub branch: String,
    /// Ahead/behind detail ("" = in sync).
    pub branch_detail: String,
    /// Dirty-file count for the commit badge.
    pub commit_count: f64,
    /// The commit row can fire.
    pub commit_enabled: bool,
    /// The workspace is a git repository.
    pub is_git: bool,
    /// Why git state is unavailable ("" = none).
    pub issue: String,
    /// `#n title` of the branch PR ("" = none).
    pub pr_label: String,
    /// Branch PR number (0 = none).
    pub pr_number: f64,
    /// Picked turn id ("" = none).
    pub turn_id: String,
    /// Picked commit hash ("" = none).
    pub commit: String,
    /// File whose patch is expanded ("" = none).
    pub expanded_path: String,
    /// Expanded patch text.
    pub patch_text: String,
    /// Patch state: "", `loading`, `ready`, `binary`, `failed`.
    pub patch_state: String,
    /// The expanded patch was truncated.
    pub patch_truncated: bool,
    /// Changed-file count of the current diff.
    pub file_count: f64,
    /// A `git.commit` is in flight.
    pub commit_busy: bool,
    /// A `github.pr.create` is in flight.
    pub pr_busy: bool,
}

impl ChangesView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.scope),
            text(&self.caption),
            text(&self.empty_text),
            flag(self.loading),
            text(&self.error),
            text(&self.project_name),
            text(&self.running_in),
            text(&self.branch),
            text(&self.branch_detail),
            num(self.commit_count),
            flag(self.commit_enabled),
            flag(self.is_git),
            text(&self.issue),
            text(&self.pr_label),
            num(self.pr_number),
            text(&self.turn_id),
            text(&self.commit),
            text(&self.expanded_path),
            text(&self.patch_text),
            text(&self.patch_state),
            flag(self.patch_truncated),
            num(self.file_count),
            flag(self.commit_busy),
            flag(self.pr_busy),
        ])
    }
}

/// Proposed Contract shape `TerminalState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TerminalView {
    /// Active terminal id.
    pub active_id: String,
    /// Output text (lines joined).
    pub output: String,
    /// Input line text.
    pub input: String,
    /// The active process is alive.
    pub running: bool,
    /// Empty-state copy when no terminal exists.
    pub empty_text: String,
}

impl TerminalView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.active_id),
            text(&self.output),
            text(&self.input),
            flag(self.running),
            text(&self.empty_text),
        ])
    }
}

/// Proposed Contract shape `TerminalRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TerminalRowView {
    /// Terminal id.
    pub id: String,
    /// Tab title.
    pub title: String,
    /// The process is alive.
    pub running: bool,
    /// Active terminal.
    pub active: bool,
}

impl TerminalRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.title),
            flag(self.running),
            flag(self.active),
        ])
    }
}

/// Proposed Contract shape `UsageState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsageView {
    /// Period id.
    pub period: String,
    /// A fetch is in flight.
    pub loading: bool,
    /// Failure line.
    pub error: String,
    /// Verbatim footnote.
    pub footnote: String,
    /// Totals line.
    pub total_line: String,
}

impl UsageView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.period),
            flag(self.loading),
            text(&self.error),
            text(&self.footnote),
            text(&self.total_line),
        ])
    }
}

/// Proposed Contract shape `UsageRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsageRowView {
    /// Bucket key.
    pub key: String,
    /// Row label.
    pub label: String,
    /// Turns.
    pub turns: f64,
    /// Input tokens.
    pub input_tokens: f64,
    /// Output tokens.
    pub output_tokens: f64,
    /// Cache tokens.
    pub cache_tokens: f64,
    /// Cost label (`$1.23`).
    pub cost_label: String,
}

impl UsageRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.key),
            text(&self.label),
            num(self.turns),
            num(self.input_tokens),
            num(self.output_tokens),
            num(self.cache_tokens),
            text(&self.cost_label),
        ])
    }
}

/// Proposed Contract shape `FindState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FindView {
    /// The find bar is open.
    pub open: bool,
    /// Query text.
    pub query: String,
    /// Count label (`3 of 12`, `No results`).
    pub count_label: String,
    /// Failure line.
    pub error: String,
    /// Case-sensitive matching.
    pub case_sensitive: bool,
    /// Jump target row key/prefix.
    pub jump_key: String,
    /// Jump revision (scroll trigger).
    pub jump_rev: f64,
    /// Focus revision.
    pub focus_rev: f64,
    /// A search is in flight.
    pub loading: bool,
    /// More matches exist beyond the loaded pages and no
    /// page is in flight (load-more affordance gate).
    pub has_more: bool,
}

impl FindView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.query),
            text(&self.count_label),
            text(&self.error),
            flag(self.case_sensitive),
            text(&self.jump_key),
            num(self.jump_rev),
            num(self.focus_rev),
            flag(self.loading),
            flag(self.has_more),
        ])
    }
}

/// Proposed Contract shape `MachineState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MachineView {
    /// Row label (machine name or `All machines`).
    pub label: String,
    /// The local machine is connected.
    pub connected: bool,
    /// Warn dot (a machine is offline/link-down).
    pub warn: bool,
    /// Several machines exist (filter menu, not a shortcut).
    pub multi: bool,
    /// Footer line (`4 machines · 1 offline`).
    pub footer: String,
}

impl MachineView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.label),
            flag(self.connected),
            flag(self.warn),
            flag(self.multi),
            text(&self.footer),
        ])
    }
}

/// Proposed Contract shape `EnvironmentState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EnvironmentView {
    /// The overlay is open.
    pub open: bool,
    /// Current branch.
    pub branch: String,
    /// Base branch.
    pub base_branch: String,
    /// The thread runs in a worktree.
    pub use_worktree: bool,
    /// Worktree branch, when in one.
    pub worktree_branch: String,
    /// Provider label.
    pub provider_label: String,
    /// Model label.
    pub model: String,
    /// Permission mode label.
    pub permission_mode: String,
    /// Working directory.
    pub cwd: String,
}

impl EnvironmentView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.branch),
            text(&self.base_branch),
            flag(self.use_worktree),
            text(&self.worktree_branch),
            text(&self.provider_label),
            text(&self.model),
            text(&self.permission_mode),
            text(&self.cwd),
        ])
    }
}

/// Proposed Contract shape `AddProjectState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AddProjectView {
    /// The browser is open.
    pub open: bool,
    /// Folder being listed.
    pub path: String,
    /// Parent folder (empty at the root).
    pub parent: String,
    /// Folder names (parallel to `paths`).
    pub names: Vec<String>,
    /// Folder paths.
    pub paths: Vec<String>,
    /// More folders exist.
    pub has_more: bool,
    /// A call is in flight.
    pub loading: bool,
    /// Failure line.
    pub error: String,
}

impl AddProjectView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.path),
            text(&self.parent),
            Value::list(self.names.iter().map(|name| text(name)).collect()),
            Value::list(self.paths.iter().map(|path| text(path)).collect()),
            flag(self.has_more),
            flag(self.loading),
            text(&self.error),
        ])
    }
}

/// Proposed Contract shape `ForkState`.
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct ForkView {
    /// The sheet is open.
    pub open: bool,
    /// `fork` or `move`.
    pub mode: String,
    /// Sheet title.
    pub title: String,
    /// Chosen machine id.
    pub machine_id: String,
    /// Chosen harness kind.
    pub provider_kind: String,
    /// Hand-off note.
    pub note: String,
    /// The note fetch is in flight.
    pub note_loading: bool,
    /// Push-origin switch.
    pub push_origin: bool,
    /// Provision switch (move).
    pub provision: bool,
    /// Confirm enabled.
    pub confirm_enabled: bool,
    /// Confirm label.
    pub confirm_label: String,
    /// A confirm is in flight.
    pub sending: bool,
    /// Failure line.
    pub error: String,
    /// Target machines.
    pub machines: Vec<ForkMachineView>,
    /// Harness kinds offered.
    pub agents: Vec<String>,
}

impl ForkView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.mode),
            text(&self.title),
            text(&self.machine_id),
            text(&self.provider_kind),
            text(&self.note),
            flag(self.note_loading),
            flag(self.push_origin),
            flag(self.provision),
            flag(self.confirm_enabled),
            text(&self.confirm_label),
            flag(self.sending),
            text(&self.error),
            Value::list(
                self.machines
                    .iter()
                    .map(ForkMachineView::to_value)
                    .collect(),
            ),
            Value::list(self.agents.iter().map(|kind| text(kind)).collect()),
        ])
    }
}

/// Proposed Contract shape `ForkMachineRow`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ForkMachineView {
    /// Machine id.
    pub id: String,
    /// Machine name.
    pub name: String,
}

impl ForkMachineView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![text(&self.id), text(&self.name)])
    }
}

/// Proposed Contract shape `SpaceRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpaceRowView {
    /// Space id (empty = all spaces).
    pub id: String,
    /// Space name.
    pub name: String,
    /// Accent color.
    pub color: String,
    /// The active space.
    pub active: bool,
}

impl SpaceRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.name),
            text(&self.color),
            flag(self.active),
        ])
    }
}

/// Proposed Contract shape `ShellState` (rail, panes, zoom).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShellView {
    /// Rail page id.
    pub rail_page: String,
    /// Split direction (`right` / `down`; empty = no split).
    pub split_dir: String,
    /// Pane thread ids.
    pub panes: Vec<String>,
    /// Active pane index.
    pub active_pane: f64,
    /// Interface zoom factor.
    pub zoom: f64,
    /// Zoom label (`125%`).
    pub zoom_label: String,
    /// Zoom revision.
    pub zoom_rev: f64,
    /// Agent providers are being re-checked.
    pub agents_checking: bool,
    /// Caught-up copy for the attention-filtered sidebar.
    pub caught_up_text: String,
    /// The new-space name entry is open.
    pub new_space_open: bool,
    /// Typed new-space name.
    pub new_space_name: String,
    /// A space create is in flight.
    pub new_space_sending: bool,
    /// The entry renames an existing space.
    pub new_space_rename: bool,
}

impl ShellView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.rail_page),
            text(&self.split_dir),
            Value::list(self.panes.iter().map(|pane| text(pane)).collect()),
            num(self.active_pane),
            num(self.zoom),
            text(&self.zoom_label),
            num(self.zoom_rev),
            flag(self.agents_checking),
            text(&self.caught_up_text),
            flag(self.new_space_open),
            text(&self.new_space_name),
            flag(self.new_space_sending),
            flag(self.new_space_rename),
        ])
    }
}
