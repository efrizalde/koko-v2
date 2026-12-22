//! M5 surface wire types: coordinator, saved sessions, projects,
//! find, GitHub PRs, terminals, tasks, usage, visuals, spaces.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::composer::PermissionMode;
use crate::model::{ProviderInstance, ThreadSummary};

/// `coordinator.open` params.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoordinatorOpenParams {
    /// Project to coordinate.
    pub project_id: String,
    /// Harness (creation only).
    pub provider: ProviderInstance,
    /// Model (creation only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Effort (creation only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Permission mode (creation only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// The user's opening words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening_message: Option<String>,
    /// Client-chosen thread id (creation only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// Client id for the opening message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
}

/// `coordinator.open` result.
#[derive(Debug, Clone, Deserialize)]
pub struct CoordinatorOpenResult {
    /// The Coordinator thread.
    pub thread: ThreadSummary,
    /// Whether this call created it.
    #[serde(default)]
    pub created: bool,
}

/// `coordinator.switch_harness` params.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoordinatorSwitchParams {
    /// Project whose Coordinator switches.
    pub project_id: String,
    /// New harness.
    pub provider: ProviderInstance,
    /// New model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// New effort.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// New permission mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
}

/// One saved provider-native session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SavedSession {
    /// Provider kind.
    #[serde(default)]
    pub provider: String,
    /// Native session id.
    #[serde(default)]
    pub id: String,
    /// Session title.
    #[serde(default)]
    pub title: String,
    /// Working directory.
    #[serde(default)]
    pub cwd: String,
    /// Last update (RFC 3339).
    #[serde(default)]
    pub updated_at: String,
    /// Model used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Koko thread that already imported it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

/// `sessions.list` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionsListParams {
    /// Provider kind to list.
    pub provider: String,
    /// Search query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Restrict to a project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Page cursor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

/// `sessions.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SessionsListResult {
    /// Saved sessions, newest first.
    #[serde(default)]
    pub sessions: Vec<SavedSession>,
    /// Next page cursor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// `projects.add` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectsAddParams {
    /// Folder path on the daemon host.
    pub path: String,
    /// Display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Space to place it in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_id: Option<String>,
}

/// `projects.browse` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ProjectsBrowseParams {
    /// Folder to list (daemon home when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// One browsable folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BrowseEntry {
    /// Folder name.
    #[serde(default)]
    pub name: String,
    /// Absolute path.
    #[serde(default)]
    pub path: String,
}

/// `projects.browse` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ProjectsBrowseResult {
    /// Folder listed.
    #[serde(default)]
    pub path: String,
    /// Parent folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Subfolders.
    #[serde(default)]
    pub directories: Vec<BrowseEntry>,
    /// More folders exist than returned.
    #[serde(default)]
    pub has_more: bool,
}

/// `projects.update` params (subset).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectsUpdateParams {
    /// Project to update.
    pub project_id: String,
    /// New display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Move to a space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_id: Option<String>,
    /// Coordinator overrides (raw); `Some(None)` clears them
    /// (encodes as JSON `null`), absent leaves them alone.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::projects::present_or_null"
    )]
    #[allow(
        clippy::option_option,
        reason = "absent vs explicitly null on the wire"
    )]
    pub coordinator: Option<Option<Value>>,
}

/// `threads.find` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadsFindParams {
    /// Thread to search.
    pub thread_id: String,
    /// Plain substring query.
    pub query: String,
    /// Case-sensitive matching.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_sensitive: Option<bool>,
    /// Most hits to return (1..=1000).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// One find hit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ThreadFindHit {
    /// Event seq of the holding row.
    #[serde(default)]
    pub seq: i64,
    /// Which text part matched (`message`/`reasoning`/`input`/`output`).
    #[serde(default)]
    pub part: String,
    /// Holding item id (message or tool call).
    #[serde(default)]
    pub item_id: String,
    /// Character offset of the match.
    #[serde(default)]
    pub offset: u32,
}

