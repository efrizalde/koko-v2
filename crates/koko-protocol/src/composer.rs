//! Composer wire types (M4): thread creation and sending, the
//! follow-up queue, next-message targets, provider catalogs,
//! completion data sources, and asset uploads.
//!
//! Delivery model: `threads.send` starts a turn on an idle
//! thread and is rejected while one runs. A running thread
//! takes follow-ups through `queue.add` (delivered when the
//! thread settles) or `threads.steer` (folded into the live
//! turn). Client message ids make sends idempotent across lost
//! responses.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::ProviderInstance;
use crate::transcript::UserMessage;

/// How much a provider may do without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    /// Every mutating/executing tool call asks for approval.
    #[default]
    Supervised,
    /// File edits proceed; shell and network still ask.
    AcceptEdits,
    /// The provider decides with its own safety heuristics.
    Auto,
    /// Nothing asks.
    FullAccess,
    /// A mode this client predates; treated as supervised.
    #[serde(other)]
    Unknown,
}

impl PermissionMode {
    /// Wire string for this mode.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Supervised | Self::Unknown => "supervised",
            Self::AcceptEdits => "accept-edits",
            Self::Auto => "auto",
            Self::FullAccess => "full-access",
        }
    }

    /// Parse a wire string (unknown values decode as supervised).
    #[must_use]
    pub fn parse(s: &str) -> Self {
        match s {
            "accept-edits" => Self::AcceptEdits,
            "auto" => Self::Auto,
            "full-access" => Self::FullAccess,
            _ => Self::Supervised,
        }
    }
}

/// The target of the next message, separate from the live session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SessionTarget {
    /// Harness + account.
    #[serde(default)]
    pub provider: ProviderInstance,
    /// Model selector, when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Effort value, when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

/// Params of `threads.create`.
#[derive(Debug, Clone, Serialize, Default)]
pub struct ThreadsCreateParams {
    /// Pin the explicitly selected account.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pin_account: bool,
    /// Owning project; omit for a free chat.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Harness + account for the new thread.
    pub provider: ProviderInstance,
    /// Model selector, when chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Effort value, when chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Permission mode, when chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// Create a git worktree (defaults to project/global setting).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_worktree: Option<bool>,
    /// Branch to start from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_branch: Option<String>,
    /// Initial title, when set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// First message, sent in the same call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<UserMessage>,
    /// Client-chosen thread id (UUID v7); repeats are idempotent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// Client id for `message`; repeats are idempotent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    /// Group projects: member paths to include.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub members: Option<Vec<String>>,
    /// Group projects: base branch per member path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_branches: Option<BTreeMap<String, String>>,
}

/// Params of the `threads.workspace_progress` notification.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ThreadsWorkspaceProgress {
    /// Thread being prepared.
    #[serde(default)]
    pub thread_id: String,
    /// Repositories whose worktree exists.
    #[serde(default)]
    pub done: u32,
    /// Total repositories/steps.
    #[serde(default)]
    pub total: u32,
    /// Member being created (group projects).
    #[serde(default)]
    pub current: Option<String>,
    /// Named setup step beyond worktrees (`"seeding"`).
    #[serde(default)]
    pub step: Option<String>,
}

/// Params of `threads.workspace_skip`.
#[derive(Debug, Clone, Serialize)]
pub struct ThreadsWorkspaceSkipParams {
    /// Thread whose seeding to skip.
    pub thread_id: String,
}

/// Result of `threads.workspace_skip`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ThreadsWorkspaceSkipResult {
    /// A seeding step was in flight and got skipped.
    #[serde(default)]
    pub skipped: bool,
}

/// Params of `threads.send`.
#[derive(Debug, Clone, Serialize)]
pub struct ThreadsSendParams {
    /// Thread to send to.
    pub thread_id: String,
    /// The message.
    pub message: UserMessage,
    /// Stable client id making the send retryable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
}

