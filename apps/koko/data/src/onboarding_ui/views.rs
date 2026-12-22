//! Onboarding view values: agent tiles, project candidates,
//! skipped imports, preferences and the onboarding state view.
//! Split from `onboarding_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

pub(crate) fn text(value: &str) -> Value {
    Value::str(value)
}

pub(crate) fn num(value: f64) -> Value {
    Value::Number(value)
}

pub(crate) fn flag(value: bool) -> Value {
    Value::Bool(value)
}

pub(crate) fn json_str(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string()
}

pub(crate) fn json_u64(value: &Json, key: &str) -> u64 {
    value.get(key).and_then(Json::as_u64).unwrap_or(0)
}

/// A daemon count as `u32`, saturating: corrupt counts past
/// `u32::MAX` clamp instead of wrapping to a small number.
pub(crate) fn json_u32(value: &Json, key: &str) -> u32 {
    u32::try_from(json_u64(value, key)).unwrap_or(u32::MAX)
}

/// One action in an agent-tile popover.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentActionView {
    /// Action id (`make-default`, `signin-browser`, …).
    pub id: String,
    /// Button label.
    pub label: String,
    /// Reference test id.
    pub test_id: String,
    /// The action can run.
    pub enabled: bool,
}

impl AgentActionView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.label),
            text(&self.test_id),
            flag(self.enabled),
        ])
    }
}

/// One agent tile with its popover copy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentTileView {
    /// Provider kind.
    pub kind: String,
    /// Display label.
    pub label: String,
    /// State word (`ready`, `sign-in`, …).
    pub state: String,
    /// State label.
    pub state_label: String,
    /// The tile is the picked default.
    pub selected: bool,
    /// Popover lead line.
    pub popover_lead: String,
    /// Popover body line.
    pub popover_body: String,
    /// Popover actions.
    pub actions: Vec<AgentActionView>,
}

impl AgentTileView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.kind),
            text(&self.label),
            text(&self.state),
            text(&self.state_label),
            flag(self.selected),
            text(&self.popover_lead),
            text(&self.popover_body),
            Value::list(self.actions.iter().map(AgentActionView::to_value).collect()),
        ])
    }
}

/// Tile state word for the Contract.
#[must_use]
pub fn tile_state_word(state: AgentTileState) -> &'static str {
    match state {
        AgentTileState::Checking => "checking",
        AgentTileState::Ready => "ready",
        AgentTileState::SignIn => "sign-in",
        AgentTileState::CheckSignIn => "check-sign-in",
        AgentTileState::NoModels => "no-models",
        AgentTileState::NotInstalled => "not-installed",
        AgentTileState::WaitingForBrowser => "waiting-for-browser",
        AgentTileState::Installing => "installing",
        AgentTileState::NeedsUpdate => "needs-update",
        AgentTileState::Disabled => "disabled",
    }
}

/// Whether an agent tile is the default for new chats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentDefault {
    /// New chats start with this agent.
    Default,
    /// Another agent is the default.
    Other,
}

