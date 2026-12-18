//! Settings, accounts, and usage wire types (M6).
//!
//! Shapes verified against koko main `b482d8f` (v0.3.2):
//! `crates/koko-protocol/src/methods.rs` (`settings.get/update`,
//! `usage.summary/limits/quota_sources.*/reset_credit.redeem`,
//! `providers.accounts.list`, `accounts.offers`) and `model.rs`
//! (`Settings`, `UsageSettings`, `UsageLimit`, `ProviderKind`).
//!
//! Two deliberate choices, both about drift:
//! - `Settings` is a whole document the daemon owns and other machines
//!   edit. [`SettingsDocument`] preserves every field verbatim
//!   (including ones this client does not know yet) so an update can
//!   never silently drop a newer daemon's settings. Typed accessors
//!   cover only the fields M6 surfaces.
//! - Provider kinds stay `String` (`"claude-code"`, `"codex"`, ...).
//!   Main already grew `grok-build` and `acp` past older clients; an
//!   unknown kind must round-trip, not fail the whole decode.
//!
//! Privacy masking (#1130) and icon packs (#1087/#1100) are per-device
//! client state in main, not daemon settings, so they have no wire
//! types here; their state lives in `koko-core::settings`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::composer::{PermissionMode, UsageLimit};
use crate::transcript::Usage;

/// Method names for this surface. Kept beside the types (rather than in
/// `methods.rs`) so parallel milestone branches do not collide there;
/// integration may fold them into `methods.rs` unchanged.
pub mod methods {
    /// Read the whole settings document.
    pub const SETTINGS_GET: &str = "settings.get";
    /// Replace the settings document (with the `base` it was edited from).
    pub const SETTINGS_UPDATE: &str = "settings.update";
    /// Notification: the settings document changed (another client).
    pub const SETTINGS_CHANGED: &str = "settings.changed";
    /// Aggregated recorded usage, grouped as requested.
    pub const USAGE_SUMMARY: &str = "usage.summary";
    /// Current plan limits per provider/account.
    pub const USAGE_LIMITS: &str = "usage.limits";
    /// Notification: full `UsageLimitsResult` whenever the cache changes.
    pub const USAGE_LIMITS_CHANGED: &str = "usage.limits.changed";
    /// Configured HTTP quota sources (never carries bearer tokens).
    pub const USAGE_QUOTA_SOURCES_GET: &str = "usage.quota_sources.get";
    /// Replace the configured HTTP quota sources.
    pub const USAGE_QUOTA_SOURCES_SET: &str = "usage.quota_sources.set";
    /// Spend one banked reset credit (requires explicit confirmation).
    pub const USAGE_RESET_CREDIT_REDEEM: &str = "usage.reset_credit.redeem";
    /// Configured accounts with sign-in state.
    pub const ACCOUNTS_LIST: &str = "providers.accounts.list";
    /// Accounts other machines offer to lend.
    pub const ACCOUNTS_OFFERS: &str = "accounts.offers";
}

// ---- settings document ----

/// The daemon's settings document, preserved verbatim.
///
/// `settings.get` returns this; `settings.update` takes
/// `{settings, base}` where `base` is the document the edit started
/// from, so account fields another machine shared meanwhile are not
/// undone by a stale client.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SettingsDocument {
    fields: Map<String, Value>,
}

impl SettingsDocument {
    /// Wrap a decoded JSON object. Non-objects become an empty document
    /// rather than an error: a malformed reply must not wedge settings.
    #[must_use]
    pub fn from_value(value: Value) -> Self {
        match value {
            Value::Object(fields) => Self { fields },
            _ => Self::default(),
        }
    }

