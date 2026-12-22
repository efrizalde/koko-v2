//! Welcome and add-project picker views, picker scan helpers,
//! the `OnboardingUi` state, and scan/welcome mapping helpers.
//! Split from `onboarding_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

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

/// Whether the add-project picker adds one folder or scans it
/// for group members.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AddProjectMode {
    /// Add the chosen folder as a single project.
    #[default]
    Single,
    /// Scan the chosen folder for group member candidates.
    Group,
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
    /// A `projects.add` call is in flight; a second add
    /// press sends nothing until its answer settles.
    pub adding: bool,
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
    // Padding is not part of a folder identity (the roots
    // editor and core folder cleaning trim too): a padded
    // root would twin the hand-added row and import under
    // a junk path.
    let root = json_str(project, "root").trim().to_string();
    let mut providers: Vec<String> = Vec::new();
    if let Some(list) = project.get("providers").and_then(Json::as_array) {
        for entry in list {
            if let Some(kind) = crate::canonical_id(&json_str(entry, "provider"))
                && !providers.contains(&kind)
            {
                providers.push(kind);
            }
        }
    }
    // A blank project id names no imported project: as
    // Some("") it unchecked the candidate and marked it
    // already imported. Padded folds canonical.
    let project_id = project
        .get("project_id")
        .and_then(Json::as_str)
        .and_then(crate::canonical_id);
    let imported = json_u32(project, "imported_count");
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
        path: root.clone(),
        session_count: json_u32(project, "session_count"),
        imported_count: imported,
        suggested,
        // A blank root names no folder to import.
        checked: suggested && project_id.is_none() && !folder_missing && !root.is_empty(),
        hidden: folder_missing || root.is_empty(),
        import_state: if project_id.is_some() {
            ImportRowState::AlreadyImported { count: imported }
        } else {
            ImportRowState::Waiting
        },
    };
    let extra = CandidateExtra {
        providers,
        recent_count: json_u32(project, "recent_count"),
        last_activity: json_str(project, "last_activity"),
        project_id,
        hand_added: false,
    };
    (candidate, extra)
}

/// What a finished import with zero imported, already-imported
/// and skipped chats reads as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZeroImportOutcome {
    /// Nothing was imported by design (zero limit or hand-added):
    /// the project was simply added.
    Added,
    /// An import ran and brought in zero chats.
    Imported,
}

/// Maps one import-job project entry to a row state.
#[must_use]
pub fn import_row_state(entry: &Json, zero: ZeroImportOutcome) -> ImportRowState {
    match json_str(entry, "state").trim() {
        "running" => ImportRowState::Importing {
            done: json_u32(entry, "done"),
            total: json_u32(entry, "total"),
        },
        "done" => {
            let imported = json_u32(entry, "imported");
            let already = json_u32(entry, "already_imported");
            let skipped = json_u32(entry, "skipped_count");
            if imported > 0 {
                ImportRowState::Imported { count: imported }
            } else if already > 0 {
                ImportRowState::AlreadyImported { count: already }
            } else if skipped > 0 {
                ImportRowState::Skipped { count: skipped }
            } else if zero == ZeroImportOutcome::Added {
                ImportRowState::Added
            } else {
                ImportRowState::Imported { count: 0 }
            }
        }
        "failed" => ImportRowState::Failed,
        _ => ImportRowState::Waiting,
    }
}

/// Whether the project/thread lists have landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListsState {
    /// Lists landed; counts are real.
    Loaded,
    /// Lists are still in flight.
    Loading,
    /// Lists failed to load.
    Failed,
}

/// Whether a thread is open in the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadPresence {
    /// A thread is selected/open.
    Open,
    /// No thread is open.
    Closed,
}

/// Whether onboarding is done or currently showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WelcomeOnboarding {
    /// Onboarding completed or its overlay is open.
    DoneOrOpen,
    /// Onboarding neither completed nor showing.
    Pending,
}

/// Facts the Welcome state selection reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WelcomeInputs {
    /// Project/thread list load state.
    pub lists: ListsState,
    /// Non-free-chat project count.
    pub project_count: usize,
    /// Thread count.
    pub thread_count: usize,
    /// Whether a thread is open.
    pub thread: ThreadPresence,
    /// Onboarding completion/visibility.
    pub onboarding: WelcomeOnboarding,
}

/// Welcome state selection (pure).
#[must_use]
pub fn welcome_state(inputs: WelcomeInputs) -> &'static str {
    match inputs.lists {
        ListsState::Loading => return "connecting",
        ListsState::Failed => return "unavailable",
        ListsState::Loaded => {}
    }
    if inputs.project_count == 0
        && inputs.thread_count == 0
        && inputs.thread == ThreadPresence::Closed
        && inputs.onboarding == WelcomeOnboarding::Pending
    {
        return "empty";
    }
    "none"
}
