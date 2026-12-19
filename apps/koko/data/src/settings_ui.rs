//! Settings surface state for the shell (M5): the settings page
//! (rail, search, fifteen tabs), the optimistic whole-document
//! store wiring, client-local preferences and their files,
//! accounts/ACP/pairing/storage/daemon-update calls, and the
//! per-tab section/row descriptors the Contract renders.
//!
//! Daemon edits go through [`SettingsStore`]: every edit applies
//! optimistically and queues one serialized `settings.update`
//! with `base` = last confirmed document. A landed write adopts
//! the daemon's document and fans changed shared fields out via
//! `settings.share`; a failed write reverts and toasts once.
//! Preferences that never leave this machine live in
//! [`LocalPrefs`] and persist to four app-storage files
//! (appearance, app prefs, gpuix-ui, notes home), mirroring the
//! reference client's file split.

use std::collections::{BTreeMap, HashMap};

use exact_data_seam::{Answer, DataError, Outcome, Request, Store, Value};
use koko_core::coordinator::{CoordinatorRole, RoleDefault};
use koko_core::settings::PrivacyMask;
use koko_core::settings_model::{
    ASK_DEADLINE_CHOICES, BackgroundField, CoordinatorAutonomy, CoordinatorWorkspace,
    GlobalNotesHome, LocalPrefs, MaterialKind, MaterialPlatform, MaterialVariant, McpAccess,
    NetworkField, NetworkFieldValue, OLDER_CHOICES, ProviderAccess, READ_FAILED_LINE,
    READ_RETRY_LABEL, ROTATION_BUDGET_CHOICES, SEARCH_PLACEHOLDER, SETTINGS_TABS, SettingsStore,
    SettingsTab, SystemTheme, ThemePreference, TranscriptDensity, TranslucencyScope,
    VariantMaterial, WindowChoice, ZOOM_FIT_LINE, ZOOM_STEPS, is_shared_field, mixed_mark,
    mixed_use_items, nearest_zoom_index, no_match_text, older_after_label, permission_mode_name,
    search_enter_pick, search_settings, settings_value_at, validate_ask_deadline_max,
    validate_background_value, validate_compaction_threshold, validate_delegation_depth,
    validate_max_children, validate_rotation_budget, zoom_label, zoom_step_fits,
};
use koko_protocol::composer::{AccountSummary, PermissionMode, ProviderStatus};
use koko_protocol::methods;
use koko_protocol::settings::{
    AccessToken, AccessTokensResult, AccountsCreateParams, AccountsSignOutParams,
    AccountsUpdateParams, AcpAddLocalParams, AcpAgentSummary, AcpAgentsListResult,
    AcpRegistryAgent, AcpRegistryResult, AcpUpdateParams, OlderAfter, PairingCreateResult,
    Settings, SettingsUpdateParams,
};
use koko_protocol::surfaces::{DaemonUpdateStatus, StorageStats};
use serde_json::{Value as Json, json};

use crate::shapes::{self, ContractValue};
use crate::{Koko, arg_f64, arg_str};

/// App-storage file holding theme + window materials.
pub const APPEARANCE_PATH: &str = "app:/data/appearance.json";
/// App-storage file holding install-wide prefs (zoom, density).
pub const APP_PREFS_PATH: &str = "app:/data/app.json";
/// App-storage file holding per-environment UI state.
pub const GPUX_UI_PATH: &str = "app:/data/gpuix-ui.json";
/// App-storage file holding the global-notes home choice.
pub const NOTES_HOME_PATH: &str = "app:/data/notes-home.json";

/// Rail back label.
pub const BACK_LABEL: &str = "Back to workspace";
/// Loading line while the settings document reads.
pub const READING_LINE: &str = "Reading settings\u{2026}";
/// Default build-output folders for thread cleanup.
pub const DEFAULT_BUILD_FOLDERS: &str = "target, node_modules, .next, .nuxt, .svelte-kit, .turbo, .parcel-cache, dist, build, DerivedData, .build";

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

fn json_bool(value: &Json, key: &str) -> bool {
    value.get(key).and_then(Json::as_bool).unwrap_or(false)
}

fn json_u64(value: &Json, key: &str) -> u64 {
    value.get(key).and_then(Json::as_u64).unwrap_or(0)
}

/// Human byte size (`12.4 MB`).
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

/// One choice in a select/segmented row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsOption {
    /// Wire value the pick sends.
    pub value: String,
    /// Display label.
    pub label: String,
    /// Secondary text (hint, machines, state).
    pub detail: String,
    /// The option cannot be picked.
    pub disabled: bool,
}

impl SettingsOption {
    /// A plain option.
    #[must_use]
    pub fn new(value: &str, label: &str) -> Self {
        Self {
            value: value.to_string(),
            label: label.to_string(),
            detail: String::new(),
            disabled: false,
        }
    }

    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.value),
            text(&self.label),
            text(&self.detail),
            flag(self.disabled),
        ])
    }
}

/// One settings row: a titled control with verbatim copy.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsRow {
    /// Stable row id (unique within the page).
    pub id: String,
    /// Reference test id.
    pub test_id: String,
    /// Row title.
    pub title: String,
    /// Description under the title.
    pub description: String,
    /// Control kind: `switch`, `select`, `segmented`, `number`,
    /// `slider`, `text`, `button`, `note`, `link`, `cards`,
    /// `account`, `agent`, `machine`, `device`, `folder`,
    /// `worktree`, `integration`, `skill`, `plugin`, `check`.
    pub control: String,
    /// Current value (select/text/button label).
    pub value: String,
    /// Display label for the current value (option label for
    /// select rows; falls back to `value`).
    pub value_label: String,
    /// Numeric value (number/slider rows).
    pub number: f64,
    /// Switch state.
    pub flag: bool,
    /// Choices for select/segmented/cards rows.
    pub options: Vec<SettingsOption>,
    /// The control is disabled.
    pub disabled: bool,
    /// Status line under the description.
    pub status: String,
    /// Settings path this row edits ("" for local/action rows).
    pub path: String,
    /// Shared-field path for the Mixed mark ("" when not shared).
    pub shared_path: String,
    /// Machines disagree on the shared field.
    pub mixed: bool,
    /// `Waiting for {machines}` while a share is queued.
    pub mixed_waiting: String,
    /// Per-machine lines for the Mixed menu (newline-joined).
    pub mixed_lines: String,
    /// `Use … on all machines` choices (value = item index).
    pub mixed_items: Vec<SettingsOption>,
    /// Mutation the control fires.
    pub action: String,
    /// First mutation argument (path, id, kind, …).
    pub action_arg: String,
    /// Slider/number minimum.
    pub min: f64,
    /// Slider/number maximum.
    pub max: f64,
    /// Slider/number step.
    pub step: f64,
    /// Unit suffix (`min`, `agents`, `%`).
    pub unit: String,
    /// Destructive styling.
    pub danger: bool,
    /// Monospace value (paths, versions).
    pub mono: bool,
}

impl SettingsRow {
    /// A row with the given identity and control.
    #[must_use]
    pub fn new(id: &str, test_id: &str, title: &str, control: &str) -> Self {
        Self {
            id: id.to_string(),
            test_id: test_id.to_string(),
            title: title.to_string(),
            control: control.to_string(),
            ..Self::default()
        }
    }

    /// Sets the description.
    #[must_use]
    pub fn desc(mut self, description: &str) -> Self {
        self.description = description.to_string();
        self
    }

    /// Sets the settings path (and shared mark when shared).
    #[must_use]
    pub fn at_path(mut self, path: &str) -> Self {
        self.path = path.to_string();
        if is_shared_field(path) {
            self.shared_path = path.to_string();
        }
        self.action = "settingsEdit".to_string();
        self.action_arg = path.to_string();
        self
    }

    /// Sets the mutation the control fires.
    #[must_use]
    pub fn fires(mut self, action: &str, arg: &str) -> Self {
        self.action = action.to_string();
        self.action_arg = arg.to_string();
        self
    }

    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.test_id),
            text(&self.title),
            text(&self.description),
            text(&self.control),
            text(&self.value),
            text(&self.value_label),
            num(self.number),
            flag(self.flag),
            Value::list(self.options.iter().map(SettingsOption::to_value).collect()),
            flag(self.disabled),
            text(&self.status),
            text(&self.path),
            text(&self.shared_path),
            flag(self.mixed),
            text(&self.mixed_waiting),
            text(&self.mixed_lines),
            Value::list(
                self.mixed_items
                    .iter()
                    .map(SettingsOption::to_value)
                    .collect(),
            ),
            text(&self.action),
            text(&self.action_arg),
            num(self.min),
            num(self.max),
            num(self.step),
            text(&self.unit),
            flag(self.danger),
            flag(self.mono),
        ])
    }
}

/// One settings section: a heading plus its card of rows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsSection {
    /// Section anchor id (`compaction`, `acp-agents`, …).
    pub id: String,
    /// Section heading.
    pub title: String,
    /// Accessory label beside the heading.
    pub accessory: String,
    /// Accessory test id.
    pub accessory_test_id: String,
    /// Accessory mutation.
    pub accessory_action: String,
    /// Rows in display order.
    pub rows: Vec<SettingsRow>,
}

impl SettingsSection {
    /// A section with rows.
    #[must_use]
    pub fn new(id: &str, title: &str, rows: Vec<SettingsRow>) -> Self {
        Self {
            id: id.to_string(),
            title: title.to_string(),
            rows,
            ..Self::default()
        }
    }

    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.title),
            text(&self.accessory),
            text(&self.accessory_test_id),
            text(&self.accessory_action),
            Value::list(self.rows.iter().map(SettingsRow::to_value).collect()),
        ])
    }
}

/// Rail glyph for a settings tab (platform symbol source).
fn tab_icon(id: &str) -> &'static str {
    match id {
        "general" => "symbol:settings",
        "appearance" => "symbol:moon",
        "notifications" => "symbol:notifications",
        "agents" => "symbol:sparkles",
        "accounts" => "symbol:people",
        "integrations" => "symbol:link",
        "skills" => "symbol:book",
        "plugins" => "symbol:adjust",
        "projects" => "symbol:document",
        "computer" => "symbol:open-app",
        "machines" => "symbol:globe",
        "devices" => "symbol:smartphone",
        "background" => "symbol:timer",
        "storage" => "symbol:package",
        "about" => "symbol:info",
        _ => "symbol:circle",
    }
}

/// One rail tab row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsTabRow {
    /// Tab id (`general`, …).
    pub id: String,
    /// Rail title.
    pub title: String,
    /// Page subtitle ("" for Accounts).
    pub subtitle: String,
    /// Rail group heading.
    pub group: String,
    /// The open tab.
    pub selected: bool,
    /// Header action beside the page title (`Add account`).
    pub header_action: String,
    /// Rail glyph (platform symbol name).
    pub icon: String,
}

impl SettingsTabRow {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.title),
            text(&self.subtitle),
            text(&self.group),
            flag(self.selected),
            text(&self.header_action),
            text(&self.icon),
        ])
    }
}

/// One settings toast.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsToast {
    /// Stable id (`settings-save`, …).
    pub id: String,
    /// Toast title.
    pub title: String,
    /// Toast description.
    pub detail: String,
}

impl SettingsToast {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![text(&self.id), text(&self.title), text(&self.detail)])
    }
}

/// The settings page state the Contract renders.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsStateView {
    /// The page is open.
    pub open: bool,
    /// Open tab id.
    pub tab_id: String,
    /// Page heading.
    pub title: String,
    /// Page subtitle.
    pub subtitle: String,
    /// Header action (`Add account` on Accounts).
    pub header_action: String,
    /// Rail back label.
    pub back_label: String,
    /// Rail search text.
    pub search: String,
    /// Rail search placeholder.
    pub search_placeholder: String,
    /// Fruitless-search line ("" when tabs match).
    pub no_match: String,
    /// Clear-search label.
    pub clear_search_label: String,
    /// The document is still reading.
    pub loading: bool,
    /// Read-failure line ("" when loaded).
    pub problem: String,
    /// Retry label for the read failure.
    pub retry_label: String,
    /// A settings write is in flight.
    pub write_in_flight: bool,
    /// Section anchor to scroll to ("" for none).
    pub anchor: String,
    /// Environment name in the rail footer.
    pub env_name: String,
    /// The daemon link is live.
    pub env_connected: bool,
    /// Appearance save problem (red label), when any.
    pub appearance_problem: String,
    /// Add-account dialog is open.
    pub add_account_open: bool,
    /// Pairing dialog is open.
    pub pairing_open: bool,
    /// Pairing code to show ("" before create).
    pub pairing_code: String,
    /// Pairing expiry hint.
    pub pairing_expiry_hint: String,
    /// Pairing connection address field.
    pub pairing_address: String,
    /// Pairing role (`viewer`/`agent`/`operator`/`admin`).
    pub pairing_role: String,
    /// Elevated-role approval switch.
    pub pairing_elevated: bool,
    /// Pairing create is disabled (elevated without approval).
    pub pairing_create_disabled: bool,
    /// Pairing problem line.
    pub pairing_problem: String,
    /// Remove-account confirm is open.
    pub remove_account_open: bool,
    /// ACP install confirm registry id ("" closed).
    pub acp_install_confirm: String,
    /// ACP remove confirm instance ("" closed).
    pub acp_remove_confirm: String,
    /// Add-account picked provider kind.
    pub add_account_kind: String,
    /// Add-account provider kinds offered.
    pub add_account_providers: Vec<String>,
    /// Add-account name field.
    pub add_account_name: String,
    /// Add-account folder field.
    pub add_account_folder: String,
    /// Add-account advanced disclosure.
    pub add_account_advanced: bool,
    /// Add-account sign-in mode.
    pub add_account_mode: String,
    /// Add-account login phase.
    pub add_account_phase: String,
    /// Add-account browser URL.
    pub add_account_url: String,
    /// Add-account device/paste code.
    pub add_account_user_code: String,
    /// Add-account paste-code field.
    pub add_account_paste_code: String,
    /// Add-account problem line.
    pub add_account_problem: String,
    /// Add-account make-default switch.
    pub add_account_make_default: bool,
    /// The account confirm is a sign-out (else a removal).
    pub remove_account_sign_out: bool,
}

impl SettingsStateView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.tab_id),
            text(&self.title),
            text(&self.subtitle),
            text(&self.header_action),
            text(&self.back_label),
            text(&self.search),
            text(&self.search_placeholder),
            text(&self.no_match),
            text(&self.clear_search_label),
            flag(self.loading),
            text(&self.problem),
            text(&self.retry_label),
            flag(self.write_in_flight),
            text(&self.anchor),
            text(&self.env_name),
            flag(self.env_connected),
            text(&self.appearance_problem),
            flag(self.add_account_open),
            flag(self.pairing_open),
            text(&self.pairing_code),
            text(&self.pairing_expiry_hint),
            text(&self.pairing_address),
            text(&self.pairing_role),
            flag(self.pairing_elevated),
            flag(self.pairing_create_disabled),
            text(&self.pairing_problem),
            flag(self.remove_account_open),
            text(&self.acp_install_confirm),
            text(&self.acp_remove_confirm),
            text(&self.add_account_kind),
            Value::list(
                self.add_account_providers
                    .iter()
                    .map(|kind| text(kind))
                    .collect(),
            ),
            text(&self.add_account_name),
            text(&self.add_account_folder),
            flag(self.add_account_advanced),
            text(&self.add_account_mode),
            text(&self.add_account_phase),
            text(&self.add_account_url),
            text(&self.add_account_user_code),
            text(&self.add_account_paste_code),
            text(&self.add_account_problem),
            flag(self.add_account_make_default),
            flag(self.remove_account_sign_out),
        ])
    }
}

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
    /// Provider statuses for this page.
    pub providers: Vec<ProviderStatus>,
    /// Coordinator MCP servers by kind (from `providers.list`).
    pub coordinator_mcp: Vec<(String, Vec<String>)>,
    /// Providers have answered.
    pub providers_loaded: bool,
    /// Harness update states by kind (raw `harness_updates.list`).
    pub harness_updates: HashMap<String, Json>,
    /// Harness update busy kinds.
    pub harness_busy: Vec<String>,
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
    /// ACP problem line.
    pub acp_problem: String,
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
    /// Tokens have answered.
    pub tokens_loaded: bool,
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
    /// Daemon update problem line.
    pub daemon_update_problem: String,
    /// `daemon.info` (raw) for the About tab.
    pub daemon_info: Option<Json>,
    /// `daemon.activity` counters (raw).
    pub activity: Option<Json>,
    /// `network.status` (raw) for the Machines tab.
    pub network_status: Option<Json>,
    /// Machines problem line.
    pub machines_problem: String,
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
    /// Computer problem line.
    pub computer_problem: String,
    /// Computer notes (raw `computer.notes.list`).
    pub computer_notes: Vec<Json>,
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
            providers: Vec::new(),
            coordinator_mcp: Vec::new(),
            providers_loaded: false,
            harness_updates: HashMap::new(),
            harness_busy: Vec::new(),
            accounts: Vec::new(),
            accounts_loaded: false,
            accounts_problem: String::new(),
            selected_account: String::new(),
            account_usage: HashMap::new(),
            add_account: AddAccountState::default(),
            remove_account: String::new(),
            sign_out_account: String::new(),
            projects_account: String::new(),
            acp_agents: Vec::new(),
            acp_registry: Vec::new(),
            acp_loaded: false,
            acp_registry_loaded: false,
            acp_problem: String::new(),
            acp_search: String::new(),
            acp_show_all: false,
            acp_panel: String::new(),
            acp_form: HashMap::new(),
            acp_install_confirm: String::new(),
            acp_remove_confirm: String::new(),
            pairing: PairingState::default(),
            tokens: Vec::new(),
            tokens_loaded: false,
            exposure: None,
            exposure_problem: String::new(),
            storage: None,
            storage_phase: StoragePhase::Idle,
            reclaim_progress: (0, 0),
            freed_bytes: 0,
            daemon_update: None,
            daemon_update_busy: false,
            daemon_update_problem: String::new(),
            daemon_info: None,
            activity: None,
            network_status: None,
            machines_problem: String::new(),
            doctor_results: Vec::new(),
            doctor_busy: false,
            machine_code: String::new(),
            machine_code_endpoints: Vec::new(),
            join_code: String::new(),
            join_address: String::new(),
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

/// Orchestration settings read out of the document extras.
#[derive(Debug, Clone, PartialEq)]
pub struct OrchestrationView {
    /// Max active children per thread.
    pub max_active_children: u32,
    /// Max active children per Coordinator.
    pub lead_max_children: u32,
    /// Delegation depth.
    pub max_depth: u32,
    /// Coordinator autonomy.
    pub autonomy: CoordinatorAutonomy,
    /// Coordinator workspace.
    pub workspace: CoordinatorWorkspace,
    /// Push without asking.
    pub push: bool,
    /// Rotation budget tokens (0 = off).
    pub rotation_budget: u64,
    /// Role defaults by role wire name.
    pub role_defaults: BTreeMap<String, RoleDefault>,
}

/// Reads the orchestration block with reference defaults.
#[must_use]
pub fn orchestration_view(settings: &Settings) -> OrchestrationView {
    let raw = settings
        .extra
        .get("orchestration")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let get_u32 = |key: &str, fallback: u32| -> u32 {
        raw.get(key)
            .and_then(Json::as_u64)
            .map_or(fallback, |value| value as u32)
    };
    let mut role_defaults = BTreeMap::new();
    if let Some(roles) = raw.get("role_defaults").and_then(Json::as_object) {
        for (role, value) in roles {
            role_defaults.insert(
                role.clone(),
                RoleDefault {
                    provider: value.get("provider").and_then(|provider| {
                        let kind = provider.as_str().map(str::to_string).or_else(|| {
                            provider
                                .get("kind")
                                .and_then(Json::as_str)
                                .map(str::to_string)
                        })?;
                        Some(koko_protocol::model::ProviderInstance {
                            kind,
                            instance: provider
                                .get("instance")
                                .and_then(Json::as_str)
                                .unwrap_or_default()
                                .to_string(),
                        })
                    }),
                    model: value
                        .get("model")
                        .and_then(Json::as_str)
                        .map(str::to_string),
                    effort: value
                        .get("effort")
                        .and_then(Json::as_str)
                        .map(str::to_string),
                },
            );
        }
    }
    OrchestrationView {
        max_active_children: get_u32("max_active_children", 4),
        lead_max_children: get_u32("lead_max_children", 6),
        max_depth: get_u32("max_depth", 2),
        autonomy: raw
            .get("lead_autonomy")
            .and_then(Json::as_str)
            .and_then(CoordinatorAutonomy::from_wire)
            .unwrap_or_default(),
        workspace: raw
            .get("lead_workspace")
            .and_then(Json::as_str)
            .and_then(CoordinatorWorkspace::from_wire)
            .unwrap_or_default(),
        push: json_bool(&raw, "lead_push_without_asking"),
        rotation_budget: raw
            .get("rotation_budget_tokens")
            .and_then(Json::as_u64)
            .unwrap_or(200_000),
        role_defaults,
    }
}

/// Permission mode from its wire name.
#[must_use]
pub fn parse_permission_mode(raw: &str) -> PermissionMode {
    PermissionMode::parse(raw)
}

/// Theme wire name.
#[must_use]
pub fn theme_wire(theme: ThemePreference) -> &'static str {
    match theme {
        ThemePreference::Light => "light",
        ThemePreference::Dark => "dark",
        ThemePreference::System => "system",
    }
}

/// Theme from its wire name.
#[must_use]
pub fn theme_from_wire(raw: &str) -> ThemePreference {
    match raw {
        "light" => ThemePreference::Light,
        "dark" => ThemePreference::Dark,
        _ => ThemePreference::System,
    }
}

/// Material wire name.
#[must_use]
pub fn material_wire(material: MaterialKind) -> &'static str {
    match material {
        MaterialKind::Solid => "solid",
        MaterialKind::Translucent => "translucent",
    }
}

/// Material from its wire name.
#[must_use]
pub fn material_from_wire(raw: &str) -> MaterialKind {
    match raw {
        "solid" => MaterialKind::Solid,
        _ => MaterialKind::Translucent,
    }
}

/// Density wire name.
#[must_use]
pub fn density_wire(density: TranscriptDensity) -> &'static str {
    match density {
        TranscriptDensity::All => "all",
        TranscriptDensity::HideSuccessful => "hide-successful",
        TranscriptDensity::HideAll => "hide-all",
        TranscriptDensity::Minimal => "minimal",
    }
}

/// Density from its wire name.
#[must_use]
pub fn density_from_wire(raw: &str) -> TranscriptDensity {
    match raw {
        "hide-successful" => TranscriptDensity::HideSuccessful,
        "hide-all" => TranscriptDensity::HideAll,
        "minimal" => TranscriptDensity::Minimal,
        _ => TranscriptDensity::All,
    }
}

/// Global-notes home wire name.
#[must_use]
pub fn notes_home_wire(home: GlobalNotesHome) -> &'static str {
    match home {
        GlobalNotesHome::Shared => "shared",
        GlobalNotesHome::Separate => "separate",
    }
}

/// Global-notes home from its wire name.
#[must_use]
pub fn notes_home_from_wire(raw: &str) -> GlobalNotesHome {
    match raw {
        "separate" => GlobalNotesHome::Separate,
        _ => GlobalNotesHome::Shared,
    }
}

/// Window-choice wire name.
#[must_use]
pub fn window_wire(choice: WindowChoice) -> &'static str {
    match choice {
        WindowChoice::Solid => "solid",
        WindowChoice::TranslucentSidebar => "sidebar",
        WindowChoice::FullTranslucency => "full",
    }
}

/// Window choice from its wire name.
#[must_use]
pub fn window_from_wire(raw: &str) -> WindowChoice {
    match raw {
        "solid" => WindowChoice::Solid,
        "full" => WindowChoice::FullTranslucency,
        _ => WindowChoice::TranslucentSidebar,
    }
}

/// Settings path for a background field.
#[must_use]
pub fn background_path(field: BackgroundField) -> &'static str {
    match field {
        BackgroundField::SessionIdle => "background.session_idle_minutes",
        BackgroundField::MaxIdleSessions => "background.max_idle_sessions",
        BackgroundField::TerminalIdle => "background.terminal_idle_minutes",
        BackgroundField::DaemonIdleExit => "background.daemon_idle_exit_minutes",
    }
}

/// Older threshold wire name.
#[must_use]
pub fn older_after_wire(older_after: OlderAfter) -> &'static str {
    match older_after {
        OlderAfter::Never => "never",
        OlderAfter::ThreeDays => "three_days",
        OlderAfter::ThirtyDays => "thirty_days",
        OlderAfter::SevenDays | OlderAfter::Unknown => "seven_days",
    }
}

impl Koko {
    /// Sends one generic surface call and forwards its frames.
    pub fn surface_call(&mut self, store: &mut Store, tag: &str, method: &str, params: Json) {
        if self.link.is_live() {
            let out = self.link.surface_call(tag, method, params);
            self.send_frames(store, &out.send);
        }
    }

    /// Queues a settings write the store produced.
    pub fn queue_settings_write(
        &mut self,
        store: &mut Store,
        params: Option<SettingsUpdateParams>,
    ) {
        let Some(params) = params else {
            return;
        };
        if self.settings_page.share_base.is_none() {
            self.settings_page.share_base = self
                .settings_page
                .store
                .as_ref()
                .map(|store| store.confirmed().clone());
        }
        let body = serde_json::to_value(&params).unwrap_or_else(|_| json!({}));
        self.surface_call(store, "settings.update", methods::settings::UPDATE, body);
    }

    /// Applies one settings edit by JSON path, with validation.
    pub fn settings_edit(&mut self, store: &mut Store, path: &str, value: Json) {
        if let Some(problem) = self.validate_settings_edit(path, &value) {
            self.settings_page
                .row_status
                .insert(path.to_string(), problem.to_string());
            self.announce();
            return;
        }
        self.settings_page.row_status.remove(path);
        let Some(settings_store) = self.settings_page.store.as_mut() else {
            return;
        };
        match settings_store.apply_patch(path, value) {
            Ok(params) => self.queue_settings_write(store, params),
            Err(problem) => {
                self.settings_page
                    .row_status
                    .insert(path.to_string(), problem);
            }
        }
        self.announce();
    }

