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

use std::collections::BTreeMap;

use koko_protocol::composer::PermissionMode;
use koko_protocol::settings::{BackgroundSettings, OlderAfter, Settings, SettingsUpdateParams};
use serde_json::{Map, Value, json};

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
        SETTINGS_TABS
            .iter()
            .find(|info| info.id == id)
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

/// A boolean settings switch, named at the call site instead of
/// a raw `bool` (`set_notifications(SwitchState::Off)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchState {
    /// The switch is on.
    On,
    /// The switch is off.
    Off,
}

impl SwitchState {
    /// The stored boolean this switch resolves to.
    #[must_use]
    pub fn is_on(self) -> bool {
        matches!(self, Self::On)
    }
}

/// The optimistic settings store: one confirmed document, one
/// current (possibly optimistic) document, and at most one
/// write in flight. Edits made while a write flies mark the
/// store dirty; when the flight lands, the next write goes out
/// with the new confirmed document as its base.
#[derive(Debug, Clone)]
pub struct SettingsStore {
    confirmed: Settings,
    current: Settings,
    in_flight: Option<Settings>,
    dirty: bool,
    toast_pending: bool,
    read_problem: Option<String>,
    revision: u64,
}

impl SettingsStore {
    /// A store seeded with the daemon's document.
    #[must_use]
    pub fn new(confirmed: Settings) -> Self {
        Self {
            current: confirmed.clone(),
            confirmed,
            in_flight: None,
            dirty: false,
            toast_pending: false,
            read_problem: None,
            revision: 0,
        }
    }

    /// The document the UI renders.
    #[must_use]
    pub fn current(&self) -> &Settings {
        &self.current
    }

    /// The last document the daemon confirmed.
    #[must_use]
    pub fn confirmed(&self) -> &Settings {
        &self.confirmed
    }

    /// Whether a write is in flight.
    #[must_use]
    pub fn write_in_flight(&self) -> bool {
        self.in_flight.is_some()
    }

    /// Monotonic edit counter (render invalidation).
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The read failure line, when the document could not load.
    #[must_use]
    pub fn read_problem(&self) -> Option<&str> {
        self.read_problem.as_deref()
    }

    /// Records a failed initial read.
    pub fn read_failed(&mut self, problem: impl Into<String>) {
        self.read_problem = Some(problem.into());
    }

    /// Applies a mutation to the current document. Returns the
    /// write to send now, or `None` when a write is already in
    /// flight (the mutation rides the next write).
    pub fn apply(&mut self, mutate: impl FnOnce(&mut Settings)) -> Option<SettingsUpdateParams> {
        mutate(&mut self.current);
        self.revision += 1;
        self.queue_write()
    }

    /// Applies a JSON-path patch (`background.session_idle_minutes`,
    /// `providers.codex.model`, ...). Unknown paths land in the
    /// document's preserved extras.
    ///
    /// # Errors
    ///
    /// Returns an error naming the bad path (never a value) when
    /// the patch cannot be written.
    pub fn apply_patch(
        &mut self,
        path: &str,
        value: Value,
    ) -> Result<Option<SettingsUpdateParams>, String> {
        let mut document = serde_json::to_value(&self.current)
            .map_err(|_| format!("settings path {path} could not be written"))?;
        set_json_path(&mut document, path, value)
            .ok_or_else(|| format!("settings path {path} could not be written"))?;
        let next: Settings = serde_json::from_value(document)
            .map_err(|_| format!("settings path {path} could not be written"))?;
        self.current = next;
        self.revision += 1;
        Ok(self.queue_write())
    }

    fn queue_write(&mut self) -> Option<SettingsUpdateParams> {
        if self.in_flight.is_some() {
            self.dirty = true;
            return None;
        }
        let params = SettingsUpdateParams::from_typed(&self.current, Some(&self.confirmed));
        self.in_flight = Some(self.current.clone());
        Some(params)
    }

    /// A write landed: adopt the daemon's document. When edits
    /// queued behind it, returns the next write to send.
    pub fn write_succeeded(&mut self, saved: Settings) -> Option<SettingsUpdateParams> {
        self.confirmed = saved;
        self.in_flight = None;
        self.read_problem = None;
        if self.dirty {
            self.dirty = false;
            let params = SettingsUpdateParams::from_typed(&self.current, Some(&self.confirmed));
            self.in_flight = Some(self.current.clone());
            self.revision += 1;
            Some(params)
        } else {
            self.current = self.confirmed.clone();
            self.revision += 1;
            None
        }
    }

    /// A write failed: revert to the confirmed document and
    /// raise the save-failed toast once.
    pub fn write_failed(&mut self) {
        self.current = self.confirmed.clone();
        self.in_flight = None;
        self.dirty = false;
        self.toast_pending = true;
        self.revision += 1;
    }

    /// Takes the pending save-failed toast, if any.
    pub fn take_toast(&mut self) -> Option<(&'static str, &'static str)> {
        if self.toast_pending {
            self.toast_pending = false;
            Some((SAVE_FAILED_TOAST, SAVE_FAILED_DETAIL))
        } else {
            None
        }
    }

