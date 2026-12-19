//! Onboarding + Welcome state for the shell (M5): the first-run
//! overlay (hero, agents, projects, preferences), the past-work
//! scan/import drivers, the Welcome empty states, and the
//! add-project folder picker (browse fallback).
//!
//! The gate lives in core ([`onboarding_gate`]); this module
//! feeds it shell facts, opens the flow, and drives the daemon
//! calls: `providers.list`/`providers.accounts.list` for tiles,
//! `sessions.scan_projects` + `sessions.import_all` for the
//! import (polled, since the link does not decode their
//! notifications yet), and settings writes through the settings
//! store for the default agent and preferences.

use std::collections::BTreeMap;

use exact_data_seam::{Answer, DataError, Store, Value};
use koko_core::onboarding::{
    AgentTile, AgentTileState, AgentTransient, DEFAULT_AGENT_SAVE_FAILED, HERO_CTA, HERO_HEADLINE,
    HERO_HINT, HERO_SECONDARY, HERO_SUBLINE, IMPORT_NO_CLIENT_ERROR, ImportMode, ImportRowState,
    OnboardingFinish, OnboardingFlow, OnboardingGate, OnboardingGateInputs, OnboardingScene,
    PREFS_HEADING, PREFS_SAVE_FAILED, PREFS_SUBLINE, ProjectCandidate, ProjectsScene,
    SCAN_NO_CLIENT_ERROR, ScanState, agents_can_continue, agents_continue_label,
    agents_status_line, build_agent_tiles, default_agent_kind, import_handoff_toast,
    onboarding_gate, prefs_permission_warning,
};
use koko_core::settings_model::{MaterialVariant, ProviderAccess, SystemTheme, WindowChoice};
use koko_protocol::composer::{AccountSummary, ProviderStatus};
use koko_protocol::methods;
use koko_protocol::model::is_free_chat_project;
use koko_protocol::projects::{ProjectsScanReposParams, ProjectsScanReposResult};
use koko_protocol::surfaces::{ProjectsAddParams, ProjectsBrowseParams, ProjectsBrowseResult};
use serde_json::{Value as Json, json};

use crate::settings_ui::{
    SettingsToast, arg_bool, parse_permission_mode, theme_from_wire, theme_wire, window_from_wire,
    window_wire,
};
use crate::shapes::{self, ContractValue};
use crate::{Koko, arg_f64, arg_str};

fn text(value: &str) -> Value {
    Value::str(value)
}

fn num(value: f64) -> Value {
    Value::Number(value)
}

fn flag(value: bool) -> Value {
    Value::Bool(value)
}

fn json_str(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string()
}

fn json_u64(value: &Json, key: &str) -> u64 {
    value.get(key).and_then(Json::as_u64).unwrap_or(0)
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

/// Popover copy for one tile (verbatim leads).
#[must_use]
pub fn tile_popover(tile: &AgentTile, is_default: bool) -> (String, String, Vec<AgentActionView>) {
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

/// Terminal install command for a kind.
#[must_use]
pub fn install_command(kind: &str, update: bool) -> Option<String> {
    install_package(kind).map(|package| {
        if update {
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

/// The Welcome (empty workspace) state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WelcomeView {
    /// `connecting`, `unavailable`, `empty`, or `none`.
    pub state: String,
    /// Heading.
    pub title: String,
    /// Body copy.
    pub body: String,
    /// Environment name.
    pub env_name: String,
    /// Show the connecting spinner (after 400 ms).
    pub show_spinner: bool,
    /// Show the add-project action.
    pub show_add_project: bool,
}

impl WelcomeView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.state),
            text(&self.title),
            text(&self.body),
            text(&self.env_name),
            flag(self.show_spinner),
            flag(self.show_add_project),
        ])
    }
}

/// One folder in the add-project picker.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowseEntryView {
    /// Folder name.
    pub name: String,
    /// Full path.
    pub path: String,
    /// Icon-pack folder glyph, filled when the view is built so a
    /// pack pick re-skins entries already listed.
    pub icon: String,
}

impl BrowseEntryView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![text(&self.name), text(&self.path), text(&self.icon)])
    }
}

/// The add-project picker state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AddProjectView {
    /// The picker is open.
    pub open: bool,
    /// Dialog title.
    pub title: String,
    /// Dialog description.
    pub description: String,
    /// Current folder path.
    pub path: String,
    /// Parent folder path ("" at the root).
    pub parent: String,
    /// A browse is in flight.
    pub loading: bool,
    /// Problem line.
    pub problem: String,
    /// More folders exist than shown.
    pub has_more: bool,
    /// Primary label.
    pub primary_label: String,
    /// The primary can run.
    pub can_add: bool,
    /// Subfolders.
    pub entries: Vec<BrowseEntryView>,
    /// Group mode (scan step after choosing the folder).
    pub group: bool,
    /// The group scan step is showing.
    pub scan_step: bool,
    /// Scan-step note (selection count or why no group).
    pub scan_note: String,
    /// Scan candidate rows (scan step only).
    pub scan_rows: Vec<shapes::ScanRow>,
    /// The single/group mode toggle shows (shell adds only;
    /// onboarding picks an import candidate).
    pub can_group: bool,
}

impl AddProjectView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.title),
            text(&self.description),
            text(&self.path),
            text(&self.parent),
            flag(self.loading),
            text(&self.problem),
            flag(self.has_more),
            text(&self.primary_label),
            flag(self.can_add),
            Value::list(self.entries.iter().map(BrowseEntryView::to_value).collect()),
            flag(self.group),
            flag(self.scan_step),
            text(&self.scan_note),
            self.scan_rows.to_value(),
            flag(self.can_group),
        ])
    }
}

/// Why the add-project picker is open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AddProjectPurpose {
    /// From the shell (adds the project, opens a draft).
    #[default]
    Shell,
    /// From onboarding (becomes an import candidate).
    Onboarding,
}

/// Add-project picker state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AddProjectState {
    /// The picker is open.
    pub open: bool,
    /// Current folder.
    pub path: String,
    /// Parent folder.
    pub parent: String,
    /// Subfolders.
    pub entries: Vec<BrowseEntryView>,
    /// A browse is in flight.
    pub loading: bool,
    /// Problem line.
    pub problem: String,
    /// More folders than shown.
    pub has_more: bool,
    /// Why it is open.
    pub purpose: AddProjectPurpose,
    /// Group mode: choosing the folder scans it for member
    /// candidates instead of adding it as a single project.
    pub group: bool,
    /// The group scan step is showing.
    pub step_scan: bool,
    /// A `projects.scan_repos` call is in flight; its answer
    /// only folds while this is set, so a late answer after
    /// Back/close never lands.
    pub scan_loading: bool,
    /// Folder the in-flight/last scan was asked for.
    pub scan_requested: String,
    /// Last scan result (scan step).
    pub scan: Option<ProjectsScanReposResult>,
    /// Member paths selected from the scan (relative).
    pub scan_selected: Vec<String>,
}

/// Scan candidate rows for the picker's group step.
/// Submodules and rejected folders are listed, not selectable.
#[must_use]
pub fn picker_scan_rows(
    scan: &ProjectsScanReposResult,
    selected: &[String],
    pack: &str,
) -> Vec<shapes::ScanRow> {
    let icon = koko_core::icons::icon_data_url(pack, koko_core::icons::IconKind::Folder);
    let mut rows: Vec<shapes::ScanRow> = scan
        .candidates
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut detail = c.path.clone();
            if let Some(branch) = &c.branch {
                detail.push_str(&format!(
                    " \u{b7} {branch}{}",
                    if c.detached { " (detached)" } else { "" }
                ));
            }
            let badge = if let Some(parent) = &c.submodule_of {
                format!("submodule of {parent}")
            } else if c.project_id.is_some() {
                "already a project".to_string()
            } else if c.added {
                "added".to_string()
            } else {
                String::new()
            };
            shapes::ScanRow {
                key: i.to_string(),
                name: c.name.clone(),
                path: c.path.clone(),
                detail,
                badge,
                pickable: c.submodule_of.is_none(),
                selected: selected.iter().any(|p| p == &c.path),
                icon: icon.clone(),
            }
        })
        .collect();
    rows.extend(
        scan.rejected
            .iter()
            .enumerate()
            .map(|(i, r)| shapes::ScanRow {
                key: format!("rejected-{i}"),
                name: r.path.clone(),
                path: r.path.clone(),
                detail: r.reason.clone(),
                badge: "rejected".to_string(),
                pickable: false,
                selected: false,
                icon: icon.clone(),
            }),
    );
    rows
}

