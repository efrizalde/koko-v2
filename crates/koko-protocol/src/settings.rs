//! Settings, accounts, access and ACP-agent wire types (M5).
//!
//! `Settings` round-trips the daemon's whole document: fields this
//! client edits are typed, everything else rides in `extra` so an
//! update never drops daemon-side state it does not model.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::composer::PermissionMode;

/// Which releases the app and daemon move to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UpdateTrack {
    /// Stable releases.
    #[default]
    Stable,
    /// Development releases.
    Dev,
    /// A track this client does not know.
    #[serde(other)]
    Unknown,
}

/// How long a thread goes without a turn before it moves to Older.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OlderAfter {
    /// Never move to Older.
    Never,
    /// After three days.
    ThreeDays,
    /// After seven days.
    #[default]
    SevenDays,
    /// After thirty days.
    ThirtyDays,
    /// A value this client does not know.
    #[serde(other)]
    Unknown,
}

/// One provider account inside [`ProviderSettings`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ProviderAccount {
    /// Account display name.
    #[serde(default)]
    pub name: String,
    /// Account config directory.
    #[serde(default)]
    pub directory: String,
    /// Accent color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Signed-in email.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// Plan label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// ACP agent definition (kind `acp` only), raw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp: Option<Value>,
}

/// Per-provider settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ProviderSettings {
    /// Accounts by instance id.
    #[serde(default)]
    pub accounts: BTreeMap<String, ProviderAccount>,
    /// Default account instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_account: Option<String>,
    /// Per-project account overrides (project path → instance).
    #[serde(default)]
    pub project_accounts: BTreeMap<String, String>,
    /// Binary path override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary: Option<String>,
    /// Default model for the provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Extra environment for the provider process.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Everything else (OMP profiles, idle compaction, lending).
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Background-activity settings (minutes/counts; 0 = off).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundSettings {
    /// Minutes before an idle session is released.
    #[serde(default = "default_session_idle")]
    pub session_idle_minutes: u32,
    /// Most idle sessions kept.
    #[serde(default = "default_max_idle")]
    pub max_idle_sessions: u32,
    /// Minutes before an idle terminal closes.
    #[serde(default = "default_terminal_idle")]
    pub terminal_idle_minutes: u32,
    /// Minutes before the daemon exits when idle (0 = never).
    #[serde(default)]
    pub daemon_idle_exit_minutes: u32,
    /// Save power on battery.
    #[serde(default)]
    pub save_power_on_battery: bool,
}

fn default_session_idle() -> u32 {
    10
}
fn default_max_idle() -> u32 {
    4
}
fn default_terminal_idle() -> u32 {
    60
}

impl Default for BackgroundSettings {
    fn default() -> Self {
        Self {
            session_idle_minutes: default_session_idle(),
            max_idle_sessions: default_max_idle(),
            terminal_idle_minutes: default_terminal_idle(),
            daemon_idle_exit_minutes: 0,
            save_power_on_battery: false,
        }
    }
}

/// Question-deadline settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskDeadlineSettings {
    /// Deadlines allowed at all.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Longest wait an agent may set, seconds.
    #[serde(default = "default_deadline_max")]
    pub max_seconds: u64,
}

fn default_true() -> bool {
    true
}
fn default_deadline_max() -> u64 {
    900
}

impl Default for AskDeadlineSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_seconds: default_deadline_max(),
        }
    }
}

/// The daemon settings document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct Settings {
    /// Provider for new threads.
    #[serde(default = "default_provider")]
    pub default_provider: String,
    /// Providers unavailable for new work.
    #[serde(default)]
    pub disabled_providers: Vec<String>,
    /// Permission mode for new threads.
    #[serde(default)]
    pub default_permission_mode: PermissionMode,
    /// New threads get worktrees by default.
    #[serde(default)]
    pub worktrees_default: bool,
    /// Remove clean merged worktrees on archive.
    #[serde(default)]
    pub automatic_worktree_cleanup: bool,
    /// Generate thread titles with a model.
    #[serde(default = "default_true")]
    pub generate_titles: bool,
    /// Provider used for titles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_provider: Option<String>,
    /// Per-provider settings by kind.
    #[serde(default)]
    pub providers: BTreeMap<String, ProviderSettings>,
    /// Show agent notifications.
    #[serde(default = "default_true")]
    pub notifications: bool,
    /// Update harnesses automatically when idle.
    #[serde(default)]
    pub auto_update_harnesses: bool,
    /// Check harness versions daily.
    #[serde(default = "default_true")]
    pub check_harness_versions: bool,
    /// Update the daemon automatically when idle.
    #[serde(default)]
    pub auto_update_daemon: bool,
    /// Release track.
    #[serde(default)]
    pub update_track: UpdateTrack,
    /// Background-activity settings.
    #[serde(default)]
    pub background: BackgroundSettings,
    /// MCP servers the Coordinator may use, by harness kind.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub coordinator_mcp_servers: BTreeMap<String, Vec<String>>,
    /// Give new sessions a short guide to Koko.
    #[serde(default = "default_true")]
    pub tell_agents_about_koko: bool,
    /// Question-deadline settings.
    #[serde(default)]
    pub ask_deadlines: AskDeadlineSettings,
    /// Older-group threshold.
    #[serde(default)]
    pub older_after: OlderAfter,
    /// Everything else (access, computer use, orchestration,
    /// network, compaction, `accounts_shared`, `thread_cleanup`, …).
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

