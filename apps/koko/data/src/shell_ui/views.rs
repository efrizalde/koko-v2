//! Contract view shapes: bell, toasts, menus, dialogs, palette, sessions.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

/// Proposed Contract shape `BellState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BellView {
    /// Dot kind: `blocked`, `failed`, `done` or empty.
    pub dot: String,
    /// Threads needing attention.
    pub count: f64,
    /// The attention filter is on.
    pub filter_on: bool,
}

impl BellView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![text(&self.dot), num(self.count), flag(self.filter_on)])
    }
}

/// Proposed Contract shape `ToastRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToastView {
    /// Toast id.
    pub id: f64,
    /// Kind id.
    pub kind: String,
    /// Title line.
    pub title: String,
    /// Body line.
    pub body: String,
    /// Owning thread id (empty when none).
    pub thread_id: String,
    /// Action button label (empty = no button).
    pub action_label: String,
    /// The toast is sticky.
    pub sticky: bool,
}

impl ToastView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            num(self.id),
            text(&self.kind),
            text(&self.title),
            text(&self.body),
            text(&self.thread_id),
            text(&self.action_label),
            flag(self.sticky),
        ])
    }
}

/// Proposed Contract shape `MenuState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MenuView {
    /// A menu is open.
    pub open: bool,
    /// Menu test id.
    pub test_id: String,
    /// Menu width in px (0 = auto).
    pub width: f64,
    /// Anchor test id to position against.
    pub anchor_id: String,
}

impl MenuView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.test_id),
            num(self.width),
            text(&self.anchor_id),
        ])
    }
}

/// Proposed Contract shape `MenuRow` (submenus flattened by depth).
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct MenuRowView {
    /// Item id (menu-local; submenu items are `{parent}/{id}`).
    pub id: String,
    /// Reference test id.
    pub test_id: String,
    /// Label.
    pub label: String,
    /// Secondary text.
    pub detail: String,
    /// Shortcut text.
    pub shortcut: String,
    /// Icon name.
    pub icon: String,
    /// The item cannot be chosen.
    pub disabled: bool,
    /// Destructive styling.
    pub destructive: bool,
    /// Check state: -1 none, 0 unchecked, 1 checked.
    pub checked: f64,
    /// Separator row.
    pub separator: bool,
    /// The item opens a submenu (rows follow at depth+1).
    pub submenu: bool,
    /// Nesting depth.
    pub depth: f64,
}

impl MenuRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.test_id),
            text(&self.label),
            text(&self.detail),
            text(&self.shortcut),
            text(&self.icon),
            flag(self.disabled),
            flag(self.destructive),
            num(self.checked),
            flag(self.separator),
            flag(self.submenu),
            num(self.depth),
        ])
    }
}

/// Flattens a menu model into rows (submenu rows follow their
/// parent at depth 1, ids prefixed `{parent}/`). Pure.
#[must_use]
pub fn menu_rows_flatten(model: &MenuModel) -> Vec<MenuRowView> {
    pub(crate) fn push(items: &[MenuItem], prefix: &str, depth: f64, rows: &mut Vec<MenuRowView>) {
        for item in items {
            let id = if prefix.is_empty() {
                item.id.clone()
            } else {
                format!("{prefix}/{}", item.id)
            };
            rows.push(MenuRowView {
                id: id.clone(),
                test_id: item.test_id.clone(),
                label: item.label.clone(),
                detail: item.detail.clone(),
                shortcut: item.shortcut.clone(),
                icon: item.icon.to_string(),
                disabled: item.disabled,
                destructive: item.destructive,
                checked: match item.checked {
                    None => -1.0,
                    Some(false) => 0.0,
                    Some(true) => 1.0,
                },
                separator: item.separator,
                submenu: !item.submenu.is_empty(),
                depth,
            });
            if !item.submenu.is_empty() {
                push(&item.submenu, &id, depth + 1.0, rows);
            }
        }
    }
    let mut rows = Vec::new();
    push(&model.items, "", 0.0, &mut rows);
    rows
}