/// `threads.find` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ThreadsFindResult {
    /// Hits in transcript order.
    #[serde(default)]
    pub hits: Vec<ThreadFindHit>,
    /// More matches exist than the limit.
    #[serde(default)]
    pub truncated: bool,
    /// Seq the search read through.
    #[serde(default)]
    pub through_seq: i64,
}

/// Pull-request detail (`github.pr.detail`, subset).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PullRequestDetail {
    /// PR number.
    #[serde(default)]
    pub number: u64,
    /// Title.
    #[serde(default)]
    pub title: String,
    /// State (`open`/`closed`/`merged`).
    #[serde(default)]
    pub state: String,
    /// Draft flag.
    #[serde(default)]
    pub draft: bool,
    /// Head branch.
    #[serde(default)]
    pub head: String,
    /// Base branch.
    #[serde(default)]
    pub base: String,
    /// Head commit sha (merge guard).
    #[serde(default)]
    pub head_sha: String,
    /// Additions.
    #[serde(default)]
    pub additions: u64,
    /// Deletions.
    #[serde(default)]
    pub deletions: u64,
    /// Merge state status.
    #[serde(default)]
    pub merge_state_status: String,
    /// Review decision (`approved`/`changes_requested`/…).
    #[serde(default)]
    pub review_decision: String,
    /// Checks summary (raw).
    #[serde(default)]
    pub checks: Value,
    /// Web URL.
    #[serde(default)]
    pub url: String,
    /// Everything else the daemon sends.
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, Value>,
}

/// `github.pr.create` result (subset).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PrCreateResult {
    /// PR number.
    #[serde(default)]
    pub number: u64,
    /// PR title.
    #[serde(default)]
    pub title: String,
    /// Web URL.
    #[serde(default)]
    pub url: String,
}

/// One terminal (`terminals.create`/`list`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TerminalInfo {
    /// Terminal id.
    #[serde(default)]
    pub id: String,
    /// Owning thread.
    #[serde(default)]
    pub thread_id: String,
    /// Working directory.
    #[serde(default)]
    pub cwd: String,
    /// Command running.
    #[serde(default)]
    pub command: String,
    /// Whether the process is alive.
    #[serde(default)]
    pub running: bool,
}

/// `terminals.create` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalsCreateParams {
    /// Thread the terminal belongs to.
    pub thread_id: String,
    /// Columns.
    pub cols: u32,
    /// Rows.
    pub rows: u32,
}

/// One background task (`tasks.list`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct TaskSummary {
    /// Task id.
    #[serde(default)]
    pub id: String,
    /// Owning thread.
    #[serde(default)]
    pub thread_id: String,
    /// Task title.
    #[serde(default)]
    pub title: String,
    /// Kind (`agent`/`process`/`monitor`).
    #[serde(default)]
    pub kind: String,
    /// Status word.
    #[serde(default)]
    pub status: String,
    /// Started at (RFC 3339).
    #[serde(default)]
    pub started_at: String,
    /// Tokens used.
    #[serde(default)]
    pub tokens: u64,
}

/// `tasks.list` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct TasksListResult {
    /// Tasks for the thread.
    #[serde(default)]
    pub tasks: Vec<TaskSummary>,
}

/// One usage bucket (`usage.summary`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct UsageBucket {
    /// Bucket key (provider/model/day).
    #[serde(default)]
    pub key: String,
    /// Turns.
    #[serde(default)]
    pub turns: u64,
    /// Input tokens.
    #[serde(default)]
    pub input_tokens: u64,
    /// Output tokens.
    #[serde(default)]
    pub output_tokens: u64,
    /// Cache tokens.
    #[serde(default)]
    pub cache_tokens: u64,
    /// Cost in USD.
    #[serde(default)]
    pub cost_usd: f64,
}

/// `usage.summary` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct UsageSummaryResult {
    /// Grouped buckets.
    #[serde(default)]
    pub buckets: Vec<UsageBucket>,
    /// Everything else (totals vary by daemon version).
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, Value>,
}