    /// Validates an edit against the core validators.
    fn validate_settings_edit(&self, path: &str, value: &Json) -> Option<&'static str> {
        match path {
            "ask_deadlines.max_seconds" => value
                .as_u64()
                .is_some_and(validate_ask_deadline_max)
                .then_some(())
                .map_or(Some("Pick a wait between 1 minute and 4 hours."), |()| None),
            "orchestration.max_active_children" | "orchestration.lead_max_children" => value
                .as_u64()
                .is_some_and(|count| validate_max_children(count as u32))
                .then_some(())
                .map_or(Some("Use a number from 1 to 16."), |()| None),
            "orchestration.max_depth" => value
                .as_u64()
                .is_some_and(|depth| validate_delegation_depth(depth as u32))
                .then_some(())
                .map_or(Some("Use a number from 1 to 4."), |()| None),
            "orchestration.rotation_budget_tokens" => value
                .as_u64()
                .is_some_and(validate_rotation_budget)
                .then_some(())
                .map_or(Some("Use 0 (off) or at least 50 000 tokens."), |()| None),
            _ if path.starts_with("compaction.auto_compact_tokens.") => {
                let tokens = if value.is_null() {
                    None
                } else {
                    value.as_u64()
                };
                validate_compaction_threshold(tokens).err()
            }
            _ if path.starts_with("background.") => {
                let field = match path {
                    "background.session_idle_minutes" => BackgroundField::SessionIdle,
                    "background.max_idle_sessions" => BackgroundField::MaxIdleSessions,
                    "background.terminal_idle_minutes" => BackgroundField::TerminalIdle,
                    "background.daemon_idle_exit_minutes" => BackgroundField::DaemonIdleExit,
                    _ => return None,
                };
                value
                    .as_u64()
                    .is_some_and(|count| validate_background_value(field, count as u32))
                    .then_some(())
                    .map_or(Some("That number is too large."), |()| None)
            }
            _ => None,
        }
    }

    /// Fans changed shared fields out after a landed write.
    fn share_changed_fields(&mut self, store: &mut Store) {
        let Some(base) = self.settings_page.share_base.take() else {
            return;
        };
        if self.settings_page.network_machines.len() <= 1 {
            return;
        }
        let Some(current) = self
            .settings_page
            .store
            .as_ref()
            .map(|s| s.confirmed().clone())
        else {
            return;
        };
        let mut fields = serde_json::Map::new();
        for path in koko_core::settings_model::SHARED_FIELDS {
            let before = settings_value_at(&base, path);
            let after = settings_value_at(&current, path);
            if before != after {
                fields.insert(path.to_string(), after.unwrap_or(Json::Null));
            }
        }
        for (kind, provider) in &current.providers {
            let path = format!("providers.{kind}.model");
            let before = settings_value_at(&base, &path);
            let after = provider.model.clone().map(Json::String);
            if before != after {
                fields.insert(path, after.unwrap_or(Json::Null));
            }
        }
        if fields.is_empty() {
            return;
        }
        for path in fields.keys() {
            self.settings_page
                .share_waiting
                .insert(path.clone(), "Waiting for your other machines".to_string());
        }
        self.surface_call(
            store,
            "settings.share",
            "settings.share",
            json!({ "fields": fields }),
        );
    }

    /// Fetches everything the open tab needs.
    pub fn settings_fetch_tab(&mut self, store: &mut Store) {
        if self.settings_page.store.is_none() && !self.settings_page.loading {
            self.settings_page.loading = true;
            self.surface_call(store, "settings.get", methods::settings::GET, json!({}));
        }
        self.surface_call(
            store,
            "settings.network_view",
            "settings.network_view",
            json!({}),
        );
        match self.settings_page.tab {
            SettingsTab::General | SettingsTab::Agents | SettingsTab::Accounts => {
                self.surface_call(
                    store,
                    "settings.providers",
                    methods::providers::LIST,
                    json!({}),
                );
                self.surface_call(
                    store,
                    "settings.accounts",
                    methods::providers::ACCOUNTS_LIST,
                    json!({ "refresh": false }),
                );
                self.surface_call(
                    store,
                    "settings.harness_updates",
                    "harness_updates.list",
                    json!({}),
                );
                self.surface_call(
                    store,
                    "settings.acp.agents",
                    methods::acp::AGENTS_LIST,
                    json!({ "probe": true }),
                );
                self.surface_call(
                    store,
                    "settings.acp.registry",
                    methods::acp::REGISTRY_LIST,
                    json!({ "force_refresh": false }),
                );
                self.surface_call(store, "settings.offers", "accounts.offers", json!({}));
                self.surface_call(
                    store,
                    "settings.daemon_update.status",
                    methods::daemon_update::STATUS,
                    json!({}),
                );
            }
            SettingsTab::Integrations => {
                let project = self.settings_integrations_project();
                if !project.is_empty() {
                    self.surface_call(
                        store,
                        "settings.integrations",
                        "integrations.list",
                        json!({ "project_id": project, "provider": self.settings_page.integrations_agent }),
                    );
                }
            }
            SettingsTab::Skills => {
                self.surface_call(store, "settings.skills", "skills.inventory", json!({}));
            }
            SettingsTab::Plugins => {
                self.surface_call(store, "settings.plugins", "plugins.inventory", json!({}));
            }
            SettingsTab::Projects => {
                let project = self.settings_projects_selected();
                if !project.is_empty() {
                    self.surface_call(
                        store,
                        "settings.worktrees",
                        "cleanup.worktrees",
                        json!({ "project_id": project }),
                    );
                }
            }
            SettingsTab::Computer => {
                self.surface_call(store, "settings.computer", "computer.status", json!({}));
                self.surface_call(
                    store,
                    "settings.computer.notes",
                    "computer.notes.list",
                    json!({}),
                );
            }
            SettingsTab::Machines => {
                self.surface_call(
                    store,
                    "settings.network.status",
                    methods::network::STATUS,
                    json!({}),
                );
                self.surface_call(
                    store,
                    "settings.machines.info",
                    methods::machines::INFO,
                    json!({}),
                );
            }
            SettingsTab::Devices => {
                self.surface_call(
                    store,
                    "settings.tokens",
                    methods::access::TOKENS_LIST,
                    json!({}),
                );
                self.surface_call(store, "settings.exposure", "access.exposure.get", json!({}));
            }
            SettingsTab::Background => {
                self.surface_call(store, "settings.activity", "daemon.activity", json!({}));
            }
            SettingsTab::Storage => {
                self.settings_page.storage_phase = StoragePhase::Loading;
                self.surface_call(
                    store,
                    "settings.storage.stats",
                    methods::storage::STATS,
                    json!({}),
                );
            }
            SettingsTab::About => {
                self.surface_call(
                    store,
                    "settings.daemon.info",
                    methods::daemon::INFO,
                    json!({}),
                );
                self.surface_call(
                    store,
                    "settings.daemon_update.status",
                    methods::daemon_update::STATUS,
                    json!({}),
                );
            }
            SettingsTab::Appearance | SettingsTab::Notifications => {}
        }
    }

    /// The integrations project pick (first project by default).
    fn settings_integrations_project(&mut self) -> String {
        if self.settings_page.integrations_project.is_empty()
            && let Some(project) = self.projects.first()
        {
            self.settings_page.integrations_project = project.id.clone();
        }
        self.settings_page.integrations_project.clone()
    }

    /// The projects-tab project pick (first project by default).
    fn settings_projects_selected(&mut self) -> String {
        if self.settings_page.projects_selected.is_empty()
            && let Some(project) = self.projects.first()
        {
            self.settings_page.projects_selected = project.id.clone();
        }
        self.settings_page.projects_selected.clone()
    }

    /// Opens the settings page (deep link: tab + section anchor).
    pub fn settings_open(&mut self, store: &mut Store, tab_id: &str, section: &str) {
        self.settings_page.open = true;
        if let Some(tab) = SettingsTab::from_id(tab_id) {
            self.settings_page.tab = tab;
        }
        self.settings_page.anchor = section.to_string();
        self.settings_fetch_tab(store);
        self.announce();
    }

    /// Folds a `settings.changed` notification.
    pub fn settings_changed_event(&mut self, settings: &Json) {
        if let Ok(document) = serde_json::from_value::<Settings>(settings.clone()) {
            match self.settings_page.store.as_mut() {
                Some(store) => store.settings_changed(document),
                None => self.settings_page.store = Some(SettingsStore::new(document)),
            }
            self.settings_page.loading = false;
            self.settings_page.read_problem.clear();
            self.announce();
        }
    }

    /// Folds a surface-call result for settings tags.
    pub fn settings_surface_event(&mut self, store: &mut Store, tag: &str, result: &Json) {
        match tag {
            "settings.get" => {
                self.settings_page.loading = false;
                match serde_json::from_value::<Settings>(result.clone()) {
                    Ok(document) => {
                        self.settings_page.store = Some(SettingsStore::new(document));
                        self.settings_page.read_problem.clear();
                    }
                    Err(_) => {
                        self.settings_page.read_problem =
                            "Koko sent settings this build could not read.".to_string();
                    }
                }
            }
            "settings.update" => {
                if let Ok(saved) = serde_json::from_value::<Settings>(result.clone()) {
                    let next = self
                        .settings_page
                        .store
                        .as_mut()
                        .and_then(|store| store.write_succeeded(saved));
                    if next.is_none() {
                        self.share_changed_fields(store);
                    }
                    self.queue_settings_write(store, next);
                }
            }
            "settings.share" => {
                self.settings_page.share_waiting.clear();
                self.surface_call(
                    store,
                    "settings.network_view",
                    "settings.network_view",
                    json!({}),
                );
            }
            "settings.network_view" => self.settings_apply_network_view(result),
            "settings.providers" => {
                if let Ok(list) = serde_json::from_value::<
                    koko_protocol::composer::ProvidersListResult,
                >(result.clone())
                {
                    self.settings_page.providers = list.providers;
                    self.settings_page.providers_loaded = true;
                }
                if let Some(map) = result
                    .get("coordinator_mcp_servers")
                    .and_then(Json::as_object)
                {
                    self.settings_page.coordinator_mcp = map
                        .iter()
                        .map(|(kind, servers)| {
                            (
                                kind.clone(),
                                servers
                                    .as_array()
                                    .map(|list| {
                                        list.iter()
                                            .filter_map(|s| s.as_str().map(str::to_string))
                                            .collect()
                                    })
                                    .unwrap_or_default(),
                            )
                        })
                        .collect();
                }
            }
            "settings.accounts" => {
                if let Ok(list) = serde_json::from_value::<
                    koko_protocol::composer::AccountsListResult,
                >(result.clone())
                {
                    self.settings_page.accounts = list.accounts;
                    self.settings_page.accounts_loaded = true;
                    self.settings_page.accounts_problem.clear();
                    if self.settings_page.selected_account.is_empty()
                        && let Some(first) = self.settings_page.accounts.first()
                    {
                        self.settings_page.selected_account =
                            format!("{}:{}", first.provider.kind, first.provider.instance);
                    }
                }
            }
            "settings.harness_updates" => {
                if let Some(list) = result.get("updates").and_then(Json::as_array) {
                    for entry in list {
                        let kind = json_str(entry, "kind");
                        if !kind.is_empty() {
                            self.settings_page
                                .harness_updates
                                .insert(kind, entry.clone());
                        }
                    }
                }
            }
            "settings.harness_run" => {
                let kind = json_str(result, "kind");
                self.settings_page.harness_busy.retain(|busy| busy != &kind);
                self.surface_call(
                    store,
                    "settings.harness_updates",
                    "harness_updates.list",
                    json!({}),
                );
                self.surface_call(
                    store,
                    "settings.providers",
                    methods::providers::LIST,
                    json!({}),
                );
            }
            "settings.acp.agents" => {
                if let Ok(list) = serde_json::from_value::<AcpAgentsListResult>(result.clone()) {
                    self.settings_page.acp_agents = list.agents;
                    self.settings_page.acp_loaded = true;
                    self.settings_page.acp_problem.clear();
                }
            }
            "settings.acp.registry" => {
                if let Ok(list) = serde_json::from_value::<AcpRegistryResult>(result.clone()) {
                    self.settings_page.acp_registry = list.agents;
                    self.settings_page.acp_registry_loaded = true;
                }
                if let Some(problem) = result.get("problem").and_then(Json::as_str) {
                    self.settings_page.acp_problem = problem.to_string();
                }
            }
            "settings.acp.changed" => {
                self.settings_page.acp_install_confirm.clear();
                self.settings_page.acp_remove_confirm.clear();
                self.settings_page.acp_panel.clear();
                self.surface_call(
                    store,
                    "settings.acp.agents",
                    methods::acp::AGENTS_LIST,
                    json!({ "probe": true }),
                );
                self.surface_call(
                    store,
                    "settings.accounts",
                    methods::providers::ACCOUNTS_LIST,
                    json!({ "refresh": false }),
                );
            }
            "settings.accounts.changed" => {
                self.settings_page.remove_account.clear();
                self.settings_page.sign_out_account.clear();
                self.surface_call(
                    store,
                    "settings.accounts",
                    methods::providers::ACCOUNTS_LIST,
                    json!({ "refresh": true }),
                );
            }
            "settings.account.usage" => {
                let kind = json_str(result, "kind");
                let instance = json_str(result, "instance");
                let percent = result
                    .get("percent_left")
                    .and_then(Json::as_f64)
                    .unwrap_or(-1.0);
                if !kind.is_empty() {
                    self.settings_page
                        .account_usage
                        .insert(format!("{kind}:{instance}"), percent);
                }
            }
            "settings.login" => self.settings_apply_login(store, result),
            "settings.pairing.create" => {
                self.settings_page.pairing.creating = false;
                if let Ok(created) = serde_json::from_value::<PairingCreateResult>(result.clone()) {
                    self.settings_page.pairing.code = created.code;
                    self.settings_page.pairing.expires_at = created.expires_at;
                    self.settings_page.pairing.endpoints = created.endpoints;
                    self.settings_page.pairing.problem.clear();
                    if self.settings_page.pairing.address.is_empty()
                        && let Some(first) = self.settings_page.pairing.endpoints.first()
                    {
                        self.settings_page.pairing.address = first.clone();
                    }
                }
            }
            "settings.tokens" => {
                if let Ok(list) = serde_json::from_value::<AccessTokensResult>(result.clone()) {
                    self.settings_page.tokens = list.tokens;
                    self.settings_page.tokens_loaded = true;
                }
            }
            "settings.tokens.changed" => {
                self.surface_call(
                    store,
                    "settings.tokens",
                    methods::access::TOKENS_LIST,
                    json!({}),
                );
            }
            "settings.exposure" => {
                self.settings_page.exposure = Some(result.clone());
                self.settings_page.exposure_problem.clear();
            }
            "settings.storage.stats" => {
                if let Ok(stats) = serde_json::from_value::<StorageStats>(result.clone()) {
                    let moving = json_bool(result, "moving_images");
                    self.settings_page.storage = Some(stats);
                    self.settings_page.storage_phase = if moving {
                        StoragePhase::Moving
                    } else if self.settings_page.storage_phase == StoragePhase::Done {
                        StoragePhase::Done
                    } else {
                        StoragePhase::Ready
                    };
                }
            }
            "settings.storage.reclaim" => {
                self.settings_page.freed_bytes = json_u64(result, "freed_bytes");
                self.settings_page.storage_phase = StoragePhase::Done;
                self.surface_call(
                    store,
                    "settings.storage.stats",
                    methods::storage::STATS,
                    json!({}),
                );
            }
            "settings.daemon_update.status" | "settings.daemon_update.check" => {
                self.settings_page.daemon_update_busy = false;
                if let Ok(status) = serde_json::from_value::<DaemonUpdateStatus>(result.clone()) {
                    self.settings_page.daemon_update = Some(status);
                    self.settings_page.daemon_update_problem.clear();
                }
            }
            "settings.daemon_update.run" => {
                self.settings_page.daemon_update_busy = false;
                self.surface_call(
                    store,
                    "settings.daemon_update.status",
                    methods::daemon_update::STATUS,
                    json!({}),
                );
            }
            "settings.daemon.info" => {
                self.settings_page.daemon_info = Some(result.clone());
            }
            "settings.activity" => {
                self.settings_page.activity = Some(result.clone());
            }
            "settings.network.status" | "settings.network.changed" => {
                self.settings_page.network_status = Some(result.clone());
                self.settings_page.machines_problem.clear();
                self.settings_page.machine_code.clear();
            }
            "settings.network.code" => {
                self.settings_page.machine_code = json_str(result, "code");
                self.settings_page.machine_code_endpoints = result
                    .get("endpoints")
                    .and_then(Json::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(|e| e.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
            }
            "settings.network.doctor" => {
                self.settings_page.doctor_busy = false;
                self.settings_page.doctor_results = result
                    .get("checks")
                    .and_then(Json::as_array)
                    .cloned()
                    .unwrap_or_default();
            }
            "settings.integrations" => {
                self.settings_page.integrations = result
                    .get("integrations")
                    .and_then(Json::as_array)
                    .cloned()
                    .unwrap_or_default();
                self.settings_page.integrations_loaded = true;
                self.settings_page.integrations_problem.clear();
            }
            "settings.integrations.changed" => {
                self.settings_page.integrations_busy.clear();
                self.settings_fetch_tab(store);
            }
            "settings.skills" => {
                self.settings_page.skills = Some(result.clone());
                self.settings_page.skills_problem.clear();
            }
            "settings.plugins" => {
                self.settings_page.plugins = Some(result.clone());
                self.settings_page.plugins_problem.clear();
            }
            "settings.worktrees" => {
                self.settings_page.worktrees = result
                    .get("worktrees")
                    .and_then(Json::as_array)
                    .cloned()
                    .unwrap_or_default();
                self.settings_page.worktrees_loaded = true;
                self.settings_page.worktrees_problem.clear();
            }
            "settings.worktree.usage" => {
                let folder = json_str(result, "path");
                let line = worktree_usage_line(result);
                if !folder.is_empty() {
                    self.settings_page.worktree_usage.insert(folder, line);
                }
            }
            "settings.worktree.clean" => {
                let folder = json_str(result, "path");
                let line = worktree_clean_line(result);
                if !folder.is_empty() {
                    self.settings_page.worktree_clean.insert(folder, line);
                }
                self.settings_fetch_tab(store);
            }
            "settings.computer" => {
                self.settings_page.computer = Some(result.clone());
                self.settings_page.computer_problem.clear();
            }
            "settings.computer.notes" => {
                self.settings_page.computer_notes = result
                    .get("notes")
                    .and_then(Json::as_array)
                    .cloned()
                    .unwrap_or_default();
            }
            "settings.computer.changed" => {
                self.surface_call(store, "settings.computer", "computer.status", json!({}));
                self.surface_call(
                    store,
                    "settings.computer.notes",
                    "computer.notes.list",
                    json!({}),
                );
            }
            "settings.offers" => {
                self.settings_apply_offers(result);
            }
            _ => {}
        }
        self.announce();
    }

    /// Folds a surface-call failure for settings tags.
    pub fn settings_surface_failed(&mut self, store: &mut Store, tag: &str, message: &str) {
        match tag {
            "settings.get" => {
                self.settings_page.loading = false;
                self.settings_page.read_problem = READ_FAILED_LINE.to_string();
                if let Some(store) = self.settings_page.store.as_mut() {
                    store.read_failed(message);
                }
            }
            "settings.update" => {
                if let Some(settings_store) = self.settings_page.store.as_mut() {
                    settings_store.write_failed();
                    if let Some((title, detail)) = settings_store.take_toast() {
                        self.settings_page.toast("settings-save", title, detail);
                    }
                }
                self.settings_page.share_base = None;
                self.onboarding_permission_write_failed(store);
            }
            "settings.accounts" => {
                self.settings_page.accounts_problem = message.to_string();
            }
            "settings.acp.agents" | "settings.acp.registry" | "settings.acp.changed" => {
                self.settings_page.acp_problem = message.to_string();
            }
            "settings.pairing.create" => {
                self.settings_page.pairing.creating = false;
                self.settings_page.pairing.problem = message.to_string();
            }
            "settings.exposure" => {
                self.settings_page.exposure_problem = message.to_string();
            }
            "settings.storage.stats" => {
                self.settings_page.storage_phase = StoragePhase::Failed;
            }
            "settings.storage.reclaim" => {
                self.settings_page.storage_phase = StoragePhase::Failed;
            }
            "settings.daemon_update.status"
            | "settings.daemon_update.check"
            | "settings.daemon_update.run" => {
                self.settings_page.daemon_update_busy = false;
                self.settings_page.daemon_update_problem = message.to_string();
            }
            "settings.network.status" | "settings.network.changed" | "settings.network.doctor" => {
                self.settings_page.doctor_busy = false;
                self.settings_page.machines_problem = message.to_string();
            }
            "settings.integrations" | "settings.integrations.changed" => {
                self.settings_page.integrations_busy.clear();
                self.settings_page.integrations_problem = message.to_string();
            }
            "settings.skills" => self.settings_page.skills_problem = message.to_string(),
            "settings.plugins" => self.settings_page.plugins_problem = message.to_string(),
            "settings.worktrees" => {
                self.settings_page.worktrees_loaded = true;
                self.settings_page.worktrees_problem =
                    "Koko couldn\u{2019}t list this project\u{2019}s worktrees".to_string();
            }
            "settings.computer" | "settings.computer.notes" | "settings.computer.changed" => {
                self.settings_page.computer_problem = message.to_string();
            }
            "settings.login" => {
                self.settings_page.add_account.problem = message.to_string();
                self.settings_page.add_account.phase = "failed".to_string();
            }
            "settings.harness_run" => {
                self.settings_page.harness_busy.clear();
                self.settings_page.toast(
                    "harness-update",
                    "Couldn\u{2019}t update the agent.",
                    message,
                );
            }
            _ => {}
        }
        self.announce();
    }

    /// Applies a `settings.network_view` result.
    fn settings_apply_network_view(&mut self, result: &Json) {
        let machines: Vec<(String, String, bool, String)> = result
            .get("machines")
            .and_then(Json::as_array)
            .map(|list| {
                list.iter()
                    .map(|machine| {
                        (
                            json_str(machine, "id"),
                            json_str(machine, "name"),
                            json_bool(machine, "is_self"),
                            json_str(machine, "state"),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let name_of = |id: &str| -> String {
            machines
                .iter()
                .find(|(machine_id, _, _, _)| machine_id == id)
                .map_or_else(|| id.to_string(), |(_, name, _, _)| name.clone())
        };
        let is_self = |id: &str| -> bool {
            machines
                .iter()
                .find(|(machine_id, _, _, _)| machine_id == id)
                .is_some_and(|(_, _, self_flag, _)| *self_flag)
        };
        self.settings_page.network_fields = result
            .get("fields")
            .and_then(Json::as_array)
            .map(|list| {
                list.iter()
                    .map(|field| NetworkField {
                        path: json_str(field, "path"),
                        values: field
                            .get("values")
                            .and_then(Json::as_array)
                            .map(|values| {
                                values
                                    .iter()
                                    .map(|entry| {
                                        let machine_id = json_str(entry, "machine_id");
                                        NetworkFieldValue {
                                            machine_name: name_of(&machine_id),
                                            is_self: is_self(&machine_id),
                                            machine_id,
                                            value: entry.get("value").cloned(),
                                        }
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                        pending_machines: field
                            .get("pending")
                            .and_then(Json::as_array)
                            .map(|pending| {
                                pending
                                    .iter()
                                    .filter_map(|p| p.as_str().map(name_of))
                                    .collect()
                            })
                            .unwrap_or_default(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.settings_page.network_machines = machines;
        self.settings_page.network_loaded = true;
    }

    /// Applies an `accounts.offers` result (lender summary only;
    /// offer rows render from the raw payload in the builder).
    fn settings_apply_offers(&mut self, result: &Json) {
        self.settings_page
            .row_status
            .insert("accounts.offers".to_string(), result.to_string());
    }

    /// Applies an account-login progress payload.
    fn settings_apply_login(&mut self, store: &mut Store, result: &Json) {
        let add = &mut self.settings_page.add_account;
        add.login_id = json_str(result, "id");
        add.phase = json_str(result, "phase");
        add.url = json_str(result, "url");
        add.user_code = json_str(result, "user_code");
        if let Some(instance) = result.get("instance").and_then(Json::as_str) {
            add.instance = instance.to_string();
        }
        if let Some(error) = result
            .get("error")
            .and_then(Json::as_str)
            .filter(|error| !error.is_empty())
        {
            add.problem = error.to_string();
        }
        if add.phase == "signed_in" {
            if add.name.is_empty() {
                add.name = json_str(result, "suggested_name");
            }
            self.surface_call(
                store,
                "settings.accounts",
                methods::providers::ACCOUNTS_LIST,
                json!({ "refresh": true }),
            );
        }
    }
}

/// Bytes for one storage category (from categories or extras).
#[must_use]
pub fn storage_category(stats: &StorageStats, id: &str) -> u64 {
    if let Some(bytes) = stats
        .categories
        .iter()
        .find(|entry| entry.get("id").and_then(Json::as_str) == Some(id))
        .and_then(|entry| entry.get("bytes"))
        .and_then(Json::as_u64)
    {
        return bytes;
    }
    let key = format!("{id}_bytes");
    stats.extra.get(&key).and_then(Json::as_u64).unwrap_or(0)
}

/// Worktree usage line from a `cleanup.worktree.usage` result.
#[must_use]
pub fn worktree_usage_line(result: &Json) -> String {
    if json_bool(result, "measuring") {
        return "Measuring\u{2026}".to_string();
    }
    match result.get("bytes").and_then(Json::as_u64) {
        Some(bytes) => {
            let build = json_u64(result, "build_bytes");
            if build > 0 {
                format!(
                    "{} \u{b7} {} build output",
                    format_bytes(bytes),
                    format_bytes(build)
                )
            } else {
                format_bytes(bytes)
            }
        }
        None => "Size unknown".to_string(),
    }
}

/// Worktree clean result line from a `cleanup.worktree.clean` result.
#[must_use]
pub fn worktree_clean_line(result: &Json) -> String {
    let freed = json_u64(result, "freed_bytes");
    let mut lines = Vec::new();
    if freed > 0 {
        lines.push(format!("Freed {}.", format_bytes(freed)));
    } else if json_bool(result, "removed") {
        lines.push(
            "Removed, but the disk gained no space: other links still hold the files.".to_string(),
        );
    } else {
        lines.push("Nothing to remove.".to_string());
    }
    if let Some(kept) = result.get("kept").and_then(Json::as_array) {
        for entry in kept {
            lines.push(format!(
                "Kept {}: {}.",
                json_str(entry, "path"),
                json_str(entry, "reason")
            ));
        }
    }
    lines.join("\n")
}

/// `{onThisComputer}` copy substitution.
#[must_use]
pub fn on_this_computer(ctx: &SettingsCtx) -> String {
    if ctx.local_daemon {
        "on this computer".to_string()
    } else if ctx.machine_name.is_empty() {
        "on the connected computer".to_string()
    } else {
        format!("on {}", ctx.machine_name)
    }
}

fn provider_label(ctx: &SettingsCtx, kind: &str) -> String {
    ctx.providers
        .iter()
        .find(|provider| provider.kind == kind)
        .map_or_else(
            || kind.to_string(),
            |provider| provider.display_name.clone(),
        )
}

fn permission_options() -> Vec<SettingsOption> {
    [
        PermissionMode::Supervised,
        PermissionMode::AcceptEdits,
        PermissionMode::Auto,
        PermissionMode::FullAccess,
    ]
    .iter()
    .map(|mode| SettingsOption {
        value: mode.as_str().to_string(),
        label: permission_mode_name(*mode).to_string(),
        detail: settings_permission_hint(*mode).to_string(),
        disabled: false,
    })
    .collect()
}

/// Settings-tab permission hints (verbatim; the core onboarding
/// hints differ slightly and stay with onboarding).
#[must_use]
pub fn settings_permission_hint(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Supervised => "Asks before every edit, command, and network call.",
        PermissionMode::AcceptEdits => {
            "Edits files freely. Asks before commands and network calls."
        }
        PermissionMode::Auto => "The agent decides and only asks when unsure.",
        PermissionMode::FullAccess => "Never asks. Use in a sandbox or a worktree.",
        PermissionMode::Unknown => "",
    }
}

fn switch_row(
    id: &str,
    test_id: &str,
    title: &str,
    description: &str,
    path: &str,
    on: bool,
) -> SettingsRow {
    let mut row = SettingsRow::new(id, test_id, title, "switch")
        .desc(description)
        .at_path(path);
    row.flag = on;
    row
}

fn select_row(
    id: &str,
    test_id: &str,
    title: &str,
    description: &str,
    path: &str,
    value: &str,
    options: Vec<SettingsOption>,
) -> SettingsRow {
    let mut row = SettingsRow::new(id, test_id, title, "select")
        .desc(description)
        .at_path(path);
    row.value = value.to_string();
    row.options = options;
    row
}

fn note_row(id: &str, title: &str, description: &str) -> SettingsRow {
    SettingsRow::new(id, "", title, "note").desc(description)
}

fn button_row(
    id: &str,
    test_id: &str,
    title: &str,
    description: &str,
    label: &str,
    action: &str,
    arg: &str,
) -> SettingsRow {
    let mut row = SettingsRow::new(id, test_id, title, "button")
        .desc(description)
        .fires(action, arg);
    row.value = label.to_string();
    row
}

impl SettingsUi {
    /// The rail tab rows (search-filtered).
    #[must_use]
    pub fn tabs(&self) -> Vec<SettingsTabRow> {
        let visible = search_settings(&self.search);
        let mut last_group = "";
        SETTINGS_TABS
            .iter()
            .filter(|info| visible.contains(&info.tab))
            .map(|info| {
                // The group heading rides only the group's first tab.
                let group = info.group.label();
                let heading = if group == last_group { "" } else { group };
                last_group = group;
                SettingsTabRow {
                    id: info.id.to_string(),
                    title: info.title.to_string(),
                    subtitle: info.subtitle.unwrap_or_default().to_string(),
                    group: heading.to_string(),
                    selected: info.tab == self.tab,
                    header_action: info.tab.header_action().unwrap_or_default().to_string(),
                    icon: tab_icon(info.id).to_string(),
                }
            })
            .collect()
    }

    /// The page state view.
    #[must_use]
    pub fn state_view(&self, ctx: &SettingsCtx) -> SettingsStateView {
        let info = self.tab.info();
        let loading = self.store.is_none() && self.read_problem.is_empty();
        let subtitle = info
            .subtitle
            .unwrap_or_default()
            .replace("{onThisComputer}", &on_this_computer(ctx));
        let elevated_blocked = matches!(self.pairing.role.as_str(), "operator" | "admin")
            && !self.pairing.allow_elevated;
        SettingsStateView {
            open: self.open,
            tab_id: self.tab.info().id.to_string(),
            title: info.title.to_string(),
            subtitle,
            header_action: self.tab.header_action().unwrap_or_default().to_string(),
            back_label: BACK_LABEL.to_string(),
            search: self.search.clone(),
            search_placeholder: SEARCH_PLACEHOLDER.to_string(),
            no_match: if search_settings(&self.search).is_empty() {
                no_match_text(&self.search)
            } else {
                String::new()
            },
            clear_search_label: koko_core::settings_model::CLEAR_SEARCH_LABEL.to_string(),
            loading,
            problem: if self.store.is_none() {
                self.read_problem.clone()
            } else {
                String::new()
            },
            retry_label: READ_RETRY_LABEL.to_string(),
            write_in_flight: self
                .store
                .as_ref()
                .is_some_and(SettingsStore::write_in_flight),
            anchor: self.anchor.clone(),
            env_name: ctx.machine_name.clone(),
            env_connected: ctx.connected,
            appearance_problem: ctx.privacy.display(&self.appearance_problem),
            add_account_open: self.add_account.open,
            pairing_open: self.pairing.open,
            pairing_code: ctx.privacy.display_secret(&self.pairing.code),
            pairing_expiry_hint: self.pairing_expiry_hint(),
            pairing_address: self.pairing.address.clone(),
            pairing_role: self.pairing.role.clone(),
            pairing_elevated: self.pairing.allow_elevated,
            pairing_create_disabled: elevated_blocked || self.pairing.creating,
            pairing_problem: ctx.privacy.display(&self.pairing.problem),
            remove_account_open: !self.remove_account.is_empty()
                || !self.sign_out_account.is_empty(),
            acp_install_confirm: self.acp_install_confirm.clone(),
            acp_remove_confirm: self.acp_remove_confirm.clone(),
            add_account_kind: self.add_account.kind.clone(),
            add_account_providers: ctx
                .providers
                .iter()
                .map(|provider| provider.kind.clone())
                .collect(),
            add_account_name: self.add_account.name.clone(),
            add_account_folder: self.add_account.folder.clone(),
            add_account_advanced: self.add_account.advanced,
            add_account_mode: self.add_account.mode.clone(),
            add_account_phase: self.add_account.phase.clone(),
            add_account_url: self.add_account.url.clone(),
            add_account_user_code: ctx.privacy.display_secret(&self.add_account.user_code),
            add_account_paste_code: self.add_account.paste_code.clone(),
            add_account_problem: ctx.privacy.display(&self.add_account.problem),
            add_account_make_default: self.add_account.make_default,
            remove_account_sign_out: !self.sign_out_account.is_empty(),
        }
    }

    /// Pairing expiry hint line.
    #[must_use]
    pub fn pairing_expiry_hint(&self) -> String {
        if self.pairing.code.is_empty() {
            return String::new();
        }
        if self.pairing.expires_at.is_empty() {
            "Use once before it expires".to_string()
        } else {
            format!("Use once before {}", self.pairing.expires_at)
        }
    }

    /// Sections for the open tab.
    #[must_use]
    pub fn sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        if self.store.is_none() {
            return self.loading_sections();
        }
        let mut sections = match self.tab {
            SettingsTab::General => self.general_sections(ctx),
            SettingsTab::Appearance => self.appearance_sections(ctx),
            SettingsTab::Notifications => self.notifications_sections(),
            SettingsTab::Agents => self.agents_sections(ctx),
            SettingsTab::Accounts => self.accounts_sections(ctx),
            SettingsTab::Integrations => self.integrations_sections(ctx),
            SettingsTab::Skills => self.skills_sections(),
            SettingsTab::Plugins => self.plugins_sections(),
            SettingsTab::Projects => self.projects_sections(ctx),
            SettingsTab::Computer => self.computer_sections(ctx),
            SettingsTab::Machines => self.machines_sections(ctx),
            SettingsTab::Devices => self.devices_sections(ctx),
            SettingsTab::Background => self.background_sections(),
            SettingsTab::Storage => self.storage_sections(ctx),
            SettingsTab::About => self.about_sections(ctx),
        };
        for section in &mut sections {
            for row in &mut section.rows {
                // Select-like rows display the chosen option's label.
                row.value_label = row
                    .options
                    .iter()
                    .find(|option| option.value == row.value)
                    .map_or_else(|| row.value.clone(), |option| option.label.clone());
                self.apply_mixed(row);
                // The shared mark only shows with a multi-machine
                // view (a field reported by more than one machine).
                let multi_machine = self
                    .network_fields
                    .iter()
                    .any(|field| field.values.len() > 1);
                if !row.mixed && !multi_machine {
                    row.shared_path.clear();
                }
                if let Some(status) = self.row_status.get(&row.path)
                    && row.status.is_empty()
                    && !row.path.is_empty()
                {
                    row.status = status.clone();
                }
            }
        }
        sections
    }

    fn loading_sections(&self) -> Vec<SettingsSection> {
        if self.read_problem.is_empty() {
            vec![SettingsSection::new(
                "loading",
                "",
                vec![note_row("loading", READING_LINE, "")],
            )]
        } else {
            let mut retry = button_row(
                "settings-retry",
                "settings-retry",
                &self.read_problem.clone(),
                "",
                READ_RETRY_LABEL,
                "settingsRetry",
                "",
            );
            retry.test_id = "settings-problem".to_string();
            vec![SettingsSection::new("problem", "", vec![retry])]
        }
    }

    fn general_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let doc = self.doc();
        let mut agent_options: Vec<SettingsOption> = ctx
            .providers
            .iter()
            .map(|provider| SettingsOption {
                value: provider.kind.clone(),
                label: provider.display_name.clone(),
                detail: String::new(),
                disabled: !provider.available,
            })
            .collect();
        if !agent_options
            .iter()
            .any(|option| option.value == doc.default_provider)
        {
            agent_options.push(SettingsOption::new(
                &doc.default_provider,
                &provider_label(ctx, &doc.default_provider),
            ));
        }
        let mut default_agent = select_row(
            "default-agent",
            "settings-default-agent",
            "Default agent",
            "Used when you start a thread from a project.",
            "default_provider",
            &doc.default_provider,
            agent_options,
        );
        if ctx.providers.is_empty() {
            default_agent.status = "Looking for agents\u{2026}".to_string();
        }
        let mode = doc.default_permission_mode;
        let mut permissions = select_row(
            "permissions",
            "settings-permissions",
            "Default permissions",
            settings_permission_hint(mode),
            "default_permission_mode",
            mode.as_str(),
            permission_options(),
        );
        if mode == PermissionMode::FullAccess {
            permissions.status = "Never asks. Use in a sandbox or a worktree.".to_string();
        }
        let older_options = OLDER_CHOICES
            .iter()
            .map(|choice| {
                SettingsOption::new(older_after_wire(*choice), older_after_label(*choice))
            })
            .collect();
        let mut files_rows = Vec::new();
        let editor_description = if ctx.editors.is_empty() {
            "No code editor was found in Applications. Install one to open files from their tabs."
                .to_string()
        } else {
            "The editor File actions \u{203a} Open in and \u{2318}\u{21e7}O use. Picking another editor there makes it the default.".to_string()
        };
        let mut editor = SettingsRow::new(
            "file-editor",
            "settings-file-editor",
            "Open files in",
            "select",
        )
        .desc(&editor_description)
        .fires("settingsLocal", "fileEditor");
        editor.value = self.prefs.file_editor.clone().unwrap_or_default();
        editor.options = ctx
            .editors
            .iter()
            .map(|name| SettingsOption::new(name, name))
            .collect();
        editor.disabled = ctx.editors.is_empty();
        files_rows.push(editor);
        let mut wrap = SettingsRow::new("file-wrap", "settings-file-wrap", "Wrap lines", "switch")
            .desc("Long lines in file tabs wrap at the tab\u{2019}s width. Off, they scroll sideways.")
            .fires("settingsLocal", "fileWrap");
        wrap.flag = self.prefs.file_wrap;
        files_rows.push(wrap);

        let mut preview_rows = Vec::new();
        let folders = preview_folders(&doc);
        if folders.is_empty() {
            preview_rows.push(note_row(
                "preview-empty",
                "Allowed folders",
                "None yet. Koko asks the first time a page outside your projects opens in Preview.",
            ));
        } else {
            for (index, folder) in folders.iter().enumerate() {
                let mut row = SettingsRow::new(
                    &format!("preview-folder-{index}"),
                    &format!("preview-folder-{index}"),
                    folder,
                    "folder",
                )
                .fires("settingsPreviewRemove", &index.to_string());
                row.value = "Remove".to_string();
                row.mono = true;
                preview_rows.push(row);
            }
        }

        let mut notes = SettingsRow::new("global-notes", "settings-global-notes", "Global notes", "select")
            .desc(&format!(
                "Notes that belong to no project. Shared keeps one set {} for every environment window. Switching never moves or deletes a note.",
                on_this_computer(ctx)
            ))
            .fires("settingsLocal", "globalNotes");
        notes.value = notes_home_wire(self.prefs.global_notes_home).to_string();
        notes.options = vec![
            SettingsOption::new("shared", "Shared across environments"),
            SettingsOption::new("separate", "Separate per environment"),
        ];

        let mut ask_close = SettingsRow::new(
            "close-confirmation",
            "settings-close-confirmation",
            "Ask before closing while threads work",
            "switch",
        )
        .desc("Agents keep going after the window closes. The prompt lists them and offers to stop them.")
        .fires("settingsLocal", "askBeforeClose");
        ask_close.flag = self.prefs.ask_before_close;

        vec![
            SettingsSection::new(
                "new-threads",
                "New threads",
                vec![
                    default_agent,
                    permissions,
                    switch_row(
                        "worktrees",
                        "settings-worktrees",
                        "Use a worktree for new threads",
                        "Each thread gets its own branch and folder. Projects can override this.",
                        "worktrees_default",
                        doc.worktrees_default,
                    ),
                ],
            ),
            SettingsSection::new(
                "worktrees",
                "Worktrees",
                vec![switch_row(
                    "cleanup",
                    "settings-cleanup",
                    "Remove eligible archived worktrees",
                    "Automatically remove clean, merged worktrees after archiving. Keeps branches and conversation history; continuing restores the folder.",
                    "automatic_worktree_cleanup",
                    doc.automatic_worktree_cleanup,
                )],
            ),
            SettingsSection::new(
                "threads",
                "Threads",
                vec![
                    switch_row(
                        "titles",
                        "settings-titles",
                        "Generate thread titles",
                        "Names the thread from its first message using the agent.",
                        "generate_titles",
                        doc.generate_titles,
                    ),
                    select_row(
                        "older-after",
                        "settings-older-after",
                        "Move inactive threads to Older",
                        "Threads without a new turn move to the Older group at the bottom of their project. Nothing is archived.",
                        "older_after",
                        older_after_wire(doc.older_after),
                        older_options,
                    ),
                    switch_row(
                        "tell-agents",
                        "settings-tell-agents",
                        "Tell agents about Koko",
                        "Adds a short guide to new agent sessions: how to show images, link notes and tasks, and reach other threads.",
                        "tell_agents_about_koko",
                        doc.tell_agents_about_koko,
                    ),
                    ask_close,
                ],
            ),
            SettingsSection::new("files", "Files", files_rows),
            SettingsSection::new("notes", "Notes", vec![notes]),
            SettingsSection::new("preview", "Preview", preview_rows),
        ]
    }

    fn appearance_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let prefs = &self.prefs;
        let mut theme = SettingsRow::new("theme", "", "Theme", "cards")
            .desc("System follows your device\u{2019}s light and dark appearance.")
            .fires("settingsLocal", "theme");
        theme.value = theme_wire(prefs.theme).to_string();
        theme.options = vec![
            SettingsOption::new("light", "Light"),
            SettingsOption::new("dark", "Dark"),
            SettingsOption::new("system", "System"),
        ];
        theme.test_id = format!("settings-theme-{}", theme_wire(prefs.theme));

        let zoom_index = nearest_zoom_index(prefs.ui_zoom);
        let mut zoom = SettingsRow::new("ui-zoom", "settings-ui-zoom", "Interface size", "slider")
            .desc(&format!(
                "Scales text and controls in every Koko window {}.",
                on_this_computer(ctx)
            ))
            .fires("settingsLocal", "zoom");
        zoom.number = prefs.ui_zoom;
        zoom.min = ZOOM_STEPS[0];
        zoom.max = ZOOM_STEPS[ZOOM_STEPS.len() - 1];
        zoom.step = 0.05;
        zoom.value = zoom_label(prefs.ui_zoom);
        if zoom_index + 1 < ZOOM_STEPS.len()
            && !zoom_step_fits(ZOOM_STEPS[zoom_index + 1], 1200.0, 1200.0)
        {
            zoom.description = format!("{}\n{}", zoom.description, ZOOM_FIT_LINE);
        }
        let mut size_rows = vec![zoom];
        if (prefs.ui_zoom - 1.0).abs() > f64::EPSILON {
            size_rows.push(button_row(
                "ui-zoom-reset",
                "settings-ui-zoom-reset",
                "Actual size",
                "",
                "Actual size",
                "settingsLocal",
                "zoomReset",
            ));
        }

        let density = prefs.transcript_density;
        let mut density_row = SettingsRow::new(
            "transcript-density",
            "settings-transcript-density",
            "Tool calls",
            "segmented",
        )
        .desc(&format!(
            "{}{}",
            density_description(density),
            koko_core::settings_model::DENSITY_SUFFIX
        ))
        .fires("settingsLocal", "density");
        density_row.value = density_wire(density).to_string();
        density_row.options = [
            TranscriptDensity::All,
            TranscriptDensity::HideSuccessful,
            TranscriptDensity::HideAll,
            TranscriptDensity::Minimal,
        ]
        .iter()
        .map(|choice| SettingsOption::new(density_wire(*choice), choice.label()))
        .collect();

        let mut sections = vec![
            SettingsSection::new("theme", "Theme", vec![theme]),
            SettingsSection::new("size", "Size", size_rows),
            SettingsSection::new("transcript", "Transcript", vec![density_row]),
        ];
        let active_dark = prefs.theme.is_dark(if self.system_dark {
            SystemTheme::Dark
        } else {
            SystemTheme::Light
        });
        let order = if active_dark {
            ["dark", "light"]
        } else {
            ["light", "dark"]
        };
        for variant in order {
            sections.push(self.variant_section(variant, active_dark));
        }
        sections
    }

    fn variant_section(&self, variant: &str, active_dark: bool) -> SettingsSection {
        let prefs = &self.prefs;
        let material = if variant == "dark" {
            prefs.dark_material
        } else {
            prefs.light_material
        };
        let defaults = VariantMaterial::defaults(
            if variant == "dark" {
                MaterialVariant::Dark
            } else {
                MaterialVariant::Light
            },
            self.platform,
        );
        let in_use = (variant == "dark") == active_dark;
        let title = if variant == "dark" {
            "Dark theme"
        } else {
            "Light theme"
        };
        let mut section = SettingsSection::new(&format!("variant-{variant}"), title, Vec::new());
        if in_use {
            section.accessory = "In use now".to_string();
        } else {
            section.accessory = match prefs.theme {
                ThemePreference::System => format!("Used when your system switches to {variant}"),
                _ => format!("Use {variant} theme"),
            };
            section.accessory_test_id = format!("settings-use-{variant}");
            section.accessory_action = "settingsLocal".to_string();
        }

        let mut window = SettingsRow::new(
            &format!("window-{variant}"),
            &format!("settings-window-{variant}"),
            "Window",
            "segmented",
        )
        .fires("settingsLocal", "window");
        window.action_arg = format!("window:{variant}");
        window.value = if material.material == MaterialKind::Solid {
            "solid"
        } else {
            "translucent"
        }
        .to_string();
        window.options = vec![
            SettingsOption::new("solid", "Solid"),
            SettingsOption::new("translucent", "Translucent"),
        ];

        let mut sidebar_only = SettingsRow::new(
            &format!("sidebar-only-{variant}"),
            &format!("settings-sidebar-only-{variant}"),
            "Sidebar only",
            "switch",
        )
        .desc("Keep the conversation solid. Only the sidebar and window frame are translucent.")
        .fires("settingsLocal", "sidebarOnly");
        sidebar_only.action_arg = format!("sidebarOnly:{variant}");
        sidebar_only.flag = material.sidebar_only();
        sidebar_only.disabled = material.material == MaterialKind::Solid;

        let open = self.advanced_open(variant, &material, &defaults);
        let mut advanced = SettingsRow::new(
            &format!("advanced-{variant}"),
            &format!("settings-advanced-{variant}"),
            "Advanced",
            "button",
        )
        .desc(&material.summary(
            if variant == "dark" {
                MaterialVariant::Dark
            } else {
                MaterialVariant::Light
            },
            self.platform,
        ))
        .fires("settingsLocal", "advancedToggle");
        advanced.action_arg = format!("advancedToggle:{variant}");
        advanced.value = if open { "Hide" } else { "Show" }.to_string();

        let mut rows = vec![window, sidebar_only, advanced];
        if open {
            rows.extend(self.variant_sliders(variant, &material, &defaults));
        }
        section.rows = rows;
        section
    }

    fn advanced_open(
        &self,
        variant: &str,
        material: &VariantMaterial,
        defaults: &VariantMaterial,
    ) -> bool {
        let stored = if variant == "dark" {
            self.advanced_dark
        } else {
            self.advanced_light
        };
        stored.unwrap_or(material != defaults)
    }

    fn variant_sliders(
        &self,
        variant: &str,
        material: &VariantMaterial,
        defaults: &VariantMaterial,
    ) -> Vec<SettingsRow> {
        let translucent = material.material == MaterialKind::Translucent;
        let mut rows = Vec::new();
        let slider = |id: &str, title: &str, description: &str, value: f64, key: &str| {
            let mut row = SettingsRow::new(
                &format!("{id}-{variant}"),
                &format!("settings-{id}-{variant}"),
                title,
                "slider",
            )
            .desc(description)
            .fires("settingsLocal", key);
            row.action_arg = format!("{key}:{variant}");
            row.number = value;
            row.min = 0.0;
            row.max = 100.0;
            row.step = 1.0;
            row.unit = "%".to_string();
            row.disabled = !translucent;
            row
        };
        rows.push(slider(
            "sidebar-opacity",
            "Sidebar opacity",
            "Lower values reveal more of the backdrop. The minimum keeps text readable.",
            f64::from(material.sidebar_opacity),
            "sidebarOpacity",
        ));
        rows.push(slider(
            "content-opacity",
            "Content opacity",
            "How much color covers your desktop behind the conversation. At 100%, only the sidebar is translucent.",
            f64::from(material.content_opacity),
            "contentOpacity",
        ));
        let mut surface = slider(
            "surface-opacity",
            "Surface opacity",
            "How solid the composer, menus and cards are on glass. Applies once content opacity is below 100%.",
            f64::from(material.surface_opacity.unwrap_or(55)),
            "surfaceOpacity",
        );
        surface.disabled = !translucent || material.sidebar_only();
        rows.push(surface);
        if self.platform == MaterialPlatform::Windows {
            let mut backdrop = SettingsRow::new(
                &format!("backdrop-{variant}"),
                &format!("settings-backdrop-{variant}"),
                "Backdrop",
                "segmented",
            )
            .desc("Mica adds a subtle wallpaper tint. Acrylic gives you frosted glass that blurs what\u{2019}s behind Koko.")
            .fires("settingsLocal", "backdrop");
            backdrop.action_arg = format!("backdrop:{variant}");
            backdrop.value = "mica".to_string();
            backdrop.options = vec![
                SettingsOption::new("mica", "Mica"),
                SettingsOption::new("acrylic", "Acrylic"),
            ];
            backdrop.disabled = !translucent;
            rows.push(backdrop);
        } else {
            let mut blur = slider(
                "blur",
                "Blur",
                "How much your desktop is blurred behind the whole window. Auto uses the macOS material.",
                f64::from(material.blur.unwrap_or(64)),
                "blur",
            );
            blur.min = 1.0;
            blur.max = 64.0;
            blur.unit = String::new();
            if material.blur.is_none() {
                blur.status = "Auto".to_string();
            }
            rows.push(blur);
            let mut auto = button_row(
                &format!("blur-auto-{variant}"),
                &format!("settings-blur-auto-{variant}"),
                "Auto",
                "",
                "Auto",
                "settingsLocal",
                "blurAuto",
            );
            auto.action_arg = format!("blurAuto:{variant}");
            auto.disabled = !translucent;
            rows.push(auto);
        }
        let mut reset = button_row(
            &format!("reset-{variant}"),
            &format!("settings-reset-{variant}"),
            "Reset to defaults",
            "",
            "Reset to defaults",
            "settingsLocal",
            "resetAdvanced",
        );
        reset.action_arg = format!("resetAdvanced:{variant}");
        reset.disabled = material == defaults;
        rows.push(reset);
        rows
    }

    fn notifications_sections(&self) -> Vec<SettingsSection> {
        let doc = self.doc();
        let (description, label) = match self.notification_status.as_str() {
            "granted" => (
                "System alerts appear when Koko is in the background.",
                "Send test notification",
            ),
            "denied" => (
                "Allow Koko notifications in system settings, then try again.",
                "Enable notifications",
            ),
            "not-determined" => (
                "Enable access to receive alerts outside Koko.",
                "Enable notifications",
            ),
            _ => (
                "System notifications aren\u{2019}t available in this environment. In-app alerts still work.",
                "Enable notifications",
            ),
        };
        let mut access = button_row(
            "notification-access",
            "settings-notification-access",
            "Notification access",
            description,
            if self.notification_busy {
                "Working\u{2026}"
            } else {
                label
            },
            "notificationAccess",
            "",
        );
        access.disabled = self.notification_busy;
        vec![
            SettingsSection::new(
                "agent-activity",
                "Agent activity",
                vec![switch_row(
                    "notifications",
                    "settings-notifications",
                    "Show agent notifications",
                    "When work finishes, fails, or needs your input.",
                    "notifications",
                    doc.notifications,
                )],
            ),
            SettingsSection::new("system-notifications", "System notifications", vec![access]),
        ]
    }
}

/// Transcript-density descriptions (verbatim settings copy).
#[must_use]
pub fn density_description(density: TranscriptDensity) -> &'static str {
    match density {
        TranscriptDensity::All => "Every tool call shows in the transcript.",
        TranscriptDensity::HideSuccessful => {
            "A tool call shows while it runs and stays only if it fails."
        }
        TranscriptDensity::HideAll => {
            "Tool calls stay out of the transcript; failures still appear."
        }
        TranscriptDensity::Minimal => {
            "Only your prompt and the final reply carry the turn; failures still appear."
        }
    }
}

/// Preview allowed folders from the document.
#[must_use]
pub fn preview_folders(settings: &Settings) -> Vec<String> {
    settings
        .extra
        .get("preview_allowed_folders")
        .and_then(Json::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|entry| entry.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

impl SettingsUi {
    fn agents_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let doc = self.doc();
        let mut sections = Vec::new();
        let mut updates = vec![
            switch_row(
                "harness-updates",
                "settings-harness-updates",
                "Update harnesses automatically",
                "Check daily on this machine. Install when the agent\u{2019}s turns and background work are finished.",
                "auto_update_harnesses",
                doc.auto_update_harnesses,
            ),
            switch_row(
                "harness-versions",
                "settings-harness-versions",
                "Show when a harness has a new version",
                "Ask each harness\u{2019}s release feed once a day. Nothing about you is sent.",
                "check_harness_versions",
                doc.check_harness_versions,
            ),
            note_row(
                "harness-note",
                "",
                "Uses each CLI\u{2019}s updater or its existing Homebrew package. Custom binaries and version-managed installations stay under your control.",
            ),
        ];
        if !ctx.local_daemon {
            updates.push(switch_row(
                "daemon-auto-update",
                "settings-daemon-auto-update",
                "Update the daemon automatically",
                "Check the release feed daily on this machine. Install and restart when nothing is running.",
                "auto_update_daemon",
                doc.auto_update_daemon,
            ));
        }
        let mut daemon_row = SettingsRow::new("kokod", "", "kokod", "note");
        if ctx.local_daemon {
            daemon_row.description = "Bundled with the app and updated with it.".to_string();
            daemon_row.value = ctx.daemon_version.clone();
            daemon_row.mono = true;
        } else {
            daemon_row.description = match &self.daemon_update {
                Some(status) => format!("{} \u{b7} {}", ctx.machine_name, status.current),
                None => ctx.machine_name.clone(),
            };
            daemon_row.control = "button".to_string();
            daemon_row.test_id = "settings-daemon-check".to_string();
            daemon_row.value = self.daemon_update_label();
            daemon_row = daemon_row.fires("daemonUpdateCheck", "");
            daemon_row.disabled = self.daemon_update_busy;
        }
        updates.push(daemon_row);
        sections.push(SettingsSection::new("updates", "Updates", updates));

        sections.push(self.omp_profiles_section(&doc, ctx));
        sections.push(self.delegation_section(&doc));
        sections.push(self.compaction_section(&doc, ctx));
        sections.push(self.questions_section(&doc));
        sections.push(self.coordinator_defaults_section(&doc, ctx));
        if !self.coordinator_mcp.is_empty() {
            sections.push(self.coordinator_tools_section(&doc, ctx));
        }
        sections.push(self.installed_agents_section(&doc, ctx));
        sections.push(self.acp_section(&doc));
        if let Some(section) = self.cursor_section(ctx) {
            sections.push(section);
        }
        if let Some(section) = self.antigravity_section(&doc, ctx) {
            sections.push(section);
        }
        sections
    }

    fn daemon_update_label(&self) -> String {
        if self.daemon_update_busy {
            return "Checking\u{2026}".to_string();
        }
        match &self.daemon_update {
            Some(status) => match &status.available {
                Some(version) => format!("Update to {version}"),
                None => "Check for updates".to_string(),
            },
            None => "Check for updates".to_string(),
        }
    }

    fn omp_profiles_section(&self, doc: &Settings, ctx: &SettingsCtx) -> SettingsSection {
        let omp = doc.providers.get("omp");
        let profile = omp
            .and_then(|provider| provider.env.get("OMP_PROFILE"))
            .cloned()
            .unwrap_or_default();
        let pick = if profile.is_empty() {
            "environment"
        } else {
            "named"
        };
        let mut row = select_row(
            "omp-default-profile",
            "settings-omp-profile",
            "Default profile",
            "For new chats.",
            "providers.omp.env.OMP_PROFILE",
            pick,
            vec![
                SettingsOption::new("environment", "Use environment"),
                SettingsOption::new("omp-default", "OMP default"),
                SettingsOption::new("named", "Named profile"),
            ],
        );
        if pick == "named" {
            row.status = format!("Profile name: {profile}");
        }
        let mut rows = vec![row];
        let mut disclosure = SettingsRow::new(
            "omp-overrides",
            "omp-project-overrides-toggle",
            "Project overrides",
            "disclosure",
        )
        .fires("settingsLocal", "ompOverrides");
        disclosure.flag = self.omp_overrides_open;
        rows.push(disclosure);
        if self.omp_overrides_open {
            for (id, name, path) in &ctx.projects {
                let override_profile = omp
                    .and_then(|provider| provider.extra.get("project_profiles"))
                    .and_then(|profiles| profiles.get(path))
                    .and_then(Json::as_str)
                    .unwrap_or_default()
                    .to_string();
                let mut project_row = SettingsRow::new(
                    &format!("omp-project-{id}"),
                    "omp-project-overrides",
                    name,
                    "text",
                )
                .desc(path)
                .at_path(&format!("providers.omp.project_profiles.{path}"));
                project_row.value = override_profile;
                project_row.mono = true;
                rows.push(project_row);
            }
        }
        rows.push(note_row(
            "omp-note",
            "",
            "Existing chats keep their profile.",
        ));
        SettingsSection::new("omp-profiles", "OMP profiles", rows)
    }

    fn delegation_section(&self, doc: &Settings) -> SettingsSection {
        let view = orchestration_view(doc);
        let number = |id: &str,
                      test_id: &str,
                      title: &str,
                      description: &str,
                      path: &str,
                      value: u32,
                      unit: &str,
                      min: f64,
                      max: f64| {
            let mut row = SettingsRow::new(id, test_id, title, "number")
                .desc(description)
                .at_path(path);
            row.number = f64::from(value);
            row.unit = unit.to_string();
            row.min = min;
            row.max = max;
            row.step = 1.0;
            row
        };
        let rotation_options = ROTATION_BUDGET_CHOICES
            .iter()
            .map(|(tokens, label)| SettingsOption::new(&tokens.to_string(), label))
            .collect();
        SettingsSection::new(
            "delegation",
            "Delegation",
            vec![
                number(
                    "max-agents",
                    "settings-max-agents",
                    "Active agents per thread",
                    "How many delegated agents one thread can have working at once. At the limit, the thread waits for one to finish before delegating again.",
                    "orchestration.max_active_children",
                    view.max_active_children,
                    "agents",
                    1.0,
                    16.0,
                ),
                number(
                    "max-lead-agents",
                    "settings-max-lead-agents",
                    "Active agents per Coordinator",
                    "The same limit for a project\u{2019}s Coordinator, which usually runs more agents at once than an ordinary thread.",
                    "orchestration.lead_max_children",
                    view.lead_max_children,
                    "agents",
                    1.0,
                    16.0,
                ),
                select_row(
                    "rotation-budget",
                    "settings-rotation-budget",
                    "Refresh Coordinator context at",
                    "Starts a fresh session with a handoff when the Coordinator\u{2019}s context passes this size.",
                    "orchestration.rotation_budget_tokens",
                    &view.rotation_budget.to_string(),
                    rotation_options,
                ),
                number(
                    "delegation-depth",
                    "settings-delegation-depth",
                    "Delegation depth",
                    "1 lets only top-level threads delegate. 2 also lets their agents delegate again.",
                    "orchestration.max_depth",
                    view.max_depth,
                    "levels",
                    1.0,
                    4.0,
                ),
            ],
        )
    }

    fn compaction_section(&self, doc: &Settings, ctx: &SettingsCtx) -> SettingsSection {
        let compaction = doc
            .extra
            .get("compaction")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let idle = compaction
            .get("idle")
            .and_then(Json::as_str)
            .unwrap_or("when_you_return");
        let mut rows = vec![select_row(
            "idle-compaction",
            "settings-idle-compaction",
            "Compact idle threads",
            "",
            "compaction.idle",
            idle,
            vec![
                SettingsOption {
                    value: "when_you_return".to_string(),
                    label: "When you return".to_string(),
                    detail: "When you come back to a long thread after its cache expired, the agent offers to compact it first.".to_string(),
                    disabled: false,
                },
                SettingsOption {
                    value: "before_cache_expires".to_string(),
                    label: "Before the cache expires".to_string(),
                    detail: "Threads over 200K tokens are compacted about 2 minutes before their prompt cache expires, while the history is still cached.".to_string(),
                    disabled: false,
                },
                SettingsOption {
                    value: "never".to_string(),
                    label: "Never".to_string(),
                    detail: "Threads keep their full history. Claude won\u{2019}t ask again on this account, even if you change this later.".to_string(),
                    disabled: false,
                },
            ],
        )];
        let tokens = compaction
            .get("auto_compact_tokens")
            .cloned()
            .unwrap_or_else(|| json!({}));
        for provider in &ctx.providers {
            let current = tokens.get(&provider.kind).and_then(Json::as_u64);
            let mut row = SettingsRow::new(
                &format!("auto-compact-{}", provider.kind),
                &format!("settings-auto-compact-{}", provider.kind),
                &format!("Auto-compact at \u{b7} {}", provider.display_name),
                "text",
            )
            .desc("Agents summarize a thread when its context passes this size. Default keeps each agent\u{2019}s own limit.")
            .at_path(&format!("compaction.auto_compact_tokens.{}", provider.kind));
            row.value = current.map_or_else(|| "Default".to_string(), |value| value.to_string());
            rows.push(row);
        }
        SettingsSection::new("compaction", "Compaction", rows)
    }

    fn questions_section(&self, doc: &Settings) -> SettingsSection {
        let mut options: Vec<SettingsOption> = ASK_DEADLINE_CHOICES
            .iter()
            .map(|(seconds, label)| SettingsOption::new(&seconds.to_string(), label))
            .collect();
        options.insert(1, SettingsOption::new("600", "10 minutes"));
        let mut max_row = select_row(
            "ask-deadline-max",
            "settings-ask-deadline-max",
            "Longest wait an agent can set",
            "Shorter requests keep their own time.",
            "ask_deadlines.max_seconds",
            &doc.ask_deadlines.max_seconds.to_string(),
            options,
        );
        max_row.disabled = !doc.ask_deadlines.enabled;
        SettingsSection::new(
            "questions",
            "Questions",
            vec![
                switch_row(
                    "ask-deadlines",
                    "settings-ask-deadlines",
                    "Let agents answer for you after a deadline",
                    "An agent may set a default and a wait. Koko shows the countdown and picks the default when it ends. Off, questions wait for you.",
                    "ask_deadlines.enabled",
                    doc.ask_deadlines.enabled,
                ),
                max_row,
            ],
        )
    }

    fn coordinator_defaults_section(&self, doc: &Settings, ctx: &SettingsCtx) -> SettingsSection {
        let view = orchestration_view(doc);
        let autonomy_options = [
            CoordinatorAutonomy::Act,
            CoordinatorAutonomy::ProposeLarge,
            CoordinatorAutonomy::ProposeAll,
        ]
        .iter()
        .map(|choice| SettingsOption {
            value: choice.wire().to_string(),
            label: choice.label().to_string(),
            detail: choice.hint().to_string(),
            disabled: false,
        })
        .collect();
        let workspace_options = [CoordinatorWorkspace::Shared, CoordinatorWorkspace::Worktree]
            .iter()
            .map(|choice| SettingsOption::new(choice.wire(), choice.label()))
            .collect();
        let mut rows = vec![
            select_row(
                "lead-autonomy",
                "settings-lead-autonomy",
                "Before starting work",
                view.autonomy.hint(),
                "orchestration.lead_autonomy",
                view.autonomy.wire(),
                autonomy_options,
            ),
            select_row(
                "lead-workspace",
                "settings-lead-workspace",
                "Agents work in",
                "Where the Coordinator\u{2019}s agents edit when it doesn\u{2019}t choose. An own worktree keeps parallel work apart.",
                "orchestration.lead_workspace",
                view.workspace.wire(),
                workspace_options,
            ),
            switch_row(
                "lead-push",
                "settings-lead-push",
                "Push and open pull requests without asking",
                "Merging a pull request always asks.",
                "orchestration.lead_push_without_asking",
                view.push,
            ),
            note_row(
                "role-defaults-note",
                "Models for each kind of work",
                "When the Coordinator delegates without choosing a model. Each project can override these in its Project tab.",
            ),
        ];
        for role in CoordinatorRole::ALL {
            let current = view
                .role_defaults
                .get(role.wire())
                .cloned()
                .unwrap_or(RoleDefault {
                    provider: None,
                    model: None,
                    effort: None,
                });
            let mut agent_options = vec![SettingsOption::new("", "Same as the Coordinator")];
            for provider in &ctx.providers {
                agent_options.push(SettingsOption {
                    value: provider.kind.clone(),
                    label: provider.display_name.clone(),
                    detail: String::new(),
                    disabled: !provider.available,
                });
            }
            rows.push(select_row(
                &format!("role-{}", role.wire()),
                &format!("settings-role-{}", role.wire()),
                role.label(),
                "",
                &format!("orchestration.role_defaults.{}.provider", role.wire()),
                current
                    .provider
                    .as_ref()
                    .map_or("", |provider| provider.kind.as_str()),
                agent_options,
            ));
            let mut model = SettingsRow::new(
                &format!("role-model-{}", role.wire()),
                &format!("settings-role-model-{}", role.wire()),
                &format!("{} model", role.label()),
                "text",
            )
            .at_path(&format!(
                "orchestration.role_defaults.{}.model",
                role.wire()
            ));
            model.value = current
                .model
                .clone()
                .unwrap_or_else(|| "Default model".to_string());
            rows.push(model);
            let mut effort = SettingsRow::new(
                &format!("role-effort-{}", role.wire()),
                &format!("settings-role-effort-{}", role.wire()),
                &format!("{} effort", role.label()),
                "text",
            )
            .at_path(&format!(
                "orchestration.role_defaults.{}.effort",
                role.wire()
            ));
            effort.value = current
                .effort
                .clone()
                .unwrap_or_else(|| "Default effort".to_string());
            rows.push(effort);
        }
        SettingsSection::new("coordinator-defaults", "Coordinator defaults", rows)
    }

    fn coordinator_tools_section(&self, doc: &Settings, ctx: &SettingsCtx) -> SettingsSection {
        let mut rows = Vec::new();
        for (kind, servers) in &self.coordinator_mcp {
            rows.push(note_row(
                &format!("mcp-header-{kind}"),
                &provider_label(ctx, kind),
                "",
            ));
            let allowed = doc
                .coordinator_mcp_servers
                .get(kind)
                .cloned()
                .unwrap_or_default();
            for server in servers {
                rows.push(switch_row(
                    &format!("mcp-{kind}-{server}"),
                    &format!("settings-coordinator-mcp-{kind}-{server}"),
                    server,
                    "",
                    &format!("coordinator_mcp_servers.{kind}.{server}"),
                    allowed.contains(server),
                ));
            }
        }
        SettingsSection::new("coordinator-tools", "Tools the Coordinator may use", rows)
    }

    fn installed_agents_section(&self, doc: &Settings, ctx: &SettingsCtx) -> SettingsSection {
        let mut rows = Vec::new();
        if !self.providers_loaded && ctx.providers.is_empty() {
            rows.push(note_row("agents-loading", "Looking for agents\u{2026}", ""));
        }
        for provider in &ctx.providers {
            if provider.kind == "acp" {
                continue;
            }
            let disabled = doc.disabled_providers.contains(&provider.kind);
            let state_line = if disabled {
                "Disabled for new work on this machine.".to_string()
            } else if let Some(path) = &provider.binary_path {
                path.clone()
            } else if let Some(reason) = &provider.unavailable_reason {
                reason.clone()
            } else {
                "Not found on this machine.".to_string()
            };
            let update = self.harness_updates.get(&provider.kind);
            let update_available = update.is_some_and(|entry| json_bool(entry, "update_available"));
            let busy = self.harness_busy.contains(&provider.kind);
            let mut row = SettingsRow::new(
                &format!("agent-{}", provider.kind),
                &format!("settings-agent-enabled-{}", provider.kind),
                &provider.display_name,
                "agent",
            )
            .desc(&state_line)
            .fires(
                "settingsEdit",
                &format!("disabled_providers.{}", provider.kind),
            );
            row.flag = !disabled;
            row.status = provider
                .version
                .clone()
                .unwrap_or_else(|| "Not installed".to_string());
            row.value = if busy {
                "Updating\u{2026}".to_string()
            } else if update_available {
                "Update now".to_string()
            } else {
                "Check for updates".to_string()
            };
            row.action = "harnessUpdate".to_string();
            row.action_arg = provider.kind.clone();
            row.disabled = busy || !provider.available;
            row.mono = provider.binary_path.is_some() && !disabled;
            rows.push(row);
        }
        let mut section = SettingsSection::new("installed-agents", "Installed agents", rows);
        if self.network_machines.len() > 1 {
            section.accessory = "Update on all machines".to_string();
            section.accessory_test_id = "agents-update-all-machines".to_string();
            section.accessory_action = "harnessUpdateAll".to_string();
        }
        section
    }

    fn acp_section(&self, doc: &Settings) -> SettingsSection {
        let supported = self
            .daemon_info
            .as_ref()
            .and_then(|info| info.get("features"))
            .and_then(Json::as_array)
            .is_none_or(|features| {
                features
                    .iter()
                    .any(|feature| feature.as_str() == Some("acp.agents.v1"))
            });
        if !supported {
            return SettingsSection::new(
                "acp-agents",
                "More agents",
                vec![note_row(
                    "acp-unsupported",
                    "Update Koko on this machine to add more agents",
                    "It runs an older Koko that can\u{2019}t install or run them.",
                )],
            );
        }
        let acp_disabled = doc.disabled_providers.iter().any(|kind| kind == "acp");
        let mut rows = vec![switch_row(
            "acp-enabled",
            "settings-agent-enabled-acp",
            "Use added agents for new work",
            "Applies to all agents in this section on this machine.",
            "disabled_providers.acp",
            !acp_disabled,
        )];
        if !self.acp_loaded {
            rows.push(note_row("acp-loading", "Looking for agents\u{2026}", ""));
        } else if !self.acp_problem.is_empty() {
            rows.push(note_row("acp-problem", &self.acp_problem.clone(), ""));
        }
        for agent in &self.acp_agents {
            let mut row = SettingsRow::new(
                &format!("acp-agent-{}", agent.instance),
                &format!("acp-agent-{}", agent.instance),
                &agent.name,
                "agent",
            )
            .desc(agent.problem.as_deref().unwrap_or_default())
            .fires("acpPanel", &agent.instance);
            row.value = acp_fix_label(agent).to_string();
            row.status = agent
                .latest_version
                .clone()
                .unwrap_or_else(|| json_str(&agent.agent, "version"));
            rows.push(row);
            if self.acp_panel.starts_with(&agent.instance) {
                rows.extend(self.acp_panel_rows(agent));
            }
        }
        rows.push(note_row("acp-registry-title", "Agents you can add", ""));
        let mut search =
            SettingsRow::new("acp-search", "acp-registry-search", "Search agents", "text")
                .fires("acpSearch", "");
        search.value = self.acp_search.clone();
        rows.push(search);
        if !self.acp_registry_loaded {
            rows.push(note_row(
                "acp-registry-loading",
                "Loading agents\u{2026}",
                "",
            ));
        } else {
            let filtered: Vec<&AcpRegistryAgent> = self
                .acp_registry
                .iter()
                .filter(|agent| {
                    self.acp_search.is_empty()
                        || agent
                            .name
                            .to_lowercase()
                            .contains(&self.acp_search.to_lowercase())
                })
                .collect();
            if filtered.is_empty() {
                let title = if self.acp_search.is_empty() {
                    "No agents run on this computer yet".to_string()
                } else {
                    format!("No agents match \u{201c}{}\u{201d}", self.acp_search)
                };
                rows.push(note_row("acp-registry-empty", &title, ""));
            }
            let shown = if self.acp_show_all {
                filtered.len()
            } else {
                filtered.len().min(6)
            };
            for agent in filtered.iter().take(shown) {
                rows.push(self.acp_registry_row(agent));
            }
            if filtered.len() > 6 {
                let (label, test_id) = if self.acp_show_all {
                    ("Show popular agents", "acp-registry-fewer")
                } else {
                    ("Show all agents", "acp-registry-all")
                };
                let label = if self.acp_show_all {
                    label.to_string()
                } else {
                    format!("Show all {} agents", filtered.len())
                };
                rows.push(button_row(
                    "acp-registry-toggle",
                    test_id,
                    &label,
                    "",
                    &label,
                    "acpShowAll",
                    "",
                ));
            }
        }
        rows.push(button_row(
            "acp-add-local",
            "acp-add-local",
            "Not in the list?",
            "Add an agent you already have on this computer.",
            "Add your own",
            "acpAddLocalOpen",
            "",
        ));
        SettingsSection::new("acp-agents", "More agents", rows)
    }

    fn acp_registry_row(&self, agent: &AcpRegistryAgent) -> SettingsRow {
        let added = self.acp_agents.iter().any(|installed| {
            installed.agent.get("registry_id").and_then(Json::as_str) == Some(agent.id.as_str())
        });
        let publisher = agent.version.clone();
        let mut description = agent.description.clone().unwrap_or_default();
        if let Some(reason) = &agent.unavailable_reason {
            description = reason.clone();
        }
        let mut row = SettingsRow::new(
            &format!("acp-registry-{}", agent.id),
            &format!("acp-registry-{}", agent.id),
            &agent.name,
            "agent",
        )
        .desc(&description)
        .fires("acpInstall", &agent.id);
        row.status = publisher;
        row.value = if added {
            "Added".to_string()
        } else if agent.unavailable_reason.is_some() {
            "Use my copy".to_string()
        } else {
            "Install".to_string()
        };
        row.disabled = added;
        row
    }

    fn acp_panel_rows(&self, agent: &AcpAgentSummary) -> Vec<SettingsRow> {
        let mut rows = Vec::new();
        if let Some(problem) = &agent.problem {
            rows.push(note_row(
                &format!("acp-problem-{}", agent.instance),
                problem,
                "",
            ));
        }
        let panel = self
            .acp_panel
            .strip_prefix(&agent.instance)
            .map_or("", |rest| rest.trim_start_matches(':'));
        match panel {
            "command" => {
                let mut program = SettingsRow::new(
                    &format!("acp-program-{}", agent.instance),
                    &format!("acp-program-{}", agent.instance),
                    "Program",
                    "text",
                )
                .fires("acpForm", "program");
                program.value = self
                    .acp_form
                    .get("program")
                    .cloned()
                    .unwrap_or_else(|| json_str(&agent.agent, "program"));
                program.mono = true;
                rows.push(program);
                let mut args = SettingsRow::new(
                    &format!("acp-args-{}", agent.instance),
                    &format!("acp-args-{}", agent.instance),
                    "Arguments",
                    "text",
                )
                .fires("acpForm", "args");
                args.value = self.acp_form.get("args").cloned().unwrap_or_else(|| {
                    agent
                        .agent
                        .get("args")
                        .and_then(Json::as_array)
                        .map(|list| {
                            list.iter()
                                .filter_map(|a| a.as_str())
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .unwrap_or_default()
                });
                args.mono = true;
                rows.push(args);
                rows.push(button_row(
                    &format!("acp-command-save-{}", agent.instance),
                    "",
                    "Save command",
                    "",
                    "Save",
                    "acpUpdate",
                    &agent.instance,
                ));
            }
            "keys" => {
                let mut key = SettingsRow::new(
                    &format!("acp-key-{}", agent.instance),
                    &format!("acp-key-{}", agent.instance),
                    "API key",
                    "text",
                )
                .desc(&format!("Paste your {} API key", agent.name))
                .fires("acpForm", "key_value");
                key.value = self.acp_form.get("key_value").cloned().unwrap_or_default();
                rows.push(key);
                rows.push(button_row(
                    &format!("acp-key-save-{}", agent.instance),
                    "",
                    "Save key",
                    "",
                    "Save",
                    "acpSetSecret",
                    &agent.instance,
                ));
            }
            "terminal" => {
                rows.push(button_row(
                    &format!("acp-terminal-{}", agent.instance),
                    &format!("acp-terminal-{}", agent.instance),
                    "Sign in in a terminal",
                    "",
                    "Open terminal",
                    "acpSignIn",
                    &agent.instance,
                ));
            }
            _ => {}
        }
        rows
    }

    fn cursor_section(&self, ctx: &SettingsCtx) -> Option<SettingsSection> {
        let cursor = ctx
            .providers
            .iter()
            .find(|provider| provider.kind == "cursor")?;
        let account = self
            .accounts
            .iter()
            .find(|account| account.provider.kind == "cursor");
        let signed_in = account.is_some_and(|account| {
            account.status == koko_protocol::composer::AccountStatus::SignedIn
        });
        let mut row = SettingsRow::new("cursor-account", "", "Account", "note");
        row.description = if !cursor.available {
            cursor
                .unavailable_reason
                .clone()
                .unwrap_or_else(|| "Not installed".to_string())
        } else if signed_in {
            "Signed in".to_string()
        } else {
            "Not signed in".to_string()
        };
        let mut rows = vec![row];
        if !cursor.available {
            rows.push(button_row(
                "cursor-install",
                "cursor-install",
                "Cursor SDK",
                "",
                "Install SDK",
                "accountSignIn",
                "cursor",
            ));
        } else if signed_in {
            rows.push(button_row(
                "cursor-sign-out",
                "cursor-sign-out",
                "Sign out",
                "",
                "Sign out",
                "accountSignOut",
                "cursor",
            ));
        } else {
            rows.push(button_row(
                "cursor-sign-in",
                "cursor-sign-in",
                "Sign in",
                "",
                "Sign in",
                "accountSignIn",
                "cursor",
            ));
        }
        Some(SettingsSection::new("cursor", "Cursor", rows))
    }

    fn antigravity_section(&self, doc: &Settings, ctx: &SettingsCtx) -> Option<SettingsSection> {
        ctx.providers
            .iter()
            .find(|provider| provider.kind == "antigravity")?;
        let antigravity = doc
            .extra
            .get("antigravity")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let has_key = json_bool(&antigravity, "has_api_key");
        let tools = antigravity
            .get("koko_tools")
            .and_then(Json::as_bool)
            .unwrap_or(true);
        let mut key_row = SettingsRow::new(
            "antigravity-key",
            "antigravity-key",
            "Use a Gemini API key",
            "text",
        )
        .desc(if has_key {
            "A key is saved on this machine. Antigravity uses it for every chat."
        } else {
            "Paste a key from Google AI Studio. It stays on this machine."
        })
        .fires("antigravityKey", "");
        key_row.value = if has_key { "Remove key" } else { "Save key" }.to_string();
        let email = self
            .accounts
            .iter()
            .find(|account| account.provider.kind == "antigravity")
            .and_then(|account| account.identity.as_ref())
            .and_then(|identity| identity.email.clone())
            .unwrap_or_default();
        let mut rows = vec![key_row];
        rows.push(button_row(
            "antigravity-signin",
            "antigravity-signin",
            "Terminal login",
            &if email.is_empty() {
                "Opens Antigravity in a terminal so you can finish in your browser.".to_string()
            } else {
                format!("Signed in as {}", ctx.privacy.display(&email))
            },
            "Sign in",
            "accountSignIn",
            "antigravity",
        ));
        rows.push(switch_row(
            "antigravity-tools",
            "antigravity-koko-tools",
            "Koko tools",
            "Lets Antigravity use Koko\u{2019}s notes, tasks and agents. Koko adds one MCP server to Antigravity.",
            "antigravity.koko_tools",
            tools,
        ));
        Some(SettingsSection::new("antigravity", "Antigravity", rows))
    }
}

/// The one fix button for an ACP agent row.
#[must_use]
pub fn acp_fix_label(agent: &AcpAgentSummary) -> &'static str {
    if agent.latest_version.is_some() {
        return "Update";
    }
    match agent.problem.as_deref() {
        Some(problem) if problem.contains("key") => "Add key",
        Some(problem) if problem.contains("sign") => "Sign in",
        Some(problem) if problem.contains("command") => "Fix command",
        Some(_) => "Check again",
        None => "Check again",
    }
}

impl SettingsUi {
    fn accounts_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let doc = self.doc();
        let mut rows = Vec::new();
        if !self.accounts_loaded {
            rows.push(note_row("accounts-loading", "Loading accounts\u{2026}", ""));
        } else if !self.accounts_problem.is_empty() {
            rows.push(note_row(
                "accounts-problem",
                &ctx.privacy.display(&self.accounts_problem),
                "",
            ));
        }
        let missing: Vec<String> = ctx
            .providers
            .iter()
            .filter(|provider| !provider.available)
            .map(|provider| provider.display_name.clone())
            .collect();
        if !missing.is_empty() {
            let verb = if missing.len() == 1 {
                "isn\u{2019}t"
            } else {
                "aren\u{2019}t"
            };
            rows.push(note_row(
                "accounts-missing",
                &format!(
                    "{} {verb} installed. Set it up in Agent providers.",
                    missing.join(", ")
                ),
                "",
            ));
        }
        let mut kinds: Vec<String> = ctx.providers.iter().map(|p| p.kind.clone()).collect();
        for account in &self.accounts {
            if !kinds.contains(&account.provider.kind) {
                kinds.push(account.provider.kind.clone());
            }
        }
        for kind in &kinds {
            let group: Vec<&AccountSummary> = self
                .accounts
                .iter()
                .filter(|account| &account.provider.kind == kind)
                .collect();
            rows.push(note_row(
                &format!("accounts-group-{kind}"),
                &provider_label(ctx, kind),
                "",
            ));
            if group.is_empty() {
                let mut row = SettingsRow::new(
                    &format!("account-none-{kind}"),
                    &format!("account-row-{kind}:@agent"),
                    "Not signed in",
                    "account",
                )
                .fires("accountSelect", &format!("{kind}:@agent"));
                row.status = "Not signed in".to_string();
                rows.push(row);
            }
            for account in group {
                let id = format!("{}:{}", account.provider.kind, account.provider.instance);
                let mut row = SettingsRow::new(
                    &format!("account-{id}"),
                    &format!("account-row-{id}"),
                    &ctx.privacy.display(&account.name),
                    "account",
                )
                .desc(
                    account
                        .identity
                        .as_ref()
                        .map_or_else(String::new, |identity| {
                            format!(
                                "{} \u{b7} {}",
                                ctx.privacy
                                    .display(&identity.email.clone().unwrap_or_default()),
                                identity.plan.clone().unwrap_or_default()
                            )
                        })
                        .as_str(),
                )
                .fires("accountSelect", &id);
                row.flag = id == self.selected_account;
                row.status = match account.status {
                    koko_protocol::composer::AccountStatus::SignedIn => "Signed in",
                    koko_protocol::composer::AccountStatus::NeedsSignIn => "Needs sign-in",
                    koko_protocol::composer::AccountStatus::SignedOut => "Signed out",
                    koko_protocol::composer::AccountStatus::Unknown => "Unknown",
                }
                .to_string();
                if let Some(percent) = self.account_usage.get(&id)
                    && *percent >= 0.0
                {
                    row.value = format!("{}%", percent.round());
                }
                rows.push(row);
            }
        }
        let mut sections = vec![SettingsSection::new("accounts", "Accounts", rows)];
        if let Some(detail) = self.account_detail_section(&doc, ctx) {
            sections.push(detail);
        }
        sections.push(self.sharing_section(&doc, ctx));
        sections
    }

    fn account_detail_section(&self, doc: &Settings, ctx: &SettingsCtx) -> Option<SettingsSection> {
        let selected = &self.selected_account;
        if selected.is_empty() {
            return None;
        }
        if let Some(kind) = selected.strip_suffix(":@agent") {
            return Some(SettingsSection::new(
                "account-detail",
                &provider_label(ctx, kind),
                vec![
                    note_row("account-not-signed-in", "Not signed in", ""),
                    button_row(
                        "account-signin",
                        "account-signin",
                        "Sign in",
                        "",
                        "Sign in",
                        "accountSignIn",
                        kind,
                    ),
                ],
            ));
        }
        let account = self.accounts.iter().find(|account| {
            format!("{}:{}", account.provider.kind, account.provider.instance) == *selected
        })?;
        let kind = &account.provider.kind;
        let instance = &account.provider.instance;
        let detail = account
            .identity
            .as_ref()
            .map_or_else(String::new, |identity| {
                format!(
                    "{} \u{b7} {}",
                    ctx.privacy
                        .display(&identity.email.clone().unwrap_or_default()),
                    identity.plan.clone().unwrap_or_default()
                )
            });
        let mut rows = vec![note_row(
            "account-detail-summary",
            &ctx.privacy.display(&account.name),
            &detail,
        )];
        if let Some(percent) = self.account_usage.get(selected)
            && *percent >= 0.0
        {
            rows.push(note_row(
                "account-usage",
                &format!("{}% left", percent.round()),
                "",
            ));
        }
        let default_key = account_default_key(doc, kind);
        let is_default = default_key == account_cross_key(account);
        let mut default_row = switch_row(
            "account-default",
            &format!("account-default-{selected}"),
            &format!("Default for {}", provider_label(ctx, kind)),
            "",
            &format!("accounts_shared.defaults.{kind}"),
            is_default,
        );
        default_row.action = "accountDefault".to_string();
        default_row.action_arg = selected.clone();
        default_row.disabled = is_default;
        rows.push(default_row);
        let manual_only = doc
            .extra
            .get("accounts_shared")
            .and_then(|shared| shared.get("profiles"))
            .and_then(|profiles| profiles.get(account_cross_key(account)))
            .is_some_and(|profile| json_bool(profile, "manual_only"));
        let mut suggest = switch_row(
            "account-suggest",
            &format!("account-suggest-{selected}"),
            "Suggest it when another account runs out",
            "",
            &format!(
                "accounts_shared.profiles.{}.manual_only",
                account_cross_key(account)
            ),
            !manual_only,
        );
        suggest.action = "accountSuggest".to_string();
        suggest.action_arg = selected.clone();
        rows.push(suggest);
        rows.push(button_row(
            "account-projects",
            &format!("account-projects-{selected}"),
            "Projects",
            "",
            "Choose\u{2026}",
            "accountProjectsOpen",
            selected,
        ));
        let mut name_row = SettingsRow::new("account-rename", "account-rename", "Name", "text")
            .desc("Enter a name up to 120 characters.")
            .fires("accountRename", selected);
        name_row.value = account.name.clone();
        rows.push(name_row);
        let mut color_row = SettingsRow::new("account-color", "account-color", "Color", "cards")
            .fires("accountColor", selected);
        color_row.value = account.color.clone().unwrap_or_default();
        color_row.options = ["blue", "green", "orange", "pink", "purple", "teal"]
            .iter()
            .map(|color| SettingsOption::new(color, color))
            .collect();
        rows.push(color_row);
        let idle_override = doc
            .providers
            .get(kind)
            .and_then(|provider| provider.extra.get("idle_compaction"))
            .and_then(|idle| idle.get(instance))
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_string();
        rows.push(select_row(
            "account-idle",
            &format!("account-idle-{selected}"),
            "Compact idle threads",
            "",
            &format!("providers.{kind}.idle_compaction.{instance}"),
            &idle_override,
            vec![
                SettingsOption::new("", "Use the agent setting"),
                SettingsOption::new("when_you_return", "When you return"),
                SettingsOption::new("before_cache_expires", "Before the cache expires"),
                SettingsOption::new("never", "Never"),
            ],
        ));
        let mut sign_out = button_row(
            "account-sign-out",
            &format!("account-sign-out-{selected}"),
            "Sign out",
            "",
            "Sign out\u{2026}",
            "accountSignOut",
            selected,
        );
        sign_out.danger = true;
        rows.push(sign_out);
        let mut remove = button_row(
            "account-remove",
            &format!("account-remove-{selected}"),
            if self.network_machines.len() > 1 {
                "Remove from all machines\u{2026}"
            } else {
                "Remove account\u{2026}"
            },
            "",
            "Remove",
            "accountRemove",
            selected,
        );
        remove.danger = true;
        rows.push(remove);
        Some(SettingsSection::new("account-detail", &account.name, rows))
    }

    fn sharing_section(&self, doc: &Settings, ctx: &SettingsCtx) -> SettingsSection {
        let mut rows = vec![note_row(
            "sharing-caption",
            "A machine without its own sign-in uses the one you choose.",
            "",
        )];
        let mut kinds: Vec<String> = ctx.providers.iter().map(|p| p.kind.clone()).collect();
        kinds.retain(|kind| kind != "acp");
        for kind in &kinds {
            let lending = doc
                .providers
                .get(kind)
                .and_then(|provider| provider.extra.get("allow_lending"))
                .and_then(Json::as_bool)
                .unwrap_or(false);
            let mut row = SettingsRow::new(
                &format!("sharing-{kind}"),
                &format!("sharing-{kind}"),
                &provider_label(ctx, kind),
                "select",
            )
            .at_path(&format!("providers.{kind}.allow_lending"));
            row.value = if lending { "shared" } else { "own" }.to_string();
            row.options = vec![
                SettingsOption::new("own", "Each machine signs in"),
                SettingsOption::new("shared", "Share this machine\u{2019}s sign-in"),
            ];
            rows.push(row);
        }
        SettingsSection::new("accounts-sharing", "Shared sign-ins", rows)
    }

    fn integrations_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let mut agent = SettingsRow::new(
            "integrations-agent",
            "integrations-agent",
            "Agent",
            "select",
        )
        .fires("integrationsAgent", "");
        agent.value = self.integrations_agent.clone();
        agent.options = vec![
            SettingsOption::new("claude-code", "Claude Code"),
            SettingsOption::new("codex", "Codex"),
        ];
        let mut project = SettingsRow::new(
            "integrations-project",
            "integrations-project",
            "Project",
            "select",
        )
        .fires("integrationsProject", "");
        project.value = self.integrations_project.clone();
        project.options = ctx
            .projects
            .iter()
            .map(|(id, name, _)| SettingsOption::new(id, name))
            .collect();
        let mut kind = SettingsRow::new(
            "integrations-kind",
            "integrations-kind",
            "Kind",
            "segmented",
        )
        .fires("integrationsKind", "");
        kind.value = self.integrations_kind.clone();
        kind.options = vec![
            SettingsOption::new("plugins", "Plugins"),
            SettingsOption::new("connectors", "Connectors"),
        ];
        let mut search = SettingsRow::new(
            "integrations-search",
            "integrations-search",
            "Search",
            "text",
        )
        .fires("integrationsSearch", "");
        search.value = self.integrations_search.clone();
        let mut rows = vec![agent, project, kind, search];
        rows.push(button_row(
            "integrations-refresh",
            "integrations-refresh",
            if self.integrations_loaded {
                "Refresh"
            } else {
                "Loading\u{2026}"
            },
            "",
            if self.integrations_loaded {
                "Refresh"
            } else {
                "Loading\u{2026}"
            },
            "integrationsRefresh",
            "",
        ));
        if !self.integrations_problem.is_empty() {
            rows.push(note_row(
                "integrations-problem",
                &self.integrations_problem.clone(),
                "",
            ));
        } else if ctx.projects.is_empty() {
            rows.push(note_row(
                "integrations-empty",
                "Add a project from the sidebar to manage its integrations.",
                "",
            ));
        } else if self.integrations.is_empty() {
            rows.push(note_row(
                "integrations-empty",
                if self.integrations_loaded {
                    "Nothing here yet."
                } else {
                    "Loading integrations\u{2026}"
                },
                "",
            ));
        }
        for entry in &self.integrations {
            let id = json_str(entry, "id");
            if !self.integrations_search.is_empty()
                && !json_str(entry, "name")
                    .to_lowercase()
                    .contains(&self.integrations_search.to_lowercase())
            {
                continue;
            }
            let mut row = SettingsRow::new(
                &format!("integration-{id}"),
                &format!("integration-{id}"),
                &json_str(entry, "name"),
                "integration",
            )
            .desc(&json_str(entry, "description"))
            .fires("integrationsChange", &id);
            row.value = if self.integrations_busy == id {
                "Working\u{2026}".to_string()
            } else {
                json_str(entry, "action_label")
            };
            row.flag = json_bool(entry, "enabled");
            row.disabled = self.integrations_busy == id;
            rows.push(row);
        }
        vec![SettingsSection::new("integrations", "Integrations", rows)]
    }

    fn skills_sections(&self) -> Vec<SettingsSection> {
        let mut machine_rows = Vec::new();
        let mut skill_rows = Vec::new();
        let mut folder_rows = Vec::new();
        if !self.skills_problem.is_empty() {
            skill_rows.push(note_row("skills-problem", &self.skills_problem.clone(), ""));
        }
        match &self.skills {
            None => skill_rows.push(note_row("skills-loading", "Loading skills\u{2026}", "")),
            Some(inventory) => {
                if let Some(machines) = inventory.get("machines").and_then(Json::as_array) {
                    for machine in machines {
                        let id = json_str(machine, "id");
                        let missing = json_u64(machine, "missing");
                        let mut row = note_row(
                            &format!("skills-machine-{id}"),
                            &json_str(machine, "name"),
                            &format!("{} skills", json_u64(machine, "count")),
                        );
                        row.test_id = format!("skills-machine-{id}");
                        if missing > 0 {
                            row.control = "button".to_string();
                            row.value = format!("Copy {missing} missing");
                            row = row.fires("skillsCopyMissing", &id);
                        }
                        machine_rows.push(row);
                    }
                }
                let mut filter =
                    SettingsRow::new("skills-filter", "skills-filter", "Filter", "segmented")
                        .fires("skillsFilter", "");
                filter.value = self.skills_filter.clone();
                filter.options = vec![
                    SettingsOption::new("all", "All"),
                    SettingsOption::new("enabled", "Enabled"),
                    SettingsOption::new("disabled", "Disabled"),
                ];
                skill_rows.push(filter);
                let mut search =
                    SettingsRow::new("skills-search", "skills-search", "Search skills", "text")
                        .fires("skillsSearch", "");
                search.value = self.skills_search.clone();
                skill_rows.push(search);
                let skills: Vec<&Json> = inventory
                    .get("skills")
                    .and_then(Json::as_array)
                    .map(|list| list.iter().collect())
                    .unwrap_or_default();
                let filtered: Vec<&&Json> = skills
                    .iter()
                    .filter(|skill| {
                        (self.skills_filter == "all"
                            || (self.skills_filter == "enabled") == json_bool(skill, "enabled"))
                            && (self.skills_search.is_empty()
                                || json_str(skill, "name")
                                    .to_lowercase()
                                    .contains(&self.skills_search.to_lowercase()))
                    })
                    .collect();
                if skills.is_empty() {
                    skill_rows.push(note_row(
                        "skills-empty",
                        "No user skills yet",
                        "A skill is a folder with a SKILL.md in one of the folders below. Add one there, and it shows up here for every machine.",
                    ));
                } else if filtered.is_empty() {
                    skill_rows.push(note_row(
                        "skills-no-match",
                        &format!("No skills match \u{201c}{}\u{201d}.", self.skills_search),
                        "",
                    ));
                }
                let shown = if self.skills_show_all {
                    filtered.len()
                } else {
                    filtered.len().min(12)
                };
                for skill in filtered.iter().take(shown) {
                    let name = json_str(skill, "name");
                    let mut row = SettingsRow::new(
                        &format!("skill-{name}"),
                        &format!("skill-{name}"),
                        &name,
                        "skill",
                    )
                    .desc(&json_str(skill, "description"))
                    .fires("skillsCopy", &name);
                    row.value = "Copy\u{2026}".to_string();
                    skill_rows.push(row);
                }
                if filtered.len() > shown {
                    skill_rows.push(button_row(
                        "skills-more",
                        "skills-more",
                        &format!("Show {} more of {}", filtered.len() - shown, filtered.len()),
                        "",
                        "Show more",
                        "skillsMore",
                        "",
                    ));
                }
                if let Some(folders) = inventory.get("folders").and_then(Json::as_array) {
                    for folder in folders {
                        let home = json_str(folder, "home");
                        let count = json_u64(folder, "count");
                        let detail = if !json_bool(folder, "exists") {
                            "Not created".to_string()
                        } else {
                            match count {
                                0 => "No skills".to_string(),
                                1 => "1 skill".to_string(),
                                n => format!("{n} skills"),
                            }
                        };
                        let mut row = note_row(
                            &format!("skills-folder-{home}"),
                            &json_str(folder, "path"),
                            &detail,
                        );
                        row.mono = true;
                        folder_rows.push(row);
                    }
                }
                folder_rows.push(note_row(
                    "skills-folders-note",
                    "",
                    "Project skills live in each repository and travel with git, so they aren\u{2019}t listed here.",
                ));
            }
        }
        vec![
            SettingsSection::new("skills-machines", "Machines", machine_rows),
            SettingsSection::new("skills", "Skills", skill_rows),
            SettingsSection::new("skills-folders", "Skill folders", folder_rows),
        ]
    }

    fn plugins_sections(&self) -> Vec<SettingsSection> {
        let mut machine_rows = vec![button_row(
            "plugins-refresh",
            "plugins-refresh",
            "Refresh",
            "",
            "Refresh",
            "pluginsRefresh",
            "",
        )];
        let mut plugin_rows = Vec::new();
        if !self.plugins_problem.is_empty() {
            plugin_rows.push(note_row(
                "plugins-problem",
                &self.plugins_problem.clone(),
                "",
            ));
        }
        match &self.plugins {
            None => plugin_rows.push(note_row("plugins-loading", "Loading plugins\u{2026}", "")),
            Some(inventory) => {
                if let Some(machines) = inventory.get("machines").and_then(Json::as_array) {
                    for machine in machines {
                        let detail = if !json_bool(machine, "online") {
                            "Offline \u{b7} copies wait for it".to_string()
                        } else {
                            format!(
                                "{} plugin(s) and sources \u{b7} {} missing",
                                json_u64(machine, "count"),
                                json_u64(machine, "missing")
                            )
                        };
                        machine_rows.push(note_row(
                            &format!("plugins-machine-{}", json_str(machine, "id")),
                            &json_str(machine, "name"),
                            &detail,
                        ));
                    }
                }
                let mut filter =
                    SettingsRow::new("plugins-filter", "plugins-filter", "Filter", "segmented")
                        .fires("pluginsFilter", "");
                filter.value = self.plugins_filter.clone();
                filter.options = vec![
                    SettingsOption::new("all", "All"),
                    SettingsOption::new("enabled", "Enabled"),
                    SettingsOption::new("disabled", "Disabled"),
                ];
                plugin_rows.push(filter);
                let mut search = SettingsRow::new(
                    "plugins-search",
                    "plugins-search",
                    "Search plugins or agents",
                    "text",
                )
                .fires("pluginsSearch", "");
                search.value = self.plugins_search.clone();
                plugin_rows.push(search);
                let plugins: Vec<&Json> = inventory
                    .get("plugins")
                    .and_then(Json::as_array)
                    .map(|list| list.iter().collect())
                    .unwrap_or_default();
                let filtered: Vec<&&Json> = plugins
                    .iter()
                    .filter(|plugin| {
                        self.plugins_search.is_empty()
                            || json_str(plugin, "name")
                                .to_lowercase()
                                .contains(&self.plugins_search.to_lowercase())
                    })
                    .collect();
                if filtered.is_empty() {
                    plugin_rows.push(note_row(
                        "plugins-empty",
                        "No plugins match",
                        "Try another filter or refresh after installing a plugin in your agent.",
                    ));
                }
                for plugin in &filtered {
                    let key = json_str(plugin, "key");
                    let version = plugin
                        .get("version")
                        .and_then(Json::as_str)
                        .unwrap_or("Version unknown");
                    let mut row = SettingsRow::new(
                        &format!("plugin-{key}"),
                        &format!("plugin-{key}"),
                        &json_str(plugin, "name"),
                        "plugin",
                    )
                    .desc(&format!(
                        "{} \u{b7} {version} \u{b7} {}",
                        json_str(plugin, "provider"),
                        if json_bool(plugin, "enabled") {
                            "Enabled"
                        } else {
                            "Disabled"
                        }
                    ))
                    .fires("pluginsCopy", &key);
                    row.value = "Copy\u{2026}".to_string();
                    plugin_rows.push(row);
                }
            }
        }
        vec![
            SettingsSection::new("plugins-machines", "Machines", machine_rows),
            SettingsSection::new("plugins", "Plugins and sources", plugin_rows),
        ]
    }

    fn projects_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        if ctx.projects.is_empty() {
            return vec![SettingsSection::new(
                "projects",
                "Projects",
                vec![note_row(
                    "projects-empty",
                    "No projects yet",
                    "Add a project from the sidebar, then choose what happens when its threads settle.",
                )],
            )];
        }
        let doc = self.doc();
        let selected = if self.projects_selected.is_empty() {
            ctx.projects[0].0.clone()
        } else {
            self.projects_selected.clone()
        };
        let cleanup = doc
            .extra
            .get("thread_cleanup")
            .and_then(|all| all.get(&selected))
            .cloned()
            .unwrap_or_else(|| json!({}));
        let mut rows = Vec::new();
        if ctx.projects.len() > 1 {
            let mut project =
                SettingsRow::new("projects-select", "projects-select", "Project", "select")
                    .fires("projectsSelect", "");
            project.value = selected.clone();
            project.options = ctx
                .projects
                .iter()
                .map(|(id, name, _)| SettingsOption::new(id, name))
                .collect();
            rows.push(project);
        }
        rows.push(select_row(
            "projects-settle-after",
            "projects-settle-after",
            "Settle threads",
            "A thread settles when you archive it, or after it sits idle this long. Finishing a turn never settles it.",
            &format!("thread_cleanup.{selected}.settle_after"),
            cleanup.get("settle_after").and_then(Json::as_str).unwrap_or("never"),
            vec![
                SettingsOption::new("never", "Only when archived"),
                SettingsOption::new("thirty_minutes", "After 30 minutes idle"),
                SettingsOption::new("two_hours", "After 2 hours idle"),
                SettingsOption::new("one_day", "After a day idle"),
            ],
        ));
        rows.push(switch_row(
            "projects-stop-on-settle",
            "projects-stop-on-settle",
            "Stop what a thread started when it settles",
            "Dev servers and other processes its agent or terminals left running.",
            &format!("thread_cleanup.{selected}.stop_on_settle"),
            json_bool(&cleanup, "stop_on_settle"),
        ));
        rows.push(switch_row(
            "projects-clean-on-archive",
            "projects-clean-on-archive",
            "Clean build output when archiving",
            "Removes the build folders below from the thread\u{2019}s worktree. Source, tracked files and files in use stay.",
            &format!("thread_cleanup.{selected}.clean_on_archive"),
            json_bool(&cleanup, "clean_on_archive"),
        ));
        let mut folders = SettingsRow::new(
            "projects-folders",
            "projects-folders",
            "Build output folders",
            "text",
        )
        .desc("Only folders git ignores are removed.")
        .at_path(&format!("thread_cleanup.{selected}.build_folders"));
        folders.value = cleanup
            .get("build_folders")
            .and_then(Json::as_str)
            .unwrap_or(DEFAULT_BUILD_FOLDERS)
            .to_string();
        folders.mono = true;
        rows.push(folders);

        let mut worktree_rows = Vec::new();
        if !self.worktrees_loaded {
            worktree_rows.push(note_row(
                "worktrees-loading",
                "Reading worktrees\u{2026}",
                "",
            ));
        } else if !self.worktrees_problem.is_empty() {
            worktree_rows.push(note_row(
                "worktrees-problem",
                &self.worktrees_problem.clone(),
                "Reopen this page to try again.",
            ));
        } else if self.worktrees.is_empty() {
            worktree_rows.push(note_row(
                "worktrees-empty",
                "No worktrees",
                "Threads that use a worktree show here with the space they take.",
            ));
        }
        for worktree in &self.worktrees {
            let folder = json_str(worktree, "path");
            let title = {
                let thread = json_str(worktree, "thread_title");
                if thread.is_empty() {
                    folder.clone()
                } else {
                    thread
                }
            };
            let branch = worktree
                .get("branch")
                .and_then(Json::as_str)
                .unwrap_or("Detached");
            let state = if json_bool(worktree, "archived") {
                "Archived"
            } else {
                "Settled"
            };
            let mut row = SettingsRow::new(
                &format!("worktree-{folder}"),
                &format!("worktree-usage-{folder}"),
                &title,
                "worktree",
            )
            .desc(&format!("{branch} \u{b7} {state}"))
            .fires("worktreeClean", &folder);
            row.value = "Clean build output".to_string();
            row.status = self
                .worktree_clean
                .get(&folder)
                .cloned()
                .unwrap_or_else(|| {
                    self.worktree_usage
                        .get(&folder)
                        .cloned()
                        .unwrap_or_else(|| "Measuring\u{2026}".to_string())
                });
            row.mono = true;
            worktree_rows.push(row);
        }
        vec![
            SettingsSection::new("when-a-thread-settles", "When a thread settles", rows),
            SettingsSection::new("worktrees", "Worktrees", worktree_rows),
        ]
    }

    fn computer_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let doc = self.doc();
        let computer = doc
            .extra
            .get("computer_use")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let status = self.computer.clone().unwrap_or_else(|| json!({}));
        if self.computer.is_some() && !json_bool(&status, "supported") {
            return vec![SettingsSection::new(
                "computer",
                "Computer use",
                vec![note_row(
                    "computer-unsupported",
                    "Not available here",
                    "Computer use is not supported on this operating system yet.",
                )],
            )];
        }
        let where_text = if ctx.local_daemon {
            "this computer"
        } else {
            &ctx.machine_name
        };
        let mut access_rows = Vec::new();
        if self.computer.is_none() {
            if self.computer_problem.is_empty() {
                access_rows.push(note_row(
                    "computer-loading",
                    "Checking computer use\u{2026}",
                    "",
                ));
            } else {
                let mut problem = note_row("computer-problem", &self.computer_problem.clone(), "");
                problem.test_id = "computer-problem".to_string();
                access_rows.push(problem);
            }
        }
        access_rows.push(switch_row(
            "computer-enabled",
            "computer-enabled",
            &format!("Let agents use apps on {where_text}"),
            "Agents can read an app\u{2019}s window and click and type in it. You approve each app the first time a conversation uses it.",
            "computer_use.enabled",
            json_bool(&computer, "enabled"),
        ));
        access_rows.push(select_row(
            "computer-foreground",
            "computer-foreground",
            "Your cursor and keyboard",
            "Agents work in the background and leave your cursor alone. When a step needs the real cursor, or you ask to watch, they can ask to take over for that app.",
            "computer_use.foreground",
            computer.get("foreground").and_then(Json::as_str).unwrap_or("ask"),
            vec![
                SettingsOption::new("ask", "Ask first"),
                SettingsOption::new("never", "Never"),
            ],
        ));
        if json_str(&status, "driver") == "cua_driver" {
            access_rows.push(switch_row(
                "computer-cursor",
                "computer-cursor",
                "Show the agent\u{2019}s cursor",
                "Draws a second cursor on screen where agents click. CuaDriver can use over a gigabyte of memory while it\u{2019}s on. The preview in each chat shows every step either way.",
                "computer_use.show_cursor",
                json_bool(&computer, "show_cursor"),
            ));
        }
        access_rows.push(note_row(
            "computer-ask-info",
            "When agents ask first",
            "This follows each chat\u{2019}s permission mode. Full access never asks. Approve for me asks only before using your cursor. Other modes ask once per app, unless you allow it below.",
        ));
        let allowed: Vec<String> = computer
            .get("allowed_apps")
            .and_then(Json::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|entry| entry.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if allowed.is_empty() {
            access_rows.push(note_row(
                "computer-allowed-empty",
                "Apps allowed without asking",
                "None yet. Choose \u{201c}Always allow\u{201d} when an agent asks to use an app.",
            ));
        } else {
            for app in &allowed {
                let mut row = SettingsRow::new(
                    &format!("computer-allowed-{app}"),
                    &format!("computer-allowed-chip-{app}"),
                    app,
                    "button",
                )
                .desc(&format!("Stop allowing {app}"))
                .fires("computerAllowedRemove", app);
                row.value = "Remove".to_string();
                access_rows.push(row);
            }
        }

        let mut setup_rows = Vec::new();
        let drivers: Vec<String> = status
            .get("drivers")
            .and_then(Json::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|entry| entry.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if drivers.len() > 1 {
            setup_rows.push(select_row(
                "computer-driver",
                "computer-driver",
                "Driver",
                "",
                "computer_use.driver",
                computer
                    .get("driver")
                    .and_then(Json::as_str)
                    .unwrap_or("cua_driver"),
                drivers
                    .iter()
                    .map(|driver| SettingsOption::new(driver, driver))
                    .collect(),
            ));
        }
        let holder = json_str(&status, "permission_holder");
        let holder = if holder.is_empty() {
            "Koko"
        } else {
            holder.as_str()
        };
        if json_str(&status, "os") == "macos" {
            for (id, title, description, granted) in [
                (
                    "accessibility",
                    "Accessibility",
                    format!("Lets {holder} read app windows and click and type in them."),
                    json_bool(&status, "accessibility"),
                ),
                (
                    "screen-recording",
                    "Screen Recording",
                    format!("Lets {holder} take screenshots of app windows."),
                    json_bool(&status, "screen_recording"),
                ),
            ] {
                let mut row = button_row(
                    &format!("computer-{id}"),
                    &format!("computer-{id}"),
                    title,
                    &description,
                    if granted { "OK" } else { "Needs attention" },
                    "computerSetup",
                    id,
                );
                row.flag = granted;
                setup_rows.push(row);
            }
            setup_rows.push(button_row(
                "computer-grant",
                "computer-grant",
                "Grant access",
                &format!("{holder} asks macOS for both permissions. This page updates when they\u{2019}re on."),
                "Grant access",
                "computerSetup",
                "grant",
            ));
        } else if json_str(&status, "os") == "linux" {
            setup_rows.push(note_row(
                "computer-display",
                "Display session",
                &json_str(&status, "display_session"),
            ));
        }
        if !json_bool(&computer, "enabled") {
            setup_rows.push(note_row(
                "computer-setup-hint",
                "",
                &format!("Turn on computer use to check {holder}\u{2019}s permissions."),
            ));
        }
        setup_rows.push(button_row(
            "computer-install",
            "computer-install",
            "Driver setup",
            "",
            if json_bool(&status, "installing") {
                "Installing\u{2026}"
            } else {
                "Set up"
            },
            "computerSetup",
            "install",
        ));

        let mut note_rows = vec![note_row(
            "computer-notes-intro",
            "",
            "When an app needs a non-obvious approach, agents note what worked. A later conversation sees an app\u{2019}s notes the first time it uses that app.",
        )];
        if self.computer_notes.is_empty() {
            note_rows.push(note_row("computer-notes-empty", "No notes yet.", ""));
        }
        for note in &self.computer_notes {
            let id = json_str(note, "id");
            let app = json_str(note, "app");
            let mut row = SettingsRow::new(
                &format!("computer-note-{id}"),
                &format!("computer-note-edit-{id}"),
                &app,
                "button",
            )
            .desc(&json_str(note, "text"))
            .fires("computerNoteEdit", &id);
            row.value = "Edit".to_string();
            note_rows.push(row);
            if self.note_edit == id {
                let mut editor = SettingsRow::new(
                    "computer-note-text",
                    "computer-note-text",
                    &format!("Notes on {app}"),
                    "text",
                )
                .fires("computerNoteText", &id);
                editor.value = self.note_text.clone();
                note_rows.push(editor);
                note_rows.push(button_row(
                    "computer-note-save",
                    "computer-note-save",
                    "Save notes",
                    "",
                    "Save notes",
                    "computerNoteSave",
                    &id,
                ));
            }
            let mut delete = button_row(
                &format!("computer-note-delete-{id}"),
                &format!("computer-note-delete-{id}"),
                "Delete",
                "",
                "Delete",
                "computerNoteDelete",
                &id,
            );
            delete.danger = true;
            note_rows.push(delete);
        }
        vec![
            SettingsSection::new("computer-access", "Access", access_rows),
            SettingsSection::new("computer-setup", "Setup", setup_rows),
            SettingsSection::new("computer-notes", "App notes", note_rows),
        ]
    }
}

/// The cross-machine account key (`kind:email`).
#[must_use]
pub fn account_cross_key(account: &AccountSummary) -> String {
    let email = account
        .identity
        .as_ref()
        .and_then(|identity| identity.email.clone())
        .unwrap_or_default();
    format!("{}:{email}", account.provider.kind)
}

/// The current default-account key for a kind.
#[must_use]
pub fn account_default_key(settings: &Settings, kind: &str) -> String {
    settings
        .extra
        .get("accounts_shared")
        .and_then(|shared| shared.get("defaults"))
        .and_then(|defaults| defaults.get(kind))
        .and_then(Json::as_str)
        .map(str::to_string)
        .or_else(|| {
            settings
                .providers
                .get(kind)
                .and_then(|provider| provider.default_account.clone())
        })
        .unwrap_or_default()
}

impl SettingsUi {
    fn machines_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let doc = self.doc();
        let network = doc
            .extra
            .get("network")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let status = self.network_status.clone().unwrap_or_else(|| json!({}));
        let mut sections = Vec::new();

        let mut machine_rows = Vec::new();
        if self.network_status.is_none() {
            if self.machines_problem.is_empty() {
                machine_rows.push(note_row(
                    "machines-loading",
                    "Looking for machines\u{2026}",
                    "",
                ));
            } else {
                machine_rows.push(note_row(
                    "machines-problem",
                    &self.machines_problem.clone(),
                    "",
                ));
            }
        }
        let members: Vec<&Json> = status
            .get("members")
            .and_then(Json::as_array)
            .map(|list| list.iter().collect())
            .unwrap_or_default();
        for member in &members {
            let id = json_str(member, "machine_id");
            let name = json_str(member, "name");
            let is_self = json_bool(member, "is_self");
            let specs = format!(
                "{} \u{b7} {}",
                json_str(member, "os"),
                member
                    .get("version")
                    .and_then(Json::as_str)
                    .map_or_else(String::new, |version| format!("Version {version}"))
            );
            let mut row = SettingsRow::new(
                &format!("machine-{id}"),
                &format!("machine-{id}"),
                &name,
                "machine",
            )
            .desc(&specs)
            .fires("machineRename", &id);
            row.flag = is_self;
            row.status = json_str(member, "status");
            if is_self {
                row.description = format!("This computer \u{b7} {specs}");
            }
            machine_rows.push(row);
            if !is_self {
                let paused = json_bool(member, "paused");
                machine_rows.push(button_row(
                    &format!("machine-pause-{id}"),
                    &format!("machine-pause-{id}"),
                    if paused { "Resume" } else { "Pause" },
                    "",
                    if paused { "Resume" } else { "Pause" },
                    "machinePause",
                    &id,
                ));
                let mut remove = button_row(
                    &format!("machine-remove-{id}"),
                    &format!("machine-remove-{id}"),
                    "Remove",
                    "",
                    "Remove",
                    "machineRemoveOpen",
                    &id,
                );
                remove.danger = true;
                machine_rows.push(remove);
            }
        }
        if members.len() <= 1 && self.network_status.is_some() {
            machine_rows.push(note_row(
                "machines-single",
                "This is your only machine. Machines on your Tailscale network show up below, and you can add one with a code.",
                "",
            ));
        }
        sections.push(SettingsSection::new("machines", "Machines", machine_rows));

        let enabled = json_bool(&status, "enabled") || json_bool(&network, "enabled");
        let mut network_rows = Vec::new();
        if !enabled {
            let mut off = SettingsRow::new(
                "machines-off",
                "machines-off",
                "Your network is off",
                "note",
            )
            .desc("Turn it on so your machines can find each other.");
            off.value = "Turn on".to_string();
            network_rows.push(off);
            network_rows.push(button_row(
                "machines-turn-on",
                "machines-turn-on",
                "Turn on",
                "",
                "Turn on",
                "machinesEnabled",
                "true",
            ));
            network_rows.push(button_row(
                "machines-tailscale",
                "machines-tailscale",
                "Get Tailscale",
                "",
                "Get Tailscale",
                "machinesTailscale",
                "",
            ));
        } else {
            let mut enabled_row = switch_row(
                "machines-enabled",
                "machines-enabled",
                "Let your machines find each other",
                "Machines signed in to the same Tailscale account join without a code. Turn this off to leave the network and keep your machines separate.",
                "network.enabled",
                true,
            );
            enabled_row.action = "machinesEnabled".to_string();
            network_rows.push(enabled_row);
            network_rows.push(switch_row(
                "machines-keep-network-data",
                "machines-keep-network-data",
                "Keep network data",
                "Keep cached project and thread lists from your other machines on this computer.",
                "network.keep_network_data",
                network
                    .get("keep_network_data")
                    .and_then(Json::as_bool)
                    .unwrap_or(true),
            ));
            let mut doctor = button_row(
                "machines-doctor",
                "machines-doctor",
                "Check the network",
                "Looks at Tailscale, the pairing and each machine, and says what to fix.",
                if self.doctor_busy {
                    "Checking\u{2026}"
                } else {
                    "Run check"
                },
                "machineDoctor",
                "",
            );
            doctor.disabled = self.doctor_busy;
            network_rows.push(doctor);
            for check in &self.doctor_results {
                network_rows.push(note_row(
                    &format!("doctor-{}", json_str(check, "id")),
                    &json_str(check, "title"),
                    &json_str(check, "detail"),
                ));
            }
        }
        let mut network_section =
            SettingsSection::new("your-network", "Your network", network_rows);
        network_section.accessory = "What is this?".to_string();
        network_section.accessory_test_id = "machines-intro".to_string();
        network_section.accessory_action = "machinesIntro".to_string();
        sections.push(network_section);

        sections.push(SettingsSection::new(
            "this-machine",
            "This machine",
            vec![switch_row(
                "machines-clipboard-auto",
                "machines-clipboard-auto",
                "Share clipboard automatically",
                "Copies you make here appear on your other machines that also turned this on. Anything that looks like a password or a key is never shared.",
                "network.clipboard_auto",
                json_bool(&network, "clipboard_auto"),
            )],
        ));

        let found: Vec<&Json> = status
            .get("found")
            .and_then(Json::as_array)
            .map(|list| list.iter().collect())
            .unwrap_or_default();
        let mut found_rows = Vec::new();
        let tailscale = status
            .get("tailscale")
            .cloned()
            .unwrap_or_else(|| json!({}));
        if !json_bool(&tailscale, "installed") && self.network_status.is_some() {
            found_rows.push(note_row(
                "found-no-tailscale",
                "Tailscale isn\u{2019}t installed on this computer, so other machines can\u{2019}t be found. Add one with a code instead.",
                "",
            ));
        } else if !json_bool(&tailscale, "running") && self.network_status.is_some() {
            found_rows.push(note_row(
                "found-tailscale-off",
                "Tailscale isn\u{2019}t running. Start it to find your other machines.",
                "",
            ));
        }
        for entry in &found {
            let id = json_str(entry, "found_id");
            let detail = format!(
                "{} \u{b7} {}",
                json_str(entry, "os"),
                entry
                    .get("version")
                    .and_then(Json::as_str)
                    .map_or_else(|| "Running Koko".to_string(), |v| format!("Version {v}"))
            );
            found_rows.push(button_row(
                &format!("found-{id}"),
                &format!("found-{id}"),
                &json_str(entry, "name"),
                &detail,
                if json_bool(entry, "mergeable") {
                    "Merge"
                } else {
                    "Add"
                },
                if json_bool(entry, "mergeable") {
                    "machineMergeFound"
                } else {
                    "machineAddFound"
                },
                &id,
            ));
        }
        sections.push(SettingsSection::new(
            "found",
            "Found on your tailnet",
            found_rows,
        ));

        let mut code_rows = Vec::new();
        let mut code_field = SettingsRow::new("machines-code", "machines-code", "Code", "text")
            .desc("On the other machine, choose Show a code for this machine (or run koko machines code), then enter the code and its address here.")
            .fires("machineJoinField", "code");
        code_field.value = self.join_code.clone();
        code_rows.push(code_field);
        let mut address_field =
            SettingsRow::new("machines-address", "machines-address", "Address", "text")
                .fires("machineJoinField", "address");
        address_field.value = self.join_address.clone();
        code_rows.push(address_field);
        code_rows.push(button_row(
            "machines-add",
            "machines-add",
            "Add a machine",
            "",
            "Add",
            "machineJoin",
            "",
        ));
        code_rows.push(button_row(
            "machines-add-ssh",
            "machines-add-ssh",
            "Add over SSH or an address",
            "For a machine that is not on your Tailscale network, or one that runs an older Koko. Koko can install and start the daemon there over SSH.",
            "Add a machine",
            "machineAddSsh",
            "",
        ));
        code_rows.push(button_row(
            "machines-show-code",
            "machines-show-code",
            "Show a code for this machine",
            "Another machine of yours enters it to add this one.",
            "Show a code",
            "machineShowCode",
            "",
        ));
        if !self.machine_code.is_empty() {
            let address = if self.machine_code_endpoints.is_empty() {
                "No reachable address yet.".to_string()
            } else {
                format!("Address: {}", self.machine_code_endpoints.join(", "))
            };
            let mut shown = note_row("machines-shown-code", &self.machine_code.clone(), &address);
            shown.test_id = "machines-shown-code".to_string();
            shown.status = "The code works for ten minutes.".to_string();
            shown.mono = true;
            code_rows.push(shown);
        }
        let mut reachable = switch_row(
            "machines-keep-reachable",
            "machines-keep-reachable",
            "Keep this machine reachable when Koko is closed",
            "",
            "network.keep_reachable",
            json_bool(&status, "keep_reachable"),
        );
        reachable.action = "machinesKeepReachable".to_string();
        code_rows.push(reachable);
        sections.push(SettingsSection::new(
            "add-by-code",
            "Add by code",
            code_rows,
        ));

        let outbox: Vec<&Json> = status
            .get("outbox")
            .and_then(Json::as_array)
            .map(|list| list.iter().collect())
            .unwrap_or_default();
        if !outbox.is_empty() {
            let mut rows = Vec::new();
            for entry in &outbox {
                let id = json_str(entry, "id");
                rows.push(button_row(
                    &format!("outbox-{id}"),
                    &format!("outbox-copy-{id}"),
                    &json_str(entry, "summary"),
                    "",
                    "Retry",
                    "outboxRetry",
                    &id,
                ));
            }
            let mut section = SettingsSection::new("outbox", "Outbox", rows);
            section.accessory = format!("{} waiting", outbox.len());
            sections.push(section);
        }

        let mut update_rows = vec![switch_row(
            "machines-follow-updates",
            "machines-follow-updates",
            "Keep all machines on the same version",
            "A machine updates itself, once it is idle, when another one runs a newer version. A deb or rpm install shows the command to run instead.",
            "network.follow_updates",
            json_bool(&status, "follow_updates"),
        )];
        update_rows[0].action = "machinesFollowUpdates".to_string();
        let mut updates = SettingsSection::new("machine-updates", "Updates", update_rows);
        updates.accessory = "Update all machines".to_string();
        updates.accessory_test_id = "machines-update-all".to_string();
        updates.accessory_action = "machinesUpdateAll".to_string();
        sections.push(updates);
        let _ = ctx;
        sections
    }

    fn devices_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let env = if ctx.machine_name.is_empty() {
            "this machine"
        } else {
            &ctx.machine_name
        };
        let mut rows = vec![button_row(
            "paired-devices-open",
            "paired-devices-open",
            "Pair a device",
            "Give a phone access to this machine. When it is in your network, the phone reaches your other machines through it too. You can remove it here at any time.",
            "Pair a device",
            "pairingOpen",
            "",
        )];
        rows[0].disabled = !ctx.connected;
        if self.pairing.open {
            rows.extend(self.pairing_rows(env, ctx.privacy));
        }
        let mut token_rows = Vec::new();
        if !self.tokens_loaded {
            token_rows.push(note_row(
                "tokens-loading",
                "Loading paired devices\u{2026}",
                "",
            ));
        } else {
            let visible: Vec<&AccessToken> = self
                .tokens
                .iter()
                .filter(|token| token.label != "bootstrap")
                .collect();
            if visible.is_empty() {
                token_rows.push(note_row(
                    "tokens-empty",
                    "Create an invitation, then open it on the device you want to connect.",
                    "",
                ));
            } else {
                token_rows.push(button_row(
                    "revoke-all",
                    "revoke-all",
                    "Revoke all",
                    "",
                    "Revoke all",
                    "tokenRevokeAll",
                    "",
                ));
            }
            for token in visible {
                let label = if token.label.is_empty() {
                    "Device".to_string()
                } else {
                    token.label.clone()
                };
                let role = token.role.clone().unwrap_or_else(|| "agent".to_string());
                let mut row = SettingsRow::new(
                    &format!("token-{}", token.id),
                    &format!("token-{}", token.id),
                    &format!("{label} \u{b7} {role}"),
                    "device",
                )
                .fires("tokenRevoke", &token.id);
                row.value = if token.revoked {
                    "Revoked"
                } else {
                    "Revoke access"
                }
                .to_string();
                row.disabled = token.revoked;
                row.danger = !token.revoked;
                row.test_id = format!("revoke-{}", token.id);
                token_rows.push(row);
            }
        }
        vec![
            SettingsSection::new("paired-devices", "Paired devices", rows),
            SettingsSection::new("devices-list", "Devices", token_rows),
        ]
    }

    fn pairing_rows(&self, env: &str, privacy: PrivacyMask) -> Vec<SettingsRow> {
        let mut rows = Vec::new();
        let exposure = self.exposure.clone().unwrap_or_else(|| json!({}));
        let mut tailscale_row = switch_row(
            "environment-tailscale",
            "environment-tailscale",
            "Reachable over Tailscale",
            &tailscale_hint(&exposure),
            "exposure.tailscale",
            json_bool(&exposure, "tailscale"),
        );
        tailscale_row.action = "exposureToggle".to_string();
        rows.push(tailscale_row);
        let mut mode = SettingsRow::new(
            "environment-tailscale-mode",
            "environment-tailscale-mode",
            "Connection mode",
            "segmented",
        )
        .desc(tailscale_mode_caption(&exposure))
        .fires("exposureMode", "");
        mode.value = json_str(&exposure, "tailscale_mode");
        if mode.value.is_empty() {
            mode.value = "magic_dns_https".to_string();
        }
        mode.options = vec![
            SettingsOption::new("magic_dns_https", "MagicDNS HTTPS"),
            SettingsOption::new("magic_dns_ws", "MagicDNS WS"),
            SettingsOption::new("tailscale_ip_ws", "Tailscale IP"),
        ];
        rows.push(mode);
        if !self.exposure_problem.is_empty() {
            rows.push(note_row(
                "environment-tailscale-error",
                &privacy.display(&self.exposure_problem),
                "",
            ));
        }
        let mut role = SettingsRow::new("pairing-role", "pairing-role", "Access role", "segmented")
            .desc("Agent access can operate threads and invoke their configured tools, but cannot use direct terminal RPCs or administer accounts, the network, or paired devices. This is not OS-level isolation.")
            .fires("pairingRole", "");
        role.value = self.pairing.role.clone();
        role.options = vec![
            SettingsOption::new("viewer", "Viewer"),
            SettingsOption::new("agent", "Agent"),
            SettingsOption::new("operator", "Operator"),
            SettingsOption::new("admin", "Admin"),
        ];
        rows.push(role);
        if matches!(self.pairing.role.as_str(), "operator" | "admin") {
            let suffix = if self.pairing.role == "admin" {
                ", accounts, and network administration"
            } else {
                ""
            };
            let mut elevated = SettingsRow::new(
                "pairing-allow-elevated",
                "pairing-allow-elevated",
                &format!(
                    "I explicitly approve this elevated role. It can access terminal operations{suffix}."
                ),
                "switch",
            )
            .fires("pairingElevated", "");
            elevated.flag = self.pairing.allow_elevated;
            rows.push(elevated);
        }
        let mut expiry =
            SettingsRow::new("pairing-expiry", "pairing-expiry", "Token expiry", "select")
                .fires("pairingExpiry", "");
        expiry.value = self.pairing.expiry_secs.to_string();
        expiry.options = vec![
            SettingsOption::new("0", "No expiry"),
            SettingsOption::new("3600", "1 hour"),
            SettingsOption::new("86400", "24 hours"),
            SettingsOption::new("604800", "7 days"),
            SettingsOption::new("2592000", "30 days"),
        ];
        rows.push(expiry);
        let mut create = button_row(
            "pairing-create",
            "pairing-create",
            &format!("Give another device access to {env}"),
            "",
            if self.pairing.code.is_empty() {
                "Create pairing invitation"
            } else {
                "Create new invitation"
            },
            "pairingCreate",
            "",
        );
        create.disabled = self
            .state_view(&SettingsCtx::default())
            .pairing_create_disabled;
        rows.push(create);
        if !self.pairing.code.is_empty() {
            let mut code = note_row(
                "pairing-code",
                &privacy.display_secret(&self.pairing.code),
                "Scan with the Koko mobile app, or copy the invitation below.",
            );
            code.test_id = "pairing-code".to_string();
            code.mono = true;
            code.status = self.pairing_expiry_hint();
            rows.push(code);
            let mut address = SettingsRow::new(
                "pairing-address",
                "pairing-address",
                "Connection address",
                "text",
            )
            .desc("Enter an address the other device can reach, such as your Tailscale HTTPS address or SSH tunnel address.")
            .fires("pairingAddress", "");
            address.value = self.pairing.address.clone();
            address.mono = true;
            rows.push(address);
            rows.push(button_row(
                "pairing-copy",
                "pairing-copy",
                "Copy invitation",
                "",
                "Copy invitation",
                "pairingCopy",
                "",
            ));
        }
        rows
    }

    fn background_sections(&self) -> Vec<SettingsSection> {
        let doc = self.doc();
        let background = &doc.background;
        let activity = self.activity.clone().unwrap_or_else(|| json!({}));
        let counter = |id: &str, title: &str, key: &str| {
            let mut row = note_row(id, title, "");
            row.value = json_u64(&activity, key).to_string();
            row
        };
        let mut rows = vec![
            counter("activity-agents", "Agents running", "agents_running"),
            counter("activity-idle", "Idle, kept warm", "idle_kept_warm"),
            counter("activity-shells", "Shells open", "shells_open"),
            counter("activity-clients", "Clients connected", "clients_connected"),
            note_row(
                "background-note",
                "",
                "Running and approval-bound threads are never released.",
            ),
        ];
        let number = |field: BackgroundField, title: &str, description: &str, value: u32| {
            let path = background_path(field);
            let mut row = SettingsRow::new(
                &format!("background-{path}"),
                &format!("settings-{}", path.replace('.', "-")),
                title,
                "number",
            )
            .desc(description)
            .at_path(path);
            row.number = f64::from(value);
            row.unit = field.unit().to_string();
            row.step = f64::from(field.step());
            row.min = 0.0;
            row.value = field.value_label(value);
            row
        };
        rows.push(number(
            BackgroundField::SessionIdle,
            "Release idle agents after",
            "Closes a quiet thread\u{2019}s agent. The next message starts it again.",
            background.session_idle_minutes,
        ));
        rows.push(number(
            BackgroundField::MaxIdleSessions,
            "Keep idle agents warm",
            "Past this many, the least recently used one is released first.",
            background.max_idle_sessions,
        ));
        rows.push(number(
            BackgroundField::TerminalIdle,
            "Close unattended shells after",
            "Only shells with no tab open and nothing running.",
            background.terminal_idle_minutes,
        ));
        rows.push(number(
            BackgroundField::DaemonIdleExit,
            "Exit the daemon after",
            "Once nothing needs it. Keep this off if you use the CLI or remote access.",
            background.daemon_idle_exit_minutes,
        ));
        rows.push(switch_row(
            "background-save-power",
            "settings-save-power",
            "Save power on battery",
            "Releases idle agents after a minute and holds harness updates until you plug in.",
            "background.save_power_on_battery",
            background.save_power_on_battery,
        ));
        vec![SettingsSection::new("background", "Background", rows)]
    }

    fn storage_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let mut rows = Vec::new();
        match (&self.storage, self.storage_phase) {
            (_, StoragePhase::Loading) => {
                rows.push(note_row("storage-loading", "Reading sizes\u{2026}", ""));
            }
            (None, _) => {
                rows.push(note_row(
                    "storage-problem",
                    "Koko could not read the sizes. Reopen this page to try again.",
                    "",
                ));
            }
            (Some(stats), phase) => {
                let mut database = note_row(
                    "storage-database",
                    "Database",
                    "Threads, their history and settings.",
                );
                database.value = format_bytes(storage_category(stats, "database"));
                rows.push(database);
                let mut images = note_row(
                    "storage-images",
                    "Images and files",
                    "Screenshots, pasted images and documents agents read.",
                );
                images.value = format_bytes(storage_category(stats, "assets"));
                if phase == StoragePhase::Moving {
                    images.status = "Moving images out of the database".to_string();
                    images.test_id = "storage-move-meter".to_string();
                }
                rows.push(images);
                let reclaimable = stats
                    .extra
                    .get("reclaimable_bytes")
                    .and_then(Json::as_u64)
                    .unwrap_or(0);
                let mut reclaim = SettingsRow::new(
                    "storage-reclaim",
                    "storage-reclaim",
                    "Reclaim space",
                    "button",
                )
                .fires("storageReclaim", "");
                match phase {
                    StoragePhase::Moving => {
                        reclaim.description =
                            "Available once images finish moving out of the database. Older threads keep showing their images.".to_string();
                        reclaim.value = "Reclaim space".to_string();
                        reclaim.disabled = true;
                    }
                    StoragePhase::Reclaiming => {
                        reclaim.description =
                            "Compacting the database. You can keep working; new messages may wait a few seconds at the end.".to_string();
                        reclaim.value = "Reclaiming\u{2026}".to_string();
                        reclaim.disabled = true;
                        reclaim.status = format!(
                            "{} of {} written",
                            format_bytes(self.reclaim_progress.0),
                            format_bytes(self.reclaim_progress.1)
                        );
                    }
                    StoragePhase::Done => {
                        reclaim.description = format!("Freed {}.", format_bytes(self.freed_bytes));
                        reclaim.value = "Reclaim space".to_string();
                        reclaim.test_id = "storage-freed".to_string();
                        reclaim.disabled = reclaimable < 32 * 1024 * 1024;
                    }
                    StoragePhase::Failed => {
                        reclaim.description =
                            "Reclaiming stopped before it finished. Your data is unchanged. Try again, and keep Koko open until it\u{2019}s done.".to_string();
                        reclaim.value = "Try again".to_string();
                    }
                    _ => {
                        if reclaimable < 32 * 1024 * 1024 {
                            reclaim.description =
                                "Nothing to reclaim. The database has no unused space.".to_string();
                            reclaim.value = "Reclaim space".to_string();
                            reclaim.disabled = true;
                        } else {
                            reclaim.description = format!(
                                "Compacts the database to free about {}. It takes a few minutes, and you can keep working.",
                                format_bytes(reclaimable)
                            );
                            reclaim.value = "Reclaim space".to_string();
                        }
                    }
                }
                rows.push(reclaim);
            }
        }
        let subtitle = format!(
            "The space Koko\u{2019}s threads and files use {}.",
            on_this_computer(ctx)
        );
        let mut section = SettingsSection::new("storage", "Storage", rows);
        section.accessory = subtitle;
        vec![section]
    }

    fn about_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let doc = self.doc();
        let info = self.daemon_info.clone().unwrap_or_else(|| json!({}));
        let mut app =
            SettingsRow::new("about-app", "about-app", "Koko", "button").fires("appUpdateRun", "");
        app.value = if self.app_update_busy {
            "Checking\u{2026}".to_string()
        } else {
            "Check for updates".to_string()
        };
        app.description = if self.app_update_status.is_empty() {
            ctx.app_version.clone()
        } else {
            self.app_update_status.clone()
        };
        app.test_id = "about-update".to_string();
        let mut track = SettingsRow::new("about-update-track", "about-update-track", "Update track", "segmented")
            .desc("Dev gets new features first and may have rough edges. Stable gets them once they have settled.")
            .at_path("update_track");
        track.value = match doc.update_track {
            koko_protocol::settings::UpdateTrack::Dev => "dev",
            _ => "stable",
        }
        .to_string();
        track.options = vec![
            SettingsOption::new("stable", "Stable"),
            SettingsOption::new("dev", "Dev"),
        ];
        let mut daemon = note_row("about-daemon", "Daemon", "");
        daemon.value = json_str(&info, "version");
        daemon.mono = true;
        let mut protocol = note_row("about-protocol", "Protocol", "");
        protocol.value = info
            .get("protocol_version")
            .and_then(Json::as_u64)
            .map_or_else(String::new, |version| version.to_string());
        protocol.mono = true;
        let mut host = note_row("about-host", "Host", "");
        host.value = format!(
            "{} \u{b7} {} {}",
            json_str(&info, "hostname"),
            json_str(&info, "os"),
            json_str(&info, "arch")
        );
        let mut data = note_row("about-data", "Data", "");
        data.value = json_str(&info, "data_dir");
        data.mono = true;
        let mut rows = vec![app, track, daemon, protocol, host, data];
        if self.daemon_info.is_none() && !self.daemon_update_problem.is_empty() {
            let mut problem = note_row("about-problem", &self.daemon_update_problem.clone(), "");
            problem.test_id = "about-problem".to_string();
            rows.push(problem);
        }
        let mut cli = SettingsRow::new("about-cli", "about-cli", "Terminal command", "button")
            .desc(if self.cli_status.is_empty() {
                "Checking\u{2026}"
            } else {
                self.cli_status.as_str()
            })
            .fires("cliInstall", "");
        cli.value = if self.cli_busy {
            "Installing\u{2026}"
        } else {
            "Install"
        }
        .to_string();
        cli.disabled = self.cli_busy;
        cli.test_id = "cli-install".to_string();
        vec![
            SettingsSection::new("about", "About", rows),
            SettingsSection::new("command-line", "Command line", vec![cli]),
        ]
    }
}

/// Tailscale reachability hint (verbatim).
#[must_use]
pub fn tailscale_hint(exposure: &Json) -> String {
    if !json_bool(exposure, "tailscale_installed") {
        return "Install Tailscale so your phone can pair without an SSH tunnel.".to_string();
    }
    if !json_bool(exposure, "tailscale") {
        return "Lets phones on your tailnet pair without an SSH tunnel.".to_string();
    }
    match json_str(exposure, "tailscale_mode").as_str() {
        "magic_dns_ws" => format!(
            "Phones connect via {} (MagicDNS WS).",
            json_str(exposure, "tailscale_dns_name")
        ),
        "tailscale_ip_ws" => format!(
            "Devices on your tailnet connect to {} directly.",
            json_str(exposure, "tailscale_ip")
        ),
        _ => format!(
            "Phones connect via {} (HTTPS).",
            json_str(exposure, "tailscale_dns_name")
        ),
    }
}

/// Tailscale connection-mode caption (verbatim).
#[must_use]
pub fn tailscale_mode_caption(exposure: &Json) -> &'static str {
    match json_str(exposure, "tailscale_mode").as_str() {
        "magic_dns_ws" => {
            "Uses your MagicDNS *.ts.net name directly on the Tailscale listener (works on Android and iOS without Tailscale Serve)."
        }
        "tailscale_ip_ws" => {
            "Uses your raw 100.x Tailscale IP directly (desktop/iOS only; Android blocks raw IP cleartext connections)."
        }
        _ => {
            "Koko automatically configures Tailscale Serve over HTTPS (wss://) for Android, iOS, and desktop."
        }
    }
}

/// Reads a boolean argument (bool, number, or text).
#[must_use]
pub fn arg_bool(args: &[Value], index: usize) -> bool {
    match args.get(index) {
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => *value != 0.0,
        Some(value) => value.text() == "true",
        None => false,
    }
}

/// Parses an edit payload: JSON text, else a plain string.
#[must_use]
pub fn parse_edit_value(text: &str) -> Json {
    serde_json::from_str(text).unwrap_or_else(|_| Json::String(text.to_string()))
}

impl Koko {
    /// Settings resource/mutation router (parent calls from `answer`).
    pub fn settings_answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        match source {
            "settingsState" => {
                if !self.settings_page.prefs_loaded {
                    return Ok(Answer::Later(self.settings_prefs_request()));
                }
                let ctx = self.settings_ctx();
                Ok(Answer::Now(self.settings_page.state_view(&ctx).to_value()))
            }
            "settingsTabs" => {
                if !self.settings_page.prefs_loaded {
                    return Ok(Answer::Later(self.settings_prefs_request()));
                }
                Ok(Answer::Now(Value::list(
                    self.settings_page
                        .tabs()
                        .iter()
                        .map(SettingsTabRow::to_value)
                        .collect(),
                )))
            }
            "settingsSections" => {
                if !self.settings_page.prefs_loaded {
                    return Ok(Answer::Later(self.settings_prefs_request()));
                }
                let ctx = self.settings_ctx();
                Ok(Answer::Now(Value::list(
                    self.settings_page
                        .sections(&ctx)
                        .iter()
                        .map(SettingsSection::to_value)
                        .collect(),
                )))
            }
            "settingsToasts" => Ok(Answer::Now(Value::list(
                self.settings_page
                    .toasts
                    .iter()
                    .map(SettingsToast::to_value)
                    .collect(),
            ))),
            _ => self.settings_mutation(store, source, args),
        }
    }

    /// The builder context from shell state.
    pub fn settings_ctx(&self) -> SettingsCtx {
        SettingsCtx {
            providers: if self.settings_page.providers.is_empty() {
                self.composer.providers.clone()
            } else {
                self.settings_page.providers.clone()
            },
            projects: self
                .projects
                .iter()
                .map(|project| {
                    (
                        project.id.clone(),
                        project.name.clone(),
                        project.path.clone(),
                    )
                })
                .collect(),
            machine_name: self.machine_name.clone(),
            local_daemon: true,
            editors: Vec::new(),
            connected: self.link.is_live(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            daemon_version: self.daemon_version.clone(),
            privacy: self.settings_panel.privacy,
        }
    }

    fn settings_mutation(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        match source {
            "settingsOpen" => {
                let tab = arg_str(args, 0);
                let section = arg_str(args, 1);
                self.settings_open(store, &tab, &section);
            }
            "settingsClose" => {
                self.settings_page.open = false;
                self.settings_page.anchor.clear();
                self.announce();
            }
            "settingsTab" => {
                if let Some(tab) = SettingsTab::from_id(&arg_str(args, 0)) {
                    self.settings_page.tab = tab;
                    self.settings_page.anchor.clear();
                    self.settings_fetch_tab(store);
                }
                self.announce();
            }
            "settingsSearch" => {
                self.settings_page.search = arg_str(args, 0).to_string();
                self.announce();
            }
            "settingsSearchEnter" => {
                if let Some(tab) = search_enter_pick(&self.settings_page.search) {
                    self.settings_page.tab = tab;
                    self.settings_fetch_tab(store);
                }
                self.announce();
            }
            "settingsClearSearch" => {
                self.settings_page.search.clear();
                self.announce();
            }
            "settingsRetry" => {
                self.settings_page.read_problem.clear();
                self.settings_page.loading = true;
                self.surface_call(store, "settings.get", methods::settings::GET, json!({}));
                self.announce();
            }
            "settingsEdit" => {
                let path = arg_str(args, 0).to_string();
                let value = parse_edit_value(&arg_str(args, 1));
                self.settings_edit_typed(store, &path, value);
            }
            "settingsToggle" => {
                let path = arg_str(args, 0).to_string();
                self.settings_edit_typed(store, &path, Json::Bool(arg_bool(args, 1)));
            }
            "settingsNumber" => {
                let path = arg_str(args, 0).to_string();
                let number = arg_f64(args, 1);
                self.settings_edit_typed(store, &path, json!(number.round() as u64));
            }
            "settingsLocal" => {
                let key = arg_str(args, 0).to_string();
                let text = arg_str(args, 1).to_string();
                let number = arg_f64(args, 2);
                let flag = arg_bool(args, 3);
                self.settings_local(&key, &text, number, flag);
            }
            "settingsMixedUse" => {
                let path = arg_str(args, 0).to_string();
                let index = arg_f64(args, 1) as usize;
                self.settings_mixed_use(store, &path, index);
            }
            "settingsPreviewRemove" => {
                let index = arg_f64(args, 0) as usize;
                let mut folders = preview_folders(&self.settings_page.doc());
                if index < folders.len() {
                    folders.remove(index);
                    self.settings_edit(store, "preview_allowed_folders", json!(folders));
                }
            }
            "settingsToastDismiss" => {
                let id = arg_str(args, 0).to_string();
                self.settings_page.toasts.retain(|toast| toast.id != id);
                self.announce();
            }
            "settingsSystemDark" => {
                self.settings_page.system_dark = arg_bool(args, 0);
                self.announce();
            }
            "settingsPlatform" => {
                self.settings_page.platform = match arg_str(args, 0).as_str() {
                    "macos" => MaterialPlatform::MacOs,
                    "windows" => MaterialPlatform::Windows,
                    "linux-blur" => MaterialPlatform::LinuxBlur,
                    "none" => MaterialPlatform::None,
                    _ => MaterialPlatform::LinuxSharp,
                };
                self.announce();
            }
            "settingsNotificationStatus" => {
                self.settings_page.notification_status = arg_str(args, 0).to_string();
                self.settings_page.notification_busy = false;
                self.announce();
            }
            "settingsAppUpdate" => {
                self.settings_page.app_update_status = arg_str(args, 0).to_string();
                self.settings_page.app_update_busy = false;
                self.announce();
            }
            "settingsCli" => {
                self.settings_page.cli_status = arg_str(args, 0).to_string();
                self.settings_page.cli_busy = false;
                self.announce();
            }
            "notificationAccess" => {
                self.settings_page.notification_busy = true;
                self.settings_page.toast(
                    "notification-test",
                    "Notifications are ready. You\u{2019}ll hear when an agent needs you.",
                    "",
                );
                self.announce();
            }
            "appUpdateCheck" | "appUpdateRun" => {
                self.settings_page.app_update_busy = true;
                self.announce();
            }
            "cliInstall" | "cliUninstall" | "cliRemoveOther" => {
                self.settings_page.cli_busy = true;
                self.announce();
            }
            _ => return self.settings_domain_mutation(store, source, args),
        }
        Ok(Answer::Now(shapes::Reply { ok: true }.to_value()))
    }

    /// Routes an edit, special-casing toggles that are not plain
    /// document paths (disabled providers, MCP allowlist, OMP).
    fn settings_edit_typed(&mut self, store: &mut Store, path: &str, value: Json) {
        if let Some(kind) = path.strip_prefix("disabled_providers.") {
            let enabled = value.as_bool().unwrap_or(true);
            let params = self.settings_page.store.as_mut().and_then(|s| {
                s.set_provider_disabled(
                    kind,
                    if enabled {
                        ProviderAccess::Enabled
                    } else {
                        ProviderAccess::Disabled
                    },
                )
            });
            self.queue_settings_write(store, params);
            self.announce();
            return;
        }
        if let Some(rest) = path.strip_prefix("coordinator_mcp_servers.")
            && let Some((kind, server)) = rest.split_once('.')
        {
            let on = value.as_bool().unwrap_or(false);
            let params = self.settings_page.store.as_mut().and_then(|s| {
                s.set_coordinator_mcp(
                    kind,
                    server,
                    if on {
                        McpAccess::Allowed
                    } else {
                        McpAccess::Denied
                    },
                )
            });
            self.queue_settings_write(store, params);
            self.announce();
            return;
        }
        if path == "providers.omp.env.OMP_PROFILE" {
            let pick = value.as_str().unwrap_or_default().to_string();
            let current = self
                .settings_page
                .doc()
                .providers
                .get("omp")
                .and_then(|provider| provider.env.get("OMP_PROFILE"))
                .cloned()
                .unwrap_or_default();
            let next = match pick.as_str() {
                "environment" => String::new(),
                "omp-default" => "default".to_string(),
                "named" if current.is_empty() => "default".to_string(),
                _ => pick,
            };
            self.settings_edit(store, path, Json::String(next));
            return;
        }
        if path.starts_with("compaction.auto_compact_tokens.") {
            let tokens = match &value {
                Json::Number(number) => number.as_u64(),
                Json::String(text) if text == "Default" || text.is_empty() => None,
                Json::String(text) => text.parse::<u64>().ok(),
                _ => None,
            };
            match tokens {
                Some(tokens) => self.settings_edit(store, path, json!(tokens)),
                None => self.settings_edit(store, path, Json::Null),
            }
            return;
        }
        if path == "network.enabled" {
            let enabled = value.as_bool().unwrap_or(false);
            self.surface_call(
                store,
                "settings.network.changed",
                "network.set_enabled",
                json!({ "enabled": enabled, "only_if_unconfigured": false }),
            );
            self.announce();
            return;
        }
        self.settings_edit(store, path, value);
    }

    /// Applies a `Use … on all machines` Mixed pick.
    fn settings_mixed_use(&mut self, store: &mut Store, path: &str, index: usize) {
        let Some(field) = self
            .settings_page
            .network_fields
            .iter()
            .find(|field| field.path == path)
            .cloned()
        else {
            return;
        };
        let items = mixed_use_items(&field);
        let Some(item) = items.get(index) else {
            return;
        };
        self.settings_page.share_waiting.insert(
            path.to_string(),
            format!("Waiting for {}", item.machines.join(", ")),
        );
        self.surface_call(
            store,
            "settings.share",
            "settings.share",
            json!({ "fields": { path: item.value.clone().unwrap_or(Json::Null) } }),
        );
        self.announce();
    }

    /// Applies a client-local preference edit.
    pub fn settings_local(&mut self, key: &str, text: &str, number: f64, flag: bool) {
        let (name, variant) = match key.split_once(':') {
            Some((name, variant)) => (name, variant),
            None => (key, ""),
        };
        let prefs = &mut self.settings_page.prefs;
        match name {
            "theme" => {
                prefs.theme = theme_from_wire(text);
                self.settings_page.dirty.appearance = true;
            }
            "useVariant" => {
                prefs.theme = if variant == "dark" {
                    ThemePreference::Dark
                } else {
                    ThemePreference::Light
                };
                self.settings_page.dirty.appearance = true;
            }
            "zoom" => {
                let index = nearest_zoom_index(number);
                prefs.ui_zoom = ZOOM_STEPS[index];
                self.settings_page.dirty.app = true;
                let zoom = prefs.ui_zoom;
                self.shell.zoom = zoom;
                self.shell.zoom_rev += 1;
            }
            "zoomReset" => {
                prefs.ui_zoom = 1.0;
                self.settings_page.dirty.app = true;
                self.shell.zoom = 1.0;
                self.shell.zoom_rev += 1;
            }
            "density" => {
                prefs.transcript_density = density_from_wire(text);
                self.settings_page.dirty.app = true;
            }
            "askBeforeClose" => {
                prefs.ask_before_close = flag;
                self.settings_page.dirty.gpuix = true;
            }
            "fileWrap" => {
                prefs.file_wrap = flag;
                self.settings_page.dirty.gpuix = true;
            }
            "fileEditor" => {
                prefs.file_editor = if text.is_empty() {
                    None
                } else {
                    Some(text.to_string())
                };
                self.settings_page.dirty.gpuix = true;
            }
            "globalNotes" => {
                prefs.global_notes_home = notes_home_from_wire(text);
                self.settings_page.dirty.notes = true;
            }
            "window" | "sidebarOnly" | "sidebarOpacity" | "contentOpacity" | "surfaceOpacity"
            | "blur" | "blurAuto" | "backdrop" | "resetAdvanced" => {
                self.settings_local_material(name, variant, text, number, flag);
            }
            "ompOverrides" => {
                self.settings_page.omp_overrides_open = !self.settings_page.omp_overrides_open;
            }
            "advancedToggle" => {
                let material = if variant == "dark" {
                    self.settings_page.prefs.dark_material
                } else {
                    self.settings_page.prefs.light_material
                };
                let defaults = VariantMaterial::defaults(
                    if variant == "dark" {
                        MaterialVariant::Dark
                    } else {
                        MaterialVariant::Light
                    },
                    self.settings_page.platform,
                );
                let open = self
                    .settings_page
                    .advanced_open(variant, &material, &defaults);
                if variant == "dark" {
                    self.settings_page.advanced_dark = Some(!open);
                } else {
                    self.settings_page.advanced_light = Some(!open);
                }
            }
            "windowChoice" => {
                let choice = window_from_wire(text);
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
            }
            _ => {}
        }
        self.announce();
    }

    fn settings_local_material(
        &mut self,
        name: &str,
        variant: &str,
        text: &str,
        number: f64,
        flag: bool,
    ) {
        let platform = self.settings_page.platform;
        let dark = variant == "dark";
        let material = if dark {
            &mut self.settings_page.prefs.dark_material
        } else {
            &mut self.settings_page.prefs.light_material
        };
        match name {
            "window" => {
                if text == "solid" {
                    material.material = MaterialKind::Solid;
                } else {
                    material.material = MaterialKind::Translucent;
                    material.content_opacity = material.last_content_opacity;
                }
            }
            "sidebarOnly" => material.set_sidebar_only(if flag {
                TranslucencyScope::SidebarOnly
            } else {
                TranslucencyScope::WholeWindow
            }),
            "sidebarOpacity" => material.sidebar_opacity = number.round().clamp(0.0, 100.0) as u8,
            "contentOpacity" => {
                material.content_opacity = number.round().clamp(0.0, 100.0) as u8;
                material.last_content_opacity = material.content_opacity;
            }
            "surfaceOpacity" => {
                material.surface_opacity = Some(number.round().clamp(0.0, 100.0) as u8);
            }
            "blur" => material.blur = Some(number.round().clamp(1.0, 64.0) as u8),
            "blurAuto" => material.blur = None,
            "backdrop" => {
                if variant == "dark" {
                    self.settings_page.backdrop_dark = text.to_string();
                } else {
                    self.settings_page.backdrop_light = text.to_string();
                }
            }
            "resetAdvanced" => material.reset_advanced(
                if dark {
                    MaterialVariant::Dark
                } else {
                    MaterialVariant::Light
                },
                platform,
            ),
            _ => {}
        }
        self.settings_page.dirty.appearance = true;
    }
}

impl Koko {
    fn settings_domain_mutation(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        match source {
            "accountSelect" => {
                let id = arg_str(args, 0).to_string();
                self.settings_page.selected_account = id.clone();
                if let Some((kind, instance)) = id.split_once(':')
                    && instance != "@agent"
                {
                    self.surface_call(
                        store,
                        "settings.account.usage",
                        "providers.accounts.usage",
                        json!({ "kind": kind, "instance": instance }),
                    );
                }
                self.announce();
            }
            "accountAddOpen" => {
                self.settings_page.add_account = AddAccountState {
                    open: true,
                    kind: self
                        .settings_page
                        .providers
                        .first()
                        .map_or_else(|| "claude-code".to_string(), |p| p.kind.clone()),
                    mode: "browser".to_string(),
                    ..AddAccountState::default()
                };
                self.announce();
            }
            "accountAddClose" => {
                self.settings_page.add_account.open = false;
                self.announce();
            }
            "accountAddProvider" => {
                self.settings_page.add_account.kind = arg_str(args, 0).to_string();
                self.announce();
            }
            "accountAddName" => {
                self.settings_page.add_account.name = arg_str(args, 0).to_string();
                self.announce();
            }
            "accountAddFolder" => {
                self.settings_page.add_account.folder = arg_str(args, 0).to_string();
                self.announce();
            }
            "accountAddAdvanced" => {
                self.settings_page.add_account.advanced = arg_bool(args, 0);
                self.announce();
            }
            "accountAddMakeDefault" => {
                self.settings_page.add_account.make_default = arg_bool(args, 0);
                self.announce();
            }
            "accountAddMode" => {
                self.settings_page.add_account.mode = arg_str(args, 0).to_string();
                self.announce();
            }
            "accountStart" => {
                let add = self.settings_page.add_account.clone();
                self.settings_page.add_account.phase = "starting".to_string();
                self.settings_page.add_account.problem.clear();
                let mut params = json!({
                    "kind": add.kind,
                    "mode": add.mode,
                    "named": !add.name.is_empty(),
                });
                if !add.folder.is_empty() {
                    params["directory"] = json!(add.folder);
                }
                self.surface_call(
                    store,
                    "settings.login",
                    "providers.accounts.login.start",
                    params,
                );
                self.announce();
            }
            "accountLoginInput" => {
                let code = arg_str(args, 0).to_string();
                self.settings_page.add_account.paste_code = code.clone();
                let id = self.settings_page.add_account.login_id.clone();
                self.surface_call(
                    store,
                    "settings.login",
                    "providers.accounts.login.input",
                    json!({ "id": id, "code": code }),
                );
                self.announce();
            }
            "accountLoginCancel" => {
                let id = self.settings_page.add_account.login_id.clone();
                self.surface_call(
                    store,
                    "settings.login",
                    "providers.accounts.login.cancel",
                    json!({ "id": id }),
                );
                self.settings_page.add_account.open = false;
                self.announce();
            }
            "accountLoginFinish" => {
                let add = self.settings_page.add_account.clone();
                self.surface_call(
                    store,
                    "settings.login",
                    "providers.accounts.login.finish",
                    json!({
                        "id": add.login_id,
                        "name": add.name,
                        "make_default": arg_bool(args, 0),
                    }),
                );
                self.announce();
            }
            "accountRename" => {
                let id = arg_str(args, 0).to_string();
                let name = arg_str(args, 1).to_string();
                if name.chars().count() > 120 {
                    self.settings_page
                        .row_status
                        .insert(id.clone(), "Enter a name up to 120 characters.".to_string());
                    self.announce();
                    return Ok(Answer::Now(shapes::Reply { ok: true }.to_value()));
                }
                if let Some((kind, instance)) = id.split_once(':') {
                    let params = AccountsUpdateParams {
                        kind: kind.to_string(),
                        instance: instance.to_string(),
                        name: Some(name),
                        color: None,
                    };
                    self.surface_call(
                        store,
                        "settings.accounts.changed",
                        methods::providers::ACCOUNTS_UPDATE,
                        serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                    );
                }
                self.announce();
            }
            "accountColor" => {
                let id = arg_str(args, 0).to_string();
                if let Some((kind, instance)) = id.split_once(':') {
                    let params = AccountsUpdateParams {
                        kind: kind.to_string(),
                        instance: instance.to_string(),
                        name: None,
                        color: Some(arg_str(args, 1).to_string()),
                    };
                    self.surface_call(
                        store,
                        "settings.accounts.changed",
                        methods::providers::ACCOUNTS_UPDATE,
                        serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                    );
                }
                self.announce();
            }
            "accountDefault" => {
                let id = arg_str(args, 0).to_string();
                if let Some(account) = self.settings_page.accounts.iter().find(|account| {
                    format!("{}:{}", account.provider.kind, account.provider.instance) == id
                }) {
                    let key = account_cross_key(account);
                    let kind = account.provider.kind.clone();
                    self.settings_edit(
                        store,
                        &format!("accounts_shared.defaults.{kind}"),
                        Json::String(key),
                    );
                }
            }
            "accountSuggest" => {
                let id = arg_str(args, 0).to_string();
                let on = arg_bool(args, 1);
                if let Some(account) = self.settings_page.accounts.iter().find(|account| {
                    format!("{}:{}", account.provider.kind, account.provider.instance) == id
                }) {
                    let key = account_cross_key(account);
                    self.settings_edit(
                        store,
                        &format!("accounts_shared.profiles.{key}.manual_only"),
                        Json::Bool(!on),
                    );
                }
            }
            "accountProjectsOpen" => {
                self.settings_page.projects_account = arg_str(args, 0).to_string();
                self.announce();
            }
            "accountProjectsSave" => {
                let id = arg_str(args, 0).to_string();
                let paths: Vec<String> =
                    serde_json::from_str(&arg_str(args, 1)).unwrap_or_default();
                if let Some((kind, instance)) = id.split_once(':') {
                    let current = self
                        .settings_page
                        .doc()
                        .providers
                        .get(kind)
                        .map(|provider| provider.project_accounts.clone())
                        .unwrap_or_default();
                    let mut next: std::collections::BTreeMap<String, String> = current
                        .into_iter()
                        .filter(|(_, assigned)| assigned != instance)
                        .collect();
                    for path in &paths {
                        next.insert(path.clone(), instance.to_string());
                    }
                    self.settings_edit(
                        store,
                        &format!("providers.{kind}.project_accounts"),
                        serde_json::to_value(next).unwrap_or_else(|_| json!({})),
                    );
                }
                self.settings_page.projects_account.clear();
            }
            "accountSignIn" => {
                let kind = arg_str(args, 0).to_string();
                self.surface_call(
                    store,
                    "settings.login",
                    "providers.accounts.login.start",
                    json!({ "kind": kind, "mode": "browser" }),
                );
                self.settings_page.add_account.open = true;
                self.settings_page.add_account.kind = kind;
                self.settings_page.add_account.phase = "starting".to_string();
                self.announce();
            }
            "accountSignOut" => {
                self.settings_page.sign_out_account = arg_str(args, 0).to_string();
                self.announce();
            }
            "accountSignOutConfirm" => {
                let id = self.settings_page.sign_out_account.clone();
                if let Some((kind, instance)) = id.split_once(':') {
                    let params = AccountsSignOutParams {
                        kind: kind.to_string(),
                        instance: instance.to_string(),
                        confirm_terminal: true,
                    };
                    self.surface_call(
                        store,
                        "settings.accounts.changed",
                        methods::providers::ACCOUNTS_SIGN_OUT,
                        serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                    );
                }
                self.announce();
            }
            "accountRemove" => {
                self.settings_page.remove_account = arg_str(args, 0).to_string();
                self.announce();
            }
            "accountRemoveConfirm" => {
                let id = self.settings_page.remove_account.clone();
                if let Some((kind, instance)) = id.split_once(':') {
                    self.surface_call(
                        store,
                        "settings.accounts.changed",
                        methods::providers::ACCOUNTS_REMOVE,
                        json!({ "kind": kind, "instance": instance }),
                    );
                }
                self.announce();
            }
            "accountRemoveCancel" => {
                self.settings_page.remove_account.clear();
                self.settings_page.sign_out_account.clear();
                self.announce();
            }
            "accountCreate" => {
                let kind = arg_str(args, 0).to_string();
                let name = arg_str(args, 1).to_string();
                let params = AccountsCreateParams {
                    kind,
                    name,
                    directory: None,
                };
                self.surface_call(
                    store,
                    "settings.accounts.changed",
                    methods::providers::ACCOUNTS_CREATE,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
                self.announce();
            }
            "accountSharing" => {
                let kind = arg_str(args, 0).to_string();
                let shared = arg_str(args, 1) == "shared";
                self.settings_edit(
                    store,
                    &format!("providers.{kind}.allow_lending"),
                    Json::Bool(shared),
                );
            }
            "acpSearch" => {
                self.settings_page.acp_search = arg_str(args, 0).to_string();
                self.announce();
            }
            "acpShowAll" => {
                self.settings_page.acp_show_all = !self.settings_page.acp_show_all;
                self.announce();
            }
            "acpRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "acpInstall" => {
                self.settings_page.acp_install_confirm = arg_str(args, 0).to_string();
                self.announce();
            }
            "acpInstallConfirm" => {
                let id = self.settings_page.acp_install_confirm.clone();
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_INSTALL,
                    json!({ "registry_id": id }),
                );
                self.announce();
            }
            "acpInstallCancel" => {
                self.settings_page.acp_install_confirm.clear();
                self.announce();
            }
            "acpOwn" => {
                let id = arg_str(args, 0).to_string();
                let program = arg_str(args, 1).to_string();
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_INSTALL,
                    json!({ "registry_id": id, "program": program }),
                );
                self.announce();
            }
            "acpAddLocalOpen" => {
                self.settings_page.acp_panel = ":local".to_string();
                self.announce();
            }
            "acpAddLocal" => {
                let params = AcpAddLocalParams {
                    name: arg_str(args, 0).to_string(),
                    program: arg_str(args, 1).to_string(),
                    args: arg_str(args, 2)
                        .split_whitespace()
                        .map(str::to_string)
                        .collect(),
                    env: std::collections::BTreeMap::new(),
                };
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_ADD_LOCAL,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
                self.announce();
            }
            "acpPanel" => {
                let instance = arg_str(args, 0).to_string();
                let panel = arg_str(args, 1).to_string();
                self.settings_page.acp_panel = format!("{instance}:{panel}");
                self.announce();
            }
            "acpForm" => {
                self.settings_page
                    .acp_form
                    .insert(arg_str(args, 0).to_string(), arg_str(args, 1).to_string());
                self.announce();
            }
            "acpUpdate" => {
                let instance = arg_str(args, 0).to_string();
                let params = AcpUpdateParams {
                    instance,
                    name: None,
                    program: self.settings_page.acp_form.get("program").cloned(),
                    args: self
                        .settings_page
                        .acp_form
                        .get("args")
                        .map(|args| args.split_whitespace().map(str::to_string).collect()),
                    env: std::collections::BTreeMap::new(),
                    upgrade: false,
                };
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_UPDATE,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
                self.announce();
            }
            "acpUpgrade" => {
                let params = AcpUpdateParams {
                    instance: arg_str(args, 0).to_string(),
                    name: None,
                    program: None,
                    args: None,
                    env: std::collections::BTreeMap::new(),
                    upgrade: true,
                };
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_UPDATE,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
                self.announce();
            }
            "acpSetSecret" => {
                let instance = arg_str(args, 0).to_string();
                let value = self
                    .settings_page
                    .acp_form
                    .get("key_value")
                    .cloned()
                    .unwrap_or_default();
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    "acp.agents.set_secret",
                    json!({ "instance": instance, "name": "API_KEY", "value": value }),
                );
                self.settings_page.acp_form.remove("key_value");
                self.announce();
            }
            "acpRemoveOpen" => {
                self.settings_page.acp_remove_confirm = arg_str(args, 0).to_string();
                self.announce();
            }
            "acpRemoveCancel" => {
                self.settings_page.acp_remove_confirm.clear();
                self.announce();
            }
            "acpRemove" => {
                let instance = self.settings_page.acp_remove_confirm.clone();
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_REMOVE,
                    json!({ "instance": instance }),
                );
                self.announce();
            }
            "acpSignIn" => {
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    methods::providers::ACCOUNTS_SIGN_IN,
                    json!({ "kind": "acp", "instance": arg_str(args, 0) }),
                );
                self.announce();
            }
            "pairingOpen" => {
                self.settings_page.pairing.open = true;
                self.settings_fetch_tab(store);
                self.announce();
            }
            "pairingClose" => {
                self.settings_page.pairing.open = false;
                self.announce();
            }
            "pairingRole" => {
                self.settings_page.pairing.role = arg_str(args, 0).to_string();
                self.announce();
            }
            "pairingElevated" => {
                self.settings_page.pairing.allow_elevated = arg_bool(args, 0);
                self.announce();
            }
            "pairingExpiry" => {
                self.settings_page.pairing.expiry_secs = arg_f64(args, 0) as u64;
                self.announce();
            }
            "pairingAddress" => {
                self.settings_page.pairing.address = arg_str(args, 0).to_string();
                self.announce();
            }
            "pairingCreate" => {
                let pairing = self.settings_page.pairing.clone();
                let mut params = json!({
                    "role": pairing.role,
                    "allow_elevated": pairing.allow_elevated,
                });
                if pairing.expiry_secs > 0 {
                    params["expires_in_secs"] = json!(pairing.expiry_secs);
                }
                self.settings_page.pairing.creating = true;
                self.surface_call(
                    store,
                    "settings.pairing.create",
                    methods::access::PAIRING_CREATE,
                    params,
                );
                self.announce();
            }
            "pairingCopy" => {
                self.settings_page
                    .toast("pairing-copy", "Copied pairing invitation", "");
                self.announce();
            }
            "tokenRevoke" => {
                self.surface_call(
                    store,
                    "settings.tokens.changed",
                    methods::access::TOKENS_REVOKE,
                    json!({ "token_id": arg_str(args, 0) }),
                );
                self.announce();
            }
            "tokenRevokeAll" => {
                self.surface_call(
                    store,
                    "settings.tokens.changed",
                    methods::access::TOKENS_REVOKE_ALL,
                    json!({ "except_self": true }),
                );
                self.announce();
            }
            "exposureToggle" => {
                self.surface_call(
                    store,
                    "settings.exposure",
                    "access.exposure.set",
                    json!({ "tailscale": arg_bool(args, 0) }),
                );
                self.announce();
            }
            "exposureMode" => {
                self.surface_call(
                    store,
                    "settings.exposure",
                    "access.exposure.set",
                    json!({ "tailscale": true, "mode": arg_str(args, 0) }),
                );
                self.announce();
            }
            "storageRefresh" => {
                self.settings_page.storage_phase = StoragePhase::Loading;
                self.surface_call(
                    store,
                    "settings.storage.stats",
                    methods::storage::STATS,
                    json!({}),
                );
                self.announce();
            }
            "storageReclaim" => {
                self.settings_page.storage_phase = StoragePhase::Reclaiming;
                self.surface_call(
                    store,
                    "settings.storage.reclaim",
                    methods::storage::RECLAIM,
                    json!({}),
                );
                self.announce();
            }
            "daemonUpdateCheck" => {
                self.settings_page.daemon_update_busy = true;
                self.surface_call(
                    store,
                    "settings.daemon_update.check",
                    methods::daemon_update::CHECK,
                    json!({}),
                );
                self.announce();
            }
            "daemonUpdateRun" => {
                self.settings_page.daemon_update_busy = true;
                self.surface_call(
                    store,
                    "settings.daemon_update.run",
                    methods::daemon_update::RUN,
                    json!({}),
                );
                self.announce();
            }
            "harnessUpdate" => {
                let kind = arg_str(args, 0).to_string();
                self.settings_page.harness_busy.push(kind.clone());
                self.surface_call(
                    store,
                    "settings.harness_run",
                    "harness_updates.run",
                    json!({ "kind": kind }),
                );
                self.announce();
            }
            "harnessUpdateAll" => {
                self.surface_call(
                    store,
                    "settings.harness_run",
                    "harness_updates.run_all",
                    json!({}),
                );
                self.announce();
            }
            "machinesRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "machinesEnabled" => {
                self.surface_call(
                    store,
                    "settings.network.changed",
                    "network.set_enabled",
                    json!({ "enabled": arg_bool(args, 0), "only_if_unconfigured": false }),
                );
                self.announce();
            }
            "machinesFollowUpdates" => {
                self.surface_call(
                    store,
                    "settings.network.changed",
                    "network.follow_updates.set",
                    json!({ "enabled": arg_bool(args, 0) }),
                );
                self.announce();
            }
            "machinesKeepReachable" => {
                self.surface_call(
                    store,
                    "settings.network.changed",
                    "network.keep_reachable.set",
                    json!({ "enabled": arg_bool(args, 0) }),
                );
                self.announce();
            }
            "machinePause" => {
                let id = arg_str(args, 0).to_string();
                let paused = self
                    .settings_page
                    .network_status
                    .as_ref()
                    .and_then(|status| status.get("members"))
                    .and_then(Json::as_array)
                    .and_then(|members| {
                        members
                            .iter()
                            .find(|member| json_str(member, "machine_id") == id)
                            .map(|member| json_bool(member, "paused"))
                    })
                    .unwrap_or(false);
                self.surface_call(
                    store,
                    "settings.network.changed",
                    "network.pause",
                    json!({ "machine_id": id, "paused": !paused }),
                );
                self.announce();
            }
            "machineRename" => {
                self.surface_call(
                    store,
                    "settings.network.changed",
                    "network.rename",
                    json!({ "machine_id": arg_str(args, 0), "name": arg_str(args, 1) }),
                );
                self.announce();
            }
            "machineRemoveOpen" => {
                self.settings_page.remove_machine = arg_str(args, 0).to_string();
                self.settings_page.remove_stolen = false;
                self.announce();
            }
            "machineRemoveStolen" => {
                self.settings_page.remove_stolen = arg_bool(args, 0);
                self.announce();
            }
            "machineRemoveConfirm" => {
                let id = self.settings_page.remove_machine.clone();
                self.surface_call(
                    store,
                    "settings.network.changed",
                    "network.remove",
                    json!({ "machine_id": id, "stolen": self.settings_page.remove_stolen, "also_remove": true }),
                );
                self.settings_page.remove_machine.clear();
                self.announce();
            }
            "machineDoctor" => {
                self.settings_page.doctor_busy = true;
                self.surface_call(
                    store,
                    "settings.network.doctor",
                    "network.doctor",
                    json!({}),
                );
                self.announce();
            }
            "machineShowCode" => {
                self.surface_call(
                    store,
                    "settings.network.code",
                    "network.code.create",
                    json!({}),
                );
                self.announce();
            }
            "machineJoinField" => {
                match arg_str(args, 0).as_str() {
                    "code" => self.settings_page.join_code = arg_str(args, 1).to_string(),
                    _ => self.settings_page.join_address = arg_str(args, 1).to_string(),
                }
                self.announce();
            }
            "machineJoin" => {
                self.surface_call(
                    store,
                    "settings.network.changed",
                    "network.join",
                    json!({ "code": self.settings_page.join_code, "address": self.settings_page.join_address }),
                );
                self.announce();
            }
            "machineAddFound" => {
                self.surface_call(
                    store,
                    "settings.network.changed",
                    "network.add",
                    json!({ "found_id": arg_str(args, 0) }),
                );
                self.announce();
            }
            "machineMergeFound" => {
                self.surface_call(
                    store,
                    "settings.network.changed",
                    "network.merge",
                    json!({ "found_id": arg_str(args, 0) }),
                );
                self.announce();
            }
            "machinesUpdateAll" => {
                self.surface_call(
                    store,
                    "settings.network.changed",
                    "network.update_all",
                    json!({}),
                );
                self.announce();
            }
            "machinesTailscale" => {
                self.settings_page.toast(
                    "tailscale",
                    "Install Tailscale so your machines can find each other.",
                    "",
                );
                self.announce();
            }
            "machinesIntro" => {
                self.settings_page.toast(
                    "machines-intro",
                    "Your machines form one network: threads, projects and settings follow you between them.",
                    "",
                );
                self.announce();
            }
            "outboxRetry" => {
                self.surface_call(
                    store,
                    "settings.network.changed",
                    "network.outbox.retry",
                    json!({ "id": arg_str(args, 0) }),
                );
                self.announce();
            }
            "outboxCancel" => {
                self.surface_call(
                    store,
                    "settings.network.changed",
                    "network.outbox.cancel",
                    json!({ "id": arg_str(args, 0) }),
                );
                self.announce();
            }
            "outboxCopy" => {
                self.settings_page.toast("outbox-copy", "Edit copied", "");
                self.announce();
            }
            "integrationsAgent" => {
                self.settings_page.integrations_agent = arg_str(args, 0).to_string();
                self.settings_fetch_tab(store);
                self.announce();
            }
            "integrationsProject" => {
                self.settings_page.integrations_project = arg_str(args, 0).to_string();
                self.settings_fetch_tab(store);
                self.announce();
            }
            "integrationsKind" => {
                self.settings_page.integrations_kind = arg_str(args, 0).to_string();
                self.announce();
            }
            "integrationsSearch" => {
                self.settings_page.integrations_search = arg_str(args, 0).to_string();
                self.announce();
            }
            "integrationsRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "integrationsChange" => {
                let id = arg_str(args, 0).to_string();
                let enabled = self
                    .settings_page
                    .integrations
                    .iter()
                    .find(|entry| json_str(entry, "id") == id)
                    .is_some_and(|entry| json_bool(entry, "enabled"));
                self.settings_page.integrations_busy = id.clone();
                self.surface_call(
                    store,
                    "settings.integrations.changed",
                    "integrations.change",
                    json!({
                        "project_id": self.settings_page.integrations_project,
                        "provider": self.settings_page.integrations_agent,
                        "id": id,
                        "kind": self.settings_page.integrations_kind,
                        "action": if enabled { "disable" } else { "enable" },
                    }),
                );
                self.announce();
            }
            "integrationsLogin" => {
                self.surface_call(
                    store,
                    "settings.integrations.changed",
                    "integrations.login",
                    json!({ "thread_id": self.selected_id.clone().unwrap_or_default(), "id": arg_str(args, 0) }),
                );
                self.announce();
            }
            "skillsFilter" => {
                self.settings_page.skills_filter = arg_str(args, 0).to_string();
                self.announce();
            }
            "skillsSearch" => {
                self.settings_page.skills_search = arg_str(args, 0).to_string();
                self.announce();
            }
            "skillsMore" => {
                self.settings_page.skills_show_all = true;
                self.announce();
            }
            "skillsRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "skillsCopy" => {
                self.surface_call(
                    store,
                    "settings.skills",
                    "skills.copy",
                    json!({ "name": arg_str(args, 0) }),
                );
                self.announce();
            }
            "skillsCopyMissing" => {
                self.surface_call(
                    store,
                    "settings.skills",
                    "skills.copy",
                    json!({ "machine_id": arg_str(args, 0) }),
                );
                self.announce();
            }
            "pluginsFilter" => {
                self.settings_page.plugins_filter = arg_str(args, 0).to_string();
                self.announce();
            }
            "pluginsSearch" => {
                self.settings_page.plugins_search = arg_str(args, 0).to_string();
                self.announce();
            }
            "pluginsRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "pluginsCopy" => {
                self.surface_call(
                    store,
                    "settings.plugins",
                    "plugins.copy",
                    json!({ "key": arg_str(args, 0) }),
                );
                self.announce();
            }
            "projectsSelect" => {
                self.settings_page.projects_selected = arg_str(args, 0).to_string();
                self.settings_page.worktrees_loaded = false;
                self.settings_fetch_tab(store);
                self.announce();
            }
            "worktreesRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "worktreeUsage" => {
                self.surface_call(
                    store,
                    "settings.worktree.usage",
                    "cleanup.worktree.usage",
                    json!({ "project_id": self.settings_page.projects_selected, "path": arg_str(args, 0) }),
                );
                self.announce();
            }
            "worktreeClean" => {
                self.surface_call(
                    store,
                    "settings.worktree.clean",
                    "cleanup.worktree.clean",
                    json!({ "project_id": self.settings_page.projects_selected, "path": arg_str(args, 0) }),
                );
                self.announce();
            }
            "computerSetup" => {
                self.surface_call(
                    store,
                    "settings.computer.changed",
                    "computer.setup",
                    json!({ "action": arg_str(args, 0) }),
                );
                self.announce();
            }
            "computerNoteEdit" => {
                let id = arg_str(args, 0).to_string();
                self.settings_page.note_text = self
                    .settings_page
                    .computer_notes
                    .iter()
                    .find(|note| json_str(note, "id") == id)
                    .map_or_else(String::new, |note| json_str(note, "text"));
                self.settings_page.note_edit = id;
                self.announce();
            }
            "computerNoteText" => {
                self.settings_page.note_text = arg_str(args, 1).to_string();
                self.announce();
            }
            "computerNoteSave" => {
                let id = arg_str(args, 0).to_string();
                let app = self
                    .settings_page
                    .computer_notes
                    .iter()
                    .find(|note| json_str(note, "id") == id)
                    .map_or_else(String::new, |note| json_str(note, "app"));
                self.surface_call(
                    store,
                    "settings.computer.changed",
                    "computer.notes.set",
                    json!({ "id": id, "app": app, "text": self.settings_page.note_text }),
                );
                self.settings_page.note_edit.clear();
                self.announce();
            }
            "computerNoteDelete" => {
                let id = arg_str(args, 0).to_string();
                if let Some(note) = self
                    .settings_page
                    .computer_notes
                    .iter()
                    .find(|note| json_str(note, "id") == id)
                    .cloned()
                {
                    let app = json_str(&note, "app");
                    self.settings_page.deleted_note = Some(note);
                    self.settings_page.toast(
                        "computer-note-delete",
                        &format!("Deleted the notes on {app}"),
                        "Undo",
                    );
                }
                self.surface_call(
                    store,
                    "settings.computer.changed",
                    "computer.notes.set",
                    json!({ "id": id, "delete": true }),
                );
                self.announce();
            }
            "computerNoteUndo" => {
                if let Some(note) = self.settings_page.deleted_note.take() {
                    self.surface_call(
                        store,
                        "settings.computer.changed",
                        "computer.notes.set",
                        note,
                    );
                }
                self.announce();
            }
            "computerAllowedRemove" => {
                let app = arg_str(args, 0).to_string();
                let mut allowed: Vec<String> = self
                    .settings_page
                    .doc()
                    .extra
                    .get("computer_use")
                    .and_then(|computer| computer.get("allowed_apps"))
                    .and_then(Json::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(|entry| entry.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                allowed.retain(|entry| entry != &app);
                self.settings_edit(store, "computer_use.allowed_apps", json!(allowed));
            }
            "antigravityKey" => {
                let value = arg_str(args, 0).to_string();
                self.settings_edit(
                    store,
                    "antigravity.has_api_key",
                    Json::Bool(!value.is_empty()),
                );
            }
            _ => return Ok(Answer::Now(shapes::Reply { ok: true }.to_value())),
        }
        Ok(Answer::Now(shapes::Reply { ok: true }.to_value()))
    }
}

