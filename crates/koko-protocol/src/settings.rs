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

mod usage_accounts;

use crate::composer::PermissionMode;
pub use usage_accounts::*;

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

/// Whether a dotted path names a field: every segment non-empty.
fn valid_path(path: &str) -> bool {
    !path.is_empty() && path.split('.').all(|part| !part.trim().is_empty())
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
    /// An empty path or empty segment (`"a..b"`, `".a"`) names no
    /// field: it must never read or write an empty-string key.
    #[must_use]
    pub fn get_path(&self, path: &str) -> Option<&Value> {
        if !valid_path(path) {
            return None;
        }
        let mut parts = path.split('.').peekable();
        let mut map = &self.fields;
        while let Some(part) = parts.next() {
            // Padding around a segment is not part of the
            // key (`" usage . enabled "` reads `usage.enabled`).
            let cur = map.get(part.trim())?;
            if parts.peek().is_none() {
                return Some(cur);
            }
            // A scalar/array intermediate has no nested field:
            // the path is absent, not the intermediate value.
            map = cur.as_object()?;
        }
        None
    }

    /// Set a dotted path, creating intermediate objects. Returns the
    /// previous value, if any.
    pub fn set_path(&mut self, path: &str, value: Value) -> Option<Value> {
        if !valid_path(path) {
            return None;
        }
        let mut parts = path.split('.').peekable();
        let mut map = &mut self.fields;
        while let Some(part) = parts.next() {
            // Trimmed segments, like `get_path`: a padded
            // path must not write padded keys into the
            // document sent back to the daemon.
            let part = part.trim();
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
        if !valid_path(path) {
            return None;
        }
        let (parent, leaf) = match path.rsplit_once('.') {
            Some((parent, leaf)) => (Some(parent), leaf),
            None => (None, path),
        };
        let map = match parent {
            None => &mut self.fields,
            Some(parent) => {
                let mut map = &mut self.fields;
                for part in parent.split('.') {
                    map = map.get_mut(part.trim())?.as_object_mut()?;
                }
                map
            }
        };
        map.remove(leaf.trim())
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
            .map_or_default(|items| {
                items
                    .iter()
                    // Blank entries name no provider; padding
                    // is not part of a kind. Neither may ride
                    // into the exclusion set sent back out.
                    .filter_map(|v| v.as_str().map(str::trim))
                    .filter(|kind| !kind.is_empty())
                    .map(str::to_string)
                    .collect()
            })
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdateTrack {
    /// Stable releases.
    #[default]
    Stable,
    /// Development releases.
    Dev,
    /// A track this client does not know.
    Unknown,
}

crate::trimmed_wire_enum!(UpdateTrack {
    "stable" => Stable,
    "dev" => Dev
});

impl UpdateTrack {
    /// Wire string. `Unknown` reads as the stable default, so it
    /// must never go back on the wire as the literal `"unknown"` a
    /// derive would emit (the typed view is re-saved whole).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Stable | Self::Unknown => "stable",
        }
    }
}

impl Serialize for UpdateTrack {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// How long a thread goes without a turn before it moves to Older.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
    Unknown,
}

crate::trimmed_wire_enum!(OlderAfter {
    "never" => Never,
    "three_days" => ThreeDays,
    "seven_days" => SevenDays,
    "thirty_days" => ThirtyDays
});

impl OlderAfter {
    /// Wire string. `Unknown` reads as the seven-day default
    /// everywhere it is displayed, so it must never go back on
    /// the wire as the literal `"unknown"` a derive would emit.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::ThreeDays => "three_days",
            Self::ThirtyDays => "thirty_days",
            Self::SevenDays | Self::Unknown => "seven_days",
        }
    }
}

impl Serialize for OlderAfter {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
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
        let settings: Settings = serde_json::from_value(raw).unwrap();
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
    fn settings_document_empty_path_segments_name_no_field() {
        let mut doc = SettingsDocument::from_value(json!({
            "": {"nested": 1},
            "usage": {"untracked_providers": ["pi"]}
        }));
        for path in [
            "",
            ".usage",
            "usage.",
            "usage..untracked_providers",
            ".",
            // Blank segments name no field either.
            " ",
            "usage. .untracked_providers",
        ] {
            assert_eq!(doc.get_path(path), None, "{path}");
            assert_eq!(doc.set_path(path, json!(true)), None, "{path}");
            assert_eq!(doc.remove_path(path), None, "{path}");
        }
        // Nothing was written or removed under an empty-string key.
        assert_eq!(
            doc.get_path("usage.untracked_providers"),
            Some(&json!(["pi"]))
        );
        assert_eq!(doc.to_value()[""]["nested"], 1);
        assert_eq!(doc.bool_at("usage.untracked_providers"), None);
        assert_eq!(doc.str_at("usage"), None);
    }

