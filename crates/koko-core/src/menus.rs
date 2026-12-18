//! Pure menu models for the M5 surfaces: sidebar thread rows, the
//! titlebar, projects, child rows, the bell, machines, the app
//! menu, and hand-off targets.
//!
//! The models are data only: stable ids, verbatim labels, gates,
//! disabled/destructive/checked state, and the action the shell
//! runs. There is no delete, no copy, and no same-machine fork
//! anywhere; fork/move appear only with another-machine targets.

use crate::sidebar::provider_label;

/// Which RPC stops a child thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopRoute {
    /// Subagent mirrors stop through the task runtime.
    TasksStop,
    /// Delegated children stop by interrupting their turn.
    ThreadsInterrupt,
}

impl StopRoute {
    /// The daemon method for this route.
    #[must_use]
    pub fn method(self) -> &'static str {
        match self {
            Self::TasksStop => "tasks.stop",
            Self::ThreadsInterrupt => "threads.interrupt",
        }
    }
}

/// What choosing a menu item does. The shell maps these to daemon
/// calls and local state changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    /// Nothing (labels and separators).
    None,
    /// Start an inline thread rename.
    RenameThread,
    /// Pin or unpin the thread.
    TogglePin,
    /// Mark the thread unread.
    MarkUnread,
    /// Move the thread out of its Older group.
    MoveOutOfOlder,
    /// Toggle "Never move to Older".
    ToggleKeepOutOfOlder,
    /// Open the hand-off dialog (or hand off to `target` directly).
    OpenHandoff {
        /// Provider kind to hand off to, when chosen directly.
        target: Option<String>,
    },
    /// Open the fork-to-another-machine sheet.
    ForkToMachine,
    /// Open the continue-on-another-machine sheet.
    MoveToMachine,
    /// Open the thread in a right split.
    OpenRight,
    /// Open the thread in a below split.
    OpenBelow,
    /// Split the current pane right.
    SplitRight,
    /// Split the current pane down.
    SplitDown,
    /// Expand the current split pane.
    ExpandPane,
    /// Close the current split pane.
    ClosePane,
    /// Open the child row's parent thread.
    OpenParent,
    /// Open the child thread itself.
    OpenChild,
    /// Dismiss the child row from the sidebar.
    DismissChild,
    /// Stop a child thread.
    StopChild {
        /// Route the stop takes.
        route: StopRoute,
    },
    /// Remove the thread's worktree (dialog first).
    RemoveWorktree,
    /// Archive the thread (Undo toast follows).
    ArchiveThread,
    /// Refresh the Coordinator's context.
    RefreshContext,
    /// Start a new thread in the project.
    NewThread,
    /// Open the resume-session dialog for the project.
    ResumeSession,
    /// Start an inline project rename.
    RenameProject,
    /// Open the group project's repositories dialog.
    Repositories,
    /// Move the project up in the sidebar order.
    MoveProjectUp,
    /// Move the project down in the sidebar order.
    MoveProjectDown,
    /// Move the project to a space (`None` = new space).
    MoveToSpace {
        /// Target space id, or `None` for "New space…".
        space_id: Option<String>,
    },
    /// Add the project to another machine.
    ProvisionProject,
    /// Remove the project (immediate; the folder stays).
    RemoveProject,
    /// Toggle the bell's attention filter.
    ToggleAttentionFilter,
    /// Dismiss every attention item.
    DismissAllAttention,
    /// Open Settings at a section.
    OpenSettings {
        /// Settings section id.
        section: &'static str,
    },
    /// Filter the sidebar by machine (`None` = all machines).
    FilterMachine {
        /// Machine id, or `None` for "All machines".
        machine_id: Option<String>,
    },
    /// Add a project (folder picker).
    AddProject,
    /// Open the command palette / shortcuts list.
    CommandsAndShortcuts,
    /// Zoom the interface in.
    ZoomIn,
    /// Zoom the interface out.
    ZoomOut,
    /// Reset the interface zoom.
    ZoomActualSize,
    /// Reload agent providers.
    ReloadAgents,
    /// Open Settings at Agents.
    AgentSettings,
    /// Open the About surface.
    About,
}

/// One menu row.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct MenuItem {
    /// Stable item id (menu-local).
    pub id: String,
    /// Reference test id.
    pub test_id: String,
    /// Verbatim label.
    pub label: String,
    /// Secondary text (status, model, branch).
    pub detail: String,
    /// Keyboard shortcut text, when the item has one.
    pub shortcut: String,
    /// Icon name for the shell's glyph set.
    pub icon: &'static str,
    /// The item cannot be chosen.
    pub disabled: bool,
    /// Destructive styling.
    pub destructive: bool,
    /// Check state for checkable items.
    pub checked: Option<bool>,
    /// This row is a separator.
    pub separator: bool,
    /// A confirmation dialog stands between the pick and the act.
    pub requires_confirmation: bool,
    /// What choosing the item does.
    pub action: MenuAction,
    /// Submenu items, when the item opens one.
    pub submenu: Vec<MenuItem>,
}

