//! Settings page state: context, dialog states, and `SettingsUi` itself.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    AccessToken, AccountSummary, AcpAgentSummary, AcpRegistryAgent, DaemonUpdateStatus, HashMap,
    Json, LocalPrefs, MaterialPlatform, NetworkField, PrivacyMask, ProviderStatus, Settings,
    SettingsOption, SettingsRow, SettingsStore, SettingsTab, SettingsToast, StorageStats, json,
    mixed_mark, mixed_use_items,
};

/// Context the row builders read from the shell.
#[derive(Debug, Clone, Default)]
pub struct SettingsCtx {
    /// Provider statuses (settings fetch, else composer's).
    pub providers: Vec<ProviderStatus>,
    /// Projects (id, name, path).
    pub projects: Vec<(String, String, String)>,
    /// Daemon machine name for `{onThisComputer}` copy.
    pub machine_name: String,
    /// The daemon is this computer's own.
    pub local_daemon: bool,
    /// The daemon advertises `accounts.login.handoff.v1`.
    pub accounts_login_handoff: bool,
    /// Installed file editors (host-provided; empty = none found).
    pub editors: Vec<String>,
    /// The daemon link is live.
    pub connected: bool,
    /// App version for the About tab.
    pub app_version: String,
    /// Connected daemon version ("" before daemon.info).
    pub daemon_version: String,
    /// Per-device privacy mask (M6 panel): identity detail, pairing
    /// and device sign-in codes render masked while this is on.
    pub privacy: PrivacyMask,
}

/// Which local files have unsaved edits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct PrefsDirty {
    /// Appearance file.
    pub appearance: bool,
    /// App prefs file.
    pub app: bool,
    /// gpuix-ui file.
    pub gpuix: bool,
    /// Notes-home file.
    pub notes: bool,
}

/// Add-account dialog state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AddAccountState {
    /// The dialog is open.
    pub open: bool,
    /// Picked provider kind.
    pub kind: String,
    /// Name field.
    pub name: String,
    /// Folder field (advanced).
    pub folder: String,
    /// Advanced disclosure open.
    pub advanced: bool,
    /// Sign-in mode (`browser`/`paste`/`device_code`/`terminal`).
    pub mode: String,
    /// Login id once started.
    pub login_id: String,
    /// Login phase word.
    pub phase: String,
    /// Browser URL to open.
    pub url: String,
    /// Loopback port the sign-in page returns to on the
    /// connected machine (`handoff.port`; 0 = none reported).
    pub handoff_port: u64,
    /// Device/paste code.
    pub user_code: String,
    /// Paste-code field.
    pub paste_code: String,
    /// Error line.
    pub problem: String,
    /// Created instance once finished.
    pub instance: String,
    /// Make the new account the default.
    pub make_default: bool,
}

/// Pairing dialog state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingState {
    /// The dialog is open.
    pub open: bool,
    /// Access role.
    pub role: String,
    /// Elevated-role approval.
    pub allow_elevated: bool,
    /// Token expiry seconds (0 = no expiry).
    pub expiry_secs: u64,
    /// Created code.
    pub code: String,
    /// Code expiry (RFC 3339).
    pub expires_at: String,
    /// Reachable endpoints.
    pub endpoints: Vec<String>,
    /// Connection address field.
    pub address: String,
    /// A create is in flight.
    pub creating: bool,
    /// Problem line.
    pub problem: String,
}

impl Default for PairingState {
    fn default() -> Self {
        Self {
            open: false,
            role: "agent".to_string(),
            allow_elevated: false,
            expiry_secs: 0,
            code: String::new(),
            expires_at: String::new(),
            endpoints: Vec::new(),
            address: String::new(),
            creating: false,
            problem: String::new(),
        }
    }
}

/// Storage tab lifecycle.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StoragePhase {
    /// Sizes not read yet.
    #[default]
    Idle,
    /// Reading sizes.
    Loading,
    /// Sizes read; reclaim may run.
    Ready,
    /// Images still moving out of the database.
    Moving,
    /// Compaction running.
    Reclaiming,
    /// Reclaim finished.
    Done,
    /// Reclaim failed.
    Failed,
}

