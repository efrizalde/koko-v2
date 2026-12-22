//! Wire model types for the shell subset (M1 shell, M2 sidebar).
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
    /// Suggested primary action (`{id, label, params?}`).
    #[serde(default)]
    pub action: Option<ProblemAction>,
    /// Suggested secondary action.
    #[serde(default)]
    pub secondary: Option<ProblemAction>,
    /// Diagnostic detail (daemon caps it at 4000 bytes).
    #[serde(default)]
    pub detail: Option<String>,
    /// Whether retrying can succeed.
    #[serde(default)]
    pub retryable: bool,
}

/// One suggested action on a [`Problem`].
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ProblemAction {
    /// Action id (`install_tool`, `retry`, ...).
    #[serde(default)]
    pub id: String,
    /// Button label.
    #[serde(default)]
    pub label: String,
    /// Action params.
    #[serde(default)]
    pub params: Option<Value>,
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

impl RawEvent {
    /// The full thread carried by `thread_created` / `thread_updated`
    /// events, when this event has one.
    pub fn thread_payload(&self) -> Option<ThreadSummary> {
        let thread = self.body.get("thread")?;
        ThreadSummary::deserialize(thread).ok()
    }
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
    /// `Some(false)` delivers large tool results as omitted markers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_tool_output: Option<bool>,
    /// When the replay gap is too large, return this snapshot
    /// instead of replaying (thread subscriptions).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap_snapshot: Option<crate::transcript::ThreadsGetParams>,
}

/// The daemon-owned project id that holds free chats (threads with no
/// project folder). Free chats render under Recents, not Projects.
pub const FREE_CHAT_PROJECT_ID: &str = "00000000-0000-0000-0000-000000000001";

/// Whether a project id is the free-chat pseudo-project.
pub fn is_free_chat_project(project_id: &str) -> bool {
    project_id == FREE_CHAT_PROJECT_ID
}

/// Lifecycle status of a thread. Unknown future statuses decode as
/// [`ThreadStatus::Unknown`] so new daemon statuses never break an
/// older client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThreadStatus {
    /// No turn running.
    #[default]
    Idle,
    /// A turn is running.
    Running,
    /// Waiting on the user (approval or question).
    AwaitingApproval,
    /// The last turn failed.
    Failed,
    /// Archived (hidden from lists unless requested).
    Archived,
    /// A status this client does not know yet.
    Unknown,
}

crate::trimmed_wire_enum!(ThreadStatus {
    "idle" => Idle,
    "running" => Running,
    "awaiting-approval" => AwaitingApproval,
    "failed" => Failed,
    "archived" => Archived
});

/// A provider harness account (`kind` + instance id; `default` is the
/// terminal login). `kind` stays text so new harnesses decode.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct ProviderInstance {
    /// Harness kind (`claude-code`, `codex`, ...).
    #[serde(default)]
    pub kind: String,
    /// Account instance id.
    #[serde(default)]
    pub instance: String,
}

/// One project row from `projects.list` (subset of the daemon's
/// `Project`; unknown fields ignored).
#[derive(Debug, Clone, Deserialize)]
pub struct ProjectSummary {
    /// Project id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Absolute path on the daemon host.
    #[serde(default)]
    pub path: String,
    /// Whether the folder is a git repository.
    #[serde(default)]
    pub is_git: bool,
    /// Space this project belongs to, when the daemon has spaces.
    #[serde(default)]
    pub space_id: Option<String>,
}

/// Result of `projects.list`.
#[derive(Debug, Clone, Deserialize)]
pub struct ProjectsListResult {
    /// All projects on this machine.
    pub projects: Vec<ProjectSummary>,
}

