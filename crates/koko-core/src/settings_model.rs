//! Settings domain model (M5): the tab catalog and search, the
//! optimistic whole-document store, client-local preferences,
//! shared-field (Mixed) detection, and field validation.
//!
//! The daemon owns one settings document. The client edits it
//! optimistically: every edit applies to the current copy at
//! once and queues a whole-document write behind any write
//! already in flight. A successful write adopts the daemon's
//! returned document; a failed write reverts to the last
//! confirmed document and raises one toast. Preferences that
//! never leave this machine (theme, materials, zoom, density)
//! live in [`LocalPrefs`].

/// Toast title for a failed settings write.
pub const SAVE_FAILED_TOAST: &str = "Couldn't save your changes.";
/// Toast description for a failed settings write.
pub const SAVE_FAILED_DETAIL: &str = "Check the connection and try again.";
/// Search field placeholder in the settings rail.
pub const SEARCH_PLACEHOLDER: &str = "Search settings";
/// Label of the button that clears a fruitless search.
pub const CLEAR_SEARCH_LABEL: &str = "Clear search";
/// Line shown when the settings document cannot be read.
pub const READ_FAILED_LINE: &str = "Settings couldn't be loaded.";
/// Retry label for the settings read failure.
pub const READ_RETRY_LABEL: &str = "Try again";

/// One settings tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    /// Defaults for new threads and everyday behavior.
    General,
    /// Theme, window materials, zoom, density.
    Appearance,
    /// Agent activity and system notification access.
    Notifications,
    /// Installed agents, delegation, coordinator defaults.
    Agents,
    /// Sign-ins per harness.
    Accounts,
    /// MCP servers and external tools.
    Integrations,
    /// Skill folders and enablement.
    Skills,
    /// Installed plugins.
    Plugins,
    /// Project cleanup and worktrees.
    Projects,
    /// Computer-use permissions and preview.
    Computer,
    /// Machines and the network view.
    Machines,
    /// Paired devices and access tokens.
    Devices,
    /// Idle-session and power behavior.
    Background,
    /// Disk usage and reclaim.
    Storage,
    /// Version, updates, diagnostics.
    About,
}

/// A rail group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsGroup {
    /// Personal preferences.
    Personal,
    /// Coding setup.
    Coding,
    /// System and machines.
    System,
}

impl SettingsGroup {
    /// Group heading.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Personal => "Personal",
            Self::Coding => "Coding",
            Self::System => "System",
        }
    }
}

/// One catalog row: identity plus the words search ranks over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsTabInfo {
    /// Tab identity.
    pub tab: SettingsTab,
    /// Stable id (`general`, `appearance`, ...).
    pub id: &'static str,
    /// Rail title.
    pub title: &'static str,
    /// Page subtitle (Accounts has none; it carries an action).
    pub subtitle: Option<&'static str>,
    /// Rail group.
    pub group: SettingsGroup,
    /// Extra search words.
    pub keywords: &'static [&'static str],
}

/// The fifteen settings tabs, in rail order.
pub const SETTINGS_TABS: [SettingsTabInfo; 15] = [
    SettingsTabInfo {
        tab: SettingsTab::General,
        id: "general",
        title: "General",
        subtitle: Some("Defaults for new threads and workspace behavior."),
        group: SettingsGroup::Personal,
        keywords: &[
            "default agent",
            "permissions",
            "worktree",
            "titles",
            "older",
            "close",
            "files",
            "notes",
            "preview",
        ],
    },
    SettingsTabInfo {
        tab: SettingsTab::Appearance,
        id: "appearance",
        title: "Appearance",
        subtitle: Some("Make Koko feel at home on your desktop."),
        group: SettingsGroup::Personal,
        keywords: &[
            "theme",
            "dark",
            "light",
            "translucent",
            "material",
            "zoom",
            "density",
            "opacity",
            "blur",
        ],
    },
    SettingsTabInfo {
        tab: SettingsTab::Notifications,
        id: "notifications",
        title: "Notifications",
        subtitle: Some("Choose when Koko gets your attention."),
        group: SettingsGroup::Personal,
        keywords: &["alerts", "bell", "sound", "system notifications"],
    },
    SettingsTabInfo {
        tab: SettingsTab::Agents,
        id: "agents",
        title: "Agent providers",
        subtitle: Some("Manage the coding agents on your connected machine."),
        group: SettingsGroup::Coding,
        keywords: &[
            "providers",
            "harness",
            "delegation",
            "coordinator",
            "compaction",
            "questions",
            "acp",
            "updates",
        ],
    },
    SettingsTabInfo {
        tab: SettingsTab::Accounts,
        id: "accounts",
        title: "Accounts",
        subtitle: None,
        group: SettingsGroup::Coding,
        keywords: &[
            "add account",
            "sign in",
            "login",
            "profile",
            "shared sign-ins",
        ],
    },
    SettingsTabInfo {
        tab: SettingsTab::Integrations,
        id: "integrations",
        title: "Integrations",
        subtitle: Some("Plugins and connectors for your agents."),
        group: SettingsGroup::Coding,
        keywords: &["mcp", "servers", "tools", "external"],
    },
    SettingsTabInfo {
        tab: SettingsTab::Skills,
        id: "skills",
        title: "Skills",
        subtitle: Some(
            "Your skills on every machine, in the folders each agent reads. Copy one where it’s missing; nothing copies by itself.",
        ),
        group: SettingsGroup::Coding,
        keywords: &["skills", "folders", "enable"],
    },
    SettingsTabInfo {
        tab: SettingsTab::Plugins,
        id: "plugins",
        title: "Plugins",
        subtitle: Some(
            "Your agents’ plugins and marketplaces across machines. Review what they bring, then choose where to install them.",
        ),
        group: SettingsGroup::Coding,
        keywords: &["plugins", "extensions", "install"],
    },
    SettingsTabInfo {
        tab: SettingsTab::Projects,
        id: "projects",
        title: "Projects",
        subtitle: Some(
            "What happens when a project’s threads settle, and the space its worktrees take.",
        ),
        group: SettingsGroup::Coding,
        keywords: &["worktrees", "cleanup", "repositories", "archive"],
    },
    SettingsTabInfo {
        tab: SettingsTab::Computer,
        id: "computer",
        title: "Computer use",
        subtitle: Some("Let agents read and use apps on your computer."),
        group: SettingsGroup::Coding,
        keywords: &["computer use", "screen", "accessibility", "preview"],
    },
    SettingsTabInfo {
        tab: SettingsTab::Machines,
        id: "machines",
        title: "Machines",
        subtitle: Some(
            "Your network: the machines you code on, and which ones can run agents for you.",
        ),
        group: SettingsGroup::System,
        keywords: &["machines", "network", "remote", "connect"],
    },
    SettingsTabInfo {
        tab: SettingsTab::Devices,
        id: "devices",
        title: "Paired devices",
        subtitle: Some("Phones and other devices that reach all your machines."),
        group: SettingsGroup::System,
        keywords: &["pairing", "tokens", "devices", "access", "qr"],
    },
    SettingsTabInfo {
        tab: SettingsTab::Background,
        id: "background",
        title: "Background activity",
        subtitle: Some("Manage idle agents, terminals, and power use."),
        group: SettingsGroup::System,
        keywords: &["idle", "battery", "power", "terminals", "sessions"],
    },
    SettingsTabInfo {
        tab: SettingsTab::Storage,
        id: "storage",
        title: "Storage",
        subtitle: Some("The space Koko’s threads and files use {onThisComputer}."),
        group: SettingsGroup::System,
        keywords: &["disk", "reclaim", "cache", "space"],
    },
    SettingsTabInfo {
        tab: SettingsTab::About,
        id: "about",
        title: "About",
        subtitle: Some("App version, updates, and connected machine."),
        group: SettingsGroup::System,
        keywords: &["version", "update", "diagnostics", "release"],
    },
];