fn default_provider() -> String {
    "claude-code".to_string()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            default_provider: default_provider(),
            disabled_providers: Vec::new(),
            default_permission_mode: PermissionMode::default(),
            worktrees_default: false,
            automatic_worktree_cleanup: false,
            generate_titles: true,
            title_provider: None,
            providers: BTreeMap::new(),
            notifications: true,
            auto_update_harnesses: false,
            check_harness_versions: true,
            auto_update_daemon: false,
            update_track: UpdateTrack::default(),
            background: BackgroundSettings::default(),
            coordinator_mcp_servers: BTreeMap::new(),
            tell_agents_about_koko: true,
            ask_deadlines: AskDeadlineSettings::default(),
            older_after: OlderAfter::default(),
            extra: BTreeMap::new(),
        }
    }
}

/// `settings.update` params.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsUpdateParams {
    /// The whole edited document.
    pub settings: Settings,
    /// The document edited from (daemon keeps concurrent fields).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Settings>,
}

/// `providers.accounts.create` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountsCreateParams {
    /// Provider kind.
    pub kind: String,
    /// Account name.
    pub name: String,
    /// Config directory (daemon picks when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
}

/// `providers.accounts.update` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountsUpdateParams {
    /// Provider kind.
    pub kind: String,
    /// Account instance.
    pub instance: String,
    /// New name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// New color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// `providers.accounts.sign_out` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountsSignOutParams {
    /// Provider kind.
    pub kind: String,
    /// Account instance.
    pub instance: String,
    /// Confirms signing out the terminal/default account.
    #[serde(default)]
    pub confirm_terminal: bool,
}

/// `access.pairing.create` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PairingCreateParams {
    /// Device label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Role (`agent` default; elevated needs `allow_elevated`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Allow operator/admin roles.
    #[serde(default)]
    pub allow_elevated: bool,
}

/// `access.pairing.create` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PairingCreateResult {
    /// The 6-digit code.
    #[serde(default)]
    pub code: String,
    /// When the code expires (RFC 3339).
    #[serde(default)]
    pub expires_at: String,
    /// Endpoints the device can reach.
    #[serde(default)]
    pub endpoints: Vec<String>,
}

/// One paired-device token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AccessToken {
    /// Token id.
    #[serde(default)]
    pub id: String,
    /// Device label.
    #[serde(default)]
    pub label: String,
    /// Granted scopes.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Creation time.
    #[serde(default)]
    pub created_at: String,
    /// Last use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<String>,
    /// Revoked.
    #[serde(default)]
    pub revoked: bool,
    /// Role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

/// `access.tokens.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AccessTokensResult {
    /// All tokens.
    #[serde(default)]
    pub tokens: Vec<AccessToken>,
}

/// One ACP agent from `acp.agents.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AcpAgentSummary {
    /// Account instance id.
    #[serde(default)]
    pub instance: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Agent definition (raw: source/program/args/env).
    #[serde(default)]
    pub agent: Value,
    /// Newer version available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    /// Problem with the agent, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// Permission modes the agent offers.
    #[serde(default)]
    pub permission_modes: Vec<String>,
}

/// `acp.agents.list` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AcpAgentsListResult {
    /// Installed ACP agents.
    #[serde(default)]
    pub agents: Vec<AcpAgentSummary>,
}

/// `acp.agents.add_local` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcpAddLocalParams {
    /// Display name.
    pub name: String,
    /// Program to run.
    pub program: String,
    /// Program arguments.
    #[serde(default)]
    pub args: Vec<String>,
    /// Environment.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// `acp.agents.update` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcpUpdateParams {
    /// Account instance.
    pub instance: String,
    /// New name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// New program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// New arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    /// Environment (whole map).
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Upgrade to the latest registry version.
    #[serde(default)]
    pub upgrade: bool,
}

/// One registry agent from `acp.registry.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AcpRegistryAgent {
    /// Registry id.
    #[serde(default)]
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Latest version.
    #[serde(default)]
    pub version: String,
    /// Description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Why it cannot install here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<String>,
}

/// `acp.registry.list` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AcpRegistryResult {
    /// Registry agents.
    #[serde(default)]
    pub agents: Vec<AcpRegistryAgent>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_preserves_unknown_fields() {
        let raw = serde_json::json!({
            "default_provider": "codex",
            "default_permission_mode": "auto",
            "notifications": false,
            "computer_use": {"enabled": true},
            "future_field": [1, 2, 3]
        });
        let settings: Settings = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(settings.default_provider, "codex");
        assert!(!settings.notifications);
        let out = serde_json::to_value(&settings).unwrap();
        assert_eq!(out["computer_use"]["enabled"], true);
        assert_eq!(out["future_field"][2], 3);
        assert_eq!(out["default_permission_mode"], "auto");
    }
}