/// One thread row from `threads.list` / `thread_created` /
/// `thread_updated` (subset of the daemon's `Thread`; unknown fields
/// ignored, missing fields defaulted).
#[derive(Debug, Clone, Deserialize)]
pub struct ThreadSummary {
    /// Thread id.
    pub id: String,
    /// Owning project id ([`FREE_CHAT_PROJECT_ID`] for free chats).
    #[serde(default)]
    pub project_id: String,
    /// Thread title.
    pub title: String,
    /// Provider harness + account.
    #[serde(default)]
    pub provider: ProviderInstance,
    /// Model label, when set.
    #[serde(default)]
    pub model: Option<String>,
    /// Reasoning effort, when set.
    #[serde(default)]
    pub effort: Option<String>,
    /// Permission mode in force for the thread.
    #[serde(default)]
    pub permission_mode: crate::composer::PermissionMode,
    /// Working directory on the daemon host.
    #[serde(default)]
    pub cwd: String,
    /// Worktree record, when the thread runs in one (raw).
    #[serde(default)]
    pub worktree: Option<Value>,
    /// Provider-native session id, when a session exists.
    #[serde(default)]
    pub provider_session_id: Option<String>,
    /// Lifecycle status.
    #[serde(default)]
    pub status: ThreadStatus,
    /// Pinned threads sort first in the sidebar.
    #[serde(default)]
    pub pinned: bool,
    /// RFC 3339 creation timestamp.
    #[serde(default)]
    pub created_at: String,
    /// RFC 3339 last-update timestamp (sidebar ordering).
    #[serde(default)]
    pub updated_at: String,
    /// Seq of the last event on this thread.
    #[serde(default)]
    pub last_seq: i64,
    /// Parent thread for helper/delegated threads.
    #[serde(default)]
    pub parent_thread_id: Option<String>,
    /// Set when this thread is its project's Coordinator.
    #[serde(default)]
    pub coordinator_project_id: Option<String>,
    /// Present when this thread mirrors a provider-native subagent
    /// (read-only; hidden from top-level lists).
    #[serde(default)]
    pub subagent: Option<Value>,
    /// Present when this thread is a delegated child (hidden from
    /// top-level lists the same way).
    #[serde(default)]
    pub delegation: Option<Value>,
    /// Set while the thread sits in its project's Older group.
    #[serde(default)]
    pub older_at: Option<String>,
    /// The user chose "Never move to Older" for this thread.
    #[serde(default)]
    pub keep_out_of_older: bool,
    /// Plain text of the latest completed reply (~240 chars), filled
    /// by the daemon on list/get reads only — never on event threads.
    #[serde(default)]
    pub latest_reply_preview: Option<String>,
}

impl ThreadSummary {
    /// Whether this is a child thread (subagent mirror or delegated
    /// child), hidden from top-level sidebar lists.
    pub fn is_child(&self) -> bool {
        self.subagent.is_some() || self.delegation.is_some()
    }

    /// Whether this thread is its project's Coordinator.
    /// A blank project id names no project, so it never
    /// matches — not even a blank coordinator marker.
    pub fn is_coordinator_of(&self, project_id: &str) -> bool {
        !project_id.trim().is_empty() && self.coordinator_project_id.as_deref() == Some(project_id)
    }
}

/// Compact per-thread activity for sidebar rendering.
#[derive(Debug, Clone, Deserialize)]
pub struct ThreadActivitySummary {
    /// Thread this summary describes.
    pub thread_id: String,
    /// Activity state (`working` / `monitoring`), when active.
    #[serde(default)]
    pub state: Option<String>,
    /// Agents currently working.
    #[serde(default)]
    pub active_agents: u32,
    /// Background processes currently running.
    #[serde(default)]
    pub active_processes: u32,
    /// Monitors currently watching.
    #[serde(default)]
    pub active_monitors: u32,
    /// Running delegated children.
    #[serde(default)]
    pub active_children: u32,
    /// What the oldest waiting request asks for, when one waits.
    #[serde(default)]
    pub pending_request: Option<String>,
    /// A delegated descendant waits on the user.
    #[serde(default)]
    pub pending_child_request: Option<String>,
}

/// How many threads of one project a list result left out.
#[derive(Debug, Clone, Deserialize)]
pub struct ProjectThreadCount {
    /// Project the count belongs to.
    pub project_id: String,
    /// Thread count.
    pub count: u32,
}