/// All settings-side state.
#[derive(Debug, Clone)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct SettingsUi {
    /// The page is open.
    pub open: bool,
    /// Open tab.
    pub tab: SettingsTab,
    /// Rail search text.
    pub search: String,
    /// Section anchor to scroll to.
    pub anchor: String,
    /// Optimistic document store (None until `settings.get`).
    pub store: Option<SettingsStore>,
    /// A `settings.get` is in flight.
    pub loading: bool,
    /// Read-failure problem sentence.
    pub read_problem: String,
    /// Confirmed document before the in-flight write (share diff).
    pub share_base: Option<Settings>,
    /// Client-local preferences.
    pub prefs: LocalPrefs,
    /// Material platform of this host.
    pub platform: MaterialPlatform,
    /// The system is in dark mode.
    pub system_dark: bool,
    /// Local files read (0..=4 sequence).
    pub load_step: u8,
    /// All local files read.
    pub prefs_loaded: bool,
    /// Unsaved local files.
    pub dirty: PrefsDirty,
    /// Last local persist (monotonic ms).
    pub last_persist_ms: f64,
    /// Preserved unknown gpuix-ui keys.
    pub gpuix_extra: Json,
    /// Preserved unknown app.json keys.
    pub app_extra: Json,
    /// Appearance save problem.
    pub appearance_problem: String,
    /// Advanced disclosure per variant (session-only).
    pub advanced_dark: Option<bool>,
    /// OMP project-overrides disclosure open.
    pub omp_overrides_open: bool,
    /// Advanced disclosure for the light variant.
    pub advanced_light: Option<bool>,
    /// Network-view shared fields.
    pub network_fields: Vec<NetworkField>,
    /// Machines from the network view (id, name, is_self, state).
    pub network_machines: Vec<(String, String, bool, String)>,
    /// The network view has answered.
    pub network_loaded: bool,
    /// Share waiting lines by path.
    pub share_waiting: HashMap<String, String>,
    /// Fields each in-flight share call carries, by its
    /// tag generation: shares of different fields run
    /// concurrently, so a settle must clear only its own
    /// call's lines, never a neighbour's.
    pub share_in_flight: Vec<(u64, Vec<String>)>,
    /// Provider statuses for this page.
    pub providers: Vec<ProviderStatus>,
    /// Coordinator MCP servers by kind (from `providers.list`).
    pub coordinator_mcp: Vec<(String, Vec<String>)>,
    /// Providers have answered.
    pub providers_loaded: bool,
    /// Providers problem line.
    pub providers_problem: String,
    /// Harness update states by kind (raw `harness_updates.list`).
    pub harness_updates: HashMap<String, Json>,
    /// Harness update busy kinds.
    pub harness_busy: Vec<String>,
    /// An update-all-machines run is in flight.
    pub harness_update_all_busy: bool,
    /// Configured accounts.
    pub accounts: Vec<AccountSummary>,
    /// Accounts have answered.
    pub accounts_loaded: bool,
    /// Accounts problem line.
    pub accounts_problem: String,
    /// Selected account id (`kind:instance` or `kind:@agent`).
    pub selected_account: String,
    /// Account usage percents by account id.
    pub account_usage: HashMap<String, f64>,
    /// Account usage problem lines by account id: a
    /// refused/unreadable usage read keeps any cached
    /// percent but must not leave it reading current.
    pub account_usage_problem: HashMap<String, String>,
    /// Add-account dialog.
    pub add_account: AddAccountState,
    /// Remove-account confirm target id.
    pub remove_account: String,
    /// Sign-out confirm target id.
    pub sign_out_account: String,
    /// Projects-chooser target account id.
    pub projects_account: String,
    /// Installed ACP agents.
    pub acp_agents: Vec<AcpAgentSummary>,
    /// Registry ACP agents.
    pub acp_registry: Vec<AcpRegistryAgent>,
    /// ACP list has answered.
    pub acp_loaded: bool,
    /// Registry has answered.
    pub acp_registry_loaded: bool,
    /// ACP agents problem line.
    pub acp_problem: String,
    /// ACP registry problem line (its own slot: an agents
    /// answer must not clear a registry refusal).
    pub acp_registry_problem: String,
    /// Registry search text.
    pub acp_search: String,
    /// Registry shows all agents.
    pub acp_show_all: bool,
    /// Open ACP panel (`instance:panel`).
    pub acp_panel: String,
    /// ACP form fields (name/program/args/key name/key value).
    pub acp_form: HashMap<String, String>,
    /// ACP install confirm registry id.
    pub acp_install_confirm: String,
    /// ACP remove confirm instance.
    pub acp_remove_confirm: String,
    /// Pairing dialog.
    pub pairing: PairingState,
    /// Paired-device tokens.
    pub tokens: Vec<AccessToken>,
    /// A revoke-all is in flight.
    pub tokens_revoke_all_busy: bool,
    /// Tokens have answered.
    pub tokens_loaded: bool,
    /// Tokens problem line.
    pub tokens_problem: String,
    /// Tailscale exposure (raw `access.exposure.get`).
    pub exposure: Option<Json>,
    /// Exposure problem line.
    pub exposure_problem: String,
    /// Storage statistics.
    pub storage: Option<StorageStats>,
    /// Storage lifecycle.
    pub storage_phase: StoragePhase,
    /// Reclaim progress (written, total).
    pub reclaim_progress: (u64, u64),
    /// Bytes freed by the last reclaim.
    pub freed_bytes: u64,
    /// Daemon update status.
    pub daemon_update: Option<DaemonUpdateStatus>,
    /// A daemon update call is in flight.
    pub daemon_update_busy: bool,
    /// The in-flight daemon update call is the run
    /// itself (a run may supersede a check, never
    /// itself).
    pub daemon_update_running: bool,
    /// Daemon update problem line.
    pub daemon_update_problem: String,
    /// `daemon.info` (raw) for the About tab.
    pub daemon_info: Option<Json>,
    /// Daemon info problem line.
    pub daemon_info_problem: String,
    /// `daemon.activity` counters (raw).
    pub activity: Option<Json>,
    /// Activity counters problem line.
    pub activity_problem: String,
    /// `network.status` (raw) for the Machines tab.
    pub network_status: Option<Json>,
    /// Machines status/mutation problem line.
    pub machines_problem: String,
    /// Shared-fields view problem line (its own slot: a
    /// status answer must not clear a view refusal).
    pub network_view_problem: String,
    /// Doctor problem line (its own slot).
    pub doctor_problem: String,
    /// Machine-code problem line (its own slot).
    pub machine_code_problem: String,
    /// Doctor results (raw rows).
    pub doctor_results: Vec<Json>,
    /// Doctor is running.
    pub doctor_busy: bool,
    /// Machine code to show (`network.code.create`).
    pub machine_code: String,
    /// Machine code endpoints.
    pub machine_code_endpoints: Vec<String>,
    /// Add-by-code fields.
    pub join_code: String,
    /// Add-by-code address field.
    pub join_address: String,
    /// An add-by-code join is in flight.
    pub machine_join_busy: bool,
    /// Remove-machine confirm target.
    pub remove_machine: String,
    /// Remove-machine stolen checkbox.
    pub remove_stolen: bool,
    /// Integrations tab state (raw catalog rows).
    pub integrations: Vec<Json>,
    /// Integrations agent pick.
    pub integrations_agent: String,
    /// Integrations project pick.
    pub integrations_project: String,
    /// Integrations kind (`plugins`/`connectors`).
    pub integrations_kind: String,
    /// Integrations search text.
    pub integrations_search: String,
    /// Integrations have answered.
    pub integrations_loaded: bool,
    /// Integrations problem line.
    pub integrations_problem: String,
    /// Integrations busy row id.
    pub integrations_busy: String,
    /// Integrations login busy row ids.
    pub integrations_login_busy: Vec<String>,
    /// Skills inventory (raw).
    pub skills: Option<Json>,
    /// Skills filter (`all`/`enabled`/`disabled`).
    pub skills_filter: String,
    /// Skills search text.
    pub skills_search: String,
    /// Skills show-all.
    pub skills_show_all: bool,
    /// Skills problem line.
    pub skills_problem: String,
    /// Plugins inventory (raw).
    pub plugins: Option<Json>,
    /// Plugins filter.
    pub plugins_filter: String,
    /// Plugins search text.
    pub plugins_search: String,
    /// Plugins problem line.
    pub plugins_problem: String,
    /// Projects-tab selected project id.
    pub projects_selected: String,
    /// Worktree rows (raw `cleanup.worktrees`).
    pub worktrees: Vec<Json>,
    /// Worktrees have answered.
    pub worktrees_loaded: bool,
    /// Worktrees problem line.
    pub worktrees_problem: String,
    /// Worktree usage lines by folder.
    pub worktree_usage: HashMap<String, String>,
    /// Worktree clean result lines by folder.
    pub worktree_clean: HashMap<String, String>,
    /// Computer-use status (raw `computer.status`).
    pub computer: Option<Json>,
    /// Computer status problem line.
    pub computer_problem: String,
    /// Computer notes (raw `computer.notes.list`).
    pub computer_notes: Vec<Json>,
    /// Computer notes problem line (its own slot: a
    /// status answer must not clear a notes refusal).
    pub computer_notes_problem: String,
    /// Note being edited (app id).
    pub note_edit: String,
    /// Note editor text.
    pub note_text: String,
    /// Notification-access OS status (host-provided).
    pub notification_status: String,
    /// Notification test busy.
    pub notification_busy: bool,
    /// App update status line (host-provided).
    pub app_update_status: String,
    /// App update busy.
    pub app_update_busy: bool,
    /// CLI install status line (host-provided).
    pub cli_status: String,
    /// CLI action busy.
    pub cli_busy: bool,
    /// Toast queue.
    pub toasts: Vec<SettingsToast>,
    /// Row validation statuses by row id.
    pub row_status: HashMap<String, String>,
    /// Windows backdrop per variant (`mica`/`acrylic`).
    pub backdrop_dark: String,
    /// Windows backdrop for the light variant.
    pub backdrop_light: String,
    /// Last deleted computer note (for Undo).
    pub deleted_note: Option<Json>,
    /// File the in-flight persist write targets.
    pub persist_file: String,
    /// Last pairing token poll (monotonic ms).
    pub last_tokens_poll_ms: f64,
}