/// Variant material as stored in `appearance.json`.
#[must_use]
pub fn material_json(material: &VariantMaterial) -> Json {
    json!({
        "material": material_wire(material.material),
        "sidebarOpacity": material.sidebar_opacity,
        "contentOpacity": material.content_opacity,
        "lastContentOpacity": material.last_content_opacity,
        "blur": material.blur,
        "surfaceOpacity": material.surface_opacity,
    })
}

/// Variant material from its stored form.
#[must_use]
pub fn material_from_json(value: &Json, platform: MaterialPlatform, dark: bool) -> VariantMaterial {
    let defaults = VariantMaterial::defaults(
        if dark {
            MaterialVariant::Dark
        } else {
            MaterialVariant::Light
        },
        platform,
    );
    let get_u8 = |key: &str, fallback: u8| -> u8 {
        value
            .get(key)
            .and_then(Json::as_u64)
            .map_or(fallback, |number| number.min(255) as u8)
    };
    VariantMaterial {
        material: value
            .get("material")
            .and_then(Json::as_str)
            .map_or(defaults.material, material_from_wire),
        sidebar_opacity: get_u8("sidebarOpacity", defaults.sidebar_opacity),
        content_opacity: get_u8("contentOpacity", defaults.content_opacity),
        last_content_opacity: get_u8("lastContentOpacity", defaults.last_content_opacity),
        blur: value
            .get("blur")
            .and_then(Json::as_u64)
            .map(|number| number.min(255) as u8),
        surface_opacity: value
            .get("surfaceOpacity")
            .and_then(Json::as_u64)
            .map(|number| number.min(255) as u8),
    }
}