/// Result of `threads.send` / `threads.steer` / `threads.compact`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ThreadsSendResult {
    /// The turn the message started (nil UUID when queued).
    #[serde(default)]
    pub turn_id: String,
    /// The delivered message id.
    #[serde(default)]
    pub message_id: String,
    /// The message waits in the queue instead of starting a turn.
    #[serde(default)]
    pub queued: bool,
}

/// Params naming one thread (`threads.interrupt`,
/// `threads.target.get`, `threads.permissions.apply`,
/// `threads.compact`, `threads.session.clear`).
#[derive(Debug, Clone, Serialize)]
pub struct ThreadsInterruptParams {
    /// The thread.
    pub thread_id: String,
}

/// A follow-up message owned by the daemon queue (also the
/// `threads.steer` params).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QueuedMessage {
    /// Client message id.
    #[serde(default)]
    pub id: String,
    /// Owning thread.
    #[serde(default)]
    pub thread_id: String,
    /// The message.
    #[serde(default)]
    pub message: UserMessage,
}

/// Params of `queue.list`.
#[derive(Debug, Clone, Serialize, Default)]
pub struct QueueListParams {
    /// One thread's queue; omit for every thread.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

/// Result of `queue.list`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct QueueListResult {
    /// Queued messages in delivery order.
    #[serde(default)]
    pub messages: Vec<QueuedMessage>,
}

/// Params of `queue.remove`.
#[derive(Debug, Clone, Serialize)]
pub struct QueueRemoveParams {
    /// Owning thread.
    pub thread_id: String,
    /// Queued message id.
    pub id: String,
}

/// Params of `threads.update` (subset: the fields the composer
/// and sidebar set).
#[derive(Debug, Clone, Serialize, Default)]
pub struct ThreadsUpdateParams {
    /// The thread.
    pub thread_id: String,
    /// New title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Pin state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    /// Permission mode (pends while a turn runs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// "Never move to Older" toggle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_out_of_older: Option<bool>,
    /// Move out of Older now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub move_out_of_older: bool,
}

/// Params of `threads.target.set`.
#[derive(Debug, Clone, Serialize)]
pub struct ThreadTargetParams {
    /// The thread.
    pub thread_id: String,
    /// The next-message target.
    pub target: SessionTarget,
    /// Clear the explicit account override.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inherit_account: bool,
}

/// Result of `threads.target.get` / `threads.target.set`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ThreadTargetState {
    /// Resolved next-message target.
    #[serde(default)]
    pub target: SessionTarget,
    /// Native session owned by the resolved account, when any.
    #[serde(default)]
    pub native_session_id: Option<String>,
    /// The thread pins an explicit account.
    #[serde(default)]
    pub account_override: bool,
    /// Permission mode currently in force.
    #[serde(default)]
    pub effective_permission_mode: PermissionMode,
    /// Mode change waiting for the running turn to settle.
    #[serde(default)]
    pub pending_permission_mode: Option<PermissionMode>,
    /// The latest settled turn was cut by an account limit.
    #[serde(default)]
    pub quota_limited: bool,
    /// The resolved account cannot run here (signed out / absent).
    #[serde(default)]
    pub account_unavailable: bool,
    /// Account offered as a one-tap alternative while limited.
    #[serde(default)]
    pub suggested_account: Option<String>,
    /// When the account-limit wait continues (RFC 3339).
    #[serde(default)]
    pub waiting_until: Option<String>,
    /// The account the wait continues on.
    #[serde(default)]
    pub waiting_account: Option<ProviderInstance>,
}