    /// A `settings.changed` notification: another client (or
    /// our own echo) moved the document. With no write in
    /// flight it becomes both confirmed and current; mid-flight
    /// it updates only the confirmed base so optimistic edits
    /// are not clobbered.
    pub fn settings_changed(&mut self, settings: Settings) {
        self.confirmed = settings;
        if self.in_flight.is_none() {
            self.current = self.confirmed.clone();
        }
        self.read_problem = None;
        self.revision += 1;
    }

    /// Sets the default provider for new threads.
    pub fn set_default_provider(&mut self, kind: &str) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.default_provider = kind.to_string())
    }

    /// Sets the default permission mode.
    pub fn set_default_permission_mode(
        &mut self,
        mode: PermissionMode,
    ) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.default_permission_mode = mode)
    }

    /// Toggles agent notifications.
    pub fn set_notifications(&mut self, state: SwitchState) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.notifications = state.is_on())
    }

    /// Toggles worktrees for new threads.
    pub fn set_worktrees_default(&mut self, state: SwitchState) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.worktrees_default = state.is_on())
    }

    /// Toggles automatic worktree cleanup.
    pub fn set_automatic_worktree_cleanup(
        &mut self,
        state: SwitchState,
    ) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.automatic_worktree_cleanup = state.is_on())
    }

    /// Toggles generated thread titles.
    pub fn set_generate_titles(&mut self, state: SwitchState) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.generate_titles = state.is_on())
    }

    /// Sets the Older threshold.
    pub fn set_older_after(&mut self, older_after: OlderAfter) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.older_after = older_after)
    }

    /// Enables or disables a provider for new work.
    pub fn set_provider_disabled(
        &mut self,
        kind: &str,
        disabled: bool,
    ) -> Option<SettingsUpdateParams> {
        self.apply(|settings| {
            settings.disabled_providers.retain(|entry| entry != kind);
            if disabled {
                settings.disabled_providers.push(kind.to_string());
            }
        })
    }

    /// Replaces the background settings.
    pub fn set_background(
        &mut self,
        background: BackgroundSettings,
    ) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.background = background)
    }

    /// Sets question-deadline enablement and cap.
    pub fn set_ask_deadlines(
        &mut self,
        state: SwitchState,
        max_seconds: u64,
    ) -> Option<SettingsUpdateParams> {
        self.apply(|settings| {
            settings.ask_deadlines.enabled = state.is_on();
            settings.ask_deadlines.max_seconds = max_seconds;
        })
    }

    /// Allows or disallows one MCP server for the Coordinator.
    pub fn set_coordinator_mcp(
        &mut self,
        kind: &str,
        server: &str,
        allowed: bool,
    ) -> Option<SettingsUpdateParams> {
        self.apply(|settings| {
            let entry = settings
                .coordinator_mcp_servers
                .entry(kind.to_string())
                .or_default();
            entry.retain(|name| name != server);
            if allowed {
                entry.push(server.to_string());
            }
        })
    }

    /// Sets a provider's default model.
    pub fn set_provider_model(
        &mut self,
        kind: &str,
        model: Option<String>,
    ) -> Option<SettingsUpdateParams> {
        self.apply(|settings| {
            settings
                .providers
                .entry(kind.to_string())
                .or_default()
                .model = model;
        })
    }
}

fn set_json_path(document: &mut Value, path: &str, value: Value) -> Option<()> {
    let mut segments = path.split('.').peekable();
    let mut cursor = document;
    while let Some(segment) = segments.next() {
        if segment.is_empty() {
            return None;
        }
        if segments.peek().is_none() {
            match cursor {
                Value::Object(map) => {
                    map.insert(segment.to_string(), value);
                    return Some(());
                }
                _ => return None,
            }
        }
        match cursor {
            Value::Object(map) => {
                cursor = map
                    .entry(segment.to_string())
                    .or_insert_with(|| Value::Object(Map::new()));
                if !cursor.is_object() {
                    *cursor = Value::Object(Map::new());
                }
            }
            _ => return None,
        }
    }
    None
}

/// Reads a JSON path out of a settings document.
#[must_use]
pub fn settings_value_at(settings: &Settings, path: &str) -> Option<Value> {
    let document = serde_json::to_value(settings).ok()?;
    let mut cursor = &document;
    for segment in path.split('.') {
        cursor = cursor.get(segment)?;
    }
    Some(cursor.clone())
}

/// Theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePreference {
    /// Follow the system.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

/// The operating system's current appearance, which
/// [`ThemePreference::System`] follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemTheme {
    /// System is in light mode.
    Light,
    /// System is in dark mode.
    Dark,
}

impl ThemePreference {
    /// Settings card label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    /// Onboarding card label.
    #[must_use]
    pub fn onboarding_label(self) -> &'static str {
        match self {
            Self::System => "Match system",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    /// Whether the dark variant is active.
    #[must_use]
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

/// Window material family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MaterialKind {
    /// Opaque window.
    Solid,
    /// Translucent window over the desktop.
    #[default]
    Translucent,
}

/// What the compositor can do (drives material defaults).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialPlatform {
    /// macOS vibrancy + blur.
    MacOs,
    /// Windows DWM (Mica/Acrylic).
    Windows,
    /// Linux with a blur-capable compositor.
    LinuxBlur,
    /// Linux without blur (sharp translucency).
    LinuxSharp,
    /// No translucency available.
    None,
}