/// Finds a menu item by flattened row id. Pure.
#[must_use]
pub fn menu_item_find<'a>(model: &'a MenuModel, row_id: &str) -> Option<&'a MenuItem> {
    let mut parts = row_id.splitn(2, '/');
    let head = parts.next()?;
    let item = model.items.iter().find(|item| item.id == head)?;
    match parts.next() {
        None => Some(item),
        Some(rest) => {
            let mut current = item;
            for part in rest.split('/') {
                current = current.submenu.iter().find(|item| item.id == part)?;
            }
            Some(current)
        }
    }
}

/// Proposed Contract shape `RenameState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RenameView {
    /// A rename is active.
    pub active: bool,
    /// `thread` or `project`.
    pub kind: String,
    /// Renamed id.
    pub id: String,
    /// Editor text.
    pub text: String,
    /// Editor test id (`rename-{id}`).
    pub test_id: String,
}

impl RenameView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.active),
            text(&self.kind),
            text(&self.id),
            text(&self.text),
            text(&self.test_id),
        ])
    }
}

/// Proposed Contract shape `ConfirmState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConfirmView {
    /// The dialog is open.
    pub open: bool,
    /// Dialog test id.
    pub test_id: String,
    /// Title.
    pub title: String,
    /// Description.
    pub detail: String,
    /// Confirm button label.
    pub confirm_label: String,
    /// Destructive confirm styling.
    pub destructive: bool,
}

impl ConfirmView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.test_id),
            text(&self.title),
            text(&self.detail),
            text(&self.confirm_label),
            flag(self.destructive),
        ])
    }
}

/// Proposed Contract shape `HandoffState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HandoffView {
    /// The dialog is open.
    pub open: bool,
    /// Dialog title.
    pub title: String,
    /// Dialog description.
    pub description: String,
    /// Empty-state copy (shown when no rows).
    pub empty_text: String,
    /// A create is in flight.
    pub sending: bool,
    /// Failure line.
    pub error: String,
}

impl HandoffView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.title),
            text(&self.description),
            text(&self.empty_text),
            flag(self.sending),
            text(&self.error),
        ])
    }
}

/// Proposed Contract shape `WorktreeState`.
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct WorktreeView {
    /// The dialog is open.
    pub open: bool,
    /// Dialog title.
    pub title: String,
    /// Dialog description.
    pub description: String,
    /// Worktree path (mono line).
    pub path: String,
    /// Branch line (`Branch: …`).
    pub branch_line: String,
    /// Clean/merged status line.
    pub status_line: String,
    /// Blocker lines (red).
    pub blockers: Vec<String>,
    /// Show the force checkbox row.
    pub show_force: bool,
    /// Force checkbox state.
    pub force: bool,
    /// Delete-branch checkbox state.
    pub delete_branch: bool,
    /// Delete-branch checkbox enabled (merged only).
    pub delete_branch_enabled: bool,
    /// Ignored-files line (empty when none).
    pub ignored_line: String,
    /// Loading line while inspecting.
    pub loading_line: String,
    /// Failure line.
    pub error: String,
    /// Remove button label.
    pub remove_label: String,
    /// Remove button enabled.
    pub remove_enabled: bool,
    /// The worktree is gone (Done button instead).
    pub removed: bool,
    /// A call is in flight.
    pub busy: bool,
}

impl WorktreeView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.title),
            text(&self.description),
            text(&self.path),
            text(&self.branch_line),
            text(&self.status_line),
            Value::list(self.blockers.iter().map(|line| text(line)).collect()),
            flag(self.show_force),
            flag(self.force),
            flag(self.delete_branch),
            flag(self.delete_branch_enabled),
            text(&self.ignored_line),
            text(&self.loading_line),
            text(&self.error),
            text(&self.remove_label),
            flag(self.remove_enabled),
            flag(self.removed),
            flag(self.busy),
        ])
    }
}

