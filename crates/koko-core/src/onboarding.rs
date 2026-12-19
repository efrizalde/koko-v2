//! Onboarding domain model (M5): the first-run gate, the four
//! scenes (hero, agents, projects, preferences), agent tile
//! derivation, the past-work scan/import state, and the
//! preference choices. The overlay itself is presentation; the
//! decisions and words live here.

use koko_protocol::composer::{AccountStatus, AccountSummary, PermissionMode, ProviderStatus};

use crate::settings_model::{ThemePreference, WindowChoice};

/// Marker key recording that onboarding finished on this machine.
pub const ONBOARDING_COMPLETED_KEY: &str = "koko.onboarding.completed";

/// Inputs to the onboarding gate.
#[derive(Debug, Clone, Copy, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct OnboardingGateInputs {
    /// Project/thread lists have loaded.
    pub lists_loaded: bool,
    /// The daemon link is live.
    pub connected: bool,
    /// The completed marker exists.
    pub completed: bool,
    /// Forced open (dev override).
    pub forced: bool,
    /// The overlay is already open (latched).
    pub latched_open: bool,
    /// Projects on the daemon.
    pub project_count: usize,
    /// Threads on the daemon.
    pub thread_count: usize,
    /// A thread is open.
    pub thread_open: bool,
}

/// What the gate decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardingGate {
    /// Show the overlay.
    Show,
    /// Keep it closed.
    Hide,
    /// Returning user: write the completed marker and stay closed.
    WriteReturningMarker,
}

/// The first-run gate. A returning user (projects or threads
/// already exist, no marker) gets the marker written at once
/// and never sees onboarding. Once open, the overlay latches:
/// importing projects mid-flow does not close it.
#[must_use]
pub fn onboarding_gate(inputs: OnboardingGateInputs) -> OnboardingGate {
    if !inputs.lists_loaded || !inputs.connected {
        return OnboardingGate::Hide;
    }
    if inputs.forced || inputs.latched_open {
        return OnboardingGate::Show;
    }
    if inputs.completed {
        return OnboardingGate::Hide;
    }
    if inputs.project_count > 0 || inputs.thread_count > 0 {
        return OnboardingGate::WriteReturningMarker;
    }
    if inputs.thread_open {
        return OnboardingGate::Hide;
    }
    OnboardingGate::Show
}

/// One onboarding scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardingScene {
    /// The opening pitch.
    Hero,
    /// Agent detection.
    Agents,
    /// Past-work import.
    Projects,
    /// Theme, window, permissions.
    Prefs,
}

impl OnboardingScene {
    /// Scene from a dev-override name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "hero" => Some(Self::Hero),
            "agents" => Some(Self::Agents),
            "projects" => Some(Self::Projects),
            "prefs" => Some(Self::Prefs),
            _ => None,
        }
    }

    /// Progress line (`Agents · 1 of 3`); the hero hides it.
    #[must_use]
    pub fn progress_label(self) -> Option<String> {
        match self {
            Self::Hero => None,
            Self::Agents => Some("Agents \u{b7} 1 of 3".to_string()),
            Self::Projects => Some("Projects \u{b7} 2 of 3".to_string()),
            Self::Prefs => Some("Preferences \u{b7} 3 of 3".to_string()),
        }
    }

    /// Progress segment index (0-based); the hero has none.
    #[must_use]
    pub fn progress_index(self) -> Option<usize> {
        match self {
            Self::Hero => None,
            Self::Agents => Some(0),
            Self::Projects => Some(1),
            Self::Prefs => Some(2),
        }
    }

    /// Next scene, when there is one.
    #[must_use]
    pub fn next(self) -> Option<Self> {
        match self {
            Self::Hero => Some(Self::Agents),
            Self::Agents => Some(Self::Projects),
            Self::Projects => Some(Self::Prefs),
            Self::Prefs => None,
        }
    }

    /// Previous scene, when there is one.
    #[must_use]
    pub fn back(self) -> Option<Self> {
        match self {
            Self::Hero => None,
            Self::Agents => Some(Self::Hero),
            Self::Projects => Some(Self::Agents),
            Self::Prefs => Some(Self::Projects),
        }
    }
}

/// How onboarding finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardingFinish {
    /// Set up later.
    Later,
    /// Jumped into a free chat.
    FreeChat,
    /// Completed the flow.
    Built,
}