impl MenuItem {
    fn new(
        id: &str,
        test_id: String,
        label: String,
        icon: &'static str,
        action: MenuAction,
    ) -> Self {
        Self {
            id: id.to_string(),
            test_id,
            label,
            detail: String::new(),
            shortcut: String::new(),
            icon,
            disabled: false,
            destructive: false,
            checked: None,
            separator: false,
            requires_confirmation: false,
            action,
            submenu: Vec::new(),
        }
    }

    fn separator() -> Self {
        Self {
            id: "separator".to_string(),
            test_id: String::new(),
            label: String::new(),
            detail: String::new(),
            shortcut: String::new(),
            icon: "",
            disabled: true,
            destructive: false,
            checked: None,
            separator: true,
            requires_confirmation: false,
            action: MenuAction::None,
            submenu: Vec::new(),
        }
    }

    fn label(text: &str) -> Self {
        Self {
            id: "label".to_string(),
            test_id: String::new(),
            label: text.to_string(),
            detail: String::new(),
            shortcut: String::new(),
            icon: "",
            disabled: true,
            destructive: false,
            checked: None,
            separator: false,
            requires_confirmation: false,
            action: MenuAction::None,
            submenu: Vec::new(),
        }
    }
}

/// A whole menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuModel {
    /// Reference test id of the menu.
    pub test_id: &'static str,
    /// Menu width in px, when the reference fixes one.
    pub width: Option<u32>,
    /// Rows in display order.
    pub items: Vec<MenuItem>,
}

/// Inputs for the sidebar thread-row menu.
#[derive(Debug, Clone, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct ThreadMenuInput {
    /// Thread id.
    pub thread_id: String,
    /// The thread is pinned.
    pub pinned: bool,
    /// The thread is already unread.
    pub unread: bool,
    /// The thread sits in Older (`older_at` set).
    pub in_older: bool,
    /// "Never move to Older" is set.
    pub keep_out_of_older: bool,
    /// The thread is a project Coordinator.
    pub coordinator: bool,
    /// Another-machine fork targets exist.
    pub fork_targets: usize,
    /// The thread already moved to another machine.
    pub moved: bool,
    /// "Open to right" is available.
    pub can_open_right: bool,
    /// "Open below" is available.
    pub can_open_below: bool,
    /// Worktree branch, when the thread runs in a worktree.
    pub worktree_branch: Option<String>,
}

/// The sidebar thread-row context menu (`thread-menu`).
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)]
pub fn thread_menu(input: &ThreadMenuInput) -> MenuModel {
    let id = &input.thread_id;
    let mut items = vec![
        MenuItem::new(
            "rename",
            format!("thread-menu-rename-{id}"),
            "Rename thread".to_string(),
            "pencil",
            MenuAction::RenameThread,
        ),
        MenuItem::new(
            "pin",
            format!("thread-menu-pin-{id}"),
            if input.pinned { "Unpin" } else { "Pin" }.to_string(),
            if input.pinned { "pin-filled" } else { "pin" },
            MenuAction::TogglePin,
        ),
    ];
    let mut mark_unread = MenuItem::new(
        "mark-unread",
        "thread-menu-mark-unread".to_string(),
        "Mark unread".to_string(),
        "bell",
        MenuAction::MarkUnread,
    );
    mark_unread.disabled = input.unread;
    items.push(mark_unread);
    if input.in_older && !input.pinned {
        items.push(MenuItem::new(
            "move-out-of-older",
            "thread-menu-move-out-of-older".to_string(),
            "Move out of Older".to_string(),
            "arrow-up",
            MenuAction::MoveOutOfOlder,
        ));
    }
    if !input.coordinator {
        let mut keep = MenuItem::new(
            "keep-out-of-older",
            "thread-menu-keep-out-of-older".to_string(),
            "Never move to Older".to_string(),
            "clock-off",
            MenuAction::ToggleKeepOutOfOlder,
        );
        keep.checked = Some(input.keep_out_of_older);
        items.push(keep);
    }
    items.push(MenuItem::new(
        "handoff",
        format!("thread-menu-handoff-{id}"),
        "Hand off to another agent".to_string(),
        "handoff",
        MenuAction::OpenHandoff { target: None },
    ));
    if input.fork_targets > 0 {
        items.push(MenuItem::new(
            "fork-machine",
            format!("thread-menu-fork-machine-{id}"),
            "Fork to another machine…".to_string(),
            "laptop",
            MenuAction::ForkToMachine,
        ));
        if !input.moved {
            items.push(MenuItem::new(
                "move-machine",
                format!("thread-menu-move-machine-{id}"),
                "Continue on another machine…".to_string(),
                "laptop",
                MenuAction::MoveToMachine,
            ));
        }
    }
    items.push(MenuItem::separator());
    let mut right = MenuItem::new(
        "right",
        format!("thread-menu-right-{id}"),
        "Open to right".to_string(),
        "split-right",
        MenuAction::OpenRight,
    );
    right.disabled = !input.can_open_right;
    items.push(right);
    let mut below = MenuItem::new(
        "below",
        format!("thread-menu-below-{id}"),
        "Open below".to_string(),
        "split-down",
        MenuAction::OpenBelow,
    );
    below.disabled = !input.can_open_below;
    items.push(below);
    items.push(MenuItem::separator());
    if let Some(branch) = &input.worktree_branch {
        let mut remove = MenuItem::new(
            "worktree-cleanup",
            format!("thread-menu-worktree-cleanup-{id}"),
            "Remove worktree…".to_string(),
            "worktree",
            MenuAction::RemoveWorktree,
        );
        remove.requires_confirmation = true;
        items.push(remove);
        let mut branch_row = MenuItem::new(
            "worktree-branch",
            format!("thread-menu-worktree-branch-{id}"),
            "Branch".to_string(),
            "branch",
            MenuAction::None,
        );
        branch_row.detail.clone_from(branch);
        branch_row.disabled = true;
        items.push(branch_row);
    }
    let mut archive = MenuItem::new(
        "archive",
        format!("thread-menu-archive-{id}"),
        "Archive".to_string(),
        "archive",
        MenuAction::ArchiveThread,
    );
    archive.destructive = true;
    items.push(archive);
    MenuModel {
        test_id: "thread-menu",
        width: None,
        items,
    }
}