impl MaterialPlatform {
    /// Whether translucency can render at all.
    #[must_use]
    pub fn supports_translucency(self) -> bool {
        !matches!(self, Self::None)
    }

    /// Backdrop label for the Advanced summary, when one applies.
    #[must_use]
    pub fn backdrop_label(self) -> Option<&'static str> {
        match self {
            Self::MacOs | Self::LinuxBlur => Some("Blur"),
            Self::Windows => Some("Mica"),
            Self::LinuxSharp | Self::None => None,
        }
    }
}

/// Which theme variant a [`VariantMaterial`] belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialVariant {
    /// The dark variant.
    Dark,
    /// The light variant.
    Light,
}

/// Material settings for one theme variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VariantMaterial {
    /// Solid or translucent.
    pub material: MaterialKind,
    /// Sidebar opacity percent.
    pub sidebar_opacity: u8,
    /// Content opacity percent (100 = sidebar-only).
    pub content_opacity: u8,
    /// Remembered content opacity for leaving sidebar-only.
    pub last_content_opacity: u8,
    /// Blur radius, when the platform blurs.
    pub blur: Option<u8>,
    /// Floating-surface opacity percent (None = variant default).
    pub surface_opacity: Option<u8>,
}

impl VariantMaterial {
    /// Platform defaults for a variant.
    #[must_use]
    pub fn defaults(_dark: bool, platform: MaterialPlatform) -> Self {
        let sharp = matches!(platform, MaterialPlatform::LinuxSharp);
        Self {
            material: if matches!(
                platform,
                MaterialPlatform::LinuxSharp | MaterialPlatform::None
            ) {
                MaterialKind::Solid
            } else {
                MaterialKind::Translucent
            },
            sidebar_opacity: if sharp { 97 } else { 90 },
            content_opacity: 100,
            last_content_opacity: 85,
            blur: match platform {
                MaterialPlatform::MacOs | MaterialPlatform::LinuxBlur => Some(64),
                _ => None,
            },
            surface_opacity: if sharp { Some(95) } else { None },
        }
    }

    /// Effective surface opacity (variant default applied).
    #[must_use]
    pub fn effective_surface_opacity(
        &self,
        variant: MaterialVariant,
        platform: MaterialPlatform,
    ) -> u8 {
        self.surface_opacity
            .unwrap_or(if matches!(platform, MaterialPlatform::LinuxSharp) {
                95
            } else if variant == MaterialVariant::Dark {
                55
            } else {
                70
            })
    }

    /// Whether only the sidebar is translucent.
    #[must_use]
    pub fn sidebar_only(&self) -> bool {
        self.material == MaterialKind::Translucent && self.content_opacity >= 100
    }

    /// Turns sidebar-only on or off, remembering the content
    /// opacity it replaces.
    pub fn set_sidebar_only(&mut self, only: bool) {
        if only {
            if self.content_opacity < 100 {
                self.last_content_opacity = self.content_opacity;
            }
            self.content_opacity = 100;
        } else {
            self.content_opacity = self.last_content_opacity.min(99);
        }
    }

    /// Advanced summary line.
    #[must_use]
    pub fn summary(&self, dark: bool, platform: MaterialPlatform) -> String {
        let mut out = format!(
            "Sidebar {}% \u{b7} Content {}% \u{b7} Surface {}%",
            self.sidebar_opacity,
            self.content_opacity,
            self.effective_surface_opacity(
                if dark {
                    MaterialVariant::Dark
                } else {
                    MaterialVariant::Light
                },
                platform,
            )
        );
        if let (Some(label), Some(blur)) = (platform.backdrop_label(), self.blur) {
            use std::fmt::Write as _;
            let _ = write!(out, " \u{b7} {label} {blur}");
        } else if let Some(label) = platform.backdrop_label() {
            use std::fmt::Write as _;
            let _ = write!(out, " \u{b7} {label}");
        }
        out
    }

    /// Resets the Advanced sliders to platform defaults.
    pub fn reset_advanced(&mut self, dark: bool, platform: MaterialPlatform) {
        let defaults = Self::defaults(dark, platform);
        self.sidebar_opacity = defaults.sidebar_opacity;
        self.content_opacity = defaults.content_opacity;
        self.last_content_opacity = defaults.last_content_opacity;
        self.blur = defaults.blur;
        self.surface_opacity = defaults.surface_opacity;
    }
}

/// The three window looks onboarding offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowChoice {
    /// Opaque.
    Solid,
    /// Translucent sidebar only.
    TranslucentSidebar,
    /// Translucent everywhere.
    FullTranslucency,
}