/// The overlay's flow state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnboardingFlow {
    /// Current scene.
    pub scene: OnboardingScene,
    /// Latched open.
    pub latched: bool,
    /// How it finished, once finished.
    pub finished: Option<OnboardingFinish>,
}

impl OnboardingFlow {
    /// Opens at the hero (or a forced scene).
    #[must_use]
    pub fn open(scene: OnboardingScene) -> Self {
        Self {
            scene,
            latched: true,
            finished: None,
        }
    }

    /// Advances one scene.
    pub fn advance(&mut self) {
        if let Some(next) = self.scene.next() {
            self.scene = next;
        }
    }

    /// Goes back one scene.
    pub fn go_back(&mut self) {
        if let Some(back) = self.scene.back() {
            self.scene = back;
        }
    }

    /// Finishes: the marker is written and the latch releases.
    pub fn finish(&mut self, kind: OnboardingFinish) {
        self.finished = Some(kind);
        self.latched = false;
    }
}

/// Hero headline.
pub const HERO_HEADLINE: &str = "Start another task while your agent works.";
/// Hero subline.
pub const HERO_SUBLINE: &str = "Run Claude Code, Codex, OpenCode, Cursor, and Antigravity in parallel. Review changes when you\u{2019}re ready.";
/// Hero primary label.
pub const HERO_CTA: &str = "Get started";
/// Hero secondary label.
pub const HERO_SECONDARY: &str = "Connect to another machine";
/// Hero footer hint.
pub const HERO_HINT: &str = "Press Return to start";
/// Agents scene heading.
pub const AGENTS_HEADING: &str = "Build in parallel.";
/// Projects scene heading.
pub const PROJECTS_HEADING: &str = "Bring in your past work.";
/// Preferences scene heading.
pub const PREFS_HEADING: &str = "Make it yours.";
/// Preferences scene subline.
pub const PREFS_SUBLINE: &str = "You can change these anytime in Settings.";
/// Preferences primary label.
pub const PREFS_CTA: &str = "Start building";
/// Ghost label that finishes without setup.
pub const SET_UP_LATER: &str = "Set up later";

/// Agent kinds onboarding tiles, in tile order.
pub const AGENT_TILE_ORDER: [&str; 7] = [
    "claude-code",
    "codex",
    "opencode",
    "cursor",
    "omp",
    "pi",
    "antigravity",
];

/// Kinds that need a model catalog to be ready.
const MODEL_REQUIRED_KINDS: [&str; 3] = ["omp", "opencode", "pi"];

/// One tile's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentTileState {
    /// Detection in flight.
    Checking,
    /// Usable now.
    Ready,
    /// Installed, needs a sign-in.
    SignIn,
    /// Installed, sign-in state unknown.
    CheckSignIn,
    /// Signed in but no usable models.
    NoModels,
    /// Not on this machine.
    NotInstalled,
    /// Browser sign-in in flight.
    WaitingForBrowser,
    /// Installing.
    Installing,
    /// Installed but too old.
    NeedsUpdate,
    /// Disabled in settings.
    Disabled,
}

impl AgentTileState {
    /// Tile state label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Checking => "Checking\u{2026}",
            Self::Ready => "Ready",
            Self::SignIn => "Sign in",
            Self::CheckSignIn => "Check sign-in",
            Self::NoModels => "No models",
            Self::NotInstalled => "Not installed",
            Self::WaitingForBrowser => "Waiting for browser\u{2026}",
            Self::Installing => "Installing\u{2026}",
            Self::NeedsUpdate => "Needs an update",
            Self::Disabled => "Disabled",
        }
    }

    /// Whether the tile's primary action is a sign-in.
    #[must_use]
    pub fn wants_sign_in(self) -> bool {
        matches!(self, Self::SignIn | Self::CheckSignIn)
    }
}

/// Transient per-agent activity the client tracks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct AgentTransient {
    /// Detection still running.
    pub checking: bool,
    /// A browser sign-in is in flight.
    pub signing_in: bool,
    /// An install is in flight.
    pub installing: bool,
    /// The installed version is too old.
    pub needs_update: bool,
}

/// One agent tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTile {
    /// Provider kind.
    pub kind: String,
    /// Display label.
    pub label: String,
    /// Tile state.
    pub state: AgentTileState,
}