/// Whether the picker scan can create the group project:
/// core's checks (not already a project, at least 2 selected
/// members) plus the locally known project paths, mirroring
/// the folders editor. Single-to-group conversion has no wire
/// call, so an existing project's folder never qualifies.
#[must_use]
pub fn picker_can_create_group(
    scan: &ProjectsScanReposResult,
    selected: &[String],
    known_paths: &[String],
) -> bool {
    let known = known_paths
        .iter()
        .any(|path| path.trim_end_matches('/') == scan.path.trim_end_matches('/'));
    !known && koko_core::projects::group_add_params(scan, selected).is_some()
}

/// Scan-step note: selection progress, or why this folder
/// cannot become a group project.
#[must_use]
pub fn picker_scan_note(
    scan: &ProjectsScanReposResult,
    selected: &[String],
    known_paths: &[String],
) -> String {
    let known = known_paths
        .iter()
        .any(|path| path.trim_end_matches('/') == scan.path.trim_end_matches('/'));
    let truncated = if scan.truncated {
        " Scan truncated."
    } else {
        ""
    };
    if known || scan.existing_project_id.is_some() {
        return format!(
            "This folder is already a project; converting a single \
             project to a group is not supported by the daemon \
             protocol. Go back and choose another folder.{truncated}"
        );
    }
    if !koko_core::projects::scan_can_create_group(scan) {
        return format!(
            "Fewer than 2 member candidates here, so no group \
             project can be created from this scan. Go back and \
             choose another folder.{truncated}"
        );
    }
    let count = koko_core::projects::scan_group_members(scan, selected).len();
    let need = if count < 2 {
        " Select at least 2 members."
    } else {
        ""
    };
    format!(
        "{count} selected \u{b7} confirming creates a new group \
         project at {} with these members.{need}{truncated}",
        scan.path
    )
}

/// A terminal sheet (types a command; never runs it).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TerminalSheet {
    /// Provider kind.
    pub kind: String,
    /// `install`, `update`, or `signin`.
    pub mode: String,
    /// Typed command.
    pub command: String,
    /// Sheet title.
    pub title: String,
}

/// Extra per-candidate scan facts the core model does not carry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CandidateExtra {
    /// Agent labels.
    pub providers: Vec<String>,
    /// Recent chats.
    pub recent_count: u32,
    /// Last activity.
    pub last_activity: String,
    /// Existing project id, when already added.
    pub project_id: Option<String>,
    /// Added by hand (import limit 0).
    pub hand_added: bool,
}

/// All onboarding-side state.
#[derive(Debug, Clone, Default)]
pub struct OnboardingUi {
    /// The flow, once opened.
    pub flow: Option<OnboardingFlow>,
    /// Forced open (dev override; parent sets).
    pub forced: bool,
    /// Forced starting scene.
    pub forced_scene: Option<OnboardingScene>,
    /// Provider statuses for tiles.
    pub providers: Vec<ProviderStatus>,
    /// Accounts for tiles.
    pub accounts: Vec<AccountSummary>,
    /// Detection has answered.
    pub detected: bool,
    /// Per-kind transients.
    pub transients: BTreeMap<String, AgentTransient>,
    /// Picked default agent kind.
    pub picked_agent: Option<String>,
    /// Tile whose popover is open.
    pub popover_kind: String,
    /// Terminal sheet, when open.
    pub terminal: Option<TerminalSheet>,
    /// Browser sign-in login id.
    pub login_id: String,
    /// Projects scene (core model).
    pub projects: ProjectsScene,
    /// Scan id.
    pub scan_id: String,
    /// Scan harness chips.
    pub chips: Vec<HarnessChipView>,
    /// Per-candidate extras by candidate id.
    pub candidate_extra: BTreeMap<String, CandidateExtra>,
    /// Import job id.
    pub import_job_id: String,
    /// Imported project ids by candidate id.
    pub imported_projects: BTreeMap<String, String>,
    /// Skipped chats by agent.
    pub skipped: Vec<SkippedGroupView>,
    /// Skipped dialog open.
    pub skipped_open: bool,
    /// Preferences choices.
    pub prefs: koko_core::onboarding::PrefsChoices,
    /// Preferences adjust sliders open.
    pub prefs_adjust_open: bool,
    /// Permission-save attempts (retry cap 6).
    pub permission_attempts: u32,
    /// Add-project picker.
    pub add_project: AddProjectState,
    /// Announcer text.
    pub announcer: String,
    /// Last scan/import poll (monotonic ms).
    pub last_poll_ms: f64,
    /// Toasts (shared shape with settings).
    pub toasts: Vec<SettingsToast>,
}

impl OnboardingUi {
    /// Pushes a toast (replacing a same-id toast).
    pub fn toast(&mut self, id: &str, title: &str, detail: &str) {
        self.toasts.retain(|toast| toast.id != id);
        self.toasts.push(SettingsToast {
            id: id.to_string(),
            title: title.to_string(),
            detail: detail.to_string(),
        });
    }

    /// The overlay is showing.
    #[must_use]
    pub fn visible(&self) -> bool {
        self.flow.is_some_and(|flow| flow.finished.is_none())
    }

    /// Tiles from current detection state.
    #[must_use]
    pub fn tiles(&self, disabled_providers: &[String]) -> Vec<AgentTile> {
        build_agent_tiles(
            &self.providers,
            &self.accounts,
            disabled_providers,
            &self.transients,
        )
    }
}

