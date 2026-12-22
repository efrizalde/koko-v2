//! Pure menu models for the M5 surfaces: sidebar thread rows, the
//! titlebar, projects, child rows, the bell, machines, the app
//! menu, and hand-off targets.
//!
//! The models are data only: stable ids, verbatim labels, gates,
//! disabled/destructive/checked state, and the action the shell
//! runs. There is no delete, no copy, and no same-machine fork
//! anywhere; fork/move appear only with another-machine targets.

mod secondary;

pub use secondary::*;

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
    // Padding is not part of the id in test ids, and a blank
    // id names no thread: its rows render disabled rather
    // than acting on nothing (matching the child menu).
    let id = input.thread_id.trim();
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
    // A blank branch names no worktree to remove or show.
    if let Some(branch) = input
        .worktree_branch
        .as_deref()
        .map(str::trim)
        .filter(|branch| !branch.is_empty())
    {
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
        branch_row.detail = branch.to_string();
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
    if id.is_empty() {
        for item in &mut items {
            item.disabled = true;
        }
    }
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
    // Padding is not part of the id in test ids, and a blank
    // id names no project: its rows render disabled rather
    // than acting on nothing (matching the child menu).
    let id = input.project_id.trim();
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
        // Padding is not identity: a padded copy of the
        // current space is still current, duplicates list
        // once, and a blank id names no space to move to.
        // A blank name falls back to the id so the row is
        // never an unlabelled target.
        // Current ids seed the seen set first: a stale
        // non-current copy listed before the current copy
        // must not offer moving to the space already held.
        let mut seen: Vec<&str> = input
            .spaces
            .iter()
            .filter(|s| s.current)
            .map(|s| s.id.trim())
            .collect();
        space.submenu = input
            .spaces
            .iter()
            .filter_map(|s| {
                let space_id = s.id.trim();
                if space_id.is_empty() || s.current || seen.contains(&space_id) {
                    return None;
                }
                seen.push(space_id);
                let name = s.name.trim();
                Some(MenuItem::new(
                    &format!("move-to-space-{space_id}"),
                    format!("move-to-space-{space_id}"),
                    if name.is_empty() {
                        space_id.to_string()
                    } else {
                        name.to_string()
                    },
                    "spaces",
                    MenuAction::MoveToSpace {
                        space_id: Some(space_id.to_string()),
                    },
                ))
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
    if id.is_empty() {
        for item in &mut items {
            item.disabled = true;
            for sub in &mut item.submenu {
                sub.disabled = true;
            }
        }
    }
    MenuModel {
        test_id: "project-menu",
        width: None,
        items,
    }
}

#[cfg(test)]
mod tests;