/// Inputs for the titlebar thread-actions menu.
#[derive(Debug, Clone, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct TitlebarMenuInput {
    /// The thread pane is part of a split.
    pub in_split: bool,
    /// Split-right is available.
    pub can_split_right: bool,
    /// Split-down is available.
    pub can_split_down: bool,
    /// The thread is a subagent mirror.
    pub is_subagent: bool,
    /// The subagent can be stopped now.
    pub can_stop_subagent: bool,
    /// The thread runs in a worktree.
    pub worktree: bool,
    /// The thread is a project Coordinator.
    pub coordinator: bool,
    /// A context refresh is in flight.
    pub refreshing_context: bool,
    /// The Coordinator is mid-turn or rotating (refresh disabled).
    pub context_busy: bool,
    /// Tokens the Coordinator's context has used.
    pub context_used_tokens: Option<u64>,
    /// The thread is pinned.
    pub pinned: bool,
    /// Another-machine fork targets exist.
    pub fork_targets: usize,
    /// The thread already moved to another machine.
    pub moved: bool,
}

/// The titlebar thread-actions menu (`thread-actions`).
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)]
pub fn titlebar_menu(input: &TitlebarMenuInput) -> MenuModel {
    let mut items = Vec::new();
    let mut right = MenuItem::new(
        "split-right",
        "header-split-right".to_string(),
        "Split right".to_string(),
        "split-right",
        MenuAction::SplitRight,
    );
    right.shortcut = "⌘\\".to_string();
    right.disabled = !input.can_split_right;
    items.push(right);
    let mut down = MenuItem::new(
        "split-down",
        "header-split-down".to_string(),
        "Split down".to_string(),
        "split-down",
        MenuAction::SplitDown,
    );
    down.shortcut = "⌘⇧\\".to_string();
    down.disabled = !input.can_split_down;
    items.push(down);
    if input.in_split {
        items.push(MenuItem::new(
            "expand",
            "header-expand".to_string(),
            "Expand pane".to_string(),
            "expand",
            MenuAction::ExpandPane,
        ));
        items.push(MenuItem::new(
            "close-pane",
            "header-close-pane".to_string(),
            "Close pane".to_string(),
            "close",
            MenuAction::ClosePane,
        ));
    }
    if input.is_subagent {
        items.push(MenuItem::separator());
        items.push(MenuItem::new(
            "parent",
            "header-parent".to_string(),
            "Open parent thread".to_string(),
            "back-to-parent",
            MenuAction::OpenParent,
        ));
        if input.can_stop_subagent {
            items.push(MenuItem::new(
                "stop",
                "header-stop".to_string(),
                "Stop subagent".to_string(),
                "stop",
                MenuAction::StopChild {
                    route: StopRoute::TasksStop,
                },
            ));
        }
    }
    if input.worktree {
        let mut cleanup = MenuItem::new(
            "worktree-cleanup",
            "header-worktree-cleanup".to_string(),
            "Remove worktree…".to_string(),
            "worktree",
            MenuAction::RemoveWorktree,
        );
        cleanup.requires_confirmation = true;
        items.push(cleanup);
    }
    if input.coordinator {
        items.push(MenuItem::separator());
        let mut refresh = MenuItem::new(
            "refresh-context",
            "header-refresh-context".to_string(),
            "Refresh context".to_string(),
            "refresh",
            MenuAction::RefreshContext,
        );
        refresh.disabled = input.context_busy || input.refreshing_context;
        refresh.detail = if input.refreshing_context {
            "Refreshing context…".to_string()
        } else if let Some(tokens) = input.context_used_tokens {
            format!("{tokens} tokens used")
        } else {
            String::new()
        };
        items.push(refresh);
    }
    if input.fork_targets > 0 {
        items.push(MenuItem::new(
            "fork-machine",
            "header-fork-machine".to_string(),
            "Fork to another machine…".to_string(),
            "laptop",
            MenuAction::ForkToMachine,
        ));
        if !input.moved {
            items.push(MenuItem::new(
                "move-machine",
                "header-move-machine".to_string(),
                "Continue on another machine…".to_string(),
                "laptop",
                MenuAction::MoveToMachine,
            ));
        }
    }
    if !input.is_subagent {
        items.push(MenuItem::separator());
        items.push(MenuItem::new(
            "rename",
            "header-rename".to_string(),
            "Rename thread".to_string(),
            "pencil",
            MenuAction::RenameThread,
        ));
        items.push(MenuItem::new(
            "pin",
            "header-pin".to_string(),
            if input.pinned { "Unpin" } else { "Pin" }.to_string(),
            if input.pinned { "pin-filled" } else { "pin" },
            MenuAction::TogglePin,
        ));
        items.push(MenuItem::separator());
        let mut archive = MenuItem::new(
            "archive",
            "header-archive".to_string(),
            "Archive".to_string(),
            "archive",
            MenuAction::ArchiveThread,
        );
        archive.destructive = true;
        items.push(archive);
    }
    MenuModel {
        test_id: "thread-actions",
        width: None,
        items,
    }
}