impl WindowChoice {
    /// Card label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::TranslucentSidebar => "Translucent sidebar",
            Self::FullTranslucency => "Full translucency",
        }
    }

    /// Card caption.
    #[must_use]
    pub fn caption(self) -> &'static str {
        match self {
            Self::Solid => "Opaque everywhere.",
            Self::TranslucentSidebar => "The sidebar lets the desktop show through.",
            Self::FullTranslucency => "The whole window lets the desktop show through.",
        }
    }

    /// Choices offered on a platform (none when material is unavailable).
    #[must_use]
    pub fn offered(platform: MaterialPlatform) -> Vec<Self> {
        if platform.supports_translucency() {
            vec![
                Self::Solid,
                Self::TranslucentSidebar,
                Self::FullTranslucency,
            ]
        } else {
            Vec::new()
        }
    }

    /// Applies the choice to a variant's material.
    pub fn apply(self, variant: &mut VariantMaterial, dark: bool, platform: MaterialPlatform) {
        match self {
            Self::Solid => variant.material = MaterialKind::Solid,
            Self::TranslucentSidebar => {
                *variant = VariantMaterial::defaults(dark, platform);
                variant.material = MaterialKind::Translucent;
                variant.set_sidebar_only(true);
            }
            Self::FullTranslucency => {
                variant.material = MaterialKind::Translucent;
                variant.sidebar_opacity = 85;
                variant.content_opacity = 85;
                variant.last_content_opacity = 85;
                variant.surface_opacity = Some(60);
                if matches!(
                    platform,
                    MaterialPlatform::MacOs | MaterialPlatform::LinuxBlur
                ) {
                    variant.blur = Some(64);
                }
            }
        }
    }
}

/// Interface zoom steps.
pub const ZOOM_STEPS: [f64; 8] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

/// `125%`-style label for a zoom step.
#[must_use]
pub fn zoom_label(step: f64) -> String {
    format!("{:.0}%", step * 100.0)
}

/// Index of the step nearest `zoom`.
#[must_use]
pub fn nearest_zoom_index(zoom: f64) -> usize {
    ZOOM_STEPS
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - zoom).abs().total_cmp(&(b.1 - zoom).abs()))
        .map_or(2, |(index, _)| index)
}

/// Whether a zoom step fits a display: the scaled minimum
/// window width must fit the display width.
#[must_use]
pub fn zoom_step_fits(step: f64, display_width_px: f64, min_window_width_px: f64) -> bool {
    step * min_window_width_px <= display_width_px
}

/// Largest step that fits the display.
#[must_use]
pub fn max_fitting_zoom(display_width_px: f64, min_window_width_px: f64) -> f64 {
    ZOOM_STEPS
        .iter()
        .copied()
        .rfind(|step| zoom_step_fits(*step, display_width_px, min_window_width_px))
        .unwrap_or(ZOOM_STEPS[0])
}

/// Line shown when the current zoom is the largest that fits.
pub const ZOOM_FIT_LINE: &str = "Larger sizes don\u{2019}t fit this display.";

/// How much tool activity the transcript shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TranscriptDensity {
    /// Everything.
    #[default]
    All,
    /// Hide successful tool calls.
    HideSuccessful,
    /// Hide all tool calls.
    HideAll,
    /// Only messages and requests.
    Minimal,
}

/// Suffix shared by every density description.
pub const DENSITY_SUFFIX: &str =
    " Approvals, questions, and errors always show, and Find reveals hidden content.";

impl TranscriptDensity {
    /// All options, in picker order.
    pub const ALL: [Self; 4] = [
        Self::All,
        Self::HideSuccessful,
        Self::HideAll,
        Self::Minimal,
    ];

    /// Option label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::HideSuccessful => "Hide successful",
            Self::HideAll => "Hide all",
            Self::Minimal => "Minimal",
        }
    }

    /// Option description (suffix included).
    #[must_use]
    pub fn description(self) -> String {
        let base = match self {
            Self::All => "Show every tool call and result.",
            Self::HideSuccessful => "Hide tool calls that succeeded; failures stay visible.",
            Self::HideAll => "Hide tool calls entirely; fold them into the work summary.",
            Self::Minimal => "Show only messages, requests, and errors.",
        };
        format!("{base}{DENSITY_SUFFIX}")
    }
}

/// Where global notes live.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GlobalNotesHome {
    /// One shared home.
    #[default]
    Shared,
    /// A separate home per machine.
    Separate,
}

impl GlobalNotesHome {
    /// Option label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Shared => "Shared",
            Self::Separate => "Separate",
        }
    }
}

/// Preferences stored on this machine only.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalPrefs {
    /// Theme preference.
    pub theme: ThemePreference,
    /// Dark variant materials.
    pub dark_material: VariantMaterial,
    /// Light variant materials.
    pub light_material: VariantMaterial,
    /// Interface zoom (one of [`ZOOM_STEPS`]).
    pub ui_zoom: f64,
    /// Transcript density.
    pub transcript_density: TranscriptDensity,
    /// Ask before closing while threads work.
    pub ask_before_close: bool,
    /// Wrap long lines in file views.
    pub file_wrap: bool,
    /// Editor for files (None = system default).
    pub file_editor: Option<String>,
    /// Onboarding finished on this machine.
    pub onboarding_completed: bool,
    /// Global notes home.
    pub global_notes_home: GlobalNotesHome,
}

