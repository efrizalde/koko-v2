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
    /// Coordinator overrides (raw; null clears).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinator: Option<Value>,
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}