/// Popover copy for one tile (verbatim leads).
#[must_use]
pub fn tile_popover(
    tile: &AgentTile,
    default: AgentDefault,
) -> (String, String, Vec<AgentActionView>) {
    let is_default = default == AgentDefault::Default;
    let action = |id: &str, label: &str, test_id: &str| AgentActionView {
        id: id.to_string(),
        label: label.to_string(),
        test_id: test_id.to_string(),
        enabled: true,
    };
    match tile.state {
        AgentTileState::Ready => (
            format!("{} is ready", tile.label),
            if is_default {
                "New chats start with this agent. Switch agents in any chat.".to_string()
            } else {
                "Koko uses it side by side with your other agents.".to_string()
            },
            if is_default {
                Vec::new()
            } else {
                vec![action(
                    "make-default",
                    "Start new chats with it",
                    "agent-make-default",
                )]
            },
        ),
        AgentTileState::SignIn => (
            format!("Sign in to {}", tile.label),
            "Koko uses it as soon as you are signed in.".to_string(),
            vec![
                action(
                    "signin-browser",
                    "Sign in with your browser",
                    "agent-signin-browser",
                ),
                action(
                    "signin-terminal",
                    "Sign in in the terminal",
                    "agent-signin-terminal",
                ),
            ],
        ),
        AgentTileState::CheckSignIn | AgentTileState::NoModels => (
            format!("{} is installed", tile.label),
            "Koko can\u{2019}t tell if you are signed in. Sign in, or check again.".to_string(),
            vec![
                action(
                    "signin-browser",
                    "Sign in with your browser",
                    "agent-signin-browser",
                ),
                action("works", "It already works", "agent-works"),
                action("recheck", "Check again", "agent-recheck"),
            ],
        ),
        AgentTileState::NotInstalled => (
            format!("{} isn\u{2019}t installed", tile.label),
            if tile.kind == "cursor" {
                "Koko installs Cursor\u{2019}s SDK for you in one step.".to_string()
            } else if matches!(tile.kind.as_str(), "omp" | "opencode" | "pi") {
                "Install it in a terminal, then set up a provider in it. Nothing runs until you press Return.".to_string()
            } else {
                "Install it in a terminal, then sign in. Nothing runs until you press Return."
                    .to_string()
            },
            vec![action(
                "install",
                if tile.kind == "cursor" {
                    "Install"
                } else {
                    "Install in terminal"
                },
                "agent-install",
            )],
        ),
        AgentTileState::NeedsUpdate => (
            format!("{} needs an update", tile.label),
            "Update it in a terminal. Nothing runs until you press Return.".to_string(),
            vec![action("update", "Update in terminal", "agent-update")],
        ),
        AgentTileState::WaitingForBrowser => (
            format!("Signing in to {}", tile.label),
            "Finish signing in in your browser. This page updates when you are done.".to_string(),
            Vec::new(),
        ),
        AgentTileState::Installing => (
            format!("Installing {}", tile.label),
            "Koko checks again when it is done.".to_string(),
            Vec::new(),
        ),
        AgentTileState::Disabled => (
            format!("{} is disabled", tile.label),
            "Turn it back on to use it for new work on this machine.".to_string(),
            Vec::new(),
        ),
        AgentTileState::Checking => (
            format!("Looking for {}", tile.label),
            "Checking this machine\u{2026}".to_string(),
            Vec::new(),
        ),
    }
}

/// npm package per installable kind (reference install table).
#[must_use]
pub fn install_package(kind: &str) -> Option<&'static str> {
    match kind {
        "claude-code" => Some("@anthropic-ai/claude-code"),
        "codex" => Some("@openai/codex"),
        "opencode" => Some("opencode-ai"),
        "pi" => Some("@earendil-works/pi-coding-agent"),
        "omp" => Some("@oh-my-pi/pi-coding-agent"),
        _ => None,
    }
}

/// Whether a terminal install is fresh or an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMode {
    /// Fresh install of the pinned package name.
    Install,
    /// Update to the latest published version.
    Update,
}

/// Terminal install command for a kind.
#[must_use]
pub fn install_command(kind: &str, mode: InstallMode) -> Option<String> {
    install_package(kind).map(|package| {
        if mode == InstallMode::Update {
            format!("npm install -g {package}@latest")
        } else {
            format!("npm install -g {package}")
        }
    })
}

/// Terminal sign-in command for a kind.
#[must_use]
pub fn sign_in_command(kind: &str) -> Option<&'static str> {
    match kind {
        "claude-code" => Some("claude auth login"),
        "codex" => Some("codex login"),
        _ => None,
    }
}