impl Koko {
    /// The next local-prefs file read in the load sequence.
    pub fn settings_prefs_request(&self) -> Request {
        let path = match self.settings_page.load_step {
            0 => APPEARANCE_PATH,
            1 => APP_PREFS_PATH,
            2 => GPUX_UI_PATH,
            _ => NOTES_HOME_PATH,
        };
        crate::host::storage_request("fs.readFile", json!({ "path": path }))
    }

    /// Folds one prefs-file read; returns the next answer, if any.
    pub fn settings_parse(&mut self, source: &str, outcome: Outcome) -> Option<Answer> {
        if source == "settingsPersist" {
            match self.settings_page.persist_file.as_str() {
                "appearance" => {
                    self.settings_page.dirty.appearance = false;
                    if crate::host::storage_response(outcome).is_err() {
                        self.settings_page.appearance_problem =
                            "Couldn\u{2019}t save the appearance.".to_string();
                        self.settings_page.toast(
                            "appearance-save",
                            "Couldn\u{2019}t save the theme.",
                            "Change it in Settings \u{203a} Appearance.",
                        );
                    } else {
                        self.settings_page.appearance_problem.clear();
                    }
                }
                "app" => self.settings_page.dirty.app = false,
                "gpuix" => self.settings_page.dirty.gpuix = false,
                "notes" => self.settings_page.dirty.notes = false,
                _ => {}
            }
            self.settings_page.persist_file.clear();
            self.announce();
            return Some(Answer::Now(shapes::Reply { ok: true }.to_value()));
        }
        if !source.starts_with("settings") && !source.starts_with("onboarding") {
            return None;
        }
        if self.settings_page.prefs_loaded {
            return None;
        }
        let text = crate::host::storage_response(outcome)
            .ok()
            .and_then(|result| {
                result
                    .get("base64")
                    .and_then(Json::as_str)
                    .map(str::to_string)
            })
            .and_then(|encoded| crate::base64_decode(&encoded).ok())
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .unwrap_or_default();
        let parsed: Json = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
        match self.settings_page.load_step {
            0 => self.settings_apply_appearance(&parsed),
            1 => self.settings_apply_app_prefs(&parsed),
            2 => self.settings_apply_gpuix(&parsed),
            _ => self.settings_apply_notes_home(&parsed),
        }
        self.settings_page.load_step += 1;
        if self.settings_page.load_step < 4 {
            return Some(Answer::Later(self.settings_prefs_request()));
        }
        self.settings_page.prefs_loaded = true;
        self.announce();
        let ctx = self.settings_ctx();
        Some(Answer::Now(self.settings_page.state_view(&ctx).to_value()))
    }