/// One selectable model in a provider catalog.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ProviderModel {
    /// Model selector accepted by the provider.
    #[serde(default)]
    pub id: String,
    /// Picker display name.
    #[serde(default)]
    pub display_name: String,
    /// Concrete id an alias selector resolves to.
    #[serde(default)]
    pub resolved_id: Option<String>,
    /// One-line description shown under the name.
    #[serde(default)]
    pub description: Option<String>,
    /// Upstream model provider (aggregating harnesses).
    #[serde(default)]
    pub provider: Option<String>,
    /// Effort values this model accepts, preferred order.
    #[serde(default)]
    pub efforts: Vec<String>,
    /// Default effort for this model.
    #[serde(default)]
    pub default_effort: Option<String>,
    /// The catalog's default model.
    #[serde(default)]
    pub is_default: bool,
    /// Traits besides effort (context size, fast mode...).
    #[serde(default)]
    pub parameters: Vec<ModelParameter>,
    /// Selectable parameter combinations.
    #[serde(default)]
    pub variants: Vec<ModelVariant>,
}

/// One trait of a model.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ModelParameter {
    /// Parameter id (key into variant params).
    #[serde(default)]
    pub id: String,
    /// Picker label.
    #[serde(default)]
    pub label: String,
    /// Selectable values.
    #[serde(default)]
    pub values: Vec<ModelParameterValue>,
    /// Value of the default combination.
    #[serde(default)]
    pub default: String,
}

/// One value of a model parameter.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ModelParameterValue {
    /// Wire value.
    #[serde(default)]
    pub value: String,
    /// Picker label.
    #[serde(default)]
    pub label: String,
}

/// One combination of a model's parameters.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ModelVariant {
    /// Model selector to send for this combination.
    #[serde(default)]
    pub id: String,
    /// Value of every parameter, keyed by parameter id.
    #[serde(default)]
    pub params: BTreeMap<String, String>,
    /// Efforts this combination accepts (empty = the row's).
    #[serde(default)]
    pub efforts: Vec<String>,
    /// Default effort for this combination.
    #[serde(default)]
    pub default_effort: Option<String>,
}

/// A command advertised by a live harness.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ProviderCommand {
    /// Command name (without the slash).
    #[serde(default)]
    pub name: String,
    /// One-line description.
    #[serde(default)]
    pub description: String,
    /// Alternate names.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Where the command comes from, when named.
    #[serde(default)]
    pub source: Option<String>,
    /// Argument hint shown after the name.
    #[serde(default)]
    pub input_hint: Option<String>,
    /// Nested commands.
    #[serde(default)]
    pub subcommands: Vec<ProviderCommand>,
}

/// Availability + selectable capabilities of one provider.
#[derive(Debug, Clone, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct ProviderStatus {
    /// Harness kind (`claude-code`, `codex`, ...).
    #[serde(default)]
    pub kind: String,
    /// Picker display name.
    #[serde(default)]
    pub display_name: String,
    /// The provider binary is usable on the daemon host.
    #[serde(default)]
    pub available: bool,
    /// Resolved executable path, when found.
    #[serde(default)]
    pub binary_path: Option<String>,
    /// Provider version, when known.
    #[serde(default)]
    pub version: Option<String>,
    /// Why the provider is unavailable.
    #[serde(default)]
    pub unavailable_reason: Option<String>,
    /// Permission modes this provider can honor.
    #[serde(default)]
    pub supported_permission_modes: Vec<PermissionMode>,
    /// The provider can fork its conversation.
    #[serde(default)]
    pub supports_fork: bool,
    /// The model can change mid-session.
    #[serde(default)]
    pub supports_model_switch: bool,
    /// Effort can change after a session started.
    #[serde(default)]
    pub supports_effort_switch: bool,
    /// Fallback efforts when the catalog does not vary by model.
    #[serde(default)]
    pub supported_efforts: Vec<String>,
    /// Models the installed harness reports.
    #[serde(default)]
    pub models: Vec<ProviderModel>,
    /// Configured account instance ids.
    #[serde(default)]
    pub instances: Vec<String>,
}

/// Params of `providers.list`.
#[derive(Debug, Clone, Serialize, Default)]
pub struct ProvidersListParams {
    /// Resolve project-scoped harness settings for this project.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Bypass the daemon's catalog cache.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub force_refresh: bool,
}