/// Params for `threads.list` (subset).
#[derive(Debug, Clone, Default, Serialize)]
pub struct ThreadsListParams {
    /// Only threads changed after this cursor (incremental refresh;
    /// archived threads are returned when they changed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since_seq: Option<i64>,
    /// Per project: all active threads plus at most this many newest
    /// settled ones; the rest are counted in `omitted`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settled_limit: Option<u32>,
}

/// Result of `threads.list`.
#[derive(Debug, Clone, Deserialize)]
pub struct ThreadsListResult {
    /// Threads visible to this session.
    pub threads: Vec<ThreadSummary>,
    /// Activity summaries for sidebar rendering.
    #[serde(default)]
    pub activity: Vec<ThreadActivitySummary>,
    /// Event head read before the rows; the `since_seq` for the next
    /// call and the `after_seq` for subscribing.
    #[serde(default)]
    pub head_seq: Option<i64>,
    /// Settled threads per project left out by `settled_limit`.
    #[serde(default)]
    pub omitted: Vec<ProjectThreadCount>,
    /// Archived top-level threads per project.
    #[serde(default)]
    pub archived: Vec<ProjectThreadCount>,
}

/// Params for `threads.search` (subset).
#[derive(Debug, Clone, Default, Serialize)]
pub struct ThreadsSearchParams {
    /// Scope to one project (composer @thread mentions).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Search every project (not just one).
    pub all_projects: bool,
    /// Search text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Include archived threads.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_archived: bool,
    /// Page cursor from a previous result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// Maximum hits.
    pub limit: u32,
}

/// One `threads.search` hit.
#[derive(Debug, Clone, Deserialize)]
pub struct ThreadSearchHit {
    /// The matching thread.
    pub thread: ThreadSummary,
    /// Matching text excerpt, when the match is in a message.
    #[serde(default)]
    pub snippet: Option<String>,
    /// When the matching message was written.
    #[serde(default)]
    pub matched_at: Option<String>,
}

/// Result of `threads.search`.
#[derive(Debug, Clone, Deserialize)]
pub struct ThreadsSearchResult {
    /// Hits, best first.
    pub threads: Vec<ThreadSearchHit>,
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
    /// Gap snapshot, when `gap_snapshot` was requested and the gap
    /// was too large to replay.
    #[serde(default)]
    pub snapshot: Option<Box<crate::transcript::ThreadsGetResult>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn daemon_info_defaults_and_unknown_fields() {
        let info: DaemonInfo = serde_json::from_value(json!({
            "version": "0.3.2", "protocol_version": 1,
            "environment_id": "env1", "hostname": "box", "os": "linux",
            "arch": "x86_64", "data_dir": "/data", "scopes": ["read"],
            "started_at": "2026-12-19T00:00:00Z",
            "future_field": {"nested": true}
        }))
        .expect("older client tolerates additive daemon fields");
        assert_eq!(info.protocol_version, PROTOCOL_VERSION);
        assert_eq!(info.machine_id, "");
        assert_eq!(info.network_protocol, 0);
        assert_eq!(info.features.len(), 0);
        // A missing required field is still an error, not a default.
        assert!(serde_json::from_value::<DaemonInfo>(json!({"version": "x"})).is_err());
    }

    #[test]
    fn problem_minimal_and_retryable_default() {
        let problem: Problem =
            serde_json::from_value(json!({"kind": "offline"})).expect("kind only");
        assert_eq!(problem.kind, "offline");
        assert!(problem.subject.is_none());
        assert!(problem.action.is_none());
        assert!(!problem.retryable);
        let problem: Problem = serde_json::from_value(json!({
            "kind": "permission", "retryable": true,
            "action": {"id": "retry", "label": "Retry"}
        }))
        .expect("full problem");
        assert!(problem.retryable);
        assert_eq!(problem.action.expect("action").id, "retry");
    }

    #[test]
    fn thread_status_unknown_future_value() {
        let status: ThreadStatus =
            serde_json::from_value(json!("awaiting-approval")).expect("known");
        assert_eq!(status, ThreadStatus::AwaitingApproval);
        let status: ThreadStatus =
            serde_json::from_value(json!("hibernating")).expect("future status decodes");
        assert_eq!(status, ThreadStatus::Unknown);
        assert_eq!(ThreadStatus::default(), ThreadStatus::Idle);
    }

