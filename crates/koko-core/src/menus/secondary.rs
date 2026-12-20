//! Secondary menu models: child rows, the bell, machines, the app
//! menu, and hand-off targets. Split from `menus.rs` verbatim;
//! public paths are re-exported by the parent module.

use super::{MenuAction, MenuItem, MenuModel, StopRoute};
use crate::sidebar::provider_label;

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
    // A blank child id names no thread: its rows render
    // disabled rather than acting on nothing. Padding is
    // not part of the id in test ids either.
    let child_id = input.child_id.trim();
    let mut open = MenuItem::new(
        "open",
        format!("child-menu-open-{child_id}"),
        "Open".to_string(),
        "open",
        MenuAction::OpenChild,
    );
    open.disabled = child_id.is_empty();
    let mut items = vec![open];
    // A blank parent id names no thread to open.
    if input
        .parent_id
        .as_deref()
        .is_some_and(|parent| !parent.trim().is_empty())
    {
        items.push(MenuItem::new(
            "parent",
            format!("child-menu-parent-{child_id}"),
            "Open parent".to_string(),
            "back-to-parent",
            MenuAction::OpenParent,
        ));
    }
    if input.can_stop && input.working {
        let mut stop = MenuItem::new(
            "stop",
            format!("child-menu-stop-{child_id}"),
            "Stop".to_string(),
            "stop",
            MenuAction::StopChild {
                route: if input.delegated {
                    StopRoute::ThreadsInterrupt
                } else {
                    StopRoute::TasksStop
                },
            },
        );
        stop.disabled = child_id.is_empty();
        items.push(stop);
    }
    if input.delegated {
        let mut archive = MenuItem::new(
            "archive",
            format!("child-menu-archive-{child_id}"),
            "Archive".to_string(),
            "archive",
            MenuAction::ArchiveThread,
        );
        archive.destructive = true;
        archive.disabled = child_id.is_empty();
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
    // One row per machine: blank ids name no machine and
    // padded duplicates are the same machine listed twice.
    let mut seen: Vec<String> = Vec::new();
    let machines: Vec<&MachineChoice> = input
        .machines
        .iter()
        .filter(|machine| {
            let id = machine.id.trim();
            !id.is_empty() && !seen.iter().any(|known| known == id) && {
                seen.push(id.to_string());
                true
            }
        })
        .collect();
    if machines.len() < 2 {
        return MachineRowModel::SettingsShortcut {
            label: match input.local_name.trim() {
                "" => machines
                    .first()
                    .map_or_else(String::new, |m| m.name.trim().to_string()),
                name => name.to_string(),
            },
            connected: input.connected,
            action: MenuAction::OpenSettings {
                section: "machines",
            },
        };
    }
    // Status copy is not case-normalized; "OFFLINE" and
    // "Link down" warn too, while a word merely containing
    // "link" ("unlinked profile") does not.
    let warn = machines.iter().any(|m| {
        let detail = m.status_detail.to_lowercase();
        detail.contains("offline") || detail.contains("link down") || detail.contains("link-down")
    });
    // A blank selection is no selection (all machines),
    // and padding is not part of the chosen id.
    let selected = input
        .selected
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    let label = selected
        .and_then(|id| machines.iter().find(|m| m.id.trim() == id))
        .map_or_else(
            || "All machines".to_string(),
            |m| match m.name.trim() {
                "" => m.id.trim().to_string(),
                name => name.to_string(),
            },
        );
    let mut items = vec![MenuItem::label("Machines")];
    let mut all = MenuItem::new(
        "all",
        "machine-filter-all".to_string(),
        "All machines".to_string(),
        "machines",
        MenuAction::FilterMachine { machine_id: None },
    );
    all.checked = Some(selected.is_none());
    items.push(all);
    for machine in &machines {
        let id = machine.id.trim();
        let name = match machine.name.trim() {
            "" => id,
            name => name,
        };
        let mut item = MenuItem::new(
            id,
            format!("machine-filter-{id}"),
            if machine.local {
                format!("{name} (this computer)")
            } else {
                name.to_string()
            },
            "laptop",
            MenuAction::FilterMachine {
                machine_id: Some(id.to_string()),
            },
        );
        item.detail = machine.status_detail.trim().to_string();
        item.checked = Some(selected == Some(id));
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

/// Available hand-off targets: kinds compare trimmed +
/// lowercased (padding/casing is not identity, matching
/// `handoff_targets`), blank kinds name no agent, the
/// current provider is never offered, duplicates collapse.
fn handoff_providers<'a>(
    providers: &'a [HandoffProvider],
    current_kind: &str,
) -> Vec<(&'a HandoffProvider, String)> {
    let current = current_kind.trim().to_lowercase();
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for provider in providers {
        let kind = provider.kind.trim().to_lowercase();
        if provider.available && !kind.is_empty() && kind != current && !seen.contains(&kind) {
            seen.push(kind.clone());
            out.push((provider, kind));
        }
    }
    out
}

/// Hand-off targets: every available provider except the current
/// harness, labelled for the dialog (`handoff-${kind}`).
#[must_use]
pub fn handoff_model(providers: &[HandoffProvider], current_kind: &str) -> HandoffModel {
    let items = handoff_providers(providers, current_kind)
        .into_iter()
        .map(|(p, kind)| {
            let mut item = MenuItem::new(
                &format!("handoff-{kind}"),
                format!("handoff-{kind}"),
                provider_label(&kind).to_string(),
                "handoff",
                MenuAction::OpenHandoff { target: Some(kind) },
            );
            item.detail = p.default_model.as_deref().map_or("", str::trim).to_string();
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
    let items = handoff_providers(providers, current_kind)
        .into_iter()
        .map(|(p, kind)| {
            let mut item = MenuItem::new(
                &format!("handoff-{kind}"),
                format!("handoff-{kind}"),
                format!("Hand off to {}", provider_label(&kind)),
                "handoff",
                MenuAction::OpenHandoff { target: Some(kind) },
            );
            item.detail = p.default_model.as_deref().map_or("", str::trim).to_string();
            item
        })
        .collect();
    MenuModel {
        test_id: "handoff-menu",
        width: None,
        items,
    }
}