/// Result of `providers.list`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ProvidersListResult {
    /// One status per provider kind.
    #[serde(default)]
    pub providers: Vec<ProviderStatus>,
}

/// Params of `providers.accounts.catalog`.
#[derive(Debug, Clone, Serialize)]
pub struct AccountsCatalogParams {
    /// Account whose catalog to resolve.
    pub provider: ProviderInstance,
    /// Resolve project-scoped harness settings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Bypass the daemon's catalog cache.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub force_refresh: bool,
}

/// Sign-in state of one account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AccountStatus {
    /// Signed in and usable.
    SignedIn,
    /// Needs a sign-in flow.
    NeedsSignIn,
    /// Signed out.
    SignedOut,
    /// Not determined.
    #[default]
    #[serde(other)]
    Unknown,
}

/// Identity a harness reports for an account.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct AccountIdentity {
    /// Account email.
    #[serde(default)]
    pub email: Option<String>,
    /// Plan name ("Max", "Pro", "API key"...).
    #[serde(default)]
    pub plan: Option<String>,
    /// Organization name.
    #[serde(default)]
    pub organization: Option<String>,
}

/// One configured account (composer-minimal subset).
#[derive(Debug, Clone, Deserialize, Default)]
pub struct AccountSummary {
    /// Harness + instance (`default` is the CLI account).
    #[serde(default)]
    pub provider: ProviderInstance,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Account color, when set.
    #[serde(default)]
    pub color: Option<String>,
    /// Reported identity.
    #[serde(default)]
    pub identity: Option<AccountIdentity>,
    /// Sign-in state.
    #[serde(default)]
    pub status: AccountStatus,
    /// The kind's default account.
    #[serde(default)]
    pub is_default: bool,
    /// Account directory (absent for the CLI account).
    #[serde(default)]
    pub directory: Option<String>,
}

/// Params of `providers.accounts.list`.
#[derive(Debug, Clone, Serialize, Default)]
pub struct AccountsListParams {
    /// Limit to one provider kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Bypass the identity cache.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub refresh: bool,
}

/// Result of `providers.accounts.list`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct AccountsListResult {
    /// Configured accounts.
    #[serde(default)]
    pub accounts: Vec<AccountSummary>,
}

/// Params of `files.search`.
#[derive(Debug, Clone, Serialize)]
pub struct FilesSearchParams {
    /// Project to search.
    pub project_id: String,
    /// Fuzzy query (characters in order, case-insensitive).
    #[serde(default)]
    pub query: String,
    /// Maximum results.
    pub limit: u32,
    /// Search a thread's worktree instead of the project root.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

/// Result of `files.search`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct FilesSearchResult {
    /// Paths relative to the project root, best match first.
    #[serde(default)]
    pub files: Vec<String>,
    /// Total files considered.
    #[serde(default)]
    pub total: u32,
}

/// Where a skill lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SkillScope {
    /// Project-local skill.
    Project,
    /// Repository skill.
    Repo,
    /// User skill.
    User,
    /// System skill.
    System,
    /// Admin skill.
    Admin,
    /// App-bundled skill.
    App,
    /// Provider plugin/connector (mentioned with `@`).
    Plugin,
    /// Anything else.
    #[default]
    #[serde(other)]
    Other,
}

/// One skill a provider can invoke in a project.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SkillInfo {
    /// Invocation name.
    #[serde(default)]
    pub name: String,
    /// Display name, when different.
    #[serde(default)]
    pub display_name: Option<String>,
    /// One-line description.
    #[serde(default)]
    pub description: Option<String>,
    /// Skill path (the `skill` part's identity).
    #[serde(default)]
    pub path: String,
    /// Where the skill lives.
    #[serde(default)]
    pub scope: SkillScope,
    /// The skill is enabled.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Home of a skill listed from another agent's folder (raw).
    #[serde(default)]
    pub home: Option<Value>,
    /// Provider plugin this skill comes from, when any.
    #[serde(default)]
    pub plugin: Option<String>,
}