fn countable_models(status: &ProviderStatus) -> usize {
    status
        .models
        .iter()
        .filter(|model| {
            model.provider.as_deref() != Some("apple")
                && !model.id.to_lowercase().starts_with("apple")
        })
        .count()
}

/// Whether the user has disabled a provider in settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderAvailability {
    /// Provider may be used.
    Enabled,
    /// Provider turned off in settings.
    Disabled,
}

/// Derives one tile's state from detection inputs.
#[must_use]
pub fn agent_tile_state(
    kind: &str,
    status: Option<&ProviderStatus>,
    accounts: &[AccountSummary],
    availability: ProviderAvailability,
    transient: AgentTransient,
) -> AgentTileState {
    if transient.checking {
        return AgentTileState::Checking;
    }
    let Some(status) = status else {
        return AgentTileState::Checking;
    };
    if availability == ProviderAvailability::Disabled {
        return AgentTileState::Disabled;
    }
    if transient.installing {
        return AgentTileState::Installing;
    }
    if transient.signing_in {
        return AgentTileState::WaitingForBrowser;
    }
    if !status.available {
        return if transient.needs_update {
            AgentTileState::NeedsUpdate
        } else {
            AgentTileState::NotInstalled
        };
    }
    let mine: Vec<&AccountSummary> = accounts
        .iter()
        .filter(|account| account.provider.kind == kind)
        .collect();
    let signed_in = mine
        .iter()
        .any(|account| account.status == AccountStatus::SignedIn);
    let needs_models = MODEL_REQUIRED_KINDS.contains(&kind);
    if signed_in {
        return if needs_models && countable_models(status) == 0 {
            AgentTileState::NoModels
        } else {
            AgentTileState::Ready
        };
    }
    // Local-catalog harnesses run without an account when they
    // report models.
    if needs_models && countable_models(status) > 0 {
        return AgentTileState::Ready;
    }
    if mine.iter().any(|account| {
        matches!(
            account.status,
            AccountStatus::NeedsSignIn | AccountStatus::SignedOut
        )
    }) {
        return AgentTileState::SignIn;
    }
    AgentTileState::CheckSignIn
}

/// Builds the seven tiles in order.
#[must_use]
pub fn build_agent_tiles(
    statuses: &[ProviderStatus],
    accounts: &[AccountSummary],
    disabled_providers: &[String],
    transients: &std::collections::BTreeMap<String, AgentTransient>,
) -> Vec<AgentTile> {
    AGENT_TILE_ORDER
        .iter()
        .map(|kind| {
            let status = statuses.iter().find(|status| status.kind == *kind);
            let transient = transients.get(*kind).copied().unwrap_or_default();
            AgentTile {
                kind: (*kind).to_string(),
                label: crate::composer::provider_label(kind),
                state: agent_tile_state(
                    kind,
                    status,
                    accounts,
                    if disabled_providers.iter().any(|entry| entry == kind) {
                        ProviderAvailability::Disabled
                    } else {
                        ProviderAvailability::Enabled
                    },
                    transient,
                ),
            }
        })
        .collect()
}

fn join_names(names: &[String]) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        2 => format!("{} and {}", names[0], names[1]),
        _ => match names.split_last() {
            Some((last, rest)) => format!("{} and {}", rest.join(", "), last),
            None => String::new(),
        },
    }
}