/// Proposed Contract shape `ArchivedBar`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArchivedBarView {
    /// The bar shows (selected thread is archived).
    pub visible: bool,
    /// Archived thread id.
    pub thread_id: String,
}

impl ArchivedBarView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![flag(self.visible), text(&self.thread_id)])
    }
}

/// Proposed Contract shape `ArchivedDialog`.
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct ArchivedView {
    /// The dialog is open.
    pub open: bool,
    /// Dialog title (`Archived`).
    pub title: String,
    /// Dialog description (project name).
    pub description: String,
    /// Search text.
    pub query: String,
    /// All-projects scope.
    pub scope_all: bool,
    /// Date range id.
    pub date_range: String,
    /// Changed-files switch.
    pub has_changes: bool,
    /// Result line.
    pub result_line: String,
    /// Empty-state title.
    pub empty_title: String,
    /// Failure line.
    pub error: String,
    /// A search is in flight.
    pub loading: bool,
    /// More pages exist (Load more).
    pub has_more: bool,
}

impl ArchivedView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.title),
            text(&self.description),
            text(&self.query),
            flag(self.scope_all),
            text(&self.date_range),
            flag(self.has_changes),
            text(&self.result_line),
            text(&self.empty_title),
            text(&self.error),
            flag(self.loading),
            flag(self.has_more),
        ])
    }
}

/// Proposed Contract shape `ArchivedRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArchivedRowView {
    /// Thread id.
    pub id: String,
    /// Row test id (`archived-thread-{id}`).
    pub test_id: String,
    /// Title.
    pub title: String,
    /// Snippet or `Title match`.
    pub detail: String,
    /// Project name (all-projects scope).
    pub project_name: String,
    /// Relative time label.
    pub time_label: String,
    /// Highlighted row.
    pub selected: bool,
}

impl ArchivedRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.test_id),
            text(&self.title),
            text(&self.detail),
            text(&self.project_name),
            text(&self.time_label),
            flag(self.selected),
        ])
    }
}

/// Proposed Contract shape `PaletteState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PaletteView {
    /// The palette is open.
    pub open: bool,
    /// Search text.
    pub query: String,
    /// Input placeholder.
    pub placeholder: String,
    /// Empty-state copy (shown when no rows).
    pub empty_text: String,
    /// Highlighted row index.
    pub selected: f64,
}

impl PaletteView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.query),
            text(&self.placeholder),
            text(&self.empty_text),
            num(self.selected),
        ])
    }
}

/// Proposed Contract shape `PaletteRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PaletteRowView {
    /// Row id.
    pub id: String,
    /// Row test id (`palette-item-{id}`).
    pub test_id: String,
    /// Group label.
    pub group: String,
    /// Title.
    pub title: String,
    /// Secondary text.
    pub detail: String,
    /// Icon name.
    pub icon: String,
    /// Archived chip shows.
    pub archived: bool,
    /// Highlighted row.
    pub selected: bool,
    /// Shortcut label ("" = none).
    pub shortcut: String,
    /// Group header row (not selectable).
    pub header: bool,
}

impl PaletteRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.test_id),
            text(&self.group),
            text(&self.title),
            text(&self.detail),
            text(&self.icon),
            flag(self.archived),
            flag(self.selected),
            text(&self.shortcut),
            flag(self.header),
        ])
    }
}