    /// The document as a JSON object value.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::Object(self.fields.clone())
    }

    /// Raw field access by dotted path (`"usage.untracked_providers"`).
    #[must_use]
    pub fn get_path(&self, path: &str) -> Option<&Value> {
        let mut cur = None;
        let mut map = &self.fields;
        for part in path.split('.') {
            cur = map.get(part);
            match cur {
                Some(Value::Object(next)) => map = next,
                _ => return cur,
            }
        }
        cur
    }

    /// Set a dotted path, creating intermediate objects. Returns the
    /// previous value, if any.
    pub fn set_path(&mut self, path: &str, value: Value) -> Option<Value> {
        let mut parts = path.split('.').peekable();
        let mut map = &mut self.fields;
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                return map.insert(part.to_string(), value);
            }
            let entry = map
                .entry(part.to_string())
                .or_insert_with(|| Value::Object(Map::new()));
            if !entry.is_object() {
                *entry = Value::Object(Map::new());
            }
            // Just ensured an object above; `?` keeps this panic-free
            // on untrusted documents regardless.
            map = entry.as_object_mut()?;
        }
        None
    }

    /// Remove a dotted path. Returns the removed value, if any.
    pub fn remove_path(&mut self, path: &str) -> Option<Value> {
        let (parent, leaf) = match path.rsplit_once('.') {
            Some((parent, leaf)) => (Some(parent), leaf),
            None => (None, path),
        };
        let map = match parent {
            None => &mut self.fields,
            Some(parent) => {
                let mut map = &mut self.fields;
                for part in parent.split('.') {
                    map = map.get_mut(part)?.as_object_mut()?;
                }
                map
            }
        };
        map.remove(leaf)
    }

    /// A boolean field, or `None` when absent/not a boolean.
    #[must_use]
    pub fn bool_at(&self, path: &str) -> Option<bool> {
        self.get_path(path).and_then(Value::as_bool)
    }

    /// A string field, or `None` when absent/not a string.
    #[must_use]
    pub fn str_at(&self, path: &str) -> Option<&str> {
        self.get_path(path).and_then(Value::as_str)
    }

    /// Providers excluded from usage tracking
    /// (`usage.untracked_providers` in `UsageSettings`).
    #[must_use]
    pub fn untracked_providers(&self) -> BTreeSet<String> {
        self.get_path("usage.untracked_providers")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }
}

// ---- typed settings view (PR #5 union) ----
//
// Duplicate-`SettingsUpdateParams` resolution (local integration
// prep): there is exactly one params type, below, and its wire form
// stays the verbatim [`SettingsDocument`]. PR #5's typed [`Settings`]
// (with `extra` for unknown top-level fields) is kept as the typed
// editing view its settings UI compiles against; conversions bridge
// the two. Rationale: the document can never drop a newer daemon's
// fields (including unknown *nested* fields, which typed structs
// like `BackgroundSettings` would lose), while typed access stays
// available where a surface edits known fields. At PR #5 rebase the
// only adaptation is its two `SettingsUpdateParams` construction
// sites, which switch to [`SettingsUpdateParams::from_typed`].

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
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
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

/// Params of `settings.update` — the single unified type (see the
/// typed-view note above). Wire form is the verbatim document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsUpdateParams {
    /// The edited document.
    pub settings: SettingsDocument,
    /// The document `settings` was edited from. With it, fields the
    /// client left alone keep what the daemon has now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<SettingsDocument>,
}

impl SettingsDocument {
    /// The typed editing view of this document. Unknown top-level
    /// fields ride in [`Settings::extra`]; a document that does not
    /// decode as typed settings reads as defaults rather than an
    /// error, matching this module's tolerant-decode rule. The
    /// document itself is unchanged and remains the wire truth.
    #[must_use]
    pub fn typed(&self) -> Settings {
        serde_json::from_value(self.to_value()).unwrap_or_default()
    }
}

impl Settings {
    /// This typed view as a wire document. Fields the typed view
    /// does not model survive only via `extra` (top level); prefer
    /// editing a loaded [`SettingsDocument`] by path when unknown
    /// nested fields must round-trip.
    #[must_use]
    pub fn to_document(&self) -> SettingsDocument {
        SettingsDocument::from_value(serde_json::to_value(self).unwrap_or(Value::Null))
    }
}

impl SettingsUpdateParams {
    /// Params from PR #5's typed editing view: the one adaptation
    /// its two construction sites need at rebase.
    #[must_use]
    pub fn from_typed(settings: &Settings, base: Option<&Settings>) -> Self {
        Self {
            settings: settings.to_document(),
            base: base.map(Settings::to_document),
        }
    }
}

// ---- usage summary ----

/// How `usage.summary` groups recorded turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageGroup {
    /// By provider kind.
    #[default]
    Provider,
    /// By model id.
    Model,
    /// By UTC day.
    Day,
    /// By thread.
    Thread,
    /// By project name (`unknown` when not known).
    Project,
    /// By hour of day in the asker's time.
    Hour,
    /// By day and hour (heatmap cells).
    DayHour,
    /// A grouping this client does not know.
    #[serde(other)]
    Unknown,
}