    fn settings_apply_appearance(&mut self, parsed: &Json) {
        let platform = self.settings_page.platform;
        self.settings_page.prefs.theme = parsed
            .get("theme")
            .and_then(Json::as_str)
            .map_or(ThemePreference::System, theme_from_wire);
        if let Some(window) = parsed.get("window") {
            if let Some(dark) = window.get("dark") {
                self.settings_page.prefs.dark_material = material_from_json(dark, platform, true);
            }
            if let Some(light) = window.get("light") {
                self.settings_page.prefs.light_material =
                    material_from_json(light, platform, false);
            }
        }
        self.settings_page.backdrop_dark = json_str(parsed, "backdropDark");
        if self.settings_page.backdrop_dark.is_empty() {
            self.settings_page.backdrop_dark = "mica".to_string();
        }
        self.settings_page.backdrop_light = json_str(parsed, "backdropLight");
        if self.settings_page.backdrop_light.is_empty() {
            self.settings_page.backdrop_light = "mica".to_string();
        }
    }

    fn settings_apply_app_prefs(&mut self, parsed: &Json) {
        self.settings_page.app_extra = parsed.clone();
        if let Some(zoom) = parsed.get("ui.zoom").and_then(Json::as_f64) {
            self.settings_page.prefs.ui_zoom = ZOOM_STEPS[nearest_zoom_index(zoom)];
        }
        if let Some(density) = parsed.get("transcript.density").and_then(Json::as_str) {
            self.settings_page.prefs.transcript_density = density_from_wire(density);
        }
    }