/// Maps one scanned project JSON object to a candidate + extras.
#[must_use]
pub fn candidate_from_scan(project: &Json) -> (ProjectCandidate, CandidateExtra) {
    let root = json_str(project, "root");
    let providers: Vec<String> = project
        .get("providers")
        .and_then(Json::as_array)
        .map(|list| {
            list.iter()
                .map(|entry| json_str(entry, "provider"))
                .filter(|kind| !kind.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let project_id = project
        .get("project_id")
        .and_then(Json::as_str)
        .map(str::to_string);
    let imported = json_u64(project, "imported_count") as u32;
    let folder_missing = project
        .get("folder_missing")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let suggested = project
        .get("suggested")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let candidate = ProjectCandidate {
        id: root.clone(),
        name: json_str(project, "name"),
        path: root,
        session_count: json_u64(project, "session_count") as u32,
        imported_count: imported,
        suggested,
        checked: suggested && project_id.is_none() && !folder_missing,
        hidden: folder_missing,
        import_state: if project_id.is_some() {
            ImportRowState::AlreadyImported { count: imported }
        } else {
            ImportRowState::Waiting
        },
    };
    let extra = CandidateExtra {
        providers,
        recent_count: json_u64(project, "recent_count") as u32,
        last_activity: json_str(project, "last_activity"),
        project_id,
        hand_added: false,
    };
    (candidate, extra)
}

/// Maps one import-job project entry to a row state.
#[must_use]
pub fn import_row_state(entry: &Json, limit_zero: bool) -> ImportRowState {
    match json_str(entry, "state").as_str() {
        "running" => ImportRowState::Importing {
            done: json_u64(entry, "done") as u32,
            total: json_u64(entry, "total") as u32,
        },
        "done" => {
            let imported = json_u64(entry, "imported") as u32;
            let already = json_u64(entry, "already_imported") as u32;
            let skipped = json_u64(entry, "skipped_count") as u32;
            if imported > 0 {
                ImportRowState::Imported { count: imported }
            } else if already > 0 {
                ImportRowState::AlreadyImported { count: already }
            } else if skipped > 0 {
                ImportRowState::Skipped { count: skipped }
            } else if limit_zero {
                ImportRowState::Added
            } else {
                ImportRowState::Imported { count: 0 }
            }
        }
        "failed" => ImportRowState::Failed,
        _ => ImportRowState::Waiting,
    }
}

/// Welcome state selection (pure).
#[must_use]
pub fn welcome_state(
    lists_loaded: bool,
    failed: bool,
    project_count: usize,
    thread_count: usize,
    thread_open: bool,
    onboarding_done_or_open: bool,
) -> &'static str {
    if !lists_loaded {
        return if failed { "unavailable" } else { "connecting" };
    }
    if project_count == 0 && thread_count == 0 && !thread_open && !onboarding_done_or_open {
        return "empty";
    }
    "none"
}

impl Koko {
    /// Re-evaluates the onboarding gate from shell facts.
    pub fn onboarding_refresh_gate(&mut self, store: &mut Store) {
        let project_count = self
            .projects
            .iter()
            .filter(|project| !is_free_chat_project(&project.id))
            .count();
        let inputs = OnboardingGateInputs {
            lists_loaded: self.lists_loaded,
            connected: self.link.is_live(),
            completed: self.settings_page.prefs.onboarding_completed,
            forced: self.onboarding.forced,
            latched_open: self.onboarding.flow.is_some_and(|flow| flow.latched),
            project_count,
            thread_count: self.threads.len(),
            thread_open: self.selected_id.is_some(),
        };
        match onboarding_gate(inputs) {
            OnboardingGate::Show => {
                if self.onboarding.flow.is_none() {
                    let scene = self
                        .onboarding
                        .forced_scene
                        .unwrap_or(OnboardingScene::Hero);
                    self.onboarding.flow = Some(OnboardingFlow::open(scene));
                    self.onboarding.prefs.theme = self.settings_page.prefs.theme;
                    self.onboarding.prefs.permission_mode =
                        self.settings_page.doc().default_permission_mode;
                    self.onboarding_detect(store);
                    self.onboarding_start_scan(store);
                    self.announce();
                }
            }
            OnboardingGate::WriteReturningMarker => {
                self.settings_mark_onboarding_completed();
            }
            OnboardingGate::Hide => {}
        }
    }

    /// Fetches providers + accounts for the tiles.
    pub fn onboarding_detect(&mut self, store: &mut Store) {
        self.surface_call(
            store,
            "onboarding.providers",
            methods::providers::LIST,
            json!({}),
        );
        self.surface_call(
            store,
            "onboarding.accounts",
            methods::providers::ACCOUNTS_LIST,
            json!({ "refresh": true }),
        );
    }

    /// Starts the past-work scan (once per flow run).
    pub fn onboarding_start_scan(&mut self, store: &mut Store) {
        if !matches!(self.onboarding.projects.scan, ScanState::Idle) {
            return;
        }
        if !self.link.is_live() {
            self.onboarding.projects.scan = ScanState::Failed(SCAN_NO_CLIENT_ERROR.to_string());
            return;
        }
        self.onboarding.projects.scan = ScanState::Scanning;
        self.surface_call(
            store,
            "onboarding.scan",
            "sessions.scan_projects",
            json!({}),
        );
    }

    /// Onboarding resource/mutation router (parent calls from `answer`).
    pub fn onboarding_answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        match source {
            "onboardingState" => {
                if !self.settings_page.prefs_loaded {
                    return Ok(Answer::Later(self.settings_prefs_request()));
                }
                self.onboarding_refresh_gate(store);
                Ok(Answer::Now(self.onboarding_state_view().to_value()))
            }
            "onboardingTiles" => Ok(Answer::Now(Value::list(
                self.onboarding_tiles_view()
                    .iter()
                    .map(AgentTileView::to_value)
                    .collect(),
            ))),
            "onboardingProjects" => Ok(Answer::Now(Value::list(
                self.onboarding_projects_view()
                    .iter()
                    .map(ProjectCandidateView::to_value)
                    .collect(),
            ))),
            "onboardingChips" => Ok(Answer::Now(Value::list(
                self.onboarding
                    .chips
                    .iter()
                    .map(HarnessChipView::to_value)
                    .collect(),
            ))),
            "onboardingPrefs" => Ok(Answer::Now(self.onboarding_prefs_view().to_value())),
            "onboardingSkipped" => Ok(Answer::Now(Value::list(
                self.onboarding
                    .skipped
                    .iter()
                    .map(SkippedGroupView::to_value)
                    .collect(),
            ))),
            "welcomeState" => {
                if !self.settings_page.prefs_loaded {
                    return Ok(Answer::Later(self.settings_prefs_request()));
                }
                self.onboarding_refresh_gate(store);
                Ok(Answer::Now(self.welcome_view(store).to_value()))
            }
            "addProjectState" => Ok(Answer::Now(self.add_project_view().to_value())),
            "onboardingToasts" => Ok(Answer::Now(Value::list(
                self.onboarding
                    .toasts
                    .iter()
                    .map(SettingsToast::to_value)
                    .collect(),
            ))),
            _ => self.onboarding_mutation(store, source, args),
        }
    }

    /// The overlay state view.
    #[must_use]
    pub fn onboarding_state_view(&self) -> OnboardingStateView {
        let flow = self.onboarding.flow;
        let scene = flow.map_or(OnboardingScene::Hero, |flow| flow.scene);
        let tiles = self
            .onboarding
            .tiles(&self.settings_page.doc().disabled_providers);
        let default_kind = default_agent_kind(&tiles, self.onboarding.picked_agent.as_deref());
        let (headline, subline) = match scene {
            OnboardingScene::Hero => (HERO_HEADLINE.to_string(), HERO_SUBLINE.to_string()),
            OnboardingScene::Agents => (
                koko_core::onboarding::AGENTS_HEADING.to_string(),
                String::new(),
            ),
            OnboardingScene::Projects => (
                koko_core::onboarding::PROJECTS_HEADING.to_string(),
                self.projects_lede(),
            ),
            OnboardingScene::Prefs => (PREFS_HEADING.to_string(), PREFS_SUBLINE.to_string()),
        };
        let projects = &self.onboarding.projects;
        let (empty_title, empty_body) = self.projects_empty_copy();
        let skipped_total: usize = self.onboarding.skipped.iter().map(|g| g.chats.len()).sum();
        let hidden_count = projects.candidates.iter().filter(|c| c.hidden).count();
        OnboardingStateView {
            visible: self.onboarding.visible(),
            scene: match scene {
                OnboardingScene::Hero => "hero",
                OnboardingScene::Agents => "agents",
                OnboardingScene::Projects => "projects",
                OnboardingScene::Prefs => "prefs",
            }
            .to_string(),
            progress_label: scene.progress_label().unwrap_or_default(),
            progress_index: scene.progress_index().map_or(-1.0, |index| index as f64),
            headline,
            subline,
            cta_label: HERO_CTA.to_string(),
            secondary_label: HERO_SECONDARY.to_string(),
            hint: HERO_HINT.to_string(),
            host: self.machine_name.clone(),
            status_line: agents_status_line(&tiles, &self.machine_name, default_kind.as_deref()),
            can_continue: agents_can_continue(&tiles),
            continue_label: agents_continue_label(&tiles),
            primary_label: projects.primary_label(),
            mode: match projects.mode {
                ImportMode::Latest50 => "latest50",
                ImportMode::AllChats => "all",
                ImportMode::DontImport => "none",
            }
            .to_string(),
            mode_caption: import_caption(projects.mode).to_string(),
            total_label: projects.total_label(),
            import_progress: projects.import_progress_line().unwrap_or_default(),
            empty_title,
            empty_body,
            skipped_line: if skipped_total > 0 {
                format!(
                    "{skipped_total} {} skipped.",
                    if skipped_total == 1 {
                        "chat was"
                    } else {
                        "chats were"
                    }
                )
            } else {
                String::new()
            },
            skipped_open: self.onboarding.skipped_open,
            announcer: self.onboarding.announcer.clone(),
            terminal_open: self.onboarding.terminal.is_some(),
            terminal_title: self
                .onboarding
                .terminal
                .as_ref()
                .map_or_else(String::new, |sheet| sheet.title.clone()),
            terminal_command: self
                .onboarding
                .terminal
                .as_ref()
                .map_or_else(String::new, |sheet| sheet.command.clone()),
            terminal_footer: if self.onboarding.terminal.is_some() {
                "Close and check".to_string()
            } else {
                String::new()
            },
            scan_state: match &projects.scan {
                ScanState::Idle => "idle",
                ScanState::Scanning => "scanning",
                ScanState::Done => "done",
                ScanState::Failed(_) => "failed",
            }
            .to_string(),
            hidden_note: if hidden_count > 0 {
                format!(
                    "{hidden_count} {} whose {} no longer {} hidden.",
                    if hidden_count == 1 {
                        "project"
                    } else {
                        "projects"
                    },
                    if hidden_count == 1 {
                        "folder"
                    } else {
                        "folders"
                    },
                    if hidden_count == 1 {
                        "exists is"
                    } else {
                        "exist are"
                    }
                )
            } else {
                String::new()
            },
        }
    }

    fn projects_lede(&self) -> String {
        match &self.onboarding.projects.scan {
            ScanState::Scanning | ScanState::Idle => {
                "Looking through your agents\u{2019} chat history\u{2026}".to_string()
            }
            ScanState::Done => {
                let chats: u32 = self
                    .onboarding
                    .projects
                    .candidates
                    .iter()
                    .map(|candidate| candidate.session_count)
                    .sum();
                let agents = self
                    .onboarding
                    .chips
                    .iter()
                    .filter(|chip| chip.sessions > 0)
                    .count();
                format!(
                    "Found {chats} {} across {agents} {}. Pick the projects to bring in.",
                    if chats == 1 { "chat" } else { "chats" },
                    if agents == 1 { "agent" } else { "agents" }
                )
            }
            ScanState::Failed(_) => String::new(),
        }
    }

    fn projects_empty_copy(&self) -> (String, String) {
        let projects = &self.onboarding.projects;
        match &projects.scan {
            ScanState::Done if projects.visible_candidates().is_empty() => (
                "No past chats found".to_string(),
                format!(
                    "Your agents have no chat history on {} yet. Choose a folder to work in, or start a free chat.",
                    self.machine_name
                ),
            ),
            ScanState::Failed(problem) => (
                "Couldn\u{2019}t read your chat history".to_string(),
                if problem.is_empty() {
                    "Scan again, or choose a folder to work in.".to_string()
                } else {
                    format!("{problem} Or choose a folder to work in.")
                },
            ),
            _ => (String::new(), String::new()),
        }
    }

    /// Tile views with popovers.
    #[must_use]
    pub fn onboarding_tiles_view(&self) -> Vec<AgentTileView> {
        let tiles = self
            .onboarding
            .tiles(&self.settings_page.doc().disabled_providers);
        let default_kind = default_agent_kind(&tiles, self.onboarding.picked_agent.as_deref());
        tiles
            .iter()
            .map(|tile| {
                let is_default = default_kind.as_deref() == Some(tile.kind.as_str());
                let (lead, body, actions) = tile_popover(tile, is_default);
                AgentTileView {
                    kind: tile.kind.clone(),
                    label: tile.label.clone(),
                    state: tile_state_word(tile.state).to_string(),
                    state_label: tile.state.label().to_string(),
                    selected: is_default,
                    popover_lead: lead,
                    popover_body: body,
                    actions,
                }
            })
            .collect()
    }

    /// Candidate views (suggested first, then the rest).
    #[must_use]
    pub fn onboarding_projects_view(&self) -> Vec<ProjectCandidateView> {
        let projects = &self.onboarding.projects;
        let mut candidates: Vec<&ProjectCandidate> = projects.visible_candidates();
        candidates.sort_by_key(|candidate| !candidate.suggested);
        candidates
            .iter()
            .map(|candidate| {
                let extra = self
                    .onboarding
                    .candidate_extra
                    .get(&candidate.id)
                    .cloned()
                    .unwrap_or_default();
                let chats = candidate.chats_to_import(projects.mode);
                ProjectCandidateView {
                    id: candidate.id.clone(),
                    name: candidate.name.clone(),
                    path: candidate.path.clone(),
                    providers: extra
                        .providers
                        .iter()
                        .map(|kind| koko_core::composer::provider_label(kind))
                        .collect::<Vec<_>>()
                        .join(", "),
                    session_count: candidate.session_count,
                    imported_count: candidate.imported_count,
                    recent_count: extra.recent_count,
                    last_activity: extra.last_activity,
                    suggested: candidate.suggested,
                    checked: candidate.checked,
                    hidden: candidate.hidden,
                    import_line: import_line(candidate.import_state),
                    chats_label: if projects.mode == ImportMode::DontImport {
                        "Projects only".to_string()
                    } else {
                        format!("{chats} {}", if chats == 1 { "chat" } else { "chats" })
                    },
                }
            })
            .collect()
    }

    /// The preferences scene view.
    #[must_use]
    pub fn onboarding_prefs_view(&self) -> PrefsView {
        let prefs = self.onboarding.prefs;
        let dark = self
            .settings_page
            .prefs
            .theme
            .is_dark(if self.settings_page.system_dark {
                SystemTheme::Dark
            } else {
                SystemTheme::Light
            });
        let material = if dark {
            self.settings_page.prefs.dark_material
        } else {
            self.settings_page.prefs.light_material
        };
        let summary = format!(
            "Sidebar {}% \u{b7} Content {}% \u{b7} Elements {} \u{b7} Blur {}",
            material.sidebar_opacity,
            material.content_opacity,
            material
                .surface_opacity
                .map_or_else(|| "Default".to_string(), |value| format!("{value}%")),
            material
                .blur
                .map_or_else(|| "Auto".to_string(), |value| format!("{value}%"))
        );
        PrefsView {
            theme: theme_wire(prefs.theme).to_string(),
            window: window_wire(prefs.window).to_string(),
            window_offered: self.settings_page.platform
                != koko_core::settings_model::MaterialPlatform::None,
            window_caption: window_caption(prefs.window).to_string(),
            permission_mode: prefs.permission_mode.as_str().to_string(),
            warning: prefs_permission_warning(prefs.permission_mode)
                .unwrap_or_default()
                .to_string(),
            adjust_open: self.onboarding.prefs_adjust_open,
            summary,
            sidebar_opacity: f64::from(material.sidebar_opacity),
            content_opacity: f64::from(material.content_opacity),
            surface_opacity: f64::from(material.surface_opacity.unwrap_or(55)),
            surface_is_default: material.surface_opacity.is_none(),
            blur: f64::from(material.blur.unwrap_or(0)),
            blur_is_auto: material.blur.is_none(),
        }
    }

    /// The Welcome view.
    #[must_use]
    pub fn welcome_view(&self, store: &Store) -> WelcomeView {
        let project_count = self
            .projects
            .iter()
            .filter(|project| !is_free_chat_project(&project.id))
            .count();
        let failed = self.failure.is_some() || self.fatal;
        let done_or_open =
            self.settings_page.prefs.onboarding_completed || self.onboarding.visible();
        let state = welcome_state(
            self.lists_loaded,
            failed,
            project_count,
            self.threads.len(),
            self.selected_id.is_some(),
            done_or_open,
        );
        let connecting_for = crate::host::monotonic_ms(store) - self.attempt_started_ms;
        match state {
            "connecting" => WelcomeView {
                state: state.to_string(),
                title: format!("Connecting to {}", self.machine_name),
                body: String::new(),
                env_name: self.machine_name.clone(),
                show_spinner: connecting_for >= 400.0,
                show_add_project: false,
            },
            "unavailable" => WelcomeView {
                state: state.to_string(),
                title: "This environment is unavailable. Reconnect or choose another machine."
                    .to_string(),
                body: String::new(),
                env_name: self.machine_name.clone(),
                show_spinner: false,
                show_add_project: false,
            },
            "empty" => WelcomeView {
                state: state.to_string(),
                title: "Add a project to begin".to_string(),
                body: "Koko runs coding agents inside your repositories. Pick a folder and start a thread.".to_string(),
                env_name: self.machine_name.clone(),
                show_spinner: false,
                show_add_project: true,
            },
            _ => WelcomeView {
                state: "none".to_string(),
                ..WelcomeView::default()
            },
        }
    }

    /// The add-project picker view.
    #[must_use]
    pub fn add_project_view(&self) -> AddProjectView {
        let state = &self.onboarding.add_project;
        let known: Vec<String> = self
            .m8
            .projects
            .iter()
            .map(|project| project.path.clone())
            .collect();
        let scan = state.scan.as_ref().filter(|_| state.step_scan);
        AddProjectView {
            open: state.open,
            title: if state.step_scan {
                "Choose group members".to_string()
            } else if state.group {
                "Choose the group folder".to_string()
            } else {
                "Add project".to_string()
            },
            description: if state.step_scan {
                format!(
                    "Repositories under {} become the group members.",
                    state.scan_requested
                )
            } else {
                format!("Choose a folder on {}.", self.machine_name)
            },
            path: state.path.clone(),
            parent: state.parent.clone(),
            loading: state.loading || state.scan_loading,
            problem: state.problem.clone(),
            has_more: state.has_more,
            primary_label: if state.step_scan {
                "Create group project".to_string()
            } else if state.group {
                "Scan this folder".to_string()
            } else {
                "Add this folder".to_string()
            },
            can_add: state.open
                && !state.loading
                && !state.scan_loading
                && if state.step_scan {
                    scan.is_some_and(|scan| {
                        picker_can_create_group(scan, &state.scan_selected, &known)
                    })
                } else {
                    !state.path.is_empty()
                },
            entries: state
                .entries
                .iter()
                .map(|entry| BrowseEntryView {
                    icon: self.row_icon(&entry.name, true),
                    ..entry.clone()
                })
                .collect(),
            group: state.group,
            scan_step: state.step_scan,
            scan_note: scan
                .map(|scan| picker_scan_note(scan, &state.scan_selected, &known))
                .unwrap_or_default(),
            scan_rows: scan
                .map(|scan| {
                    picker_scan_rows(
                        scan,
                        &state.scan_selected,
                        self.settings_panel.icons.selected(),
                    )
                })
                .unwrap_or_default(),
            can_group: state.purpose == AddProjectPurpose::Shell,
        }
    }

    fn onboarding_mutation(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        match source {
            "onboardingStart" => {
                if let Some(flow) = self.onboarding.flow.as_mut() {
                    flow.advance();
                }
                self.onboarding_detect(store);
                self.onboarding_start_scan(store);
                self.announce();
            }
            "onboardingConnect" => {
                self.settings_open(store, "machines", "");
            }
            "onboardingBack" => {
                if let Some(flow) = self.onboarding.flow.as_mut() {
                    flow.go_back();
                }
                self.announce();
            }
            "onboardingLater" => self.finish_onboarding(store, OnboardingFinish::Later),
            "onboardingFreeChat" => self.finish_onboarding(store, OnboardingFinish::FreeChat),
            "onboardingDone" => self.finish_onboarding(store, OnboardingFinish::Built),
            "agentsContinue" => {
                let tiles = self
                    .onboarding
                    .tiles(&self.settings_page.doc().disabled_providers);
                if let Some(kind) =
                    default_agent_kind(&tiles, self.onboarding.picked_agent.as_deref())
                {
                    self.settings_edit(store, "default_provider", Json::String(kind));
                    if self.settings_page.store.is_none() {
                        let (title, detail) = DEFAULT_AGENT_SAVE_FAILED;
                        self.onboarding.toast("default-agent", title, detail);
                    }
                }
                if let Some(flow) = self.onboarding.flow.as_mut() {
                    flow.advance();
                }
                self.onboarding_start_scan(store);
                self.announce();
            }
            "agentPick" => {
                self.onboarding.popover_kind = arg_str(args, 0).to_string();
                self.announce();
            }
            "agentMakeDefault" => {
                self.onboarding.picked_agent = Some(arg_str(args, 0).to_string());
                self.announce();
            }
            "agentSignInBrowser" => {
                let kind = arg_str(args, 0).to_string();
                self.onboarding
                    .transients
                    .entry(kind.clone())
                    .or_default()
                    .signing_in = true;
                self.surface_call(
                    store,
                    "onboarding.login",
                    "providers.accounts.login.start",
                    json!({ "kind": kind, "mode": "browser" }),
                );
                self.announce();
            }
            "agentSignInTerminal" => {
                let kind = arg_str(args, 0).to_string();
                match sign_in_command(&kind) {
                    Some(command) => {
                        self.onboarding.terminal = Some(TerminalSheet {
                            kind: kind.clone(),
                            mode: "signin".to_string(),
                            command: command.to_string(),
                            title: format!(
                                "Sign in to {}",
                                koko_core::composer::provider_label(&kind)
                            ),
                        });
                    }
                    None => {
                        self.surface_call(
                            store,
                            "onboarding.sign_in",
                            methods::providers::ACCOUNTS_SIGN_IN,
                            json!({ "kind": kind }),
                        );
                    }
                }
                self.announce();
            }
            "agentWorks" | "agentRecheck" => {
                self.onboarding_detect(store);
                self.announce();
            }
            "agentInstall" | "agentUpdate" => {
                let kind = arg_str(args, 0).to_string();
                let update = source == "agentUpdate";
                if kind == "cursor" {
                    self.surface_call(
                        store,
                        "onboarding.sign_in",
                        methods::providers::ACCOUNTS_SIGN_IN,
                        json!({ "kind": kind }),
                    );
                } else if let Some(command) = install_command(&kind, update) {
                    self.onboarding
                        .transients
                        .entry(kind.clone())
                        .or_default()
                        .installing = true;
                    self.onboarding.terminal = Some(TerminalSheet {
                        kind: kind.clone(),
                        mode: if update { "update" } else { "install" }.to_string(),
                        command,
                        title: format!(
                            "{} {}",
                            if update { "Update" } else { "Install" },
                            koko_core::composer::provider_label(&kind)
                        ),
                    });
                }
                self.announce();
            }
            "agentEnabled" => {
                let kind = arg_str(args, 0).to_string();
                let enabled = arg_bool(args, 1);
                let params = self.settings_page.store.as_mut().and_then(|s| {
                    s.set_provider_disabled(
                        &kind,
                        if enabled {
                            ProviderAccess::Enabled
                        } else {
                            ProviderAccess::Disabled
                        },
                    )
                });
                self.queue_settings_write(store, params);
                self.announce();
            }
            "onboardingTerminalClose" => {
                let sheet = self.onboarding.terminal.take();
                if let Some(sheet) = sheet
                    && let Some(transient) = self.onboarding.transients.get_mut(&sheet.kind)
                {
                    transient.installing = false;
                    transient.signing_in = false;
                }
                if arg_bool(args, 0) {
                    self.onboarding_detect(store);
                }
                self.announce();
            }
            "onboardingLoginInput" => {
                let id = self.onboarding.login_id.clone();
                self.surface_call(
                    store,
                    "onboarding.login",
                    "providers.accounts.login.input",
                    json!({ "id": id, "code": arg_str(args, 0) }),
                );
                self.announce();
            }
            "onboardingLoginCancel" => {
                let id = self.onboarding.login_id.clone();
                self.surface_call(
                    store,
                    "onboarding.login",
                    "providers.accounts.login.cancel",
                    json!({ "id": id }),
                );
                self.announce();
            }
            "projectsMode" => {
                self.onboarding.projects.mode = match arg_str(args, 0).as_str() {
                    "all" => ImportMode::AllChats,
                    "none" => ImportMode::DontImport,
                    _ => ImportMode::Latest50,
                };
                self.announce();
            }
            "projectToggle" => {
                let id = arg_str(args, 0).to_string();
                if let Some(candidate) = self
                    .onboarding
                    .projects
                    .candidates
                    .iter_mut()
                    .find(|candidate| candidate.id == id)
                {
                    candidate.checked = !candidate.checked;
                }
                self.announce();
            }
            "projectsRescan" => {
                self.onboarding.projects.scan = ScanState::Idle;
                self.onboarding_start_scan(store);
                self.announce();
            }
            "projectsChooseFolder" => {
                self.open_add_project(store, AddProjectPurpose::Onboarding, false);
            }
            "projectsPrimary" => match self.onboarding.projects.primary_action() {
                koko_core::onboarding::ProjectsPrimaryAction::StartImport => {
                    self.onboarding_start_import(store);
                }
                koko_core::onboarding::ProjectsPrimaryAction::Advance => {
                    if let Some(flow) = self.onboarding.flow.as_mut() {
                        flow.advance();
                    }
                    self.announce();
                }
            },
            "projectsFreeChat" => self.finish_onboarding(store, OnboardingFinish::FreeChat),
            "skippedOpen" => {
                self.onboarding.skipped_open = true;
                self.announce();
            }
            "skippedClose" => {
                self.onboarding.skipped_open = false;
                self.announce();
            }
            "prefsTheme" => {
                let theme = theme_from_wire(&arg_str(args, 0));
                self.onboarding.prefs.theme = theme;
                self.settings_page.prefs.theme = theme;
                self.settings_page.dirty.appearance = true;
                self.announce();
            }
            "prefsWindow" => {
                let choice = window_from_wire(&arg_str(args, 0));
                self.onboarding.prefs.window = choice;
                let platform = self.settings_page.platform;
                choice.apply(
                    &mut self.settings_page.prefs.dark_material,
                    MaterialVariant::Dark,
                    platform,
                );
                choice.apply(
                    &mut self.settings_page.prefs.light_material,
                    MaterialVariant::Light,
                    platform,
                );
                self.settings_page.dirty.appearance = true;
                self.announce();
            }
            "prefsAdjust" => {
                self.onboarding.prefs_adjust_open = arg_bool(args, 0);
                self.announce();
            }
            "prefsSlider" => {
                let name = arg_str(args, 0).to_string();
                let value = arg_f64(args, 1);
                let dark =
                    self.settings_page
                        .prefs
                        .theme
                        .is_dark(if self.settings_page.system_dark {
                            SystemTheme::Dark
                        } else {
                            SystemTheme::Light
                        });
                let variant = if dark { "dark" } else { "light" };
                let key = format!("{name}:{variant}");
                self.settings_local(&key, "", value, false);
            }
            "prefsPermission" => {
                let mode = parse_permission_mode(&arg_str(args, 0));
                self.onboarding.prefs.permission_mode = mode;
                self.onboarding.permission_attempts = 0;
                self.settings_edit(
                    store,
                    "default_permission_mode",
                    Json::String(mode.as_str().to_string()),
                );
            }
            "addProjectOpen" => {
                self.open_add_project(store, AddProjectPurpose::Shell, arg_bool(args, 0));
            }
            "addProjectClose" => {
                self.onboarding.add_project.open = false;
                self.onboarding.add_project.scan_loading = false;
                self.announce();
            }
            "addProjectGroup" => {
                // Mode toggle on the browse step; switching
                // drops any scan so stale members never apply.
                let state = &mut self.onboarding.add_project;
                if state.purpose == AddProjectPurpose::Shell {
                    state.group = arg_bool(args, 0);
                }
                state.step_scan = false;
                state.scan_loading = false;
                state.scan = None;
                state.scan_selected.clear();
                state.problem.clear();
                self.announce();
            }
            "addProjectBack" => {
                let state = &mut self.onboarding.add_project;
                state.step_scan = false;
                state.scan_loading = false;
                state.scan = None;
                state.scan_selected.clear();
                state.problem.clear();
                self.announce();
            }
            "addProjectToggleMember" => {
                let path = arg_str(args, 0);
                let state = &mut self.onboarding.add_project;
                if state.step_scan
                    && let Some(scan) = &state.scan
                    && scan
                        .candidates
                        .iter()
                        .any(|c| c.path == path && c.submodule_of.is_none())
                {
                    if let Some(i) = state.scan_selected.iter().position(|p| p == &path) {
                        state.scan_selected.remove(i);
                    } else {
                        state.scan_selected.push(path);
                    }
                }
                self.announce();
            }
            "addProjectPath" => {
                self.onboarding.add_project.path = arg_str(args, 0).to_string();
                self.announce();
            }
            "addProjectOpenFolder" => {
                let path = arg_str(args, 0).to_string();
                self.browse_folder(store, &path);
            }
            "addProjectParent" => {
                let parent = self.onboarding.add_project.parent.clone();
                if !parent.is_empty() {
                    self.browse_folder(store, &parent);
                }
            }
            "addProjectAdd" => self.add_project_add(store),
            "welcomeAddProject" => {
                self.open_add_project(store, AddProjectPurpose::Shell, false);
            }
            "welcomeReconnect" => {
                self.reconnect_now = true;
                self.announce();
            }
            "onboardingToastDismiss" => {
                let id = arg_str(args, 0).to_string();
                self.onboarding.toasts.retain(|toast| toast.id != id);
                self.announce();
            }
            _ => return Ok(Answer::Now(shapes::Reply { ok: true }.to_value())),
        }
        Ok(Answer::Now(shapes::Reply { ok: true }.to_value()))
    }

    /// Starts the import for the checked candidates.
    pub fn onboarding_start_import(&mut self, store: &mut Store) {
        if !self.link.is_live() {
            self.onboarding.projects.scan = ScanState::Failed(IMPORT_NO_CLIENT_ERROR.to_string());
            self.announce();
            return;
        }
        let mode = self.onboarding.projects.mode;
        let roots: Vec<Json> = self
            .onboarding
            .projects
            .candidates
            .iter()
            .filter(|candidate| candidate.checked && !candidate.hidden)
            .map(|candidate| {
                let extra = self
                    .onboarding
                    .candidate_extra
                    .get(&candidate.id)
                    .cloned()
                    .unwrap_or_default();
                let limit = if extra.hand_added {
                    json!(0)
                } else {
                    match mode.import_limit() {
                        Some(limit) => json!(limit),
                        None => Json::Null,
                    }
                };
                json!({
                    "root": candidate.path,
                    "project_id": extra.project_id,
                    "limit": limit,
                })
            })
            .collect();
        let total = roots.len() as u32;
        self.onboarding.projects.import_running = true;
        self.onboarding.projects.import_started = true;
        self.onboarding.projects.import_total_projects = total;
        self.onboarding.projects.import_done_projects = 0;
        self.surface_call(
            store,
            "onboarding.import",
            "sessions.import_all",
            json!({ "roots": roots, "scan_id": self.onboarding.scan_id }),
        );
        self.announce();
    }

    /// Finishes the flow: marker, cancellations, handoff toasts.
    pub fn finish_onboarding(&mut self, store: &mut Store, kind: OnboardingFinish) {
        if let Some(flow) = self.onboarding.flow.as_mut() {
            flow.finish(kind);
        }
        self.settings_mark_onboarding_completed();
        if matches!(self.onboarding.projects.scan, ScanState::Scanning) {
            let scan_id = self.onboarding.scan_id.clone();
            self.surface_call(
                store,
                "onboarding.scan_cancel",
                "sessions.scan_cancel",
                json!({ "scan_id": scan_id }),
            );
            self.onboarding.projects.scan = ScanState::Done;
        }
        match kind {
            OnboardingFinish::Later => {
                self.onboarding.toast(
                    "onboarding-later",
                    "You can finish setup later",
                    "Set up an agent anytime in Settings \u{203a} Agent providers.",
                );
            }
            OnboardingFinish::Built => {
                let target = self
                    .onboarding
                    .imported_projects
                    .values()
                    .next()
                    .cloned()
                    .or_else(|| {
                        self.projects
                            .iter()
                            .find(|project| !is_free_chat_project(&project.id))
                            .map(|project| project.id.clone())
                    });
                if let Some(project_id) = target {
                    self.draft_project_id = Some(project_id);
                    self.draft_chosen = true;
                    self.selected_id = None;
                }
                if self.onboarding.projects.import_running {
                    let done = self.onboarding.projects.import_done_projects;
                    let total = self.onboarding.projects.import_total_projects;
                    self.onboarding.toast(
                        "onboarding-importing",
                        "Importing your chats",
                        &format!("{done} of {total} projects done. You can start working now."),
                    );
                }
            }
            OnboardingFinish::FreeChat => {}
        }
        self.announce();
    }

    /// Opens the add-project picker and browses the home folder.
    pub fn open_add_project(&mut self, store: &mut Store, purpose: AddProjectPurpose, group: bool) {
        self.onboarding.add_project = AddProjectState {
            open: true,
            purpose,
            group,
            ..AddProjectState::default()
        };
        self.browse_folder(store, "");
    }

    fn browse_folder(&mut self, store: &mut Store, path: &str) {
        self.onboarding.add_project.loading = true;
        self.onboarding.add_project.problem.clear();
        let params = ProjectsBrowseParams {
            path: if path.is_empty() {
                None
            } else {
                Some(path.to_string())
            },
        };
        self.surface_call(
            store,
            "onboarding.browse",
            methods::projects::BROWSE,
            serde_json::to_value(params).unwrap_or_else(|_| json!({})),
        );
        self.announce();
    }

    fn add_project_add(&mut self, store: &mut Store) {
        let path = self.onboarding.add_project.path.clone();
        if path.is_empty() {
            return;
        }
        // Group mode, browse step: scan the chosen folder for
        // member candidates instead of adding it as a single
        // project.
        if self.onboarding.add_project.group
            && self.onboarding.add_project.purpose == AddProjectPurpose::Shell
            && !self.onboarding.add_project.step_scan
        {
            let state = &mut self.onboarding.add_project;
            state.step_scan = true;
            state.scan_loading = true;
            state.scan_requested = path.clone();
            state.scan = None;
            state.scan_selected.clear();
            state.problem.clear();
            let params = ProjectsScanReposParams {
                path,
                include: Vec::new(),
                depth: None,
            };
            self.surface_call(
                store,
                "onboarding.scan_repos",
                koko_protocol::projects::methods::PROJECTS_SCAN_REPOS,
                serde_json::to_value(params).unwrap_or_else(|_| json!({})),
            );
            self.announce();
            return;
        }
        // Group mode, scan step: create the group project from
        // the member selection (`projects.add {kind: group,
        // members}`; core owns the eligibility checks, and a
        // locally known project path blocks like the folders
        // editor, since conversion has no wire call).
        if self.onboarding.add_project.step_scan {
            let known: Vec<String> = self
                .m8
                .projects
                .iter()
                .map(|project| project.path.clone())
                .collect();
            let params = self.onboarding.add_project.scan.as_ref().and_then(|scan| {
                picker_can_create_group(scan, &self.onboarding.add_project.scan_selected, &known)
                    .then(|| {
                        koko_core::projects::group_add_params(
                            scan,
                            &self.onboarding.add_project.scan_selected,
                        )
                    })
                    .flatten()
            });
            if let Some(params) = params {
                self.onboarding.add_project.problem.clear();
                self.surface_call(
                    store,
                    "onboarding.projects.add",
                    methods::projects::ADD,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
                self.announce();
            }
            return;
        }
        match self.onboarding.add_project.purpose {
            AddProjectPurpose::Shell => {
                let params = ProjectsAddParams {
                    path,
                    name: None,
                    space_id: None,
                };
                self.surface_call(
                    store,
                    "onboarding.projects.add",
                    methods::projects::ADD,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
            }
            AddProjectPurpose::Onboarding => {
                let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                let candidate = ProjectCandidate {
                    id: path.clone(),
                    name,
                    path: path.clone(),
                    session_count: 0,
                    imported_count: 0,
                    suggested: true,
                    checked: true,
                    hidden: false,
                    import_state: ImportRowState::Waiting,
                };
                self.onboarding.candidate_extra.insert(
                    path.clone(),
                    CandidateExtra {
                        hand_added: true,
                        ..CandidateExtra::default()
                    },
                );
                self.onboarding.projects.candidates.retain(|c| c.id != path);
                self.onboarding.projects.candidates.insert(0, candidate);
                self.onboarding.add_project.open = false;
                self.announce();
            }
        }
    }

    /// Folds an onboarding surface result.
    pub fn onboarding_surface_event(&mut self, store: &mut Store, tag: &str, result: &Json) {
        match tag {
            "onboarding.providers" => {
                if let Ok(list) = serde_json::from_value::<
                    koko_protocol::composer::ProvidersListResult,
                >(result.clone())
                {
                    self.onboarding.providers = list.providers;
                    self.onboarding.detected = true;
                }
            }
            "onboarding.accounts" => {
                if let Ok(list) = serde_json::from_value::<
                    koko_protocol::composer::AccountsListResult,
                >(result.clone())
                {
                    self.onboarding.accounts = list.accounts;
                }
            }
            "onboarding.login" => {
                self.onboarding.login_id = json_str(result, "id");
                let phase = json_str(result, "phase");
                let kind = json_str(result, "kind");
                if matches!(phase.as_str(), "signed_in" | "failed" | "canceled") {
                    if let Some(transient) = self.onboarding.transients.get_mut(&kind) {
                        transient.signing_in = false;
                    }
                    self.onboarding_detect(store);
                }
            }
            "onboarding.sign_in" => {
                self.onboarding_detect(store);
            }
            "onboarding.scan" | "onboarding.scan_get" => {
                self.onboarding_apply_scan(result);
            }
            "onboarding.import" | "onboarding.import_get" => {
                self.onboarding_apply_import(store, result);
            }
            "onboarding.browse" => {
                self.onboarding.add_project.loading = false;
                match serde_json::from_value::<ProjectsBrowseResult>(result.clone()) {
                    Ok(browse) => {
                        self.onboarding.add_project.path = browse.path;
                        self.onboarding.add_project.parent = browse.parent.unwrap_or_default();
                        self.onboarding.add_project.has_more = browse.has_more;
                        self.onboarding.add_project.entries = browse
                            .directories
                            .iter()
                            .take(1000)
                            .map(|entry| BrowseEntryView {
                                name: entry.name.clone(),
                                path: entry.path.clone(),
                                // Filled in `add_project_view`.
                                icon: String::new(),
                            })
                            .collect();
                    }
                    Err(_) => {
                        self.onboarding.add_project.problem =
                            "Koko couldn\u{2019}t open that folder.".to_string();
                    }
                }
            }
            "onboarding.scan_repos" => {
                // Only the in-flight scan folds; a late answer
                // after Back/close (scan_loading cleared) drops.
                if self.onboarding.add_project.scan_loading {
                    self.onboarding.add_project.scan_loading = false;
                    match serde_json::from_value::<ProjectsScanReposResult>(result.clone()) {
                        Ok(scan) => {
                            self.onboarding.add_project.scan_requested = scan.path.clone();
                            self.onboarding.add_project.scan = Some(scan);
                            self.onboarding.add_project.scan_selected.clear();
                        }
                        Err(_) => {
                            self.onboarding.add_project.step_scan = false;
                            self.onboarding.add_project.problem =
                                "Koko couldn\u{2019}t scan that folder.".to_string();
                        }
                    }
                }
            }
            "onboarding.projects.add" => {
                self.onboarding.add_project.open = false;
                self.onboarding.add_project.step_scan = false;
                self.onboarding.add_project.scan = None;
                self.onboarding.add_project.scan_selected.clear();
                let out = self.link.refresh_projects();
                self.send_frames(store, &out.send);
                let id = json_str(result, "id");
                if !id.is_empty() {
                    self.draft_project_id = Some(id);
                    self.draft_chosen = true;
                    self.selected_id = None;
                }
            }
            _ => {}
        }
        self.announce();
    }

    /// Folds an onboarding surface failure.
    pub fn onboarding_surface_failed(&mut self, tag: &str, message: &str) {
        match tag {
            "onboarding.scan" | "onboarding.scan_get" => {
                self.onboarding.projects.scan = ScanState::Failed(message.to_string());
            }
            "onboarding.import" | "onboarding.import_get" => {
                self.onboarding.projects.import_running = false;
                self.onboarding
                    .toast("onboarding-import", IMPORT_NO_CLIENT_ERROR, message);
            }
            "onboarding.browse" => {
                self.onboarding.add_project.loading = false;
                self.onboarding.add_project.problem =
                    "Koko couldn\u{2019}t open that folder.".to_string();
            }
            "onboarding.scan_repos" => {
                if self.onboarding.add_project.scan_loading {
                    self.onboarding.add_project.scan_loading = false;
                    self.onboarding.add_project.step_scan = false;
                    self.onboarding.add_project.problem =
                        "Koko couldn\u{2019}t scan that folder.".to_string();
                }
            }
            "onboarding.projects.add" => {
                self.onboarding.add_project.problem =
                    "Koko couldn\u{2019}t add that folder.".to_string();
            }
            "onboarding.login" => {
                for transient in self.onboarding.transients.values_mut() {
                    transient.signing_in = false;
                }
                self.onboarding
                    .toast("onboarding-login", "Unable to sign in", message);
            }
            _ => {}
        }
        self.announce();
    }

    fn onboarding_apply_scan(&mut self, result: &Json) {
        self.onboarding.scan_id = json_str(result, "scan_id");
        let state = json_str(result, "state");
        self.onboarding.chips = result
            .get("providers")
            .and_then(Json::as_array)
            .map(|list| {
                list.iter()
                    .map(|entry| {
                        let kind = json_str(entry, "provider");
                        HarnessChipView {
                            label: koko_core::composer::provider_label(&kind),
                            kind,
                            state: json_str(entry, "state"),
                            sessions: json_u64(entry, "sessions") as u32,
                            error: json_str(entry, "error"),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(projects) = result.get("projects").and_then(Json::as_array) {
            let hand_added: Vec<ProjectCandidate> = self
                .onboarding
                .projects
                .candidates
                .iter()
                .filter(|candidate| {
                    self.onboarding
                        .candidate_extra
                        .get(&candidate.id)
                        .is_some_and(|extra| extra.hand_added)
                })
                .cloned()
                .collect();
            let mut candidates = hand_added;
            for project in projects {
                let (candidate, extra) = candidate_from_scan(project);
                self.onboarding
                    .candidate_extra
                    .insert(candidate.id.clone(), extra);
                candidates.push(candidate);
            }
            self.onboarding.projects.candidates = candidates;
        }
        self.onboarding.projects.scan = match state.as_str() {
            "done" => ScanState::Done,
            "failed" => ScanState::Failed(json_str(result, "error")),
            _ => ScanState::Scanning,
        };
    }

    fn onboarding_apply_import(&mut self, store: &mut Store, result: &Json) {
        let job_id = json_str(result, "job_id");
        if !job_id.is_empty() {
            self.onboarding.import_job_id = job_id;
        }
        let state = json_str(result, "state");
        let mode_limit_zero = self.onboarding.projects.mode == ImportMode::DontImport;
        let mut done_projects = 0u32;
        let mut skipped_total = 0u32;
        let mut skipped_groups: Vec<SkippedGroupView> = Vec::new();
        if let Some(projects) = result.get("projects").and_then(Json::as_array) {
            for entry in projects {
                let root = json_str(entry, "root");
                let entry_state = json_str(entry, "state");
                if matches!(entry_state.as_str(), "done" | "failed") {
                    done_projects += 1;
                }
                skipped_total += json_u64(entry, "skipped_count") as u32;
                if let Some(project_id) = entry.get("project_id").and_then(Json::as_str) {
                    self.onboarding
                        .imported_projects
                        .insert(root.clone(), project_id.to_string());
                }
                let hand_added = self
                    .onboarding
                    .candidate_extra
                    .get(&root)
                    .is_some_and(|extra| extra.hand_added);
                if let Some(candidate) = self
                    .onboarding
                    .projects
                    .candidates
                    .iter_mut()
                    .find(|candidate| candidate.id == root)
                {
                    candidate.import_state = import_row_state(entry, mode_limit_zero || hand_added);
                    candidate.imported_count = json_u64(entry, "imported") as u32
                        + json_u64(entry, "already_imported") as u32;
                }
                if let Some(skipped) = entry.get("skipped").and_then(Json::as_array) {
                    for chat in skipped {
                        let provider = json_str(chat, "provider");
                        let group = match skipped_groups
                            .iter_mut()
                            .find(|group| group.provider == provider)
                        {
                            Some(group) => group,
                            None => {
                                skipped_groups.push(SkippedGroupView {
                                    label: koko_core::composer::provider_label(&provider),
                                    provider: provider.clone(),
                                    chats: Vec::new(),
                                });
                                match skipped_groups.last_mut() {
                                    Some(group) => group,
                                    None => continue,
                                }
                            }
                        };
                        group.chats.push(SkippedChatView {
                            session_id: json_str(chat, "session_id"),
                            title: json_str(chat, "title"),
                            detail: json_str(chat, "detail"),
                        });
                    }
                }
            }
        }
        self.onboarding.projects.import_done_projects = done_projects;
        self.onboarding.projects.skipped_count = skipped_total;
        self.onboarding.skipped = skipped_groups;
        let finished = matches!(state.as_str(), "done" | "failed" | "canceled");
        if finished && self.onboarding.projects.import_running {
            self.onboarding.projects.import_running = false;
            let imported = self.onboarding.imported_projects.len() as u32;
            let (title, detail) = import_handoff_toast(imported, skipped_total);
            self.onboarding
                .toast("onboarding-imported", &title, &detail);
            self.onboarding.announcer = title;
            let out = self.link.refresh_projects();
            self.send_frames(store, &out.send);
            let out = self.link.refresh_threads(None);
            self.send_frames(store, &out.send);
        }
    }

    /// Retries a failed preferences permission save (cap 6).
    pub fn onboarding_permission_write_failed(&mut self, store: &mut Store) {
        if !self.onboarding.visible() {
            return;
        }
        let wanted = self.onboarding.prefs.permission_mode;
        if self.settings_page.doc().default_permission_mode == wanted {
            return;
        }
        if self.onboarding.permission_attempts >= 6 {
            let (title, detail) = PREFS_SAVE_FAILED;
            self.onboarding.toast("prefs-save", title, detail);
            return;
        }
        self.onboarding.permission_attempts += 1;
        self.settings_edit(
            store,
            "default_permission_mode",
            Json::String(wanted.as_str().to_string()),
        );
    }

    /// Onboarding tick: scan/import polling (1 s cadence).
    pub fn onboarding_tick(&mut self, store: &mut Store) {
        let scanning = matches!(self.onboarding.projects.scan, ScanState::Scanning)
            && !self.onboarding.scan_id.is_empty();
        let importing =
            self.onboarding.projects.import_running && !self.onboarding.import_job_id.is_empty();
        if !scanning && !importing {
            return;
        }
        let now = crate::host::monotonic_ms(store);
        if now - self.onboarding.last_poll_ms < 1000.0 {
            return;
        }
        self.onboarding.last_poll_ms = now;
        if scanning {
            let scan_id = self.onboarding.scan_id.clone();
            self.surface_call(
                store,
                "onboarding.scan_get",
                "sessions.scan_get",
                json!({ "scan_id": scan_id }),
            );
        }
        if importing {
            let job_id = self.onboarding.import_job_id.clone();
            self.surface_call(
                store,
                "onboarding.import_get",
                "sessions.import_get",
                json!({ "job_id": job_id }),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_mapping_honors_scan_facts() {
        let project = json!({
            "root": "/work/alpha",
            "name": "alpha",
            "session_count": 12,
            "imported_count": 3,
            "recent_count": 5,
            "last_activity": "2026-12-01T00:00:00Z",
            "suggested": true,
            "folder_missing": false,
            "providers": [{ "provider": "codex", "sessions": 12, "imported": 3 }],
        });
        let (candidate, extra) = candidate_from_scan(&project);
        assert!(candidate.checked);
        assert!(!candidate.hidden);
        assert_eq!(candidate.chats_to_import(ImportMode::Latest50), 9);
        assert_eq!(extra.providers, vec!["codex".to_string()]);

        let missing = json!({
            "root": "/gone",
            "name": "gone",
            "session_count": 4,
            "imported_count": 0,
            "suggested": true,
            "folder_missing": true,
            "providers": [],
        });
        let (candidate, _) = candidate_from_scan(&missing);
        assert!(candidate.hidden);
        assert!(!candidate.checked);
    }

    #[test]
    fn import_row_states_map() {
        let running = json!({ "state": "running", "done": 3, "total": 9 });
        assert_eq!(
            import_row_state(&running, false),
            ImportRowState::Importing { done: 3, total: 9 }
        );
        let done =
            json!({ "state": "done", "imported": 0, "already_imported": 0, "skipped_count": 0 });
        assert_eq!(import_row_state(&done, true), ImportRowState::Added);
        let failed = json!({ "state": "failed" });
        assert_eq!(import_row_state(&failed, false), ImportRowState::Failed);
    }

    #[test]
    fn welcome_selection() {
        assert_eq!(
            welcome_state(false, false, 0, 0, false, false),
            "connecting"
        );
        assert_eq!(
            welcome_state(false, true, 0, 0, false, false),
            "unavailable"
        );
        assert_eq!(welcome_state(true, false, 0, 0, false, false), "empty");
        assert_eq!(welcome_state(true, false, 0, 0, false, true), "none");
        assert_eq!(welcome_state(true, false, 1, 0, false, false), "none");
    }

    #[test]
    fn tile_popover_ready_default() {
        let tile = AgentTile {
            kind: "claude-code".to_string(),
            label: "Claude Code".to_string(),
            state: AgentTileState::Ready,
        };
        let (lead, body, actions) = tile_popover(&tile, true);
        assert_eq!(lead, "Claude Code is ready");
        assert!(body.contains("New chats start"));
        assert!(actions.is_empty());
        let (_, _, actions) = tile_popover(&tile, false);
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].test_id, "agent-make-default");
    }

    #[test]
    fn install_commands() {
        assert_eq!(
            install_command("codex", false).as_deref(),
            Some("npm install -g @openai/codex")
        );
        assert_eq!(
            install_command("codex", true).as_deref(),
            Some("npm install -g @openai/codex@latest")
        );
        assert!(install_command("cursor", false).is_none());
        assert_eq!(sign_in_command("claude-code"), Some("claude auth login"));
    }

    fn picker_scan() -> ProjectsScanReposResult {
        serde_json::from_value(json!({
            "path": "/home/u/group", "name": "group", "is_git": false,
            "candidates": [
                {"path": "web", "name": "web", "branch": "main"},
                {"path": "api", "name": "api"},
                {"path": "api/vendor", "name": "vendor",
                 "submodule_of": "api"}
            ],
            "rejected": [{"path": "docs", "reason": "not a repo"}]
        }))
        .unwrap()
    }

    #[test]
    fn picker_scan_rows_mark_selection_and_unpickable() {
        let rows = picker_scan_rows(&picker_scan(), &["api".to_string()], "anime");
        assert_eq!(rows.len(), 4);
        assert!(rows[0].pickable && !rows[0].selected);
        assert!(rows[0].detail.contains("main"));
        assert!(rows[1].pickable && rows[1].selected);
        assert!(!rows[2].pickable && rows[2].badge.contains("submodule"));
        assert!(!rows[3].pickable && rows[3].badge == "rejected");
    }

    #[test]
    fn picker_group_creation_gates() {
        let scan = picker_scan();
        let two = vec!["api".to_string(), "web".to_string()];
        assert!(picker_can_create_group(&scan, &two, &[]));
        // Fewer than 2, and submodules never count.
        assert!(!picker_can_create_group(&scan, &two[..1], &[]));
        assert!(!picker_can_create_group(
            &scan,
            &["api".to_string(), "api/vendor".to_string()],
            &[]
        ));
        // Locally known project path blocks (no conversion wire
        // call), trailing slash or not.
        assert!(!picker_can_create_group(
            &scan,
            &two,
            &["/home/u/group/".to_string()]
        ));
        let note = picker_scan_note(&scan, &two[..1], &[]);
        assert!(note.contains("1 selected") && note.contains("at least 2"));
        let note = picker_scan_note(&scan, &two, &["/home/u/group".to_string()]);
        assert!(note.contains("already a project"));
    }

    #[test]
    fn import_lines_are_verbatim() {
        assert_eq!(
            import_line(ImportRowState::Imported { count: 4 }),
            "4 imported"
        );
        assert_eq!(
            import_line(ImportRowState::AlreadyImported { count: 2 }),
            "2 already imported"
        );
        assert_eq!(
            import_line(ImportRowState::Failed),
            "Couldn\u{2019}t import"
        );
    }
}