/// The status line under the tiles.
#[must_use]
pub fn agents_status_line(tiles: &[AgentTile], host: &str, default_kind: Option<&str>) -> String {
    let ready: Vec<&AgentTile> = tiles
        .iter()
        .filter(|tile| tile.state == AgentTileState::Ready)
        .collect();
    if ready.is_empty() {
        if tiles
            .iter()
            .any(|tile| tile.state == AgentTileState::Checking)
        {
            return format!("Looking for agents on {host}\u{2026}");
        }
        if tiles
            .iter()
            .any(|tile| tile.state == AgentTileState::Disabled)
        {
            return "Enable or install an agent to continue. Click one to start.".to_string();
        }
        return "Install or sign in to an agent to continue. Click one to start.".to_string();
    }
    let default_tile = default_kind
        .and_then(|kind| ready.iter().find(|tile| tile.kind == kind).copied())
        .unwrap_or(ready[0]);
    if ready.len() == 1 {
        let only = ready[0];
        let sign_in: Vec<&AgentTile> = tiles
            .iter()
            .filter(|tile| tile.state.wants_sign_in())
            .collect();
        if sign_in.len() == 1 {
            return format!(
                "{} is ready. Sign in to {} to use both, side by side.",
                only.label, sign_in[0].label
            );
        }
        if sign_in.len() > 1 {
            return format!(
                "{} is ready. Sign in to {} to use them all, side by side.",
                only.label, sign_in[0].label
            );
        }
        return format!(
            "{} is ready. Add more agents anytime to use them side by side.",
            only.label
        );
    }
    let names: Vec<String> = ready.iter().map(|tile| tile.label.clone()).collect();
    if ready.len() == tiles.len() {
        format!(
            "All {} agents are ready to use side by side. New chats start with {}.",
            ready.len(),
            default_tile.label
        )
    } else {
        format!(
            "You can use {} side by side. New chats start with {}.",
            join_names(&names),
            default_tile.label
        )
    }
}

/// Whether Continue is enabled (at least one ready agent).
#[must_use]
pub fn agents_can_continue(tiles: &[AgentTile]) -> bool {
    tiles.iter().any(|tile| tile.state == AgentTileState::Ready)
}

/// Continue label for the agents scene.
#[must_use]
pub fn agents_continue_label(tiles: &[AgentTile]) -> String {
    let ready = tiles
        .iter()
        .filter(|tile| tile.state == AgentTileState::Ready)
        .count();
    if ready <= 1 {
        "Continue".to_string()
    } else {
        format!("Continue with {ready} agents")
    }
}

/// The default agent Continue saves: the picked tile when it is
/// ready, else the first ready tile.
#[must_use]
pub fn default_agent_kind(tiles: &[AgentTile], picked: Option<&str>) -> Option<String> {
    if let Some(picked) = picked
        && tiles
            .iter()
            .any(|tile| tile.kind == picked && tile.state == AgentTileState::Ready)
    {
        return Some(picked.to_string());
    }
    tiles
        .iter()
        .find(|tile| tile.state == AgentTileState::Ready)
        .map(|tile| tile.kind.clone())
}

/// Toast when saving the default agent fails.
pub const DEFAULT_AGENT_SAVE_FAILED: (&str, &str) = (
    "Couldn\u{2019}t save your default agent.",
    "Choose it in Settings \u{203a} General.",
);

/// How much past work to import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImportMode {
    /// The 50 most recent chats per project.
    #[default]
    Latest50,
    /// Every chat found.
    AllChats,
    /// Projects only, no chats.
    DontImport,
}

impl ImportMode {
    /// Segmented label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Latest50 => "Latest 50",
            Self::AllChats => "All chats",
            Self::DontImport => "Don\u{2019}t import chats",
        }
    }

    /// Caption under the segmented control.
    #[must_use]
    pub fn caption(self) -> &'static str {
        match self {
            Self::Latest50 => "Brings the 50 most recent chats from each project.",
            Self::AllChats => "Brings every chat Koko can find.",
            Self::DontImport => "Adds the projects without their chats.",
        }
    }

    /// `sessions.import_all` limit (None = all).
    #[must_use]
    pub fn import_limit(self) -> Option<u32> {
        match self {
            Self::Latest50 => Some(50),
            Self::AllChats => None,
            Self::DontImport => Some(0),
        }
    }
}

/// One project's import row state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportRowState {
    /// Not started.
    Waiting,
    /// Importing now.
    Importing {
        /// Chats done.
        done: u32,
        /// Chats total.
        total: u32,
    },
    /// Imported.
    Imported {
        /// Chats imported.
        count: u32,
    },
    /// Already in Koko.
    AlreadyImported {
        /// Chats already present.
        count: u32,
    },
    /// Skipped (nothing new).
    Skipped {
        /// Chats skipped.
        count: u32,
    },
    /// Project added without chats.
    Added,
    /// Import failed.
    Failed,
}

