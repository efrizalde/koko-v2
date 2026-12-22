//! Onboarding domain model (M5): the first-run gate, the four
//! scenes (hero, agents, projects, preferences), agent tile
//! derivation, the past-work scan/import state, and the
//! preference choices. The overlay itself is presentation; the
//! decisions and words live here.

use koko_protocol::composer::PermissionMode;

use crate::settings_model::{ThemePreference, WindowChoice};

mod agents;

pub use agents::*;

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
        // Padding (e.g. from an env override) is not part
        // of the name; case stays significant.
        match name.trim() {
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
        // A finished flow is settled: a stray advance (a
        // queued click landing after finish) must not move
        // the scene the marker was written for.
        if self.finished.is_none()
            && let Some(next) = self.scene.next()
        {
            self.scene = next;
        }
    }

    /// Goes back one scene.
    pub fn go_back(&mut self) {
        if self.finished.is_none()
            && let Some(back) = self.scene.back()
        {
            self.scene = back;
        }
    }

    /// Finishes: the marker is written and the latch releases.
    /// The first finish wins; a second one (double submit)
    /// must not rewrite how onboarding ended.
    pub fn finish(&mut self, kind: OnboardingFinish) {
        if self.finished.is_none() {
            self.finished = Some(kind);
            self.latched = false;
        }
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
            // Clamp like the overall progress line: a done
            // count past the total must not print more
            // chats than exist.
            Self::Importing { done, total } => {
                format!("Importing {} of {total}\u{2026}", done.min(total))
            }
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
            // Saturate: corrupt scan counts must not overflow.
            .fold(0u32, u32::saturating_add)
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
        // Clamp a malformed progress count: done never
        // exceeds the total it is a part of.
        Some(format!(
            "Importing {} of {} projects\u{2026}",
            self.import_done_projects.min(self.import_total_projects),
            self.import_total_projects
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
        format!(
            "Skipped {skipped} {} that {} already here.",
            if skipped == 1 { "chat" } else { "chats" },
            if skipped == 1 { "was" } else { "were" }
        )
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
    use koko_protocol::composer::{AccountStatus, AccountSummary, ProviderModel, ProviderStatus};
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
        // A finished flow is settled: stray navigation and a
        // second finish change nothing.
        flow.advance();
        flow.go_back();
        flow.finish(OnboardingFinish::Built);
        assert_eq!(flow.scene, OnboardingScene::Agents);
        assert_eq!(flow.finished, Some(OnboardingFinish::Later));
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

    #[test]
    fn scene_names_progress_and_flow_clamps() {
        assert_eq!(
            OnboardingScene::from_name("hero"),
            Some(OnboardingScene::Hero)
        );
        assert_eq!(
            OnboardingScene::from_name("prefs"),
            Some(OnboardingScene::Prefs)
        );
        assert_eq!(OnboardingScene::from_name("Hero"), None);
        assert_eq!(OnboardingScene::from_name(""), None);
        assert_eq!(OnboardingScene::Hero.progress_index(), None);
        assert_eq!(OnboardingScene::Agents.progress_index(), Some(0));
        assert_eq!(OnboardingScene::Prefs.progress_index(), Some(2));
        let mut flow = OnboardingFlow::open(OnboardingScene::Hero);
        flow.go_back();
        assert_eq!(flow.scene, OnboardingScene::Hero, "clamped at hero");
        flow.advance();
        flow.advance();
        flow.advance();
        assert_eq!(flow.scene, OnboardingScene::Prefs);
        flow.advance();
        assert_eq!(flow.scene, OnboardingScene::Prefs, "clamped at prefs");
        flow.go_back();
        assert_eq!(flow.scene, OnboardingScene::Projects);
    }

    #[test]
    fn import_modes_and_handoff_toast_copy() {
        assert_eq!(ImportMode::Latest50.import_limit(), Some(50));
        assert_eq!(ImportMode::AllChats.import_limit(), None);
        assert_eq!(ImportMode::DontImport.import_limit(), Some(0));
        assert_eq!(
            import_handoff_toast(1, 0),
            (
                "Imported 1 project".to_string(),
                "Your past work is in the sidebar.".to_string()
            )
        );
        assert_eq!(import_handoff_toast(3, 2).0, "Imported 3 projects");
        assert_eq!(
            import_handoff_toast(3, 2).1,
            "Skipped 2 chats that were already here."
        );
        assert_eq!(
            ImportRowState::Imported { count: 1 }.line(),
            "Imported 1 chat"
        );
        assert_eq!(
            ImportRowState::Skipped { count: 0 }.line(),
            "Skipped 0 chats"
        );
    }

    #[test]
    fn import_totals_saturate_and_hide_hidden_candidates() {
        let candidate = |id: &str, sessions: u32, hidden: bool| ProjectCandidate {
            id: id.to_string(),
            name: id.to_string(),
            path: format!("/{id}"),
            session_count: sessions,
            imported_count: 0,
            suggested: true,
            checked: true,
            hidden,
            import_state: ImportRowState::Waiting,
        };
        let scene = ProjectsScene {
            mode: ImportMode::AllChats,
            candidates: vec![
                candidate("a", u32::MAX, false),
                candidate("b", u32::MAX, false),
                candidate("c", 5, true),
            ],
            ..ProjectsScene::default()
        };
        // Corrupt counts saturate instead of overflowing; the
        // hidden candidate contributes nothing.
        assert_eq!(scene.chats_to_import(), u32::MAX);
        assert_eq!(scene.picked_count(), 2);
        assert_eq!(scene.visible_candidates().len(), 2);
        assert_eq!(scene.import_progress_line(), None);
        assert_eq!(scene.empty_title(), None);
    }

    #[test]
    fn tile_state_priority_order() {
        let ready_status = status("codex", true, 1);
        let signed_in = [account("codex", AccountStatus::SignedIn)];
        let enabled = ProviderAvailability::Enabled;
        let idle = AgentTransient::default();
        // Checking wins over everything, including disabled.
        let checking = AgentTransient {
            checking: true,
            ..idle
        };
        assert_eq!(
            agent_tile_state(
                "codex",
                Some(&ready_status),
                &signed_in,
                ProviderAvailability::Disabled,
                checking,
            ),
            AgentTileState::Checking
        );
        // No status yet is still checking, not not-installed.
        assert_eq!(
            agent_tile_state("codex", None, &[], enabled, idle),
            AgentTileState::Checking
        );
        // Disabled wins over install/sign-in transients.
        let busy = AgentTransient {
            installing: true,
            signing_in: true,
            ..idle
        };
        assert_eq!(
            agent_tile_state(
                "codex",
                Some(&ready_status),
                &signed_in,
                ProviderAvailability::Disabled,
                busy,
            ),
            AgentTileState::Disabled
        );
        // Installing wins over waiting-for-browser.
        assert_eq!(
            agent_tile_state("codex", Some(&ready_status), &signed_in, enabled, busy),
            AgentTileState::Installing
        );
        let signing_in = AgentTransient {
            signing_in: true,
            ..idle
        };
        assert_eq!(
            agent_tile_state(
                "codex",
                Some(&ready_status),
                &signed_in,
                enabled,
                signing_in
            ),
            AgentTileState::WaitingForBrowser
        );
        // Unavailable splits on needs_update.
        let missing = status("codex", false, 0);
        assert_eq!(
            agent_tile_state("codex", Some(&missing), &[], enabled, idle),
            AgentTileState::NotInstalled
        );
        let outdated = AgentTransient {
            needs_update: true,
            ..idle
        };
        assert_eq!(
            agent_tile_state("codex", Some(&missing), &[], enabled, outdated),
            AgentTileState::NeedsUpdate
        );
    }

    #[test]
    fn tile_state_models_and_sign_in_fallbacks() {
        let enabled = ProviderAvailability::Enabled;
        let idle = AgentTransient::default();
        // Model-required harness signed in but reporting only
        // Apple models: no countable models.
        let mut apple_only = status("pi", true, 1);
        apple_only.models[0].id = "apple-foundation".to_string();
        let signed_in = [account("pi", AccountStatus::SignedIn)];
        assert_eq!(
            agent_tile_state("pi", Some(&apple_only), &signed_in, enabled, idle),
            AgentTileState::NoModels
        );
        // Provider spellings are not case-normalized: an
        // "Apple"-provider model is still not countable, even
        // under a non-Apple id.
        let mut apple_provider = status("pi", true, 1);
        apple_provider.models[0].provider = Some(" Apple ".to_string());
        assert_eq!(
            agent_tile_state("pi", Some(&apple_provider), &signed_in, enabled, idle),
            AgentTileState::NoModels
        );
        // A blank-id catalog row is no usable model either.
        let mut blank_only = status("pi", true, 1);
        blank_only.models[0].id = "  ".to_string();
        assert_eq!(
            agent_tile_state("pi", Some(&blank_only), &signed_in, enabled, idle),
            AgentTileState::NoModels
        );
        assert_eq!(
            agent_tile_state("pi", Some(&blank_only), &[], enabled, idle),
            AgentTileState::CheckSignIn
        );
        // The same harness with a real model is ready without
        // any account (local catalog).
        let with_model = status("pi", true, 1);
        assert_eq!(
            agent_tile_state("pi", Some(&with_model), &[], enabled, idle),
            AgentTileState::Ready
        );
        // Accounts of other providers do not count.
        let other = [account("codex", AccountStatus::SignedIn)];
        let codex = status("codex", true, 1);
        assert_eq!(
            agent_tile_state("claude-code", Some(&codex), &other, enabled, idle),
            AgentTileState::CheckSignIn
        );
        let signed_out = [account("codex", AccountStatus::SignedOut)];
        assert_eq!(
            agent_tile_state("codex", Some(&codex), &signed_out, enabled, idle),
            AgentTileState::SignIn
        );
        assert!(AgentTileState::SignIn.wants_sign_in());
        assert!(AgentTileState::CheckSignIn.wants_sign_in());
        assert!(!AgentTileState::Ready.wants_sign_in());
    }

    #[test]
    fn import_handoff_toast_singular_skipped_chat() {
        assert_eq!(
            import_handoff_toast(2, 1),
            (
                "Imported 2 projects".to_string(),
                "Skipped 1 chat that was already here.".to_string()
            )
        );
        assert_eq!(import_handoff_toast(0, 0).0, "Imported 0 projects");
    }

    #[test]
    fn projects_scene_empty_and_started_edges() {
        let candidate = |hidden: bool, sessions: u32, imported: u32| ProjectCandidate {
            id: "a".to_string(),
            name: "Alpha".to_string(),
            path: "/alpha".to_string(),
            session_count: sessions,
            imported_count: imported,
            suggested: true,
            checked: true,
            hidden,
            import_state: ImportRowState::Waiting,
        };
        // A scan that found only hidden (already-known)
        // projects reads as empty, like finding none.
        let mut scene = ProjectsScene {
            scan: ScanState::Done,
            candidates: vec![candidate(true, 5, 0)],
            ..ProjectsScene::default()
        };
        assert_eq!(scene.empty_title(), Some("No past chats found"));
        assert_eq!(scene.primary_label(), "Continue without importing");
        assert_eq!(scene.primary_action(), ProjectsPrimaryAction::Advance);
        // A failed scan names the failure even with rows kept.
        scene.scan = ScanState::Failed("boom".to_string());
        scene.candidates[0].hidden = false;
        assert_eq!(
            scene.empty_title(),
            Some("Couldn\u{2019}t read your chat history")
        );
        // Once an import has started, the primary button
        // advances instead of restarting it.
        scene.scan = ScanState::Done;
        scene.import_started = true;
        scene.import_done_projects = 1;
        scene.import_total_projects = 1;
        assert_eq!(scene.primary_action(), ProjectsPrimaryAction::Advance);
        assert_eq!(
            scene.import_progress_line().as_deref(),
            Some("Importing 1 of 1 projects\u{2026}")
        );
        // A done count past the total clamps instead of
        // printing more projects than exist.
        scene.import_done_projects = u32::MAX;
        assert_eq!(
            scene.import_progress_line().as_deref(),
            Some("Importing 1 of 1 projects\u{2026}")
        );
        // One fresh chat labels singularly in the total.
        scene.candidates[0].session_count = 3;
        scene.candidates[0].imported_count = 2;
        assert_eq!(scene.total_label(), "1 chat");
        // Already-imported chats beyond the scan count bring
        // nothing new, never a negative wrap.
        scene.candidates[0].imported_count = 99;
        assert_eq!(scene.chats_to_import(), 0);
        assert_eq!(scene.total_label(), "0 chats");
    }

    #[test]
    fn import_row_line_clamps_done_to_total() {
        assert_eq!(
            ImportRowState::Importing { done: 3, total: 10 }.line(),
            "Importing 3 of 10\u{2026}"
        );
        // A malformed done count never prints past the
        // total, matching the overall progress line.
        assert_eq!(
            ImportRowState::Importing {
                done: u32::MAX,
                total: 10
            }
            .line(),
            "Importing 10 of 10\u{2026}"
        );
        assert_eq!(
            ImportRowState::Importing { done: 1, total: 0 }.line(),
            "Importing 0 of 0\u{2026}"
        );
    }

    #[test]
    fn scene_name_padding_is_not_identity() {
        // A padded dev-override name still names its scene;
        // case stays significant.
        assert_eq!(
            OnboardingScene::from_name(" agents "),
            Some(OnboardingScene::Agents)
        );
        assert_eq!(OnboardingScene::from_name(" Agents "), None);
        assert_eq!(OnboardingScene::from_name("  "), None);
    }
}