impl SettingsTab {
    /// Catalog row for this tab.
    ///
    /// # Panics
    ///
    /// Panics only if the catalog loses a tab (a programming error).
    #[must_use]
    pub fn info(self) -> &'static SettingsTabInfo {
        SETTINGS_TABS
            .iter()
            .find(|info| info.tab == self)
            .unwrap_or(&SETTINGS_TABS[0])
    }

    /// Tab from its stable id.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        // A persisted id may carry padding; a blank id
        // names no tab.
        SETTINGS_TABS
            .iter()
            .find(|info| info.id == id.trim())
            .map(|info| info.tab)
    }

    /// Header action beside the title (Accounts only).
    #[must_use]
    pub fn header_action(self) -> Option<&'static str> {
        match self {
            Self::Accounts => Some("Add account"),
            _ => None,
        }
    }
}

fn search_score(info: &SettingsTabInfo, query: &str) -> Option<u32> {
    let title = info.title.to_lowercase();
    let subtitle = info.subtitle.unwrap_or_default().to_lowercase();
    let group = info.group.label().to_lowercase();
    let mut total = 0u32;
    for token in query.split_whitespace() {
        let mut best = 0u32;
        if title == token {
            best = best.max(100);
        }
        if title.starts_with(token) {
            best = best.max(80);
        }
        if title.contains(token) {
            best = best.max(60);
        }
        if info
            .keywords
            .iter()
            .any(|keyword| keyword.to_lowercase().starts_with(token))
        {
            best = best.max(50);
        }
        if info
            .keywords
            .iter()
            .any(|keyword| keyword.to_lowercase().contains(token))
        {
            best = best.max(40);
        }
        if subtitle.contains(token) {
            best = best.max(30);
        }
        if group.contains(token) {
            best = best.max(10);
        }
        if best == 0 {
            return None;
        }
        total += best;
    }
    Some(total)
}

/// Tabs matching `query`, best first. An empty query lists the
/// whole catalog in rail order. Every whitespace-separated word
/// must match somewhere in title, subtitle, keywords, or group.
#[must_use]
pub fn search_settings(query: &str) -> Vec<SettingsTab> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return SETTINGS_TABS.iter().map(|info| info.tab).collect();
    }
    let mut scored: Vec<(usize, u32, SettingsTab)> = SETTINGS_TABS
        .iter()
        .enumerate()
        .filter_map(|(index, info)| {
            search_score(info, &query).map(|score| (index, score, info.tab))
        })
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    scored.into_iter().map(|(_, _, tab)| tab).collect()
}

/// The tab Enter picks for `query` (the first match).
#[must_use]
pub fn search_enter_pick(query: &str) -> Option<SettingsTab> {
    search_settings(query).into_iter().next()
}

/// Empty-search copy.
#[must_use]
pub fn no_match_text(query: &str) -> String {
    format!("No settings match \u{201c}{}\u{201d}.", query.trim())
}

mod fields;
mod prefs;
mod store;

pub use fields::*;
pub use prefs::*;
pub use store::*;

#[cfg(test)]
mod tests;