impl ImportRowState {
    /// Row status line.
    #[must_use]
    pub fn line(self) -> String {
        match self {
            Self::Waiting => "Waiting".to_string(),
            Self::Importing { done, total } => format!("Importing {done} of {total}\u{2026}"),
            Self::Imported { count } => {
                format!(
                    "Imported {count} {}",
                    if count == 1 { "chat" } else { "chats" }
                )
            }
            Self::AlreadyImported { count } => format!(
                "Already in Koko \u{b7} {count} {}",
                if count == 1 { "chat" } else { "chats" }
            ),
            Self::Skipped { count } => {
                format!(
                    "Skipped {count} {}",
                    if count == 1 { "chat" } else { "chats" }
                )
            }
            Self::Added => "Added".to_string(),
            Self::Failed => "Couldn\u{2019}t import".to_string(),
        }
    }
}

/// One candidate project from the scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectCandidate {
    /// Scan id.
    pub id: String,
    /// Project name.
    pub name: String,
    /// Folder path.
    pub path: String,
    /// Chats found.
    pub session_count: u32,
    /// Chats already imported.
    pub imported_count: u32,
    /// Suggested by the scan.
    pub suggested: bool,
    /// Checked for import.
    pub checked: bool,
    /// Hidden (already a project, or dismissed).
    pub hidden: bool,
    /// Import row state.
    pub import_state: ImportRowState,
}

impl ProjectCandidate {
    /// Chats this mode would bring.
    #[must_use]
    pub fn chats_to_import(&self, mode: ImportMode) -> u32 {
        let fresh = self.session_count.saturating_sub(self.imported_count);
        match mode {
            ImportMode::Latest50 => fresh.min(50),
            ImportMode::AllChats => fresh,
            ImportMode::DontImport => 0,
        }
    }
}

/// Scan lifecycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanState {
    /// Not started.
    Idle,
    /// Scanning.
    Scanning,
    /// Done.
    Done,
    /// Failed with a problem sentence.
    Failed(String),
}

/// The projects scene state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectsScene {
    /// Scan lifecycle.
    pub scan: ScanState,
    /// Import mode.
    pub mode: ImportMode,
    /// Candidates found.
    pub candidates: Vec<ProjectCandidate>,
    /// An import is running.
    pub import_running: bool,
    /// Projects finished importing.
    pub import_done_projects: u32,
    /// Projects in the running import.
    pub import_total_projects: u32,
    /// Chats skipped so far.
    pub skipped_count: u32,
    /// The import has been started at least once.
    pub import_started: bool,
}

impl Default for ProjectsScene {
    fn default() -> Self {
        Self {
            scan: ScanState::Idle,
            mode: ImportMode::Latest50,
            candidates: Vec::new(),
            import_running: false,
            import_done_projects: 0,
            import_total_projects: 0,
            skipped_count: 0,
            import_started: false,
        }
    }
}

/// What the projects primary button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectsPrimaryAction {
    /// Start the import.
    StartImport,
    /// Move to preferences.
    Advance,
}

impl ProjectsScene {
    /// Visible (not hidden) candidates.
    #[must_use]
    pub fn visible_candidates(&self) -> Vec<&ProjectCandidate> {
        self.candidates
            .iter()
            .filter(|candidate| !candidate.hidden)
            .collect()
    }

    /// Checked, visible projects.
    #[must_use]
    pub fn picked_count(&self) -> usize {
        self.candidates
            .iter()
            .filter(|candidate| candidate.checked && !candidate.hidden)
            .count()
    }

    /// Chats the picked projects would bring.
    #[must_use]
    pub fn chats_to_import(&self) -> u32 {
        self.candidates
            .iter()
            .filter(|candidate| candidate.checked && !candidate.hidden)
            .map(|candidate| candidate.chats_to_import(self.mode))
            .sum()
    }

    /// Total label beside the mode control.
    #[must_use]
    pub fn total_label(&self) -> String {
        if self.mode == ImportMode::DontImport {
            "Projects only".to_string()
        } else {
            let chats = self.chats_to_import();
            format!("{chats} {}", if chats == 1 { "chat" } else { "chats" })
        }
    }

    /// Primary button label.
    #[must_use]
    pub fn primary_label(&self) -> String {
        if self.import_running {
            return "Continue".to_string();
        }
        let picked = self.picked_count();
        if picked == 0 {
            return "Continue without importing".to_string();
        }
        let noun = if picked == 1 { "project" } else { "projects" };
        if self.mode == ImportMode::DontImport {
            format!("Add {picked} {noun}")
        } else {
            format!("Import {picked} {noun}")
        }
    }