    #[test]
    fn settings_document_scalar_intermediate_and_malformed_lists() {
        let mut doc = SettingsDocument::from_value(json!({
            "usage": "not-an-object",
            "notifications": "yes"
        }));
        // Writing through a scalar replaces it with an object
        // rather than failing the whole settings save.
        assert_eq!(
            doc.set_path("usage.untracked_providers", json!(["pi", 7, "pi", null])),
            None
        );
        assert_eq!(
            doc.untracked_providers(),
            BTreeSet::from(["pi".to_string()]),
            "non-strings drop, duplicates collapse"
        );
        assert_eq!(doc.bool_at("notifications"), None);
        // Removing through a missing/scalar parent is a no-op.
        assert_eq!(doc.remove_path("missing.deep.leaf"), None);
        assert_eq!(doc.remove_path("notifications.deep"), None);
        assert_eq!(doc.str_at("notifications"), Some("yes"));
        // A non-array untracked list reads empty, not an error.
        let doc = SettingsDocument::from_value(json!({"usage": {"untracked_providers": "pi"}}));
        assert!(doc.untracked_providers().is_empty());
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

    #[test]
    fn settings_document_scalar_intermediate_is_absent() {
        // A scalar/array where an object was expected means the
        // nested path does not exist; it must not read back as
        // the intermediate value itself.
        let doc = SettingsDocument::from_value(json!({
            "usage": true,
            "list": [1, 2],
            "deep": {"leaf": "x"}
        }));
        assert_eq!(doc.get_path("usage.untracked_providers"), None);
        assert_eq!(doc.bool_at("usage.enabled"), None);
        assert_eq!(doc.get_path("list.0"), None);
        assert_eq!(doc.str_at("deep.leaf.deeper"), None);
        assert_eq!(doc.str_at("deep.leaf"), Some("x"));
        assert_eq!(doc.bool_at("usage"), Some(true));
        assert_eq!(doc.get_path("missing.child"), None);
        // Type mismatches read as absent, never coerced.
        assert_eq!(doc.bool_at("deep.leaf"), None);
        assert_eq!(doc.str_at("usage"), None);
    }

    #[test]
    fn settings_document_set_and_remove_through_scalars() {
        let mut doc = SettingsDocument::from_value(json!({"a": 5, "b": {"c": 1}}));
        // Setting through a scalar replaces it with an object;
        // the previous leaf value is what returns.
        assert_eq!(doc.set_path("a.b", json!(2)), None);
        assert_eq!(doc.get_path("a.b"), Some(&json!(2)));
        assert_eq!(doc.set_path("a.b", json!(3)), Some(json!(2)));
        // Removing through a scalar/array/missing parent is a
        // no-op, and removing a leaf keeps its (now empty) parent.
        assert_eq!(doc.remove_path("a.b.c"), None);
        assert_eq!(doc.remove_path("missing.child"), None);
        assert_eq!(doc.remove_path("b.c"), Some(json!(1)));
        assert_eq!(doc.get_path("b"), Some(&json!({})));
        assert_eq!(doc.remove_path("b.c"), None);
    }

    #[test]
    fn untracked_providers_tolerates_malformed_values() {
        let doc = SettingsDocument::from_value(json!({
            "usage": {"untracked_providers": ["pi", 7, "pi", null, "codex"]}
        }));
        assert_eq!(
            doc.untracked_providers(),
            BTreeSet::from(["codex".to_string(), "pi".to_string()])
        );
        // Blank entries name no provider and padding is not
        // part of a kind: neither rides into the set.
        let doc = SettingsDocument::from_value(json!({
            "usage": {"untracked_providers": ["", "  ", " pi ", "pi"]}
        }));
        assert_eq!(
            doc.untracked_providers(),
            BTreeSet::from(["pi".to_string()])
        );
        for value in [
            json!({"usage": {"untracked_providers": "pi"}}),
            json!({"usage": true}),
            json!({}),
        ] {
            assert!(
                SettingsDocument::from_value(value)
                    .untracked_providers()
                    .is_empty()
            );
        }
        // Non-object documents of every shape become empty.
        for value in [json!(null), json!([1]), json!(42), json!(true)] {
            assert_eq!(SettingsDocument::from_value(value).to_value(), json!({}));
        }
    }

    #[test]
    fn unknown_track_and_older_after_resave_as_defaults() {
        // A newer daemon's values decode as Unknown; re-saving the
        // typed view must emit the defaults those values read as,
        // never the literal "unknown" the daemon would refuse.
        let doc = SettingsDocument::from_value(json!({
            "update_track": "beta",
            "older_after": "ninety_days"
        }));
        let typed = doc.typed();
        assert_eq!(typed.update_track, UpdateTrack::Unknown);
        assert_eq!(typed.older_after, OlderAfter::Unknown);
        let wire = typed.to_document().to_value();
        assert_eq!(wire["update_track"], "stable");
        assert_eq!(wire["older_after"], "seven_days");
        // Known values round-trip under their own names.
        for (track, name) in [(UpdateTrack::Stable, "stable"), (UpdateTrack::Dev, "dev")] {
            assert_eq!(serde_json::to_value(track).unwrap(), json!(name));
            assert_eq!(
                serde_json::from_value::<UpdateTrack>(json!(name)).unwrap(),
                track
            );
        }
        for (older, name) in [
            (OlderAfter::Never, "never"),
            (OlderAfter::ThreeDays, "three_days"),
            (OlderAfter::SevenDays, "seven_days"),
            (OlderAfter::ThirtyDays, "thirty_days"),
        ] {
            assert_eq!(serde_json::to_value(older).unwrap(), json!(name));
            assert_eq!(
                serde_json::from_value::<OlderAfter>(json!(name)).unwrap(),
                older
            );
        }
        assert_eq!(UpdateTrack::default(), UpdateTrack::Stable);
        assert_eq!(OlderAfter::default(), OlderAfter::SevenDays);
    }

    #[test]
    fn to_document_and_from_typed_without_base() {
        let mut settings = Settings {
            notifications: false,
            ..Settings::default()
        };
        settings
            .extra
            .insert("future_field".to_string(), json!({"nested": [1]}));
        let doc = settings.to_document();
        assert_eq!(doc.get_path("notifications"), Some(&json!(false)));
        assert_eq!(doc.get_path("future_field.nested"), Some(&json!([1])));
        // Without a base the wire form omits `base` entirely
        // rather than sending null.
        let wire = serde_json::to_value(SettingsUpdateParams::from_typed(&settings, None))
            .expect("encode");
        assert_eq!(wire["settings"]["notifications"], false);
        assert!(wire.get("base").is_none());
        let decoded: SettingsUpdateParams = serde_json::from_value(wire).expect("decode");
        assert_eq!(decoded.base, None);
    }

    #[test]
    fn usage_group_unknown_serializes_as_provider() {
        for (group, wire) in [
            (UsageGroup::Provider, "provider"),
            (UsageGroup::Model, "model"),
            (UsageGroup::Day, "day"),
            (UsageGroup::Thread, "thread"),
            (UsageGroup::Project, "project"),
            (UsageGroup::Hour, "hour"),
            (UsageGroup::DayHour, "day_hour"),
            // A future grouping reads as the provider default;
            // it must never go back as literal "unknown".
            (UsageGroup::Unknown, "provider"),
        ] {
            assert_eq!(group.as_str(), wire);
            assert_eq!(serde_json::to_value(group).unwrap(), json!(wire));
            if group != UsageGroup::Unknown {
                let back: UsageGroup = serde_json::from_value(json!(wire)).unwrap();
                assert_eq!(back, group);
            }
        }
        let future: UsageGroup = serde_json::from_value(json!("machine")).unwrap();
        assert_eq!(future, UsageGroup::Unknown);
        let params = UsageSummaryParams {
            group_by: future,
            ..UsageSummaryParams::default()
        };
        assert_eq!(
            serde_json::to_value(&params).unwrap(),
            json!({"group_by": "provider"})
        );
    }

    #[test]
    fn usage_summary_params_omit_false_and_absent() {
        let params = UsageSummaryParams::default();
        assert_eq!(
            serde_json::to_value(&params).unwrap(),
            json!({"group_by": "provider"})
        );
        let decoded: UsageSummaryParams = serde_json::from_value(json!({
            "since": "2026-12-01T00:00:00Z",
            "group_by": "day_hour",
            "split_by_provider": true,
            "utc_offset_minutes": 540
        }))
        .unwrap();
        assert_eq!(decoded.group_by, UsageGroup::DayHour);
        assert!(decoded.split_by_provider && !decoded.pooled);
        assert_eq!(decoded.utc_offset_minutes, Some(540));
    }

    #[test]
    fn quota_source_input_bearer_absent_vs_empty() {
        // Absent bearer keeps the stored token; an empty
        // string clears it. The two must stay distinct on
        // the wire (full-replacement set params).
        let keep = QuotaSourceInput {
            name: "quota".to_string(),
            url: "https://example.com/q".to_string(),
            provider: "codex".to_string(),
            ..QuotaSourceInput::default()
        };
        let wire = serde_json::to_value(&keep).unwrap();
        assert!(wire.get("bearer").is_none(), "{wire}");
        assert!(wire.get("id").is_none(), "{wire}");
        let clear = QuotaSourceInput {
            bearer: Some(String::new()),
            ..keep
        };
        let wire = serde_json::to_value(&clear).unwrap();
        assert_eq!(wire["bearer"], "");
    }

    #[test]
    fn typed_view_of_malformed_document_falls_back_wholesale() {
        // One mistyped known field makes the typed view read
        // as defaults (documented tolerant decode), but the
        // document itself — the wire truth — keeps every
        // field verbatim, including the mistyped one.
        let doc = SettingsDocument::from_value(json!({
            "default_provider": "codex",
            "notifications": "yes",
            "future_field": {"nested": true}
        }));
        let typed = doc.typed();
        assert_eq!(typed.default_provider, "claude-code");
        assert!(typed.notifications);
        assert_eq!(doc.get_path("default_provider"), Some(&json!("codex")));
        assert_eq!(doc.get_path("notifications"), Some(&json!("yes")));
        assert_eq!(doc.get_path("future_field.nested"), Some(&json!(true)));
        // A nested mistype behaves the same way.
        let doc = SettingsDocument::from_value(json!({
            "background": {"session_idle_minutes": -1}
        }));
        assert_eq!(doc.typed().background, BackgroundSettings::default());
        // Non-object documents wrap as empty, never error.
        for value in [json!(null), json!([1]), json!("x"), json!(42)] {
            let doc = SettingsDocument::from_value(value);
            assert_eq!(doc.to_value(), json!({}));
            assert_eq!(doc.typed(), Settings::default());
        }
    }

    #[test]
    fn settings_update_params_base_null_and_missing_settings() {
        // An explicit null base is the same as no base.
        let params: SettingsUpdateParams =
            serde_json::from_value(json!({"settings": {"a": 1}, "base": null})).unwrap();
        assert_eq!(params.base, None);
        assert_eq!(params.settings.get_path("a"), Some(&json!(1)));
        // Unknown params fields are ignored; a present base
        // round-trips verbatim.
        let params: SettingsUpdateParams = serde_json::from_value(json!({
            "settings": {}, "base": {"old": [1, 2]}, "future": true
        }))
        .unwrap();
        let wire = serde_json::to_value(&params).unwrap();
        assert_eq!(wire["base"], json!({"old": [1, 2]}));
        assert!(wire.get("future").is_none());
        // Without a settings document there is nothing to
        // apply: that frame must not decode as an empty edit.
        assert!(serde_json::from_value::<SettingsUpdateParams>(json!({})).is_err());
        assert!(serde_json::from_value::<SettingsUpdateParams>(json!({"settings": null})).is_err());
    }

    #[test]
    fn acp_update_absent_env_stays_absent() {
        // A rename-only update must not round-trip into an
        // explicit empty env (whole-map replace = wipe).
        let params: AcpUpdateParams =
            serde_json::from_value(json!({"instance": "a1", "name": "renamed"})).unwrap();
        let wire = serde_json::to_value(&params).unwrap();
        assert!(wire.get("env").is_none(), "{wire}");
        assert_eq!(wire["name"], "renamed");
        // A spelled-out env still goes out whole.
        let params: AcpUpdateParams =
            serde_json::from_value(json!({"instance": "a1", "env": {"KEY": "value"}})).unwrap();
        assert_eq!(
            serde_json::to_value(&params).unwrap()["env"],
            json!({"KEY": "value"})
        );
    }

    #[test]
    fn settings_document_padded_path_segments_fold() {
        // Padding around a segment is not part of the key:
        // padded paths read, write, and remove the canonical
        // field instead of creating padded keys that would
        // ride back to the daemon.
        let mut doc = SettingsDocument::from_value(json!({
            "usage": {"untracked_providers": ["pi"]},
            "notifications": true
        }));
        assert_eq!(
            doc.get_path(" usage . untracked_providers "),
            Some(&json!(["pi"]))
        );
        assert_eq!(doc.bool_at(" notifications "), Some(true));
        assert_eq!(doc.set_path(" usage . enabled ", json!(false)), None);
        assert_eq!(doc.get_path("usage.enabled"), Some(&json!(false)));
        assert_eq!(doc.to_value().get(" usage "), None);
        assert_eq!(doc.remove_path(" usage . enabled "), Some(json!(false)));
        assert_eq!(doc.get_path("usage.enabled"), None);
    }
}