impl LocalPrefs {
    /// Defaults for a platform.
    #[must_use]
    pub fn defaults(platform: MaterialPlatform) -> Self {
        Self {
            theme: ThemePreference::System,
            dark_material: VariantMaterial::defaults(true, platform),
            light_material: VariantMaterial::defaults(false, platform),
            ui_zoom: 1.0,
            transcript_density: TranscriptDensity::All,
            ask_before_close: true,
            file_wrap: true,
            file_editor: None,
            onboarding_completed: false,
            global_notes_home: GlobalNotesHome::Shared,
        }
    }

    /// The active variant's material.
    #[must_use]
    pub fn active_material(&self, system: SystemTheme) -> &VariantMaterial {
        if self.theme.is_dark(system == SystemTheme::Dark) {
            &self.dark_material
        } else {
            &self.light_material
        }
    }

    /// Sets the zoom to the nearest step.
    pub fn set_zoom(&mut self, zoom: f64) {
        self.ui_zoom = ZOOM_STEPS[nearest_zoom_index(zoom)];
    }

    /// Whether the Actual size button shows.
    #[must_use]
    pub fn show_actual_size(&self) -> bool {
        (self.ui_zoom - 1.0).abs() > f64::EPSILON
    }
}

impl Default for LocalPrefs {
    fn default() -> Self {
        Self::defaults(MaterialPlatform::MacOs)
    }
}

/// Fields shared across machines (everything else is per-machine).
pub const SHARED_FIELDS: [&str; 15] = [
    "default_provider",
    "default_permission_mode",
    "worktrees_default",
    "automatic_worktree_cleanup",
    "generate_titles",
    "title_provider",
    "notifications",
    "auto_update_harnesses",
    "check_harness_versions",
    "auto_update_daemon",
    "update_track",
    "orchestration",
    "tell_agents_about_koko",
    "ask_deadlines",
    "older_after",
];

/// Whether a settings path is a shared field (including the
/// dynamic `providers.{kind}.model`).
#[must_use]
pub fn is_shared_field(path: &str) -> bool {
    if SHARED_FIELDS.contains(&path) {
        return true;
    }
    let mut parts = path.split('.');
    matches!(parts.next(), Some("providers"))
        && parts.next().is_some_and(|kind| !kind.is_empty())
        && parts.next() == Some("model")
        && parts.next().is_none()
}

/// One machine's value for a shared field.
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkFieldValue {
    /// Machine id.
    pub machine_id: String,
    /// Machine display name.
    pub machine_name: String,
    /// This is the machine the user is on.
    pub is_self: bool,
    /// The value, or None when unset there.
    pub value: Option<Value>,
}

/// A shared field as the network view reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkField {
    /// Settings path.
    pub path: String,
    /// Per-machine values.
    pub values: Vec<NetworkFieldValue>,
    /// Machines whose value has not arrived yet.
    pub pending_machines: Vec<String>,
}

/// The Mixed mark a disagreeing shared field carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MixedMark {
    /// "Waiting for {machines}" while values are outstanding.
    pub waiting_line: Option<String>,
    /// Menu label.
    pub menu_label: &'static str,
}

/// Whether the machines disagree on a field (unset counts).
#[must_use]
pub fn is_mixed(field: &NetworkField) -> bool {
    let mut distinct: Vec<&Option<Value>> = Vec::new();
    for entry in &field.values {
        if !distinct.contains(&&entry.value) {
            distinct.push(&entry.value);
        }
    }
    distinct.len() > 1
}

/// The Mixed mark for a field, when it is mixed.
#[must_use]
pub fn mixed_mark(field: &NetworkField) -> Option<MixedMark> {
    if !is_mixed(field) {
        return None;
    }
    let waiting_line = if field.pending_machines.is_empty() {
        None
    } else {
        Some(format!("Waiting for {}", field.pending_machines.join(", ")))
    };
    Some(MixedMark {
        waiting_line,
        menu_label: "On each machine",
    })
}

/// One "Use {value} on all machines" menu item.
#[derive(Debug, Clone, PartialEq)]
pub struct MixedUseItem {
    /// Menu label.
    pub label: String,
    /// Value to write everywhere.
    pub value: Option<Value>,
    /// Machines currently holding it.
    pub machines: Vec<String>,
}

/// The distinct values a Mixed menu offers.
#[must_use]
pub fn mixed_use_items(field: &NetworkField) -> Vec<MixedUseItem> {
    let mut items: Vec<MixedUseItem> = Vec::new();
    for entry in &field.values {
        if let Some(item) = items.iter_mut().find(|item| item.value == entry.value) {
            item.machines.push(entry.machine_name.clone());
        } else {
            items.push(MixedUseItem {
                label: format!(
                    "Use {} on all machines",
                    describe_field_value(&field.path, entry.value.as_ref())
                ),
                value: entry.value.clone(),
                machines: vec![entry.machine_name.clone()],
            });
        }
    }
    items
}

/// Human label for a shared field's value.
#[must_use]
pub fn describe_field_value(path: &str, value: Option<&Value>) -> String {
    let Some(value) = value else {
        return "Not set".to_string();
    };
    match path {
        "default_permission_mode" => value.as_str().map_or_else(
            || value.to_string(),
            |raw| permission_mode_name(parse_permission_mode(raw)).to_string(),
        ),
        "older_after" => value.as_str().map_or_else(
            || value.to_string(),
            |raw| older_after_label(parse_older_after(raw)).to_string(),
        ),
        _ => match value {
            Value::Bool(true) => "On".to_string(),
            Value::Bool(false) => "Off".to_string(),
            Value::String(text) => text.clone(),
            other => other.to_string(),
        },
    }
}