    /// Primary button action.
    #[must_use]
    pub fn primary_action(&self) -> ProjectsPrimaryAction {
        if !self.import_running && !self.import_started && self.picked_count() > 0 {
            ProjectsPrimaryAction::StartImport
        } else {
            ProjectsPrimaryAction::Advance
        }
    }

    /// Overall import progress line.
    #[must_use]
    pub fn import_progress_line(&self) -> Option<String> {
        if !self.import_running && !self.import_started {
            return None;
        }
        Some(format!(
            "Importing {} of {} projects\u{2026}",
            self.import_done_projects, self.import_total_projects
        ))
    }

    /// Empty-state title when the scan found nothing.
    #[must_use]
    pub fn empty_title(&self) -> Option<&'static str> {
        match &self.scan {
            ScanState::Done if self.visible_candidates().is_empty() => Some("No past chats found"),
            ScanState::Failed(_) => Some("Couldn\u{2019}t read your chat history"),
            _ => None,
        }
    }
}

/// Scan error when the daemon is unreachable.
pub const SCAN_NO_CLIENT_ERROR: &str = "Koko isn\u{2019}t connected. Reconnect, then scan again.";
/// Import error when the daemon is unreachable.
pub const IMPORT_NO_CLIENT_ERROR: &str =
    "Koko isn\u{2019}t connected. Reconnect, then import again.";
/// Empty-state body for a fruitless scan.
pub const SCAN_EMPTY_BODY: &str =
    "Koko looked for chats from your other agents and found none. Add a project to start fresh.";

/// Handoff toast when an import finishes in the background.
#[must_use]
pub fn import_handoff_toast(imported_projects: u32, skipped: u32) -> (String, String) {
    let title = format!(
        "Imported {imported_projects} {}",
        if imported_projects == 1 {
            "project"
        } else {
            "projects"
        }
    );
    let detail = if skipped > 0 {
        format!("Skipped {skipped} chats that were already here.")
    } else {
        "Your past work is in the sidebar.".to_string()
    };
    (title, detail)
}

/// Preferences scene choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrefsChoices {
    /// Theme card.
    pub theme: ThemePreference,
    /// Window look card.
    pub window: WindowChoice,
    /// Permission radio.
    pub permission_mode: PermissionMode,
}

impl Default for PrefsChoices {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            window: WindowChoice::TranslucentSidebar,
            permission_mode: PermissionMode::Supervised,
        }
    }
}

/// Permission radio copy for the preferences scene.
#[must_use]
pub fn prefs_permission_copy(mode: PermissionMode) -> (&'static str, &'static str) {
    (
        crate::settings_model::permission_mode_name(mode),
        crate::settings_model::permission_mode_hint(mode),
    )
}

/// Warning to show for a picked permission mode, when one applies.
#[must_use]
pub fn prefs_permission_warning(mode: PermissionMode) -> Option<&'static str> {
    match mode {
        PermissionMode::FullAccess => Some(crate::settings_model::FULL_ACCESS_WARNING),
        _ => None,
    }
}

/// Toast when saving preferences fails.
pub const PREFS_SAVE_FAILED: (&str, &str) = (
    "Couldn\u{2019}t save your preferences.",
    "Choose them in Settings.",
);

#[cfg(test)]
mod tests {
    use super::*;
    use koko_protocol::composer::ProviderModel;
    use koko_protocol::model::ProviderInstance;

    fn status(kind: &str, available: bool, models: usize) -> ProviderStatus {
        ProviderStatus {
            kind: kind.to_string(),
            display_name: kind.to_string(),
            available,
            binary_path: None,
            version: None,
            unavailable_reason: None,
            supported_permission_modes: vec![PermissionMode::Supervised],
            supports_fork: false,
            supports_model_switch: false,
            supports_effort_switch: false,
            supported_efforts: Vec::new(),
            models: (0..models)
                .map(|index| ProviderModel {
                    id: format!("model-{index}"),
                    display_name: format!("Model {index}"),
                    resolved_id: None,
                    description: None,
                    provider: None,
                    efforts: Vec::new(),
                    default_effort: None,
                    is_default: index == 0,
                    parameters: Vec::new(),
                    variants: Vec::new(),
                })
                .collect(),
            instances: vec!["default".to_string()],
        }
    }