/// One space choice for the project menu's space submenu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpaceChoice {
    /// Space id.
    pub id: String,
    /// Space name.
    pub name: String,
    /// The project already sits in this space.
    pub current: bool,
}

/// Inputs for the project menu.
#[derive(Debug, Clone, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct ProjectMenuInput {
    /// Project id.
    pub project_id: String,
    /// The project is a group project.
    pub is_group: bool,
    /// The project can move up.
    pub can_move_up: bool,
    /// The project can move down.
    pub can_move_down: bool,
    /// Spaces exist on this daemon.
    pub spaces_supported: bool,
    /// Space choices (the current one is omitted from the submenu).
    pub spaces: Vec<SpaceChoice>,
    /// The project can be added to another machine.
    pub can_provision: bool,
}

/// The project context menu (`project-menu`). Removing a project
/// is immediate — no confirmation stands in front of it.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)]
pub fn project_menu(input: &ProjectMenuInput) -> MenuModel {
    let id = &input.project_id;
    let mut items = vec![
        MenuItem::new(
            "new-thread",
            format!("project-menu-new-thread-{id}"),
            "New thread".to_string(),
            "plus",
            MenuAction::NewThread,
        ),
        MenuItem::new(
            "resume",
            format!("project-menu-resume-{id}"),
            "Resume session".to_string(),
            "history",
            MenuAction::ResumeSession,
        ),
    ];
    if input.is_group {
        items.push(MenuItem::new(
            "repositories",
            "project-menu-repositories".to_string(),
            "Repositories…".to_string(),
            "folder",
            MenuAction::Repositories,
        ));
    }
    items.push(MenuItem::new(
        "rename",
        "project-menu-rename".to_string(),
        "Rename…".to_string(),
        "pencil",
        MenuAction::RenameProject,
    ));
    let mut up = MenuItem::new(
        "move-up",
        format!("project-menu-move-up-{id}"),
        "Move up".to_string(),
        "arrow-up",
        MenuAction::MoveProjectUp,
    );
    up.disabled = !input.can_move_up;
    items.push(up);
    let mut down = MenuItem::new(
        "move-down",
        format!("project-menu-move-down-{id}"),
        "Move down".to_string(),
        "arrow-down",
        MenuAction::MoveProjectDown,
    );
    down.disabled = !input.can_move_down;
    items.push(down);
    if input.spaces_supported {
        let mut space = MenuItem::new(
            "space",
            "project-menu-space".to_string(),
            "Move to space".to_string(),
            "spaces",
            MenuAction::None,
        );
        space.submenu = input
            .spaces
            .iter()
            .filter(|s| !s.current)
            .map(|s| {
                MenuItem::new(
                    &format!("move-to-space-{}", s.id),
                    format!("move-to-space-{}", s.id),
                    s.name.clone(),
                    "spaces",
                    MenuAction::MoveToSpace {
                        space_id: Some(s.id.clone()),
                    },
                )
            })
            .collect();
        space.submenu.push(MenuItem::new(
            "move-to-new-space",
            "move-to-new-space".to_string(),
            "New space…".to_string(),
            "plus",
            MenuAction::MoveToSpace { space_id: None },
        ));
        items.push(space);
    }
    if input.can_provision {
        items.push(MenuItem::new(
            "provision",
            "project-menu-provision".to_string(),
            "Add to another machine…".to_string(),
            "laptop",
            MenuAction::ProvisionProject,
        ));
    }
    let mut remove = MenuItem::new(
        "remove",
        format!("project-menu-remove-{id}"),
        "Remove project".to_string(),
        "trash",
        MenuAction::RemoveProject,
    );
    remove.destructive = true;
    remove.requires_confirmation = false;
    items.push(remove);
    MenuModel {
        test_id: "project-menu",
        width: None,
        items,
    }
}

