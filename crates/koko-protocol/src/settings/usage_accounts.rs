//! Usage, limits, accounts, and ACP registry wire types. Split
//! from `settings.rs` verbatim; public paths are re-exported by
//! the parent module.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::composer::UsageLimit;

use crate::transcript::Usage;

// ---- usage summary ----

/// How `usage.summary` groups recorded turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
    Unknown,
}

crate::trimmed_wire_enum!(UsageGroup {
    "provider" => Provider,
    "model" => Model,
    "day" => Day,
    "thread" => Thread,
    "project" => Project,
    "hour" => Hour,
    "day_hour" => DayHour
});

impl UsageGroup {
    /// Wire string. `Unknown` reads as the provider default, so
    /// it must never go back on the wire as the literal
    /// `"unknown"` a derive would emit (params are re-sent).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::Day => "day",
            Self::Thread => "thread",
            Self::Project => "project",
            Self::Hour => "hour",
            Self::DayHour => "day_hour",
            Self::Provider | Self::Unknown => "provider",
        }
    }
}

impl Serialize for UsageGroup {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    Unknown,
}

crate::trimmed_wire_enum!(LimitsSource {
    "live" => Live,
    "session" => Session,
    "stored" => Stored,
    "quota_source" => QuotaSource
});

/// Why a live read left limit values as they were.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    Unknown,
}

crate::trimmed_wire_enum!(LimitsStale {
    "login_refresh" => LoginRefresh,
    "throttled" => Throttled,
    "unavailable" => Unavailable,
    "signed_out" => SignedOut,
    "from_last_run" => FromLastRun
});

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccountStatus {
    /// Signed in and usable.
    SignedIn,
    /// Needs sign-in before use.
    NeedsSignIn,
    /// Signed out.
    SignedOut,
    /// State not known / not recognized.
    #[default]
    Unknown,
}

crate::trimmed_wire_enum!(AccountStatus {
    "signed_in" => SignedIn,
    "needs_sign_in" => NeedsSignIn,
    "signed_out" => SignedOut
});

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
    /// Environment (whole map). Empty means leave alone,
    /// like the absent optional fields above: a rename-only
    /// update must not round-trip into wiping the env.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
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