/// `threads.visuals.frame` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct VisualFrameResult {
    /// One-use frame ticket.
    #[serde(default)]
    pub ticket: String,
    /// Frame URL path.
    #[serde(default)]
    pub url: String,
}

/// One space (`spaces.list`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Space {
    /// Space id.
    #[serde(default)]
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Accent color.
    #[serde(default)]
    pub color: String,
    /// Sort position.
    #[serde(default)]
    pub position: i64,
    /// The default space.
    #[serde(default)]
    pub is_default: bool,
}

/// `spaces.list` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SpacesListResult {
    /// All spaces.
    #[serde(default)]
    pub spaces: Vec<Space>,
}

/// `storage.stats` result (subset).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct StorageStats {
    /// Total bytes used.
    #[serde(default)]
    pub total_bytes: u64,
    /// Per-category rows (raw).
    #[serde(default)]
    pub categories: Vec<Value>,
    /// Everything else.
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, Value>,
}

/// `daemon_update.status` result (subset).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DaemonUpdateStatus {
    /// Current version.
    #[serde(default)]
    pub current: String,
    /// Available version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available: Option<String>,
    /// Update in progress.
    #[serde(default)]
    pub updating: bool,
}

/// Source selector for a `threads.diff` request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DiffSource {
    /// Everything since the thread started.
    Thread,
    /// Only one turn.
    Turn {
        /// Turn id from `threads.checkpoints`.
        turn_id: String,
    },
    /// Working tree against HEAD.
    Uncommitted,
    /// Merge-base of the branch against its base.
    Branch {
        /// Explicit base ref, when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<String>,
    },
    /// One commit against its parent.
    Commit {
        /// Commit hash from `git.log`.
        commit: String,
    },
}

impl<'de> serde::Deserialize<'de> for DiffSource {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(serde::Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Wire {
            Thread,
            Turn {
                turn_id: String,
            },
            Uncommitted,
            Branch {
                #[serde(default)]
                base: Option<String>,
            },
            Commit {
                commit: String,
            },
        }
        // Strict: no Unknown variant, unknown tags refuse.
        let wire = crate::decode_trimmed_tagged::<D, Wire>(deserializer, "kind", None)?
            .ok_or_else(|| serde::de::Error::custom("unknown diff source kind"))?;
        Ok(match wire {
            Wire::Thread => Self::Thread,
            Wire::Turn { turn_id } => Self::Turn { turn_id },
            Wire::Uncommitted => Self::Uncommitted,
            Wire::Branch { base } => Self::Branch { base },
            Wire::Commit { commit } => Self::Commit { commit },
        })
    }
}

/// `threads.diff` params.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ThreadsDiffParams {
    /// Thread whose workspace is diffed.
    pub thread_id: String,
    /// Legacy single-turn selector (absent when `source` is set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// Scoped diff source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<DiffSource>,
    /// Include unified patch text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_patch: Option<bool>,
    /// Restrict the patch to one file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// `git.status` result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct GitStatus {
    /// The workspace is a git repository.
    #[serde(default)]
    pub is_git: bool,
    /// Current branch, when on one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Number of dirty working-tree files.
    #[serde(default)]
    pub dirty_files: u64,
    /// Commits ahead of upstream.
    #[serde(default)]
    pub ahead: i64,
    /// Commits behind upstream.
    #[serde(default)]
    pub behind: i64,
    /// Upstream ref, when tracking one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    /// Origin URL, when configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_url: Option<String>,
    /// Open pull request for the branch, when one exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<PullRequestDetail>,
    /// Why git state is unavailable, when it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
    /// Everything else (group-thread repo summaries vary).
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, Value>,
}

/// One `git.log` entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GitLogEntry {
    /// Full commit hash.
    #[serde(default)]
    pub hash: String,
    /// Author display name.
    #[serde(default)]
    pub author: String,
    /// Commit date (daemon-formatted).
    #[serde(default)]
    pub date: String,
    /// Subject line.
    #[serde(default)]
    pub subject: String,
}