    #[test]
    fn thread_summary_minimal_child_and_coordinator() {
        let thread: ThreadSummary =
            serde_json::from_value(json!({"id": "t1", "title": "Hi"})).expect("minimal");
        assert_eq!(thread.project_id, "");
        assert_eq!(thread.status, ThreadStatus::Idle);
        assert!(!thread.pinned);
        assert!(!thread.is_child());
        assert!(!thread.is_coordinator_of("p1"));

        let child: ThreadSummary = serde_json::from_value(json!({
            "id": "t2", "title": "Sub", "subagent": {"kind": "explore"},
            "coordinator_project_id": "p1"
        }))
        .expect("child");
        assert!(child.is_child());
        assert!(child.is_coordinator_of("p1"));
        assert!(!child.is_coordinator_of("p2"));

        let delegated: ThreadSummary = serde_json::from_value(json!({
            "id": "t3", "title": "Del", "delegation": {"parent": "t1"}
        }))
        .expect("delegated");
        assert!(delegated.is_child());
    }

    #[test]
    fn raw_event_thread_payload_tolerant() {
        let event: RawEvent = serde_json::from_value(json!({
            "seq": 7, "thread_id": "t1", "kind": "thread_updated",
            "thread": {"id": "t1", "title": "Renamed", "future": 1}
        }))
        .expect("event");
        assert_eq!(event.seq, 7);
        let thread = event.thread_payload().expect("payload");
        assert_eq!(thread.title, "Renamed");

        // No thread key, and a malformed thread value, both read as
        // "no payload" rather than failing the event.
        let event: RawEvent =
            serde_json::from_value(json!({"seq": 8, "kind": "turn_started"})).expect("event");
        assert!(event.thread_payload().is_none());
        let event: RawEvent = serde_json::from_value(json!({
            "seq": 9, "kind": "thread_updated", "thread": {"nope": true}
        }))
        .expect("event");
        assert!(event.thread_payload().is_none());
        // Routing fields are optional; seq is not.
        assert!(serde_json::from_value::<RawEvent>(json!({"kind": "x"})).is_err());
    }

    #[test]
    fn subscribe_params_omit_unset_fields() {
        let value = serde_json::to_value(EventsSubscribeParams::default()).expect("serialize");
        assert_eq!(value, json!({}));
        let value = serde_json::to_value(EventsSubscribeParams {
            thread_id: Some("t1".to_string()),
            after_seq: Some(42),
            include_tool_output: Some(false),
            gap_snapshot: None,
        })
        .expect("serialize");
        assert_eq!(
            value,
            json!({"thread_id": "t1", "after_seq": 42, "include_tool_output": false})
        );
    }

    #[test]
    fn free_chat_project_id_exact_match_only() {
        assert!(is_free_chat_project(FREE_CHAT_PROJECT_ID));
        assert!(!is_free_chat_project(""));
        assert!(!is_free_chat_project(
            "00000000-0000-0000-0000-000000000002"
        ));
        assert!(!is_free_chat_project(
            "00000000-0000-0000-0000-000000000001 "
        ));
    }

    #[test]
    fn thread_summary_blank_coordinator_and_null_child_markers() {
        // Explicit null markers are absent markers: the
        // thread is top-level, not a hidden child.
        let thread: ThreadSummary = serde_json::from_value(json!({
            "id": "t1", "title": "Hi", "subagent": null,
            "delegation": null, "coordinator_project_id": ""
        }))
        .expect("thread");
        assert!(!thread.is_child());
        assert!(!thread.is_coordinator_of(""));
        assert!(!thread.is_coordinator_of("p1"));
        // A real marker still only matches its own project,
        // exactly (no trimming of the stored id).
        let coordinator: ThreadSummary = serde_json::from_value(json!({
            "id": "t2", "title": "Coord", "coordinator_project_id": "p1"
        }))
        .expect("thread");
        assert!(coordinator.is_coordinator_of("p1"));
        assert!(!coordinator.is_coordinator_of(" p1"));
        assert!(!coordinator.is_coordinator_of(""));
    }
}