fn parse_permission_mode(raw: &str) -> PermissionMode {
    match raw {
        "supervised" => PermissionMode::Supervised,
        "accept-edits" => PermissionMode::AcceptEdits,
        "auto" => PermissionMode::Auto,
        "full-access" => PermissionMode::FullAccess,
        _ => PermissionMode::Unknown,
    }
}

fn parse_older_after(raw: &str) -> OlderAfter {
    match raw {
        "never" => OlderAfter::Never,
        "three_days" => OlderAfter::ThreeDays,
        "thirty_days" => OlderAfter::ThirtyDays,
        "seven_days" => OlderAfter::SevenDays,
        _ => OlderAfter::Unknown,
    }
}

/// Settings name for a permission mode.
#[must_use]
pub fn permission_mode_name(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Supervised | PermissionMode::Unknown => "Supervised",
        PermissionMode::AcceptEdits => "Accept edits",
        PermissionMode::Auto => "Auto",
        PermissionMode::FullAccess => "Full access",
    }
}

/// One-line hint under a permission mode.
#[must_use]
pub fn permission_mode_hint(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Supervised | PermissionMode::Unknown => {
            "Ask before editing files or running commands"
        }
        PermissionMode::AcceptEdits => "Edit files freely, ask before running commands",
        PermissionMode::Auto => "Ask only for actions that look unsafe",
        PermissionMode::FullAccess => "Any file, any command, the whole internet",
    }
}

/// Warning shown when Full access is picked.
pub const FULL_ACCESS_WARNING: &str = "Agents can change any file and reach the internet without asking. Use it only for folders you trust.";

/// Label for an Older threshold.
#[must_use]
pub fn older_after_label(older_after: OlderAfter) -> &'static str {
    match older_after {
        OlderAfter::Never => "Never",
        OlderAfter::ThreeDays => "3 days",
        OlderAfter::SevenDays | OlderAfter::Unknown => "7 days",
        OlderAfter::ThirtyDays => "30 days",
    }
}

/// Older choices in picker order.
pub const OLDER_CHOICES: [OlderAfter; 4] = [
    OlderAfter::Never,
    OlderAfter::ThreeDays,
    OlderAfter::SevenDays,
    OlderAfter::ThirtyDays,
];

/// Question-deadline cap choices (seconds, label).
pub const ASK_DEADLINE_CHOICES: [(u64, &str); 5] = [
    (300, "5 minutes"),
    (900, "15 minutes"),
    (1800, "30 minutes"),
    (3600, "1 hour"),
    (14400, "4 hours"),
];

/// Whether a deadline cap is inside the daemon's 60s–4h range.
#[must_use]
pub fn validate_ask_deadline_max(seconds: u64) -> bool {
    (60..=14400).contains(&seconds)
}

/// Compaction threshold range error (verbatim).
pub const COMPACTION_THRESHOLD_ERROR: &str =
    "Set the auto-compact threshold between 100 000 and 1 000 000 tokens, or choose Default.";

/// Validates an auto-compact threshold (None = Default).
///
/// # Errors
///
/// Returns [`COMPACTION_THRESHOLD_ERROR`] outside 100 000–1 000 000.
pub fn validate_compaction_threshold(tokens: Option<u64>) -> Result<(), &'static str> {
    match tokens {
        None => Ok(()),
        Some(value) if (100_000..=1_000_000).contains(&value) => Ok(()),
        Some(_) => Err(COMPACTION_THRESHOLD_ERROR),
    }
}

/// One numeric Background field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundField {
    /// Idle-session release delay.
    SessionIdle,
    /// Idle sessions kept.
    MaxIdleSessions,
    /// Idle-terminal close delay.
    TerminalIdle,
    /// Daemon idle exit.
    DaemonIdleExit,
}

impl BackgroundField {
    /// All numeric fields, in section order.
    pub const ALL: [Self; 4] = [
        Self::SessionIdle,
        Self::MaxIdleSessions,
        Self::TerminalIdle,
        Self::DaemonIdleExit,
    ];

    /// Row label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::SessionIdle => "Release idle sessions after",
            Self::MaxIdleSessions => "Idle sessions to keep",
            Self::TerminalIdle => "Close idle terminals after",
            Self::DaemonIdleExit => "Exit when idle after",
        }
    }

    /// Unit suffix.
    #[must_use]
    pub fn unit(self) -> &'static str {
        match self {
            Self::MaxIdleSessions => "sessions",
            _ => "minutes",
        }
    }

    /// Stepper step.
    #[must_use]
    pub fn step(self) -> u32 {
        match self {
            Self::MaxIdleSessions => 1,
            _ => 5,
        }
    }

    /// Current value from a settings document.
    #[must_use]
    pub fn value(self, background: &BackgroundSettings) -> u32 {
        match self {
            Self::SessionIdle => background.session_idle_minutes,
            Self::MaxIdleSessions => background.max_idle_sessions,
            Self::TerminalIdle => background.terminal_idle_minutes,
            Self::DaemonIdleExit => background.daemon_idle_exit_minutes,
        }
    }

    /// Applies a value.
    pub fn set(self, background: &mut BackgroundSettings, value: u32) {
        match self {
            Self::SessionIdle => background.session_idle_minutes = value,
            Self::MaxIdleSessions => background.max_idle_sessions = value,
            Self::TerminalIdle => background.terminal_idle_minutes = value,
            Self::DaemonIdleExit => background.daemon_idle_exit_minutes = value,
        }
    }

    /// Value label (`Off` for zero).
    #[must_use]
    pub fn value_label(self, value: u32) -> String {
        if value == 0 {
            "Off".to_string()
        } else {
            format!("{value} {}", self.unit())
        }
    }
}