    fn settings_apply_gpuix(&mut self, parsed: &Json) {
        self.settings_page.gpuix_extra = parsed.clone();
        let prefs = &mut self.settings_page.prefs;
        if let Some(ask) = parsed.get("koko.askBeforeClose").and_then(Json::as_bool) {
            prefs.ask_before_close = ask;
        }
        if let Some(wrap) = parsed.get("koko.files.wrap").and_then(Json::as_bool) {
            prefs.file_wrap = wrap;
        }
        prefs.file_editor = parsed
            .get("koko.files.editor")
            .and_then(Json::as_str)
            .map(str::to_string);
        prefs.onboarding_completed = parsed
            .get("koko.onboarding.completed")
            .and_then(Json::as_bool)
            .unwrap_or(false);
    }

    fn settings_apply_notes_home(&mut self, parsed: &Json) {
        if let Some(home) = parsed.get("globalHome").and_then(Json::as_str) {
            self.settings_page.prefs.global_notes_home = notes_home_from_wire(home);
        }
    }

    /// The appearance file body.
    #[must_use]
    pub fn appearance_body(&self) -> String {
        json!({
            "version": 3,
            "theme": theme_wire(self.settings_page.prefs.theme),
            "window": {
                "dark": material_json(&self.settings_page.prefs.dark_material),
                "light": material_json(&self.settings_page.prefs.light_material),
            },
            "backdropDark": self.settings_page.backdrop_dark,
            "backdropLight": self.settings_page.backdrop_light,
        })
        .to_string()
    }