    fn account(kind: &str, status: AccountStatus) -> AccountSummary {
        AccountSummary {
            provider: ProviderInstance {
                kind: kind.to_string(),
                instance: "default".to_string(),
            },
            name: "Default".to_string(),
            color: None,
            identity: None,
            status,
            is_default: true,
            directory: None,
        }
    }

    #[test]
    fn gate_latches_and_marks_returning_users() {
        let fresh = OnboardingGateInputs {
            lists_loaded: true,
            connected: true,
            ..OnboardingGateInputs::default()
        };
        assert_eq!(onboarding_gate(fresh), OnboardingGate::Show);
        let returning = OnboardingGateInputs {
            project_count: 2,
            ..fresh
        };
        assert_eq!(
            onboarding_gate(returning),
            OnboardingGate::WriteReturningMarker
        );
        let latched = OnboardingGateInputs {
            latched_open: true,
            ..returning
        };
        assert_eq!(onboarding_gate(latched), OnboardingGate::Show);
        let offline = OnboardingGateInputs {
            connected: false,
            ..fresh
        };
        assert_eq!(onboarding_gate(offline), OnboardingGate::Hide);
    }

    #[test]
    fn flow_and_progress() {
        let mut flow = OnboardingFlow::open(OnboardingScene::Hero);
        assert_eq!(flow.scene.progress_label(), None);
        flow.advance();
        assert_eq!(
            flow.scene.progress_label().as_deref(),
            Some("Agents \u{b7} 1 of 3")
        );
        flow.finish(OnboardingFinish::Later);
        assert!(!flow.latched);
    }

    #[test]
    fn tile_states_and_status_line() {
        let statuses = vec![
            status("claude-code", true, 2),
            status("codex", true, 1),
            status("opencode", true, 0),
            status("cursor", false, 0),
        ];
        let accounts = vec![
            account("claude-code", AccountStatus::SignedIn),
            account("codex", AccountStatus::NeedsSignIn),
        ];
        let tiles = build_agent_tiles(
            &statuses,
            &accounts,
            &[],
            &std::collections::BTreeMap::new(),
        );
        assert_eq!(tiles[0].state, AgentTileState::Ready);
        assert_eq!(tiles[1].state, AgentTileState::SignIn);
        assert_eq!(tiles[2].state, AgentTileState::CheckSignIn);
        assert_eq!(tiles[3].state, AgentTileState::NotInstalled);
        assert_eq!(tiles[4].state, AgentTileState::Checking);
        assert!(agents_can_continue(&tiles));
        assert_eq!(agents_continue_label(&tiles), "Continue");
        assert_eq!(
            default_agent_kind(&tiles, None).as_deref(),
            Some("claude-code")
        );
        let line = agents_status_line(&tiles, "this machine", None);
        assert!(line.contains("Claude Code is ready"), "{line}");
        assert!(line.contains("Sign in to Codex"), "{line}");
    }

    #[test]
    fn projects_primary_logic() {
        let mut scene = ProjectsScene {
            scan: ScanState::Done,
            candidates: vec![ProjectCandidate {
                id: "a".to_string(),
                name: "Alpha".to_string(),
                path: "/alpha".to_string(),
                session_count: 80,
                imported_count: 10,
                suggested: true,
                checked: true,
                hidden: false,
                import_state: ImportRowState::Waiting,
            }],
            ..ProjectsScene::default()
        };
        assert_eq!(scene.chats_to_import(), 50);
        assert_eq!(scene.primary_label(), "Import 1 project");
        assert_eq!(scene.primary_action(), ProjectsPrimaryAction::StartImport);
        scene.mode = ImportMode::DontImport;
        assert_eq!(scene.primary_label(), "Add 1 project");
        assert_eq!(scene.total_label(), "Projects only");
        scene.import_running = true;
        assert_eq!(scene.primary_label(), "Continue");
        assert_eq!(scene.primary_action(), ProjectsPrimaryAction::Advance);
        scene.candidates[0].checked = false;
        scene.import_running = false;
        assert_eq!(scene.primary_label(), "Continue without importing");
    }

    #[test]
    fn prefs_warning_only_for_full_access() {
        assert!(prefs_permission_warning(PermissionMode::FullAccess).is_some());
        assert!(prefs_permission_warning(PermissionMode::Supervised).is_none());
        assert_eq!(prefs_permission_copy(PermissionMode::Auto).0, "Auto");
    }
}