impl Default for SettingsUi {
    fn default() -> Self {
        Self {
            open: false,
            tab: SettingsTab::General,
            search: String::new(),
            anchor: String::new(),
            store: None,
            loading: false,
            read_problem: String::new(),
            share_base: None,
            prefs: LocalPrefs::defaults(MaterialPlatform::LinuxSharp),
            platform: MaterialPlatform::LinuxSharp,
            system_dark: true,
            load_step: 0,
            prefs_loaded: false,
            dirty: PrefsDirty::default(),
            last_persist_ms: 0.0,
            gpuix_extra: json!({}),
            app_extra: json!({}),
            appearance_problem: String::new(),
            advanced_dark: None,
            advanced_light: None,
            omp_overrides_open: false,
            network_fields: Vec::new(),
            network_machines: Vec::new(),
            network_loaded: false,
            share_waiting: HashMap::new(),
            share_in_flight: Vec::new(),
            providers: Vec::new(),
            coordinator_mcp: Vec::new(),
            providers_loaded: false,
            providers_problem: String::new(),
            harness_updates: HashMap::new(),
            harness_busy: Vec::new(),
            harness_update_all_busy: false,
            accounts: Vec::new(),
            accounts_loaded: false,
            accounts_problem: String::new(),
            selected_account: String::new(),
            account_usage: HashMap::new(),
            account_usage_problem: HashMap::new(),
            add_account: AddAccountState::default(),
            remove_account: String::new(),
            sign_out_account: String::new(),
            projects_account: String::new(),
            acp_agents: Vec::new(),
            acp_registry: Vec::new(),
            acp_loaded: false,
            acp_registry_loaded: false,
            acp_problem: String::new(),
            acp_registry_problem: String::new(),
            acp_search: String::new(),
            acp_show_all: false,
            acp_panel: String::new(),
            acp_form: HashMap::new(),
            acp_install_confirm: String::new(),
            acp_remove_confirm: String::new(),
            pairing: PairingState::default(),
            tokens: Vec::new(),
            tokens_revoke_all_busy: false,
            tokens_loaded: false,
            tokens_problem: String::new(),
            exposure: None,
            exposure_problem: String::new(),
            storage: None,
            storage_phase: StoragePhase::Idle,
            reclaim_progress: (0, 0),
            freed_bytes: 0,
            daemon_update: None,
            daemon_update_busy: false,
            daemon_update_running: false,
            daemon_update_problem: String::new(),
            daemon_info: None,
            daemon_info_problem: String::new(),
            activity: None,
            activity_problem: String::new(),
            network_status: None,
            machines_problem: String::new(),
            network_view_problem: String::new(),
            doctor_problem: String::new(),
            machine_code_problem: String::new(),
            doctor_results: Vec::new(),
            doctor_busy: false,
            machine_code: String::new(),
            machine_code_endpoints: Vec::new(),
            join_code: String::new(),
            join_address: String::new(),
            machine_join_busy: false,
            remove_machine: String::new(),
            remove_stolen: false,
            integrations: Vec::new(),
            integrations_agent: "claude-code".to_string(),
            integrations_project: String::new(),
            integrations_kind: "plugins".to_string(),
            integrations_search: String::new(),
            integrations_loaded: false,
            integrations_problem: String::new(),
            integrations_busy: String::new(),
            integrations_login_busy: Vec::new(),
            skills: None,
            skills_filter: "all".to_string(),
            skills_search: String::new(),
            skills_show_all: false,
            skills_problem: String::new(),
            plugins: None,
            plugins_filter: "all".to_string(),
            plugins_search: String::new(),
            plugins_problem: String::new(),
            projects_selected: String::new(),
            worktrees: Vec::new(),
            worktrees_loaded: false,
            worktrees_problem: String::new(),
            worktree_usage: HashMap::new(),
            worktree_clean: HashMap::new(),
            computer: None,
            computer_problem: String::new(),
            computer_notes: Vec::new(),
            computer_notes_problem: String::new(),
            note_edit: String::new(),
            note_text: String::new(),
            notification_status: "unsupported".to_string(),
            notification_busy: false,
            app_update_status: String::new(),
            app_update_busy: false,
            cli_status: String::new(),
            cli_busy: false,
            toasts: Vec::new(),
            row_status: HashMap::new(),
            backdrop_dark: "mica".to_string(),
            backdrop_light: "mica".to_string(),
            deleted_note: None,
            persist_file: String::new(),
            last_tokens_poll_ms: 0.0,
        }
    }
}