/// Params of `usage.summary`. All fields optional on the wire.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageSummaryParams {
    /// Only turns at/after this RFC 3339 instant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// Grouping for the rows.
    #[serde(default)]
    pub group_by: UsageGroup,
    /// One row per (group key, provider).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub split_by_provider: bool,
    /// Estimate API-equivalent cost where no charge was reported.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub api_equivalent: bool,
    /// Aggregate every reachable machine; unreachable ones contribute
    /// their last snapshot and are named stale, never read as zero.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pooled: bool,
    /// Minutes east of UTC for `hour`/`day_hour` groups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utc_offset_minutes: Option<i32>,
}

/// One aggregated usage row. Honesty flags matter: `unmeasured_turns`
/// reported no tokens/cost (unknown, not zero), `cost_estimated` was
/// priced from rates, `unpriced` means `cost_usd` understates the row.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct UsageRow {
    /// Group key (provider kind, model, day, ...).
    #[serde(default)]
    pub key: String,
    /// Provider kind, only when `split_by_provider` was requested.
    #[serde(default)]
    pub provider: Option<String>,
    /// Turns in the row.
    #[serde(default)]
    pub turns: u64,
    /// Turns with no reported tokens/cost.
    #[serde(default)]
    pub unmeasured_turns: u64,
    /// Token totals over measured turns.
    #[serde(default)]
    pub usage: Usage,
    /// Cost in USD over priced turns.
    #[serde(default)]
    pub cost_usd: f64,
    /// Some cost was estimated from rates, not reported.
    #[serde(default)]
    pub cost_estimated: bool,
    /// Some tokens have no reported cost and no known rate.
    #[serde(default)]
    pub unpriced: bool,
}

/// One machine's part in a pooled answer.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct MachineUsageStatus {
    /// Machine id.
    #[serde(default)]
    pub machine_id: String,
    /// Machine name as shown.
    #[serde(default)]
    pub name: String,
    /// The machine answered for this result.
    #[serde(default)]
    pub reachable: bool,
    /// When its values were observed (RFC 3339), if ever.
    #[serde(default)]
    pub updated_at: Option<String>,
    /// Values are a kept snapshot, not a fresh answer.
    #[serde(default)]
    pub stale: bool,
}

/// Result of `usage.summary`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct UsageSummaryResult {
    /// Grouped rows.
    #[serde(default)]
    pub rows: Vec<UsageRow>,
    /// Grand total row.
    #[serde(default)]
    pub total: UsageRow,
    /// Per-machine state for pooled answers.
    #[serde(default)]
    pub machines: Vec<MachineUsageStatus>,
}

// ---- usage limits ----

/// One provider account instance (`default` is the CLI account).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderInstance {
    /// Provider kind, e.g. `"claude-code"`.
    pub kind: String,
    /// Instance name.
    pub instance: String,
}

/// Params of `usage.limits`. The bools are the wire shape, not state.
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageLimitsParams {
    /// Providers excluded from usage tracking.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub untracked_providers: BTreeSet<String>,
    /// Answer from cache at once; stale providers re-read in the
    /// background and arrive via `usage.limits.changed`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cached: bool,
    /// Re-read every provider now (coalesced by the daemon).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub refresh: bool,
    /// Also read these accounts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instances: Vec<ProviderInstance>,
    /// Also read every named account (Settings, rail card, Usage page).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_accounts: bool,
    /// Pool the same account across machines by `<kind>:<email>` key.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pooled: bool,
}

/// Where a provider's current limits came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitsSource {
    /// Turn-free live read of the account.
    Live,
    /// Reported by a running turn.
    Session,
    /// Last report in the event log.
    Stored,
    /// User-configured HTTP quota source.
    QuotaSource,
    /// A source this client does not know.
    #[serde(other)]
    Unknown,
}

/// Why a live read left limit values as they were.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitsStale {
    /// Login due for refresh; only the provider's session renews it.
    LoginRefresh,
    /// Provider throttles usage reads.
    Throttled,
    /// Read failed (unreachable or unexpected answer).
    Unavailable,
    /// Provider is signed out; only signing in fixes it.
    SignedOut,
    /// Cache from an earlier daemon run; no live read has succeeded yet.
    FromLastRun,
    /// A reason this client does not know (show no caption, as main does).
    #[serde(other)]
    Unknown,
}

/// Banked reset credits for an account.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct ResetCredits {
    /// Credits available to spend.
    #[serde(default)]
    pub available: u32,
    /// Koko can redeem one. False until a redemption path is verified;
    /// the credits still show.
    #[serde(default)]
    pub redeemable: bool,
}