    /// The app-prefs file body (unknown keys preserved).
    #[must_use]
    pub fn app_prefs_body(&self) -> String {
        let mut body = self.settings_page.app_extra.clone();
        if !body.is_object() {
            body = json!({});
        }
        body["ui.zoom"] = json!(self.settings_page.prefs.ui_zoom);
        body["transcript.density"] =
            json!(density_wire(self.settings_page.prefs.transcript_density));
        body.to_string()
    }

    /// The gpuix-ui file body (unknown keys preserved).
    #[must_use]
    pub fn gpuix_body(&self) -> String {
        let mut body = self.settings_page.gpuix_extra.clone();
        if !body.is_object() {
            body = json!({});
        }
        let prefs = &self.settings_page.prefs;
        body["koko.askBeforeClose"] = json!(prefs.ask_before_close);
        body["koko.files.wrap"] = json!(prefs.file_wrap);
        body["koko.files.editor"] = json!(prefs.file_editor);
        body["koko.onboarding.completed"] = json!(prefs.onboarding_completed);
        body.to_string()
    }

    /// The notes-home file body.
    #[must_use]
    pub fn notes_home_body(&self) -> String {
        json!({ "globalHome": notes_home_wire(self.settings_page.prefs.global_notes_home) })
            .to_string()
    }