/// One import candidate row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectCandidateView {
    /// Candidate id (folder root).
    pub id: String,
    /// Project name.
    pub name: String,
    /// Folder path.
    pub path: String,
    /// Agent labels that found chats (joined).
    pub providers: String,
    /// Chats found.
    pub session_count: u32,
    /// Chats already imported.
    pub imported_count: u32,
    /// Recent chats (last 30 days).
    pub recent_count: u32,
    /// Last activity (RFC 3339).
    pub last_activity: String,
    /// Suggested by the scan.
    pub suggested: bool,
    /// Checked for import.
    pub checked: bool,
    /// Hidden (folder gone).
    pub hidden: bool,
    /// Import status line.
    pub import_line: String,
    /// Chats this mode would bring.
    pub chats_label: String,
}

impl ProjectCandidateView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.name),
            text(&self.path),
            text(&self.providers),
            num(f64::from(self.session_count)),
            num(f64::from(self.imported_count)),
            num(f64::from(self.recent_count)),
            text(&self.last_activity),
            flag(self.suggested),
            flag(self.checked),
            flag(self.hidden),
            text(&self.import_line),
            text(&self.chats_label),
        ])
    }
}

/// One scan harness chip.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HarnessChipView {
    /// Provider kind.
    pub kind: String,
    /// Display label.
    pub label: String,
    /// Scan state word.
    pub state: String,
    /// Sessions found.
    pub sessions: u32,
    /// Failure line.
    pub error: String,
}

impl HarnessChipView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.kind),
            text(&self.label),
            text(&self.state),
            num(f64::from(self.sessions)),
            text(&self.error),
        ])
    }
}

/// One skipped chat in the skipped dialog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkippedChatView {
    /// Session id.
    pub session_id: String,
    /// Chat title.
    pub title: String,
    /// Skip detail.
    pub detail: String,
}

impl SkippedChatView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.session_id),
            text(&self.title),
            text(&self.detail),
        ])
    }
}

/// Skipped chats grouped by agent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkippedGroupView {
    /// Provider kind.
    pub provider: String,
    /// Display label.
    pub label: String,
    /// Skipped chats.
    pub chats: Vec<SkippedChatView>,
}

impl SkippedGroupView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.provider),
            text(&self.label),
            Value::list(self.chats.iter().map(SkippedChatView::to_value).collect()),
        ])
    }
}

/// The preferences scene view.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PrefsView {
    /// Theme wire name.
    pub theme: String,
    /// Window choice wire name.
    pub window: String,
    /// The window section is offered (materials supported).
    pub window_offered: bool,
    /// Window caption.
    pub window_caption: String,
    /// Permission mode wire name.
    pub permission_mode: String,
    /// Full-access warning ("" otherwise).
    pub warning: String,
    /// Adjust sliders open.
    pub adjust_open: bool,
    /// Material summary line.
    pub summary: String,
    /// Sidebar opacity of the active variant.
    pub sidebar_opacity: f64,
    /// Content opacity.
    pub content_opacity: f64,
    /// Surface opacity.
    pub surface_opacity: f64,
    /// Surface uses the default.
    pub surface_is_default: bool,
    /// Blur value (0 = auto).
    pub blur: f64,
    /// Blur is automatic.
    pub blur_is_auto: bool,
}

impl PrefsView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.theme),
            text(&self.window),
            flag(self.window_offered),
            text(&self.window_caption),
            text(&self.permission_mode),
            text(&self.warning),
            flag(self.adjust_open),
            text(&self.summary),
            num(self.sidebar_opacity),
            num(self.content_opacity),
            num(self.surface_opacity),
            flag(self.surface_is_default),
            num(self.blur),
            flag(self.blur_is_auto),
        ])
    }
}

/// Window-choice captions (verbatim preferences copy).
#[must_use]
pub fn window_caption(choice: WindowChoice) -> &'static str {
    match choice {
        WindowChoice::Solid => "An opaque window. Nothing behind Koko shows through.",
        WindowChoice::TranslucentSidebar => {
            "Your desktop shows through the sidebar. The conversation stays solid."
        }
        WindowChoice::FullTranslucency => {
            "Your desktop shows through the whole window. It uses more GPU while agents stream. On Windows, Koko uses Acrylic."
        }
    }
}