fn default_true() -> bool {
    true
}

/// Params of `skills.list`.
#[derive(Debug, Clone, Serialize)]
pub struct SkillsListParams {
    /// Account instance (`"default"` for the CLI account).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    /// Project to resolve skills for.
    pub project_id: String,
    /// Provider kind.
    pub provider: String,
    /// Also list other agents' skills, tagged with their home.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_other_agents: bool,
}

/// Result of `skills.list`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SkillsListResult {
    /// Available skills.
    #[serde(default)]
    pub skills: Vec<SkillInfo>,
}

/// Authoritative context occupancy for one provider session.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ProviderUsage {
    /// Context window occupancy.
    #[serde(default)]
    pub context: Option<ContextUsage>,
    /// Rate-limit windows.
    #[serde(default)]
    pub limits: Option<Vec<UsageLimit>>,
    /// Prompt-cache warmth left by the latest turn.
    #[serde(default)]
    pub prompt_cache: Option<PromptCache>,
}

/// Context window occupancy in tokens.
#[derive(Debug, Clone, Copy, Deserialize, Default)]
pub struct ContextUsage {
    /// Tokens currently in context.
    #[serde(default)]
    pub used_tokens: u64,
    /// Context window size.
    #[serde(default)]
    pub window_tokens: u64,
}

/// One rate-limit window.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct UsageLimit {
    /// Window name.
    #[serde(default)]
    pub name: String,
    /// Percent of the window consumed.
    #[serde(default)]
    pub used_percent: f64,
    /// Window length in minutes.
    #[serde(default)]
    pub window_minutes: Option<u64>,
    /// Reset time (unix seconds).
    #[serde(default)]
    pub resets_at: Option<i64>,
}

/// Prompt-cache lifetime left by the latest turn.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct PromptCache {
    /// Seconds an entry lives after a request.
    #[serde(default)]
    pub ttl_seconds: Option<u64>,
    /// When the cache expires (RFC 3339).
    #[serde(default)]
    pub expires_at: Option<String>,
    /// The TTL is the provider's documented default.
    #[serde(default)]
    pub estimated: bool,
}

/// Response of `POST /assets`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct AssetInfo {
    /// Asset id.
    #[serde(default)]
    pub id: String,
    /// Stored file name.
    #[serde(default)]
    pub name: String,
    /// MIME type.
    #[serde(default)]
    pub media_type: String,
    /// Size in bytes.
    #[serde(default)]
    pub size: u64,
    /// Creation time (RFC 3339).
    #[serde(default)]
    pub created_at: String,
}

/// Params of `git.branches`.
#[derive(Debug, Clone, Serialize)]
pub struct GitBranchesParams {
    /// Project whose branches to list.
    pub project_id: String,
    /// Group member path (defaults to the primary).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// Fetch remotes first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fetch: bool,
    /// Also list remote-tracking branches without a local twin.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_remote: bool,
}

/// One branch row.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct BranchInfo {
    /// Branch name (`origin/feature` for remote-tracking).
    #[serde(default)]
    pub name: String,
    /// The checkout's current branch.
    #[serde(default)]
    pub is_current: bool,
    /// Upstream branch, when tracked.
    #[serde(default)]
    pub upstream: Option<String>,
    /// Tip committer time (unix seconds).
    #[serde(default)]
    pub committed_at: i64,
    /// A remote-tracking branch.
    #[serde(default)]
    pub remote: bool,
}

/// Result of `git.branches`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct GitBranchesResult {
    /// Current branch name, when HEAD names one.
    #[serde(default)]
    pub current: Option<String>,
    /// Branches, most recently committed first.
    #[serde(default)]
    pub branches: Vec<BranchInfo>,
}