/// Inputs for the child-row menu.
#[derive(Debug, Clone, Default)]
pub struct ChildMenuInput {
    /// Child thread id.
    pub child_id: String,
    /// Parent thread id, when known.
    pub parent_id: Option<String>,
    /// Delegated child (vs subagent mirror).
    pub delegated: bool,
    /// The child is still moving.
    pub working: bool,
    /// The child can be stopped now.
    pub can_stop: bool,
}

/// The child-row context menu (`child-menu`).
#[must_use]
pub fn child_menu(input: &ChildMenuInput) -> MenuModel {
    let mut items = vec![MenuItem::new(
        "open",
        format!("child-menu-open-{}", input.child_id),
        "Open".to_string(),
        "open",
        MenuAction::OpenChild,
    )];
    if input.parent_id.is_some() {
        items.push(MenuItem::new(
            "parent",
            format!("child-menu-parent-{}", input.child_id),
            "Open parent".to_string(),
            "back-to-parent",
            MenuAction::OpenParent,
        ));
    }
    if input.can_stop && input.working {
        items.push(MenuItem::new(
            "stop",
            format!("child-menu-stop-{}", input.child_id),
            "Stop".to_string(),
            "stop",
            MenuAction::StopChild {
                route: if input.delegated {
                    StopRoute::ThreadsInterrupt
                } else {
                    StopRoute::TasksStop
                },
            },
        ));
    }
    if input.delegated {
        let mut archive = MenuItem::new(
            "archive",
            format!("child-menu-archive-{}", input.child_id),
            "Archive".to_string(),
            "archive",
            MenuAction::ArchiveThread,
        );
        archive.destructive = true;
        items.push(archive);
    }
    MenuModel {
        test_id: "child-menu",
        width: None,
        items,
    }
}

/// Inputs for the bell menu.
#[derive(Debug, Clone, Copy, Default)]
pub struct BellMenuInput {
    /// The attention filter is on.
    pub attention_filter: bool,
    /// Threads needing attention.
    pub attention_count: usize,
}

/// The bell's right-click menu: header `Notifications`, the filter
/// toggle, and dismiss-all.
#[must_use]
pub fn bell_menu(input: &BellMenuInput) -> MenuModel {
    let mut dismiss = MenuItem::new(
        "dismiss",
        "bell-dismiss".to_string(),
        "Dismiss all".to_string(),
        "check",
        MenuAction::DismissAllAttention,
    );
    dismiss.disabled = input.attention_count == 0;
    MenuModel {
        test_id: "bell-menu",
        width: Some(224),
        items: vec![
            MenuItem::label("Notifications"),
            MenuItem::new(
                "toggle",
                "bell-toggle".to_string(),
                if input.attention_filter {
                    "Show all threads"
                } else {
                    "Show notifications"
                }
                .to_string(),
                "bell",
                MenuAction::ToggleAttentionFilter,
            ),
            dismiss,
        ],
    }
}

/// One machine choice for the machine filter menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineChoice {
    /// Machine id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// This computer.
    pub local: bool,
    /// Status detail ("Online", "Offline · …").
    pub status_detail: String,
}

/// The sidebar machine row: a Settings shortcut on one machine, a
/// filter menu on several.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MachineRowModel {
    /// Single machine: opens Settings → Machines.
    SettingsShortcut {
        /// Row label (local profile name).
        label: String,
        /// Connected (green dot) vs failed (red dot).
        connected: bool,
        /// What activating the row does.
        action: MenuAction,
    },
    /// Several machines: the `All machines` filter menu.
    FilterMenu {
        /// Trigger label (chosen machine or "All machines").
        label: String,
        /// Any machine is offline or link-down (warn dot).
        warn: bool,
        /// The menu itself.
        menu: MenuModel,
    },
}

/// Inputs for the machine row.
#[derive(Debug, Clone, Default)]
pub struct MachineMenuInput {
    /// Known machines.
    pub machines: Vec<MachineChoice>,
    /// Chosen machine filter (`None` = all).
    pub selected: Option<String>,
    /// The local machine is connected.
    pub connected: bool,
    /// Local profile name for the single-machine row.
    pub local_name: String,
}