impl SettingsUi {
    /// The document the page renders (defaults before load).
    #[must_use]
    pub fn doc(&self) -> Settings {
        self.store
            .as_ref()
            .map_or_else(Settings::default, |store| store.current().clone())
    }

    /// Pushes a toast (replacing a same-id toast).
    pub fn toast(&mut self, id: &str, title: &str, detail: &str) {
        self.toasts.retain(|toast| toast.id != id);
        self.toasts.push(SettingsToast {
            id: id.to_string(),
            title: title.to_string(),
            detail: detail.to_string(),
        });
    }

    /// The Mixed mark data for a shared path, when mixed.
    #[must_use]
    pub fn mixed_for(&self, path: &str) -> Option<(String, String, Vec<SettingsOption>)> {
        let field = self
            .network_fields
            .iter()
            .find(|field| field.path == path)?;
        let mark = mixed_mark(field)?;
        let waiting = self
            .share_waiting
            .get(path)
            .cloned()
            .or(mark.waiting_line)
            .unwrap_or_default();
        let lines = field
            .values
            .iter()
            .map(|entry| {
                let name = if entry.is_self {
                    format!("{} (this computer)", entry.machine_name)
                } else {
                    entry.machine_name.clone()
                };
                format!(
                    "{name} \u{b7} {}",
                    koko_core::settings_model::describe_field_value(path, entry.value.as_ref())
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let items = mixed_use_items(field)
            .iter()
            .enumerate()
            .map(|(index, item)| SettingsOption {
                value: index.to_string(),
                label: item.label.clone(),
                detail: item.machines.join(", "),
                disabled: false,
            })
            .collect();
        Some((waiting, lines, items))
    }

    /// Fills a row's Mixed fields from the network view.
    pub fn apply_mixed(&self, row: &mut SettingsRow) {
        if row.shared_path.is_empty() {
            return;
        }
        if let Some((waiting, lines, items)) = self.mixed_for(&row.shared_path) {
            row.mixed = true;
            row.mixed_waiting = waiting;
            row.mixed_lines = lines;
            row.mixed_items = items;
        }
    }
}