/// Current limits for one provider (or one account, when `instance` set).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProviderLimits {
    /// Provider kind.
    #[serde(default)]
    pub provider: String,
    /// Limit windows.
    #[serde(default)]
    pub limits: Vec<UsageLimit>,
    /// When observed (RFC 3339); absent from older daemons.
    #[serde(default)]
    pub updated_at: Option<String>,
    /// Where the values came from.
    #[serde(default)]
    pub source: Option<LimitsSource>,
    /// Plan name when reported, e.g. `"Pro+"`.
    #[serde(default)]
    pub plan: Option<String>,
    /// Why the last live read did not update these values.
    #[serde(default)]
    pub stale: Option<LimitsStale>,
    /// While throttled: when the next read may run (RFC 3339).
    #[serde(default)]
    pub retry_at: Option<String>,
    /// Account instance on per-account entries.
    #[serde(default)]
    pub instance: Option<String>,
    /// `<kind>:<email>` pooling key, when the email is known.
    #[serde(default)]
    pub account_key: Option<String>,
    /// Machine the values were read on (pooled answers).
    #[serde(default)]
    pub machine_id: Option<String>,
    /// That machine's name.
    #[serde(default)]
    pub machine_name: Option<String>,
    /// Machines pooled into this entry, freshest first.
    #[serde(default)]
    pub pooled_from: Vec<String>,
    /// Banked reset credits, when reported.
    #[serde(default)]
    pub reset_credits: Option<ResetCredits>,
}

/// Health of one configured HTTP quota source.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct QuotaSourceStatus {
    /// Source id.
    #[serde(default)]
    pub id: String,
    /// Source name.
    #[serde(default)]
    pub name: String,
    /// Provider kind it feeds.
    #[serde(default)]
    pub provider: String,
    /// Account instance it feeds, if bound to one.
    #[serde(default)]
    pub instance: Option<String>,
    /// Last fetch validated and fed limit windows.
    #[serde(default)]
    pub ok: bool,
    /// Why the last fetch failed, in the source's/transport's words.
    #[serde(default)]
    pub error: Option<String>,
    /// Last successful fetch (RFC 3339).
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// Result of `usage.limits` and params of `usage.limits.changed`.
///
/// `forecast` (daemon-computed quota pools/headlines) is kept as raw
/// JSON for now: M6's rail card reads providers/accounts; the forecast
/// projection lands with the full Usage page. Keeping it verbatim
/// avoids pretending a partial decode is the whole shape.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct UsageLimitsResult {
    /// Global default entry per provider kind.
    #[serde(default)]
    pub providers: Vec<ProviderLimits>,
    /// Providers with a live read in flight.
    #[serde(default)]
    pub refreshing: Vec<String>,
    /// Per-account entries (`instance` set).
    #[serde(default)]
    pub accounts: Vec<ProviderLimits>,
    /// Per-machine state for pooled answers.
    #[serde(default)]
    pub machines: Vec<MachineUsageStatus>,
    /// HTTP quota source health.
    #[serde(default)]
    pub quota_sources: Vec<QuotaSourceStatus>,
    /// Daemon-computed quota forecast, verbatim (see type docs).
    #[serde(default)]
    pub forecast: Option<Value>,
}

// ---- quota sources ----

/// One configured HTTP quota source as clients see it. The bearer token
/// is never returned; `has_bearer` says whether one is stored.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct QuotaSourceView {
    /// Source id.
    #[serde(default)]
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// URL the daemon GETs.
    #[serde(default)]
    pub url: String,
    /// Provider kind it feeds.
    #[serde(default)]
    pub provider: String,
    /// Account instance it feeds, if bound.
    #[serde(default)]
    pub instance: Option<String>,
    /// A bearer token is stored for it.
    #[serde(default)]
    pub has_bearer: bool,
}

/// Result of `usage.quota_sources.get/set`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct QuotaSourcesResult {
    /// Configured sources.
    #[serde(default)]
    pub sources: Vec<QuotaSourceView>,
    /// Per-source fetch health.
    #[serde(default)]
    pub status: Vec<QuotaSourceStatus>,
}

/// One quota source to store. Absent `bearer` keeps the stored token;
/// an empty string clears it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QuotaSourceInput {
    /// Absent for a new source; the daemon assigns one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Display name.
    pub name: String,
    /// URL the daemon GETs.
    pub url: String,
    /// Provider kind it feeds.
    pub provider: String,
    /// Account instance it feeds, if bound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    /// Bearer token; absent keeps, empty clears.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bearer: Option<String>,
}