/// Builds the machine row model.
#[must_use]
pub fn machine_row(input: &MachineMenuInput) -> MachineRowModel {
    if input.machines.len() < 2 {
        return MachineRowModel::SettingsShortcut {
            label: input.local_name.clone(),
            connected: input.connected,
            action: MenuAction::OpenSettings {
                section: "machines",
            },
        };
    }
    let warn = input
        .machines
        .iter()
        .any(|m| m.status_detail.starts_with("Offline") || m.status_detail.contains("link"));
    let label = input
        .selected
        .as_ref()
        .and_then(|id| input.machines.iter().find(|m| &m.id == id))
        .map_or_else(|| "All machines".to_string(), |m| m.name.clone());
    let mut items = vec![MenuItem::label("Machines")];
    let mut all = MenuItem::new(
        "all",
        "machine-filter-all".to_string(),
        "All machines".to_string(),
        "machines",
        MenuAction::FilterMachine { machine_id: None },
    );
    all.checked = Some(input.selected.is_none());
    items.push(all);
    for machine in &input.machines {
        let mut item = MenuItem::new(
            &machine.id,
            format!("machine-filter-{}", machine.id),
            if machine.local {
                format!("{} (this computer)", machine.name)
            } else {
                machine.name.clone()
            },
            "laptop",
            MenuAction::FilterMachine {
                machine_id: Some(machine.id.clone()),
            },
        );
        item.detail.clone_from(&machine.status_detail);
        item.checked = Some(input.selected.as_deref() == Some(machine.id.as_str()));
        items.push(item);
    }
    MachineRowModel::FilterMenu {
        label,
        warn,
        menu: MenuModel {
            test_id: "machine-filter",
            width: None,
            items,
        },
    }
}

/// Inputs for the app menu.
#[derive(Debug, Clone, Default)]
pub struct AppMenuInput {
    /// macOS (zoom lives in the system menu there).
    pub is_mac: bool,
    /// Agent providers are being re-checked.
    pub agents_checking: bool,
    /// Ready agent count, when known.
    pub agents_ready: Option<usize>,
    /// App version for the About row.
    pub version: String,
}

/// The app menu (`app-menu`).
#[must_use]
pub fn app_menu(input: &AppMenuInput) -> MenuModel {
    let mut items = vec![
        MenuItem::new(
            "add-project",
            "app-menu-add-project".to_string(),
            "Add project".to_string(),
            "folder-plus",
            MenuAction::AddProject,
        ),
        {
            let mut item = MenuItem::new(
                "settings",
                "app-menu-settings".to_string(),
                "Settings".to_string(),
                "settings",
                MenuAction::OpenSettings { section: "general" },
            );
            item.shortcut = "⌘,".to_string();
            item
        },
        {
            let mut item = MenuItem::new(
                "commands",
                "app-menu-commands".to_string(),
                "Commands and shortcuts".to_string(),
                "keyboard",
                MenuAction::CommandsAndShortcuts,
            );
            item.shortcut = "⌘K".to_string();
            item
        },
    ];
    if !input.is_mac {
        items.push(MenuItem::new(
            "zoom-in",
            "app-menu-zoom-in".to_string(),
            "Zoom in".to_string(),
            "zoom-in",
            MenuAction::ZoomIn,
        ));
        items.push(MenuItem::new(
            "zoom-out",
            "app-menu-zoom-out".to_string(),
            "Zoom out".to_string(),
            "zoom-out",
            MenuAction::ZoomOut,
        ));
        items.push(MenuItem::new(
            "zoom-actual",
            "app-menu-zoom-actual".to_string(),
            "Actual size".to_string(),
            "zoom-actual",
            MenuAction::ZoomActualSize,
        ));
    }
    let mut reload = MenuItem::new(
        "reload-agents",
        "app-menu-reload-agents".to_string(),
        "Reload agents".to_string(),
        "refresh",
        MenuAction::ReloadAgents,
    );
    reload.detail = if input.agents_checking {
        "Checking…".to_string()
    } else if let Some(ready) = input.agents_ready {
        format!("{ready} ready")
    } else {
        String::new()
    };
    items.push(reload);
    items.push(MenuItem::new(
        "agent-settings",
        "app-menu-agent-settings".to_string(),
        "Agent settings".to_string(),
        "agents",
        MenuAction::AgentSettings,
    ));
    let mut about = MenuItem::new(
        "about",
        "app-menu-about".to_string(),
        "About Koko".to_string(),
        "info",
        MenuAction::About,
    );
    about.detail.clone_from(&input.version);
    items.push(about);
    MenuModel {
        test_id: "app-menu",
        width: None,
        items,
    }
}

/// One hand-off target provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffProvider {
    /// Provider kind.
    pub kind: String,
    /// The provider is installed and usable.
    pub available: bool,
    /// Default model name, when known.
    pub default_model: Option<String>,
}