/// Proposed Contract shape `CoordinatorState`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CoordinatorView {
    /// Draft purpose (`thread` / `coordinator`).
    pub purpose: String,
    /// Draft eyebrow line.
    pub eyebrow: String,
    /// Draft hint line.
    pub hint: String,
    /// Composer placeholder for the draft/thread.
    pub placeholder: String,
    /// Draft project id.
    pub project_id: String,
    /// Draft project name.
    pub project_name: String,
    /// Send refusal reason (empty = send allowed).
    pub send_reason: String,
    /// The selected thread is a Coordinator.
    pub is_coordinator: bool,
    /// Titlebar label (`Project coordinator`).
    pub titlebar_label: String,
    /// Edits-not-blocked chip (empty when enforced).
    pub chip: String,
    /// Refresh-context button label.
    pub refresh_label: String,
    /// Refresh-context enabled.
    pub refresh_enabled: bool,
    /// A create/refresh is in flight.
    pub busy: bool,
    /// Failure line.
    pub error: String,
}

impl CoordinatorView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.purpose),
            text(&self.eyebrow),
            text(&self.hint),
            text(&self.placeholder),
            text(&self.project_id),
            text(&self.project_name),
            text(&self.send_reason),
            flag(self.is_coordinator),
            text(&self.titlebar_label),
            text(&self.chip),
            text(&self.refresh_label),
            flag(self.refresh_enabled),
            flag(self.busy),
            text(&self.error),
        ])
    }
}

/// Proposed Contract shape `SessionsState`.
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct SessionsView {
    /// The dialog is open.
    pub open: bool,
    /// Dialog title.
    pub title: String,
    /// Dialog description.
    pub description: String,
    /// Search text.
    pub query: String,
    /// Search placeholder.
    pub search_placeholder: String,
    /// Agent filter label.
    pub agent_label: String,
    /// Project filter label.
    pub project_label: String,
    /// The project filter shows (scoped open).
    pub show_project_filter: bool,
    /// Primary button label.
    pub primary_label: String,
    /// Primary button enabled.
    pub primary_enabled: bool,
    /// Footer line.
    pub footer_line: String,
    /// Empty-state title.
    pub empty_title: String,
    /// Empty-state body / failure line.
    pub empty_body: String,
    /// Empty-state action label ("" = none).
    pub empty_action: String,
    /// Per-provider failure lines.
    pub errors: Vec<String>,
    /// First load is in flight.
    pub loading: bool,
    /// A resume is in flight.
    pub opening: bool,
    /// Previous button shows.
    pub show_previous: bool,
    /// Next button shows.
    pub show_next: bool,
    /// Load-more button shows.
    pub show_load_more: bool,
}

impl SessionsView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.title),
            text(&self.description),
            text(&self.query),
            text(&self.search_placeholder),
            text(&self.agent_label),
            text(&self.project_label),
            flag(self.show_project_filter),
            text(&self.primary_label),
            flag(self.primary_enabled),
            text(&self.footer_line),
            text(&self.empty_title),
            text(&self.empty_body),
            text(&self.empty_action),
            Value::list(self.errors.iter().map(|line| text(line)).collect()),
            flag(self.loading),
            flag(self.opening),
            flag(self.show_previous),
            flag(self.show_next),
            flag(self.show_load_more),
        ])
    }
}

/// Proposed Contract shape `SessionRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionRowView {
    /// Row id (`{provider}:{id}`).
    pub id: String,
    /// Provider kind.
    pub provider: String,
    /// Session title.
    pub title: String,
    /// Provider · folder subtitle.
    pub subtitle: String,
    /// Relative time label.
    pub time_label: String,
    /// `In Koko` badge shows.
    pub in_koko: bool,
    /// Highlighted row.
    pub selected: bool,
}

impl SessionRowView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.provider),
            text(&self.title),
            text(&self.subtitle),
            text(&self.time_label),
            flag(self.in_koko),
            flag(self.selected),
        ])
    }
}

/// Proposed Contract shape `SessionFilterRow`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionFilterView {
    /// Filter id (kind / project id; empty = all).
    pub id: String,
    /// Label.
    pub label: String,
    /// Detail (`Not installed`).
    pub detail: String,
    /// Chosen filter.
    pub selected: bool,
}

impl SessionFilterView {
    /// The Contract record.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.label),
            text(&self.detail),
            flag(self.selected),
        ])
    }
}
