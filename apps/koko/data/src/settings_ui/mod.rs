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
    ASK_DEADLINE_CHOICES, BackgroundField, COMPACTION_THRESHOLD_ERROR, CoordinatorAutonomy,
    CoordinatorWorkspace, GlobalNotesHome, LocalPrefs, MaterialKind, MaterialPlatform,
    MaterialVariant, McpAccess, NetworkField, NetworkFieldValue, OLDER_CHOICES, ProviderAccess,
    READ_FAILED_LINE, READ_RETRY_LABEL, ROTATION_BUDGET_CHOICES, SEARCH_PLACEHOLDER, SETTINGS_TABS,
    SettingsStore, SettingsTab, SwitchState, SystemTheme, ThemePreference, TranscriptDensity,
    TranslucencyScope, VariantMaterial, WindowChoice, ZOOM_FIT_LINE, ZOOM_STEPS, is_shared_field,
    mixed_mark, mixed_use_items, nearest_zoom_index, no_match_text, older_after_label,
    permission_mode_name, search_enter_pick, search_settings, settings_value_at,
    validate_ask_deadline_max, validate_background_value, validate_compaction_threshold,
    validate_delegation_depth, validate_max_children, validate_rotation_budget, zoom_label,
    zoom_step_fits,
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
use crate::{Koko, arg_f64, arg_index, arg_str, arg_str_opt, arg_u64};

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

/// A stored switch read as its typed state (missing reads off,
/// matching `json_bool`).
fn json_switch(value: &Json, key: &str) -> SwitchState {
    if json_bool(value, key) {
        SwitchState::On
    } else {
        SwitchState::Off
    }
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

mod accounts;
mod acp;
mod agents;
mod appearance;
mod computer;
mod domain_accounts;
mod domain_integrations;
mod domain_machines;
mod events;
mod integrations;
mod machines;
mod mutations;
mod prefs;
mod sections;
mod state;
mod store;
mod system;
#[cfg(test)]
mod tests;
mod view;
mod wire;

pub use accounts::*;
// Re-exported to preserve `settings_ui::` paths; the parent module is
// crate-private, so an unused glob here is not dead code.
#[allow(
    unused_imports,
    reason = "glob re-export preserves settings_ui:: paths; parent is crate-private"
)]
pub use acp::*;
pub use appearance::*;
#[allow(
    unused_imports,
    reason = "glob re-export preserves settings_ui:: paths; parent is crate-private"
)]
pub use prefs::*;
pub use sections::*;
pub use state::*;
pub use view::*;
pub use wire::*;

use sections::{button_row, note_row, provider_label, select_row, switch_row};
use view::tab_icon;