/// Import-mode captions (verbatim projects copy).
#[must_use]
pub fn import_caption(mode: ImportMode) -> &'static str {
    match mode {
        ImportMode::Latest50 => "Brings in the 50 most recent chats from each project.",
        ImportMode::AllChats => "Brings in every chat. Big projects take a little longer.",
        ImportMode::DontImport => "Adds the projects without their chats.",
    }
}

/// Import row line (verbatim projects copy).
#[must_use]
pub fn import_line(state: ImportRowState) -> String {
    match state {
        ImportRowState::Waiting => "Waiting".to_string(),
        ImportRowState::Importing { done, total } => format!("Importing {done} of {total}"),
        ImportRowState::Imported { count } => format!("{count} imported"),
        ImportRowState::AlreadyImported { count } => format!("{count} already imported"),
        ImportRowState::Skipped { count } => format!("{count} skipped"),
        ImportRowState::Added => "Added".to_string(),
        ImportRowState::Failed => "Couldn\u{2019}t import".to_string(),
    }
}

/// The onboarding overlay state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OnboardingStateView {
    /// The overlay is visible.
    pub visible: bool,
    /// Scene word (`hero`/`agents`/`projects`/`prefs`).
    pub scene: String,
    /// Progress label ("" on the hero).
    pub progress_label: String,
    /// Progress segment index (-1 on the hero).
    pub progress_index: f64,
    /// Scene headline.
    pub headline: String,
    /// Scene subline.
    pub subline: String,
    /// Hero CTA label.
    pub cta_label: String,
    /// Hero secondary label.
    pub secondary_label: String,
    /// Hero keyboard hint.
    pub hint: String,
    /// Host name for status lines.
    pub host: String,
    /// Agents status line.
    pub status_line: String,
    /// Continue is enabled.
    pub can_continue: bool,
    /// Continue label.
    pub continue_label: String,
    /// Projects primary label.
    pub primary_label: String,
    /// Import mode wire name.
    pub mode: String,
    /// Import mode caption.
    pub mode_caption: String,
    /// Total chats label.
    pub total_label: String,
    /// Import progress line.
    pub import_progress: String,
    /// Empty-state title.
    pub empty_title: String,
    /// Empty-state body.
    pub empty_body: String,
    /// Skipped-chats line.
    pub skipped_line: String,
    /// The skipped dialog is open.
    pub skipped_open: bool,
    /// Screen-reader announcer text.
    pub announcer: String,
    /// A terminal sheet is open.
    pub terminal_open: bool,
    /// Terminal sheet title.
    pub terminal_title: String,
    /// Typed (never run) command.
    pub terminal_command: String,
    /// Terminal sheet footer label.
    pub terminal_footer: String,
    /// Scan state word (`idle`/`scanning`/`done`/`failed`).
    pub scan_state: String,
    /// Hidden-projects note.
    pub hidden_note: String,
}

impl OnboardingStateView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.visible),
            text(&self.scene),
            text(&self.progress_label),
            num(self.progress_index),
            text(&self.headline),
            text(&self.subline),
            text(&self.cta_label),
            text(&self.secondary_label),
            text(&self.hint),
            text(&self.host),
            text(&self.status_line),
            flag(self.can_continue),
            text(&self.continue_label),
            text(&self.primary_label),
            text(&self.mode),
            text(&self.mode_caption),
            text(&self.total_label),
            text(&self.import_progress),
            text(&self.empty_title),
            text(&self.empty_body),
            text(&self.skipped_line),
            flag(self.skipped_open),
            text(&self.announcer),
            flag(self.terminal_open),
            text(&self.terminal_title),
            text(&self.terminal_command),
            text(&self.terminal_footer),
            text(&self.scan_state),
            text(&self.hidden_note),
        ])
    }
}
