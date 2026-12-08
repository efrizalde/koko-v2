//! Wire model types for the M1 shell subset.
//!
//! Shapes mirror the daemon's protocol definitions (the spec). Unknown
//! fields are ignored on decode: additive daemon changes must never break
//! an older client.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The only protocol version this client speaks. The daemon echoes it in
/// `daemon.info`; a mismatch is fatal (exact-match, not negotiated).
pub const PROTOCOL_VERSION: u32 = 1;

/// Result of `daemon.info` — the post-connect probe.
#[derive(Debug, Clone, Deserialize)]
pub struct DaemonInfo {
    /// Daemon release version.
    pub version: String,
    /// Wire protocol version; must equal [`PROTOCOL_VERSION`].
    pub protocol_version: u32,
    /// Stable id of this daemon install.
    pub environment_id: String,
    /// Hostname of the daemon machine.
    pub hostname: String,
    /// Operating system name.
    pub os: String,
    /// CPU architecture.
    pub arch: String,
    /// Daemon data directory.
    pub data_dir: String,
    /// Scopes granted to this session's credential.
    pub scopes: Vec<String>,
    /// RFC 3339 start timestamp.
    pub started_at: String,
    /// This machine's network id (equals `environment_id`).
    #[serde(default)]
    pub machine_id: String,
    /// Daemon-to-daemon protocol version.
    #[serde(default)]
    pub network_protocol: u32,
    /// Feature names this daemon supports (capability gating).
    #[serde(default)]
    pub features: Vec<String>,
}

/// The `data.problem` object the daemon attaches to every RPC error.
/// Clients key their own copy off `kind` + `subject` and fall back to
/// `title`/`hint`/message.
#[derive(Debug, Clone, Deserialize)]
pub struct Problem {
    /// Machine-readable category (`offline`, `permission`, `not_found`, ...).
    pub kind: String,
    /// What the problem is about, when specific.
    #[serde(default)]
    pub subject: Option<String>,
    /// Short human title.
    #[serde(default)]
    pub title: Option<String>,
    /// Actionable hint.
    #[serde(default)]
    pub hint: Option<String>,
    /// Suggested action label.
    #[serde(default)]
    pub action: Option<String>,
    /// Diagnostic detail (daemon caps it at 4000 bytes).
    #[serde(default)]
    pub detail: Option<String>,
    /// Whether retrying can succeed.
    #[serde(default)]
    pub retryable: bool,
}

/// Params of the `event` notification. The event body is a flattened
/// `{seq, thread_id, turn_id?, at, kind, ...}` object; M1 keeps it raw
/// and extracts the routing fields tolerantly.
#[derive(Debug, Clone, Deserialize)]
pub struct EventNotification {
    /// Subscription this event belongs to.
    pub subscription_id: String,
    /// The event itself.
    pub event: RawEvent,
}

/// A daemon event with routing fields extracted; the full body stays
/// available for later milestones' typed decoding.
#[derive(Debug, Clone, Deserialize)]
pub struct RawEvent {
    /// Per-daemon monotonic sequence number.
    pub seq: i64,
    /// Thread the event belongs to.
    #[serde(default)]
    pub thread_id: Option<String>,
    /// RFC 3339 timestamp.
    #[serde(default)]
    pub at: Option<String>,
    /// Event kind (`snake_case`). Unknown kinds must be ignored, not fatal.
    #[serde(default)]
    pub kind: Option<String>,
    /// Full event body, untouched.
    #[serde(flatten)]
    pub body: Value,
}

/// Params of the `events.ready` notification: replay through `head_seq`
/// has been queued; live events follow without overtaking it.
#[derive(Debug, Clone, Deserialize)]
pub struct EventsReady {
    /// Subscription that finished replaying.
    pub subscription_id: String,
    /// Replay covered events up to and including this seq.
    pub head_seq: i64,
}

/// Params for `events.subscribe` (M1 subset).
#[derive(Debug, Clone, Default, Serialize)]
pub struct EventsSubscribeParams {
    /// Restrict to one thread; omit for all threads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// Replay persisted events with `seq > after_seq` before going live.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_seq: Option<i64>,
}

/// One project row from `projects.list` (M1 subset of the daemon's
/// `Project`; unknown fields ignored).
#[derive(Debug, Clone, Deserialize)]
pub struct ProjectSummary {
    /// Project id.
    pub id: String,
    /// Display name.
    pub name: String,
}

/// Result of `projects.list`.
#[derive(Debug, Clone, Deserialize)]
pub struct ProjectsListResult {
    /// All projects on this machine.
    pub projects: Vec<ProjectSummary>,
}

/// One thread row from `threads.list` (M1 subset of the daemon's
/// `Thread`; unknown fields ignored).
#[derive(Debug, Clone, Deserialize)]
pub struct ThreadSummary {
    /// Thread id.
    pub id: String,
    /// Owning project id.
    #[serde(default)]
    pub project_id: String,
    /// Thread title.
    pub title: String,
    /// Model label, when set.
    #[serde(default)]
    pub model: Option<String>,
    /// Thread status (`running`, `idle`, ...), kept as text so new
    /// daemon statuses never break decoding.
    #[serde(default)]
    pub status: String,
}

/// Result of `threads.list` (M1 subset).
#[derive(Debug, Clone, Deserialize)]
pub struct ThreadsListResult {
    /// Threads visible to this session.
    pub threads: Vec<ThreadSummary>,
    /// Event head read before the rows; the `after_seq` for subscribing.
    #[serde(default)]
    pub head_seq: Option<i64>,
}

/// Result of `events.subscribe`.
#[derive(Debug, Clone, Deserialize)]
pub struct EventsSubscribeResult {
    /// Id to pass to `events.unsubscribe`.
    pub subscription_id: String,
    /// Latest persisted seq at subscribe time.
    pub head_seq: i64,
    /// Whether this daemon sends `events.ready` after replay.
    #[serde(default)]
    pub replay_ready: bool,
}