/// Validates a Background numeric value (0 = off, always valid).
#[must_use]
pub fn validate_background_value(field: BackgroundField, value: u32) -> bool {
    let _ = field;
    value <= 100_000
}

/// Coordinator autonomy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CoordinatorAutonomy {
    /// Start work right away.
    Act,
    /// Plan first for larger work.
    #[default]
    ProposeLarge,
    /// Plan before any work.
    ProposeAll,
}

impl CoordinatorAutonomy {
    /// Wire value.
    #[must_use]
    pub fn wire(self) -> &'static str {
        match self {
            Self::Act => "act",
            Self::ProposeLarge => "propose_large",
            Self::ProposeAll => "propose_first",
        }
    }

    /// From a wire value.
    #[must_use]
    pub fn from_wire(raw: &str) -> Option<Self> {
        match raw {
            "act" => Some(Self::Act),
            "propose_large" => Some(Self::ProposeLarge),
            "propose_first" => Some(Self::ProposeAll),
            _ => None,
        }
    }

    /// Option label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Act => "Act",
            Self::ProposeLarge => "Propose large",
            Self::ProposeAll => "Propose all",
        }
    }

    /// Option hint.
    #[must_use]
    pub fn hint(self) -> &'static str {
        match self {
            Self::Act => "Starts work right away and reports when it's done.",
            Self::ProposeLarge => {
                "Small fixes start right away. Larger work and protocol changes get a plan first."
            }
            Self::ProposeAll => "Proposes a plan before any work.",
        }
    }
}

/// Where delegated agents work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CoordinatorWorkspace {
    /// The project's own checkout.
    #[default]
    Shared,
    /// A worktree per agent.
    Worktree,
}

impl CoordinatorWorkspace {
    /// Wire value.
    #[must_use]
    pub fn wire(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Worktree => "worktree",
        }
    }

    /// From a wire value.
    #[must_use]
    pub fn from_wire(raw: &str) -> Option<Self> {
        match raw {
            "shared" => Some(Self::Shared),
            "worktree" => Some(Self::Worktree),
            _ => None,
        }
    }

    /// Option label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Shared => "This checkout",
            Self::Worktree => "Own worktree",
        }
    }
}

/// Coordinator rotation budget choices (tokens; 0 = Off).
pub const ROTATION_BUDGET_CHOICES: [(u64, &str); 5] = [
    (100_000, "100k"),
    (200_000, "200k"),
    (400_000, "400k"),
    (0, "Off"),
    (u64::MAX, "Use default"),
];

/// Label for a rotation budget.
#[must_use]
pub fn rotation_budget_label(tokens: u64) -> String {
    match tokens {
        0 => "Off".to_string(),
        value if value % 1000 == 0 => format!("{}k", value / 1000),
        value => value.to_string(),
    }
}

/// Validates a rotation budget (0 = Off; otherwise at least 50k).
#[must_use]
pub fn validate_rotation_budget(tokens: u64) -> bool {
    tokens == 0 || tokens >= 50_000
}

/// Validates a max-children count (1–16).
#[must_use]
pub fn validate_max_children(count: u32) -> bool {
    (1..=16).contains(&count)
}

/// Validates a delegation depth (1–4).
#[must_use]
pub fn validate_delegation_depth(depth: u32) -> bool {
    (1..=4).contains(&depth)
}