/// Params of `usage.quota_sources.set` (full replacement).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QuotaSourcesSetParams {
    /// The complete configured list.
    pub sources: Vec<QuotaSourceInput>,
}

/// Params of `usage.reset_credit.redeem`. The daemon refuses an
/// unconfirmed call; the client confirms naming account and window.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ResetCreditRedeemParams {
    /// Account to spend the credit on.
    pub provider: ProviderInstance,
    /// Window the credit resets, as shown on the account.
    pub window: String,
    /// The person confirmed the spend.
    #[serde(default)]
    pub confirm: bool,
}

/// Result of `usage.reset_credit.redeem`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct ResetCreditRedeemResult {
    /// The provider's answer, verbatim.
    #[serde(default)]
    pub message: String,
}

// ---- accounts ----

/// Sign-in state of one account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountStatus {
    /// Signed in and usable.
    SignedIn,
    /// Needs sign-in before use.
    NeedsSignIn,
    /// Signed out.
    SignedOut,
    /// State not known / not recognized.
    #[default]
    #[serde(other)]
    Unknown,
}

/// Identity a harness reports for an account.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct AccountIdentity {
    /// Account email, when known. Privacy-masking applies to display.
    #[serde(default)]
    pub email: Option<String>,
    /// Plan name, e.g. `"Max"`, `"Pro+"`, `"API key"`.
    #[serde(default)]
    pub plan: Option<String>,
    /// Organization name, when reported.
    #[serde(default)]
    pub organization: Option<String>,
}

/// One configured account (`providers.accounts.list` row).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct AccountSummary {
    /// Kind + instance (`default` is the CLI account).
    #[serde(default)]
    pub provider: ProviderInstance,
    /// Display name (`"CLI account"` for the default instance).
    #[serde(default)]
    pub name: String,
    /// Account colour, when chosen.
    #[serde(default)]
    pub color: Option<String>,
    /// Reported identity, when known.
    #[serde(default)]
    pub identity: Option<AccountIdentity>,
    /// Sign-in state.
    #[serde(default)]
    pub status: AccountStatus,
    /// New threads default to this account.
    #[serde(default)]
    pub is_default: bool,
    /// Project paths overriding to this account.
    #[serde(default)]
    pub projects: Vec<String>,
    /// Account directory; `None` for the CLI account.
    #[serde(default)]
    pub directory: Option<String>,
    /// Koko created the directory (removal deletes it).
    #[serde(default)]
    pub managed: bool,
    /// Sign-out is available for this account.
    #[serde(default)]
    pub can_sign_out: bool,
}

/// A shared default this machine cannot follow.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct UnfollowedDefault {
    /// Provider kind.
    #[serde(default)]
    pub kind: String,
    /// Shared default's account key (`<kind>:<email>`).
    #[serde(default)]
    pub key: String,
    /// Instance new threads run on instead.
    #[serde(default)]
    pub running_on: String,
    /// A login exists here but another account runs by choice.
    #[serde(default)]
    pub has_account: bool,
}

/// Params of `providers.accounts.list`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AccountsListParams {
    /// Restrict to one provider kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Bypass the identity cache.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub refresh: bool,
}

/// Result of `providers.accounts.list`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct AccountsListResult {
    /// Configured accounts.
    #[serde(default)]
    pub accounts: Vec<AccountSummary>,
    /// Shared defaults this machine does not run on.
    #[serde(default)]
    pub unfollowed_defaults: Vec<UnfollowedDefault>,
}