/// The hand-off dialog model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffModel {
    /// Dialog title.
    pub title: &'static str,
    /// Dialog description.
    pub description: &'static str,
    /// Empty-state copy when no target exists.
    pub empty_text: &'static str,
    /// Target rows (available providers other than the current one).
    pub items: Vec<MenuItem>,
}

/// Hand-off targets: every available provider except the current
/// harness, labelled for the dialog (`handoff-${kind}`).
#[must_use]
pub fn handoff_model(providers: &[HandoffProvider], current_kind: &str) -> HandoffModel {
    let items = providers
        .iter()
        .filter(|p| p.available && p.kind != current_kind)
        .map(|p| {
            let mut item = MenuItem::new(
                &format!("handoff-{}", p.kind),
                format!("handoff-{}", p.kind),
                provider_label(&p.kind).to_string(),
                "handoff",
                MenuAction::OpenHandoff {
                    target: Some(p.kind.clone()),
                },
            );
            item.detail = p.default_model.clone().unwrap_or_default();
            item
        })
        .collect();
    HandoffModel {
        title: "Hand off to another agent",
        description: "Starts a new thread in the same project. The new agent gets the conversation so far and continues from there.",
        empty_text: "No other agent is installed in this environment.",
        items,
    }
}

/// The titlebar Hand off menu (`handoff-menu`): `Hand off to
/// ${provider}` for every available provider but the current one.
#[must_use]
pub fn handoff_menu(providers: &[HandoffProvider], current_kind: &str) -> MenuModel {
    let items = providers
        .iter()
        .filter(|p| p.available && p.kind != current_kind)
        .map(|p| {
            let mut item = MenuItem::new(
                &format!("handoff-{}", p.kind),
                format!("handoff-{}", p.kind),
                format!("Hand off to {}", provider_label(&p.kind)),
                "handoff",
                MenuAction::OpenHandoff {
                    target: Some(p.kind.clone()),
                },
            );
            item.detail = p.default_model.clone().unwrap_or_default();
            item
        })
        .collect();
    MenuModel {
        test_id: "handoff-menu",
        width: None,
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(menu: &MenuModel) -> Vec<&str> {
        menu.items
            .iter()
            .filter(|i| !i.separator)
            .map(|i| i.label.as_str())
            .collect()
    }

    fn item<'a>(menu: &'a MenuModel, id: &str) -> &'a MenuItem {
        menu.items.iter().find(|i| i.id == id).unwrap()
    }

    #[test]
    fn thread_menu_gates() {
        let input = ThreadMenuInput {
            thread_id: "t1".to_string(),
            in_older: true,
            keep_out_of_older: true,
            fork_targets: 2,
            can_open_right: true,
            worktree_branch: Some("koko/t1".to_string()),
            ..Default::default()
        };
        let menu = thread_menu(&input);
        assert_eq!(
            labels(&menu),
            vec![
                "Rename thread",
                "Pin",
                "Mark unread",
                "Move out of Older",
                "Never move to Older",
                "Hand off to another agent",
                "Fork to another machine…",
                "Continue on another machine…",
                "Open to right",
                "Open below",
                "Remove worktree…",
                "Branch",
                "Archive",
            ]
        );
        assert_eq!(item(&menu, "keep-out-of-older").checked, Some(true));
        assert!(item(&menu, "worktree-branch").disabled);
        assert_eq!(item(&menu, "worktree-branch").detail, "koko/t1");
        assert!(item(&menu, "below").disabled);
        assert!(
            !labels(&menu)
                .iter()
                .any(|l| l.contains("Delete") || l.contains("Copy"))
        );

        // Single machine: no fork/move. Coordinator: no Older toggle.
        // Moved thread: fork stays, move goes.
        let input = ThreadMenuInput {
            coordinator: true,
            moved: true,
            fork_targets: 1,
            ..Default::default()
        };
        let menu = thread_menu(&input);
        assert!(!labels(&menu).contains(&"Never move to Older"));
        assert!(labels(&menu).contains(&"Fork to another machine…"));
        assert!(!labels(&menu).contains(&"Continue on another machine…"));

        let menu = thread_menu(&ThreadMenuInput::default());
        assert!(!labels(&menu).contains(&"Fork to another machine…"));
        assert!(!labels(&menu).contains(&"Move out of Older"));
    }

    #[test]
    fn titlebar_menu_split_subagent_coordinator() {
        let input = TitlebarMenuInput {
            in_split: true,
            can_split_right: true,
            is_subagent: true,
            can_stop_subagent: true,
            ..Default::default()
        };
        let menu = titlebar_menu(&input);
        assert!(labels(&menu).contains(&"Expand pane"));
        assert!(labels(&menu).contains(&"Stop subagent"));
        assert!(!labels(&menu).contains(&"Archive"));
        assert_eq!(
            item(&menu, "stop").action,
            MenuAction::StopChild {
                route: StopRoute::TasksStop
            }
        );

        let input = TitlebarMenuInput {
            coordinator: true,
            context_busy: true,
            context_used_tokens: Some(42_000),
            ..Default::default()
        };
        let menu = titlebar_menu(&input);
        assert!(item(&menu, "refresh-context").disabled);
        assert_eq!(item(&menu, "refresh-context").detail, "42000 tokens used");
    }

    #[test]
    fn project_child_bell() {
        let input = ProjectMenuInput {
            project_id: "p1".to_string(),
            is_group: true,
            can_move_down: true,
            spaces_supported: true,
            spaces: vec![
                SpaceChoice {
                    id: "s1".to_string(),
                    name: "Work".to_string(),
                    current: true,
                },
                SpaceChoice {
                    id: "s2".to_string(),
                    name: "Play".to_string(),
                    current: false,
                },
            ],
            can_provision: true,
            ..Default::default()
        };
        let menu = project_menu(&input);
        assert!(labels(&menu).contains(&"Repositories…"));
        assert!(item(&menu, "move-up").disabled);
        let space = item(&menu, "space");
        assert_eq!(space.submenu.len(), 2);
        assert_eq!(space.submenu[0].label, "Play");
        assert_eq!(space.submenu[1].label, "New space…");
        assert!(!item(&menu, "remove").requires_confirmation);
        assert!(item(&menu, "remove").destructive);

        let child = child_menu(&ChildMenuInput {
            child_id: "c1".to_string(),
            parent_id: Some("t1".to_string()),
            delegated: true,
            working: true,
            can_stop: true,
        });
        assert_eq!(
            item(&child, "stop").action,
            MenuAction::StopChild {
                route: StopRoute::ThreadsInterrupt
            }
        );
        assert!(labels(&child).contains(&"Archive"));
        let child = child_menu(&ChildMenuInput {
            child_id: "c2".to_string(),
            ..Default::default()
        });
        assert!(!labels(&child).contains(&"Archive"));

        let bell = bell_menu(&BellMenuInput {
            attention_filter: false,
            attention_count: 0,
        });
        assert_eq!(bell.width, Some(224));
        assert_eq!(
            labels(&bell),
            vec!["Notifications", "Show notifications", "Dismiss all"]
        );
        assert!(item(&bell, "dismiss").disabled);
        let bell = bell_menu(&BellMenuInput {
            attention_filter: true,
            attention_count: 3,
        });
        assert_eq!(item(&bell, "toggle").label, "Show all threads");
        assert!(!item(&bell, "dismiss").disabled);
    }

    #[test]
    fn machine_app_handoff() {
        let single = machine_row(&MachineMenuInput {
            local_name: "This Mac".to_string(),
            connected: true,
            ..Default::default()
        });
        assert!(matches!(single, MachineRowModel::SettingsShortcut { .. }));
        let multi = machine_row(&MachineMenuInput {
            machines: vec![
                MachineChoice {
                    id: "m1".to_string(),
                    name: "Mac".to_string(),
                    local: true,
                    status_detail: "Online".to_string(),
                },
                MachineChoice {
                    id: "m2".to_string(),
                    name: "Box".to_string(),
                    local: false,
                    status_detail: "Offline · sends when it returns".to_string(),
                },
            ],
            selected: Some("m2".to_string()),
            ..Default::default()
        });
        match multi {
            MachineRowModel::FilterMenu { label, warn, menu } => {
                assert_eq!(label, "Box");
                assert!(warn);
                assert_eq!(item(&menu, "m2").checked, Some(true));
                assert_eq!(item(&menu, "m1").label, "Mac (this computer)");
            }
            other @ MachineRowModel::SettingsShortcut { .. } => {
                panic!("expected filter menu, got {other:?}")
            }
        }

        let app = app_menu(&AppMenuInput {
            agents_ready: Some(4),
            version: "0.1.8".to_string(),
            ..Default::default()
        });
        assert!(labels(&app).contains(&"Zoom in"));
        assert_eq!(item(&app, "reload-agents").detail, "4 ready");
        let app = app_menu(&AppMenuInput {
            is_mac: true,
            ..Default::default()
        });
        assert!(!labels(&app).contains(&"Zoom in"));

        let providers = vec![
            HandoffProvider {
                kind: "claude-code".to_string(),
                available: true,
                default_model: Some("Sonnet".to_string()),
            },
            HandoffProvider {
                kind: "codex".to_string(),
                available: true,
                default_model: Some("GPT".to_string()),
            },
            HandoffProvider {
                kind: "cursor".to_string(),
                available: false,
                default_model: None,
            },
        ];
        let handoff = handoff_model(&providers, "claude-code");
        assert_eq!(handoff.items.len(), 1);
        assert_eq!(handoff.items[0].label, "Codex");
        assert_eq!(handoff.items[0].detail, "GPT");
        let menu = handoff_menu(&providers, "claude-code");
        assert_eq!(menu.items[0].label, "Hand off to Codex");
    }
}