/// JSON for a coordinator defaults patch inside `orchestration`.
#[must_use]
pub fn orchestration_patch(fields: &BTreeMap<String, Value>) -> Value {
    json!({ "orchestration": fields })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_fifteen_tabs_and_accounts_action() {
        assert_eq!(SETTINGS_TABS.len(), 15);
        assert_eq!(SettingsTab::Accounts.info().subtitle, None);
        assert_eq!(SettingsTab::Accounts.header_action(), Some("Add account"));
        assert_eq!(SettingsTab::from_id("devices"), Some(SettingsTab::Devices));
    }

    #[test]
    fn search_ranks_and_enter_picks_first() {
        assert_eq!(search_settings("").len(), 15);
        assert_eq!(
            search_enter_pick("appearance"),
            Some(SettingsTab::Appearance)
        );
        assert_eq!(search_enter_pick("pairing"), Some(SettingsTab::Devices));
        assert_eq!(search_enter_pick("worktree"), Some(SettingsTab::General));
        assert_eq!(search_settings("zzzz"), Vec::<SettingsTab>::new());
        assert_eq!(
            no_match_text("zzzz"),
            "No settings match \u{201c}zzzz\u{201d}."
        );
    }

    #[test]
    fn store_optimistic_write_cycle() {
        let mut store = SettingsStore::new(Settings::default());
        let first = store
            .set_notifications(SwitchState::Off)
            .expect("first write");
        assert!(!first.settings.typed().notifications);
        assert!(first.base.expect("base").typed().notifications);
        assert!(store.write_in_flight());
        // A second edit queues behind the flight.
        assert!(store.set_worktrees_default(SwitchState::On).is_none());
        let saved = Settings {
            notifications: false,
            ..Settings::default()
        };
        let next = store.write_succeeded(saved).expect("queued write");
        assert!(next.settings.typed().worktrees_default);
        assert!(!next.base.expect("base").typed().notifications);
        // Failure reverts to confirmed and toasts once.
        store.write_failed();
        assert!(!store.current().worktrees_default);
        assert_eq!(
            store.take_toast().map(|toast| toast.0),
            Some(SAVE_FAILED_TOAST)
        );
        assert!(store.take_toast().is_none());
    }

    #[test]
    fn store_patch_and_changed() {
        let mut store = SettingsStore::new(Settings::default());
        let write = store
            .apply_patch("background.session_idle_minutes", json!(25))
            .expect("patch")
            .expect("write");
        assert_eq!(write.settings.typed().background.session_idle_minutes, 25);
        let remote = Settings {
            generate_titles: false,
            ..Settings::default()
        };
        store.settings_changed(remote);
        // Mid-flight: optimistic edit survives, base moved.
        assert_eq!(store.current().background.session_idle_minutes, 25);
        assert!(!store.confirmed().generate_titles);
        assert!(store.apply_patch("bad..path", json!(1)).is_err());
    }

    #[test]
    fn local_prefs_materials_and_zoom() {
        let mut variant = VariantMaterial::defaults(true, MaterialPlatform::MacOs);
        assert_eq!(variant.sidebar_opacity, 90);
        assert_eq!(variant.blur, Some(64));
        assert!(variant.sidebar_only());
        variant.set_sidebar_only(false);
        assert_eq!(variant.content_opacity, 85);
        variant.set_sidebar_only(true);
        assert_eq!(variant.last_content_opacity, 85);
        assert!(
            variant
                .summary(true, MaterialPlatform::MacOs)
                .contains("Sidebar 90%")
        );
        let sharp = VariantMaterial::defaults(false, MaterialPlatform::LinuxSharp);
        assert_eq!(sharp.material, MaterialKind::Solid);
        assert_eq!(sharp.sidebar_opacity, 97);
        assert_eq!(zoom_label(1.25), "125%");
        assert_eq!(nearest_zoom_index(1.2), 4);
        assert_eq!(max_fitting_zoom(1200.0, 800.0), 1.5);
        let mut prefs = LocalPrefs::defaults(MaterialPlatform::MacOs);
        prefs.dark_material.sidebar_opacity = 61;
        prefs.light_material.sidebar_opacity = 62;
        assert_eq!(prefs.active_material(SystemTheme::Dark).sidebar_opacity, 61);
        assert_eq!(
            prefs.active_material(SystemTheme::Light).sidebar_opacity,
            62
        );
        prefs.theme = ThemePreference::Light;
        assert_eq!(prefs.active_material(SystemTheme::Dark).sidebar_opacity, 62);
        prefs.set_zoom(1.3);
        assert_eq!(prefs.ui_zoom, 1.25);
        assert!(prefs.show_actual_size());
    }

    #[test]
    fn density_and_validation_copy() {
        assert!(
            TranscriptDensity::All
                .description()
                .ends_with(DENSITY_SUFFIX)
        );
        assert_eq!(
            validate_compaction_threshold(Some(50_000)),
            Err(COMPACTION_THRESHOLD_ERROR)
        );
        assert!(validate_compaction_threshold(None).is_ok());
        assert!(validate_ask_deadline_max(900));
        assert!(!validate_ask_deadline_max(30));
        assert!(validate_rotation_budget(0));
        assert!(!validate_rotation_budget(10_000));
        assert_eq!(
            permission_mode_hint(PermissionMode::Auto),
            "Ask only for actions that look unsafe"
        );
    }

    #[test]
    fn mixed_detection_and_shared_fields() {
        assert!(is_shared_field("providers.codex.model"));
        assert!(!is_shared_field("background"));
        let field = NetworkField {
            path: "notifications".to_string(),
            values: vec![
                NetworkFieldValue {
                    machine_id: "a".to_string(),
                    machine_name: "Desk".to_string(),
                    is_self: true,
                    value: Some(json!(true)),
                },
                NetworkFieldValue {
                    machine_id: "b".to_string(),
                    machine_name: "Laptop".to_string(),
                    is_self: false,
                    value: Some(json!(false)),
                },
            ],
            pending_machines: vec!["Server".to_string()],
        };
        assert!(is_mixed(&field));
        let mark = mixed_mark(&field).expect("mark");
        assert_eq!(mark.waiting_line.as_deref(), Some("Waiting for Server"));
        let items = mixed_use_items(&field);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].label, "Use On on all machines");
    }
}