// ---- accounts, pairing, access, ACP (PR #5 union) ----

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
    use serde_json::json;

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

    #[test]
    fn settings_document_preserves_unknown_fields() {
        let doc: SettingsDocument = serde_json::from_value(json!({
            "default_provider": "codex",
            "future_field": {"nested": [1, 2]},
            "usage": {"untracked_providers": ["pi", "acp"]}
        }))
        .expect("decode");
        assert_eq!(doc.str_at("default_provider"), Some("codex"));
        assert_eq!(
            doc.untracked_providers(),
            BTreeSet::from(["acp".to_string(), "pi".to_string()])
        );
        let mut edited = doc.clone();
        edited.set_path("notifications", json!(false));
        let params = SettingsUpdateParams {
            settings: edited,
            base: Some(doc),
        };
        let wire = serde_json::to_value(&params).expect("encode");
        assert_eq!(wire["settings"]["future_field"]["nested"][1], 2);
        assert_eq!(wire["settings"]["notifications"], false);
        assert_eq!(wire["base"]["default_provider"], "codex");
    }

    #[test]
    fn typed_settings_union_round_trips_through_document() {
        // PR #5 typed view over the verbatim document: known fields
        // decode typed, unknown top-level fields ride in `extra`,
        // and `from_typed` emits the one unified params wire shape.
        let doc = SettingsDocument::from_value(json!({
            "default_provider": "codex",
            "notifications": false,
            "future_field": {"nested": true}
        }));
        let mut typed = doc.typed();
        assert_eq!(typed.default_provider, "codex");
        assert!(!typed.notifications);
        assert_eq!(typed.extra["future_field"]["nested"], true);
        typed.notifications = true;
        let base = doc.typed();
        let wire = serde_json::to_value(SettingsUpdateParams::from_typed(&typed, Some(&base)))
            .expect("encode");
        assert_eq!(wire["settings"]["notifications"], true);
        assert_eq!(wire["settings"]["future_field"]["nested"], true);
        assert_eq!(wire["base"]["notifications"], false);
    }

    #[test]
    fn settings_document_paths_create_and_remove() {
        let mut doc = SettingsDocument::default();
        assert_eq!(
            doc.set_path("usage.untracked_providers", json!(["pi"])),
            None
        );
        assert_eq!(
            doc.get_path("usage.untracked_providers"),
            Some(&json!(["pi"]))
        );
        assert_eq!(
            doc.remove_path("usage.untracked_providers"),
            Some(json!(["pi"]))
        );
        assert_eq!(doc.get_path("usage.untracked_providers"), None);
        assert_eq!(
            SettingsDocument::from_value(json!("nope")).to_value(),
            json!({})
        );
    }

    #[test]
    fn usage_limits_tolerates_unknown_values() {
        let result: UsageLimitsResult = serde_json::from_value(json!({
            "providers": [{
                "provider": "grok-build",
                "limits": [{"name": "Weekly", "used_percent": 42.5, "window_minutes": 10_080, "resets_at": 1_767_225_600}],
                "source": "carrier_pigeon",
                "stale": "signed_out",
                "reset_credits": {"available": 2}
            }],
            "refreshing": ["codex"],
            "forecast": {"pools": []}
        }))
        .expect("decode");
        assert_eq!(result.providers[0].source, Some(LimitsSource::Unknown));
        assert_eq!(result.providers[0].stale, Some(LimitsStale::SignedOut));
        assert_eq!(
            result.providers[0]
                .reset_credits
                .expect("credits")
                .available,
            2
        );
        assert!(result.forecast.is_some());
    }

    #[test]
    fn usage_summary_and_accounts_decode() {
        let summary: UsageSummaryResult = serde_json::from_value(json!({
            "rows": [{"key": "codex", "turns": 3, "unmeasured_turns": 1,
                      "usage": {"input_tokens": 10, "output_tokens": 2}, "cost_usd": 0.5, "unpriced": true}],
            "total": {"key": "total", "turns": 3, "usage": {}, "cost_usd": 0.5},
            "machines": [{"machine_id": "m1", "name": "desk", "reachable": false, "stale": true}]
        }))
        .expect("summary");
        assert_eq!(summary.rows[0].unmeasured_turns, 1);
        assert!(summary.rows[0].unpriced);
        assert!(summary.machines[0].stale);

        let accounts: AccountsListResult = serde_json::from_value(json!({
            "accounts": [{"provider": {"kind": "claude-code", "instance": "default"},
                          "name": "CLI account", "status": "signed_in", "is_default": true,
                          "identity": {"email": "a@example.com", "plan": "Max"}}]
        }))
        .expect("accounts");
        assert_eq!(accounts.accounts[0].status, AccountStatus::SignedIn);
        assert_eq!(
            accounts.accounts[0]
                .identity
                .as_ref()
                .and_then(|i| i.plan.as_deref()),
            Some("Max")
        );
    }

    #[test]
    fn params_omit_defaults() {
        let wire = serde_json::to_value(UsageLimitsParams {
            all_accounts: true,
            pooled: true,
            ..Default::default()
        })
        .expect("encode");
        assert_eq!(wire, json!({"all_accounts": true, "pooled": true}));
        let wire = serde_json::to_value(UsageSummaryParams::default()).expect("encode");
        assert_eq!(wire, json!({"group_by": "provider"}));
    }
}