    /// Marks onboarding completed (finish + returning-user marker).
    pub fn settings_mark_onboarding_completed(&mut self) {
        self.settings_page.prefs.onboarding_completed = true;
        self.settings_page.dirty.gpuix = true;
    }

    /// Settings tick: debounced prefs persist + token polling.
    pub fn settings_tick(&mut self, store: &mut Store) -> Option<Request> {
        if self.settings_page.pairing.open {
            let now = crate::host::monotonic_ms(store);
            if now - self.settings_page.last_tokens_poll_ms >= 5000.0 {
                self.settings_page.last_tokens_poll_ms = now;
                self.surface_call(
                    store,
                    "settings.tokens",
                    methods::access::TOKENS_LIST,
                    json!({}),
                );
            }
        }
        if !self.settings_page.prefs_loaded || !self.settings_page.persist_file.is_empty() {
            return None;
        }
        let dirty = self.settings_page.dirty;
        if !(dirty.appearance || dirty.app || dirty.gpuix || dirty.notes) {
            return None;
        }
        let now = crate::host::monotonic_ms(store);
        if now - self.settings_page.last_persist_ms < 400.0 {
            return None;
        }
        self.settings_page.last_persist_ms = now;
        let (name, path, body) = if dirty.appearance {
            ("appearance", APPEARANCE_PATH, self.appearance_body())
        } else if dirty.app {
            ("app", APP_PREFS_PATH, self.app_prefs_body())
        } else if dirty.gpuix {
            ("gpuix", GPUX_UI_PATH, self.gpuix_body())
        } else {
            ("notes", NOTES_HOME_PATH, self.notes_home_body())
        };
        self.settings_page.persist_file = name.to_string();
        Some(crate::host::storage_request(
            "fs.atomicWriteFile",
            json!({ "path": path, "text": body }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koko_core::settings::MaskState;
    use koko_core::settings_model::SETTINGS_TABS;

    fn ctx() -> SettingsCtx {
        SettingsCtx {
            providers: vec![ProviderStatus {
                kind: "claude-code".to_string(),
                display_name: "Claude Code".to_string(),
                available: true,
                binary_path: Some("/usr/bin/claude".to_string()),
                version: Some("1.0".to_string()),
                unavailable_reason: None,
                supported_permission_modes: Vec::new(),
                supports_fork: false,
                supports_model_switch: false,
                supports_effort_switch: false,
                supported_efforts: Vec::new(),
                models: Vec::new(),
                instances: Vec::new(),
            }],
            projects: vec![("p1".to_string(), "Alpha".to_string(), "/alpha".to_string())],
            machine_name: "This computer".to_string(),
            local_daemon: true,
            editors: vec!["Code".to_string()],
            connected: true,
            app_version: "1.0".to_string(),
            daemon_version: "0.1.6".to_string(),
            privacy: PrivacyMask::default(),
        }
    }

    fn loaded_ui() -> SettingsUi {
        SettingsUi {
            store: Some(SettingsStore::new(Settings::default())),
            prefs_loaded: true,
            providers_loaded: true,
            ..SettingsUi::default()
        }
    }

    #[test]
    fn tab_catalog_has_fifteen_tabs() {
        assert_eq!(SETTINGS_TABS.len(), 15);
        let ui = SettingsUi::default();
        assert_eq!(ui.tabs().len(), 15);
    }

    #[test]
    fn search_filters_tabs() {
        let ui = SettingsUi {
            search: "appearance".to_string(),
            ..SettingsUi::default()
        };
        let tabs = ui.tabs();
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].id, "appearance");
    }

    #[test]
    fn general_rows_carry_verbatim_copy() {
        let ui = loaded_ui();
        let sections = ui.sections(&ctx());
        let titles: Vec<&str> = sections
            .iter()
            .flat_map(|section| section.rows.iter().map(|row| row.title.as_str()))
            .collect();
        assert!(titles.contains(&"Default agent"));
        assert!(titles.contains(&"Use a worktree for new threads"));
        let permissions = sections
            .iter()
            .flat_map(|section| &section.rows)
            .find(|row| row.id == "permissions")
            .expect("permissions row");
        assert_eq!(
            permissions.description,
            "Asks before every edit, command, and network call."
        );
        assert_eq!(permissions.test_id, "settings-permissions");
    }

    #[test]
    fn background_rows_use_reference_labels() {
        let mut ui = loaded_ui();
        ui.tab = SettingsTab::Background;
        let sections = ui.sections(&ctx());
        let titles: Vec<&str> = sections[0]
            .rows
            .iter()
            .map(|row| row.title.as_str())
            .collect();
        assert!(titles.contains(&"Release idle agents after"));
        assert!(titles.contains(&"Keep idle agents warm"));
        assert!(titles.contains(&"Exit the daemon after"));
    }

    #[test]
    fn mixed_mark_surfaces_on_shared_rows() {
        let mut ui = loaded_ui();
        ui.network_fields = vec![NetworkField {
            path: "default_provider".to_string(),
            values: vec![
                NetworkFieldValue {
                    machine_id: "a".to_string(),
                    machine_name: "Studio".to_string(),
                    is_self: true,
                    value: Some(json!("claude-code")),
                },
                NetworkFieldValue {
                    machine_id: "b".to_string(),
                    machine_name: "Laptop".to_string(),
                    is_self: false,
                    value: Some(json!("codex")),
                },
            ],
            pending_machines: Vec::new(),
        }];
        let sections = ui.sections(&ctx());
        let row = sections
            .iter()
            .flat_map(|section| &section.rows)
            .find(|row| row.id == "default-agent")
            .expect("default agent row");
        assert!(row.mixed);
        assert_eq!(row.mixed_items.len(), 2);
        assert!(row.mixed_lines.contains("Studio (this computer)"));
    }

    #[test]
    fn storage_states_render_honestly() {
        let mut ui = loaded_ui();
        ui.tab = SettingsTab::Storage;
        let sections = ui.sections(&ctx());
        assert_eq!(
            sections[0].rows[0].title,
            "Koko could not read the sizes. Reopen this page to try again."
        );
        ui.storage = Some(StorageStats {
            total_bytes: 15_000_000,
            categories: vec![
                json!({ "id": "database", "bytes": 10_000_000 }),
                json!({ "id": "assets", "bytes": 5_000_000 }),
            ],
            extra: [("reclaimable_bytes".to_string(), json!(100_000_000))]
                .into_iter()
                .collect(),
        });
        ui.storage_phase = StoragePhase::Ready;
        let sections = ui.sections(&ctx());
        let reclaim = sections[0]
            .rows
            .iter()
            .find(|row| row.id == "storage-reclaim")
            .expect("reclaim row");
        assert!(reclaim.description.contains("Compacts the database"));
        assert!(!reclaim.disabled);
    }

    #[test]
    fn pairing_elevated_blocks_create() {
        let mut ui = loaded_ui();
        ui.pairing.role = "admin".to_string();
        let view = ui.state_view(&ctx());
        assert!(view.pairing_create_disabled);
        ui.pairing.allow_elevated = true;
        assert!(!ui.state_view(&ctx()).pairing_create_disabled);
    }

    #[test]
    fn orchestration_defaults_match_reference() {
        let view = orchestration_view(&Settings::default());
        assert_eq!(view.max_active_children, 4);
        assert_eq!(view.lead_max_children, 6);
        assert_eq!(view.max_depth, 2);
        assert_eq!(view.rotation_budget, 200_000);
    }

    #[test]
    fn format_bytes_is_human() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
    }

    #[test]
    fn worktree_lines_are_verbatim() {
        let line = worktree_clean_line(&json!({
            "freed_bytes": 0,
            "removed": false,
            "kept": [{ "path": "target", "reason": "git tracks files in it" }],
        }));
        assert!(line.contains("Nothing to remove."));
        assert!(line.contains("Kept target: git tracks files in it."));
    }

    #[test]
    fn account_rows_mask_email_when_privacy_on() {
        let ui = SettingsUi {
            accounts_loaded: true,
            accounts: vec![
                serde_json::from_value(json!({
                    "provider": {"kind": "claude-code", "instance": "default"},
                    "name": "Claude",
                    "identity": {"email": "grope@example.com", "plan": "Max"},
                    "status": "signed_in",
                }))
                .expect("account summary"),
            ],
            ..Default::default()
        };
        let mut masked = ctx();
        masked.privacy.set(MaskState::Masked);
        let sections = ui.accounts_sections(&masked);
        let desc = &sections[0]
            .rows
            .iter()
            .find(|row| row.control == "account" && row.title == "Claude")
            .expect("account row")
            .description;
        assert!(!desc.contains("grope@example.com"), "{desc}");
        assert!(desc.contains("Max"), "{desc}");
        let plain = ui.accounts_sections(&ctx());
        assert!(
            plain[0]
                .rows
                .iter()
                .any(|row| row.description.contains("grope@example.com"))
        );
    }

    #[test]
    fn pairing_and_device_codes_mask_when_privacy_on() {
        let mut ui = loaded_ui();
        ui.pairing.open = true;
        ui.pairing.code = "123 456".to_string();
        ui.add_account.user_code = "WXYZ-9876".to_string();
        let mut masked = ctx();
        masked.privacy.set(MaskState::Masked);
        let view = ui.state_view(&masked);
        assert!(!view.pairing_code.contains("123"), "{}", view.pairing_code);
        assert!(!view.add_account_user_code.contains("WXYZ"));
        let rows = ui.pairing_rows("this machine", masked.privacy);
        let code_row = rows
            .iter()
            .find(|row| row.id == "pairing-code")
            .expect("pairing code row");
        assert!(!code_row.title.contains("123"), "{}", code_row.title);
        // Display-only: stored codes still copy/submit verbatim,
        // and unmasked rendering is unchanged.
        assert_eq!(ui.pairing.code, "123 456");
        assert_eq!(ui.state_view(&ctx()).pairing_code, "123 456");
        assert_eq!(ui.state_view(&ctx()).add_account_user_code, "WXYZ-9876");
    }
}