/// `git.log` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GitLogResult {
    /// Newest-first commits.
    #[serde(default)]
    pub commits: Vec<GitLogEntry>,
    /// Branch the log was read from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

/// One per-turn git checkpoint (`threads.checkpoints`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Checkpoint {
    /// Owning thread id.
    #[serde(default)]
    pub thread_id: String,
    /// Turn id.
    #[serde(default)]
    pub turn_id: String,
    /// Workspace ref before the turn.
    #[serde(default)]
    pub before: String,
    /// Workspace ref after the turn, when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// Provider turn id at the checkpoint start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_turn_id: Option<String>,
    /// Provider turn id at the checkpoint end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_turn_end: Option<String>,
    /// RFC 3339 creation timestamp.
    #[serde(default)]
    pub created_at: String,
    /// The checkpoint could not capture the whole workspace.
    #[serde(default)]
    pub incomplete: bool,
}

/// `threads.checkpoints` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CheckpointsResult {
    /// Oldest-first checkpoints.
    #[serde(default)]
    pub checkpoints: Vec<Checkpoint>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_source_serializes_by_kind() {
        let turn = serde_json::to_value(DiffSource::Turn {
            turn_id: "turn-1".to_string(),
        })
        .expect("turn source serializes");
        assert_eq!(
            turn,
            serde_json::json!({"kind": "turn", "turn_id": "turn-1"})
        );

        let branch = serde_json::to_value(DiffSource::Branch { base: None })
            .expect("branch source serializes");
        assert_eq!(branch, serde_json::json!({"kind": "branch"}));

        let commit: DiffSource =
            serde_json::from_value(serde_json::json!({"kind": "commit", "commit": "abc123"}))
                .expect("commit source parses");
        assert_eq!(
            commit,
            DiffSource::Commit {
                commit: "abc123".to_string()
            }
        );
    }

    #[test]
    fn git_status_parses_tolerantly() {
        let status: GitStatus = serde_json::from_value(serde_json::json!({
            "is_git": true,
            "branch": "main",
            "dirty_files": 2,
            "ahead": 1,
            "pull_request": {"number": 7, "title": "Ship it"},
            "repos": []
        }))
        .expect("git status parses");
        assert!(status.is_git);
        assert_eq!(status.branch.as_deref(), Some("main"));
        assert_eq!(status.dirty_files, 2);
        assert_eq!(status.pull_request.map(|pr| pr.number), Some(7));
        assert!(status.extra.contains_key("repos"));
    }

    #[test]
    fn coordinator_params_omit_absent_optionals() {
        let params = CoordinatorOpenParams {
            project_id: "p1".to_string(),
            provider: ProviderInstance {
                kind: "codex".to_string(),
                instance: "default".to_string(),
            },
            model: None,
            effort: None,
            permission_mode: None,
            opening_message: None,
            thread_id: None,
            message_id: None,
        };
        assert_eq!(
            serde_json::to_value(&params).expect("serializes"),
            serde_json::json!({
                "project_id": "p1",
                "provider": {"kind": "codex", "instance": "default"},
            })
        );
        let switch: CoordinatorSwitchParams = serde_json::from_value(serde_json::json!({
            "project_id": "p1",
            "provider": {"kind": "pi", "instance": "default"},
            "permission_mode": "full-access",
        }))
        .expect("switch parses");
        assert_eq!(switch.permission_mode, Some(PermissionMode::FullAccess));
        assert!(switch.model.is_none());
    }

    #[test]
    fn session_and_browse_results_default_tolerantly() {
        let sessions: SessionsListResult = serde_json::from_value(serde_json::json!({
            "sessions": [{"provider": "codex", "id": "s1", "future_field": true}],
        }))
        .expect("sessions parse");
        assert_eq!(sessions.sessions.len(), 1);
        assert_eq!(sessions.sessions[0].title, "");
        assert!(sessions.next_cursor.is_none());
        // Serializing back drops the absent optionals.
        let value = serde_json::to_value(&sessions.sessions[0]).expect("serializes");
        assert!(value.get("model").is_none());
        assert!(value.get("thread_id").is_none());
        let browse: ProjectsBrowseResult = serde_json::from_value(serde_json::json!({
            "path": "/work",
            "directories": [{"name": "alpha"}],
            "has_more": true,
        }))
        .expect("browse parses");
        assert!(browse.parent.is_none());
        assert_eq!(browse.directories[0].path, "");
        assert!(browse.has_more);
        let params = serde_json::to_value(SessionsListParams {
            provider: "codex".to_string(),
            query: None,
            project_id: None,
            cursor: Some("c2".to_string()),
        })
        .expect("serializes");
        assert_eq!(
            params,
            serde_json::json!({"provider": "codex", "cursor": "c2"})
        );
    }

    #[test]
    fn find_and_diff_params_omit_defaults() {
        let find = serde_json::to_value(ThreadsFindParams {
            thread_id: "t1".to_string(),
            query: "needle".to_string(),
            case_sensitive: None,
            limit: Some(50),
        })
        .expect("serializes");
        assert_eq!(
            find,
            serde_json::json!({"thread_id": "t1", "query": "needle", "limit": 50})
        );
        let result: ThreadsFindResult = serde_json::from_value(serde_json::json!({
            "hits": [{"seq": 9, "part": "message"}],
            "truncated": true,
        }))
        .expect("find result parses");
        assert_eq!(result.hits[0].offset, 0);
        assert!(result.truncated);
        assert_eq!(result.through_seq, 0);
        let diff = serde_json::to_value(ThreadsDiffParams {
            thread_id: "t1".to_string(),
            ..ThreadsDiffParams::default()
        })
        .expect("serializes");
        assert_eq!(diff, serde_json::json!({"thread_id": "t1"}));
        // An unknown diff source kind is a decode error, never a
        // silently widened diff.
        assert!(
            serde_json::from_value::<DiffSource>(serde_json::json!({"kind": "everything"}))
                .is_err()
        );
    }

    #[test]
    fn surface_results_keep_unknown_fields_in_extra() {
        let pr: PullRequestDetail = serde_json::from_value(serde_json::json!({
            "number": 12,
            "state": "open",
            "labels": ["bug"],
        }))
        .expect("pr parses");
        assert_eq!(pr.number, 12);
        assert!(!pr.draft);
        assert!(pr.extra.contains_key("labels"));
        let usage: UsageSummaryResult = serde_json::from_value(serde_json::json!({
            "buckets": [{"key": "codex", "turns": 3, "cost_usd": 1.5}],
            "total_cost_usd": 1.5,
        }))
        .expect("usage parses");
        assert_eq!(usage.buckets[0].input_tokens, 0);
        assert!(usage.extra.contains_key("total_cost_usd"));
        let storage: StorageStats = serde_json::from_value(serde_json::json!({
            "total_bytes": 42,
            "quota_bytes": 100,
        }))
        .expect("storage parses");
        assert_eq!(storage.categories.len(), 0);
        assert!(storage.extra.contains_key("quota_bytes"));
    }

    #[test]
    fn misc_surface_types_default_and_omit() {
        let terminal: TerminalInfo =
            serde_json::from_value(serde_json::json!({"id": "term1", "running": true}))
                .expect("terminal parses");
        assert!(terminal.running);
        assert_eq!(terminal.command, "");
        let create = serde_json::to_value(TerminalsCreateParams {
            thread_id: "t1".to_string(),
            cols: 100,
            rows: 24,
        })
        .expect("serializes");
        assert_eq!(
            create,
            serde_json::json!({"thread_id": "t1", "cols": 100, "rows": 24})
        );
        let tasks: TasksListResult = serde_json::from_value(serde_json::json!({
            "tasks": [{"id": "task1", "kind": "agent"}],
        }))
        .expect("tasks parse");
        assert_eq!(tasks.tasks[0].tokens, 0);
        let spaces: SpacesListResult = serde_json::from_value(serde_json::json!({
            "spaces": [{"id": "sp1", "is_default": true, "position": -1}],
        }))
        .expect("spaces parse");
        assert!(spaces.spaces[0].is_default);
        assert_eq!(spaces.spaces[0].position, -1);
        let update: DaemonUpdateStatus =
            serde_json::from_value(serde_json::json!({"current": "0.3.2"})).expect("parses");
        assert!(update.available.is_none());
        assert!(!update.updating);
        let checkpoint = serde_json::to_value(Checkpoint {
            thread_id: "t1".to_string(),
            turn_id: "turn1".to_string(),
            ..Checkpoint::default()
        })
        .expect("serializes");
        assert!(checkpoint.get("after").is_none());
        assert!(checkpoint.get("provider_turn_id").is_none());
        assert_eq!(checkpoint["incomplete"], serde_json::json!(false));
    }

    #[test]
    fn projects_update_params_keep_raw_coordinator() {
        // `coordinator: null` (clear) decodes to Some(None), an
        // absent coordinator to None; a present object stays raw.
        let cleared: ProjectsUpdateParams = serde_json::from_value(serde_json::json!({
            "project_id": "p1",
            "coordinator": null,
        }))
        .expect("parses");
        assert_eq!(cleared.coordinator, Some(None));
        let absent: ProjectsUpdateParams = serde_json::from_value(serde_json::json!({
            "project_id": "p1",
        }))
        .expect("parses");
        assert_eq!(absent.coordinator, None);
        let set: ProjectsUpdateParams = serde_json::from_value(serde_json::json!({
            "project_id": "p1",
            "name": "Renamed",
            "coordinator": {"provider": "codex"},
        }))
        .expect("parses");
        assert_eq!(set.name.as_deref(), Some("Renamed"));
        assert_eq!(
            set.coordinator.expect("present").expect("raw")["provider"],
            serde_json::json!("codex")
        );
        let add = serde_json::to_value(ProjectsAddParams {
            path: "/work/alpha".to_string(),
            name: None,
            space_id: None,
        })
        .expect("serializes");
        assert_eq!(add, serde_json::json!({"path": "/work/alpha"}));
    }

    #[test]
    fn projects_update_coordinator_clear_encodes_null() {
        // Clearing must reach the daemon as an explicit null;
        // omitting the field would leave the overrides in place.
        let clear = serde_json::to_value(ProjectsUpdateParams {
            project_id: "p1".to_string(),
            name: None,
            space_id: None,
            coordinator: Some(None),
        })
        .expect("serializes");
        assert_eq!(
            clear,
            serde_json::json!({"project_id": "p1", "coordinator": null})
        );
        let leave = serde_json::to_value(ProjectsUpdateParams {
            project_id: "p1".to_string(),
            name: None,
            space_id: None,
            coordinator: None,
        })
        .expect("serializes");
        assert_eq!(leave, serde_json::json!({"project_id": "p1"}));
    }

    #[test]
    fn git_status_extra_round_trips_and_signed_counts() {
        // Unknown fields survive a decode/encode cycle (group
        // repo summaries ride in `extra`), and ahead/behind
        // keep their sign.
        let status: GitStatus = serde_json::from_value(serde_json::json!({
            "is_git": true,
            "ahead": -2,
            "behind": 3,
            "repos": [{"path": "/work/a", "dirty": true}],
        }))
        .expect("parses");
        assert_eq!(status.ahead, -2);
        assert_eq!(status.behind, 3);
        let wire = serde_json::to_value(&status).expect("serializes");
        assert_eq!(wire["repos"][0]["path"], "/work/a");
        assert_eq!(wire["ahead"], -2);
        // Absent optionals stay absent, not null.
        assert!(wire.get("branch").is_none());
        assert!(wire.get("pull_request").is_none());
        // A named branch base round-trips through DiffSource.
        let source: DiffSource =
            serde_json::from_value(serde_json::json!({"kind": "branch", "base": "origin/main"}))
                .expect("parses");
        assert_eq!(
            serde_json::to_value(&source).expect("serializes"),
            serde_json::json!({"kind": "branch", "base": "origin/main"})
        );
    }

    #[test]
    fn diff_source_unit_variants_and_missing_fields() {
        // Unit variants carry only the kind tag, both ways.
        for (wire, source) in [
            ("thread", DiffSource::Thread),
            ("uncommitted", DiffSource::Uncommitted),
        ] {
            assert_eq!(
                serde_json::to_value(&source).expect("serializes"),
                serde_json::json!({"kind": wire})
            );
            let back: DiffSource =
                serde_json::from_value(serde_json::json!({"kind": wire})).expect("parses");
            assert_eq!(back, source);
        }
        // A scoped source without its selector is a decode
        // error, never a silently widened diff.
        assert!(serde_json::from_value::<DiffSource>(serde_json::json!({"kind": "turn"})).is_err());
        assert!(
            serde_json::from_value::<DiffSource>(serde_json::json!({"kind": "commit"})).is_err()
        );
        // An explicit null branch base is the same as absent.
        let branch: DiffSource =
            serde_json::from_value(serde_json::json!({"kind": "branch", "base": null}))
                .expect("parses");
        assert_eq!(branch, DiffSource::Branch { base: None });
        // Params keep an explicit false include_patch and a
        // path restriction; absence omits both.
        let params = serde_json::to_value(ThreadsDiffParams {
            thread_id: "t1".to_string(),
            include_patch: Some(false),
            path: Some("src/main.rs".to_string()),
            ..ThreadsDiffParams::default()
        })
        .expect("serializes");
        assert_eq!(
            params,
            serde_json::json!({
                "thread_id": "t1",
                "include_patch": false,
                "path": "src/main.rs",
            })
        );
    }

    #[test]
    fn visual_frame_git_log_and_pr_create_defaults() {
        // A frame reply missing its ticket/url decodes empty
        // rather than failing the visuals call.
        let frame: VisualFrameResult =
            serde_json::from_value(serde_json::json!({})).expect("parses");
        assert_eq!(frame, VisualFrameResult::default());
        let frame: VisualFrameResult = serde_json::from_value(serde_json::json!({
            "ticket": "tk1", "url": "/frame/tk1",
        }))
        .expect("parses");
        assert_eq!(frame.ticket, "tk1");
        // Log entries default field by field; an absent
        // branch stays absent on the way back out.
        let log: GitLogResult = serde_json::from_value(serde_json::json!({
            "commits": [{"hash": "abc", "subject": "init"}],
        }))
        .expect("parses");
        assert_eq!(log.commits[0].author, "");
        assert!(log.branch.is_none());
        let wire = serde_json::to_value(&log).expect("serializes");
        assert!(wire.get("branch").is_none());
        // PR create result keeps its number verbatim,
        // including a zero a daemon should never send.
        let created: PrCreateResult =
            serde_json::from_value(serde_json::json!({"number": 0})).expect("parses");
        assert_eq!(created.number, 0);
        assert_eq!(created.url, "");
    }

    #[test]
    fn browse_params_and_coordinator_result_shapes() {
        // Browsing with no path asks for the default root:
        // the field is omitted, not sent as null or empty.
        assert_eq!(
            serde_json::to_value(ProjectsBrowseParams { path: None }).expect("serializes"),
            serde_json::json!({})
        );
        assert_eq!(
            serde_json::to_value(ProjectsBrowseParams {
                path: Some("/work".to_string()),
            })
            .expect("serializes"),
            serde_json::json!({"path": "/work"})
        );
        // A coordinator open that reused an existing thread
        // reports created=false by default.
        let result: CoordinatorOpenResult = serde_json::from_value(serde_json::json!({
            "thread": {"id": "t9", "title": "Coord"},
        }))
        .expect("parses");
        assert!(!result.created);
        assert_eq!(result.thread.id, "t9");
        // Checkpoints default to an empty list.
        let checkpoints: CheckpointsResult =
            serde_json::from_value(serde_json::json!({})).expect("parses");
        assert_eq!(checkpoints, CheckpointsResult::default());
    }
}
