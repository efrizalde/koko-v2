//! Dock wire types (M7): files/editor, changes/Git, terminal,
//! preview, and pull requests.
//!
//! Re-declared from koko main v0.3.2 (`b482d8f`) `methods.rs`/
//! `utilities.rs` shapes; ids and timestamps stay strings (v2 style),
//! unknown fields are tolerated, absent optionals default. Diff line
//! comments (#616) are client-queued to the composer, not a wire
//! method; spreadsheet copy / word-level diff (#1015/#1028) and
//! preview zoom/find/appearance (#509) are client-side controls.

use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}
fn default_cols() -> u16 {
    120
}
fn default_rows() -> u16 {
    32
}
fn default_pr_state() -> String {
    "open".into()
}
fn default_pr_limit() -> u32 {
    30
}
fn default_read_max() -> u64 {
    512 * 1024
}

/// Pull-request action (`github.pr.action`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PrActionKind {
    /// Comment (body / `inline_comments`).
    #[default]
    Comment,
    /// Approve (header approve, #515).
    Approve,
    /// Request changes.
    RequestChanges,
    /// Check out into the thread worktree.
    Checkout,
    /// Merge with `merge_method` (squash default); admin bypasses protection.
    Merge,
    /// Close without merging.
    Close,
    /// Arm auto-merge.
    EnableAutoMerge,
    /// Disarm auto-merge.
    DisableAutoMerge,
    /// Join the merge queue at `head_sha`.
    Enqueue,
    /// Leave the merge queue.
    Dequeue,
    /// Merge base into head.
    UpdateBranch,
    /// Take a draft out of draft.
    MarkReady,
    /// Rename to title.
    Rename,
}

/// Directory entry kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FileEntryKind {
    /// Regular file.
    #[default]
    File,
    /// Directory.
    Directory,
    /// Anything else.
    #[serde(other)]
    Other,
}

/// What a `terminal.activity` notification reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TerminalActivityKind {
    /// Program wrote output (throttled, byte count only).
    #[default]
    Output,
    /// A shell command finished, with exit code and duration.
    CommandFinished,
    /// The program exited on its own.
    Exited,
    /// A kind this client predates.
    #[serde(other)]
    Other,
}

/// Normalized preview target (tagged by `kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviewTargetInfo {
    /// Local HTML file.
    File {
        /// File path.
        path: String,
        /// Granted root.
        root: String,
        /// Inside the project.
        in_project: bool,
    },
    /// Dev server.
    Server {
        /// Server URL.
        url: String,
        /// Server port.
        port: u16,
    },
    /// External address.
    External {
        /// External URL.
        url: String,
    },
}

impl Default for PreviewTargetInfo {
    fn default() -> Self {
        Self::External { url: String::new() }
    }
}

/// Why a preview probe failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewProbeError {
    /// Nothing listening.
    ConnectionRefused,
    /// Probe timed out.
    TimedOut,
    /// DNS failure.
    Dns,
    /// TLS failure.
    Tls,
    /// HTTP error status.
    HttpStatus,
    /// Not HTTP at all.
    NotHttp,
    /// A failure this client predates.
    #[serde(other)]
    Other,
}

/// Params of `git.status` / stash list/action base.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitStatusParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `root_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_id: Option<String>,
}

/// One changed file: which side of the index its change sits on (#616/#617).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitFileStatus {
    /// `path`.
    pub path: String,
    /// `old_path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    /// `staged`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub staged: bool,
    /// `unstaged`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unstaged: bool,
    /// `untracked`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untracked: bool,
    /// `conflicted`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub conflicted: bool,
}

/// Result of `git.status` and of stage/unstage/discard/stash writes (fresh status).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitStatus {
    /// `is_git`.
    #[serde(default)]
    pub is_git: bool,
    /// `branch`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// `dirty_files`.
    #[serde(default)]
    pub dirty_files: u32,
    /// `staged_files`.
    #[serde(default)]
    pub staged_files: u32,
    /// `unstaged_files`.
    #[serde(default)]
    pub unstaged_files: u32,
    /// `conflicted_files`.
    #[serde(default)]
    pub conflicted_files: u32,
    /// `operation`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    /// `remote`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    /// `ahead`.
    #[serde(default)]
    pub ahead: u32,
    /// `behind`.
    #[serde(default)]
    pub behind: u32,
    /// `upstream`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    /// `remote_url`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_url: Option<String>,
    /// `pull_request`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<PullRequest>,
    /// `issue`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
    /// `files`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<GitFileStatus>,
    /// `repos`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repos: Vec<RepoGitStatus>,
}

/// One member's git state in a group thread; `git` fields flatten on the wire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct RepoGitStatus {
    /// `repo`.
    #[serde(default)]
    pub repo: String,
    /// `name`.
    #[serde(default)]
    pub name: String,
    /// `included`.
    #[serde(default)]
    pub included: bool,
    /// Flattened member git status (its `repos` is empty).
    #[serde(flatten)]
    pub git: GitStatus,
}

/// Params of `git.log`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitLogParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `limit`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// `offset`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u32>,
    /// `all_branches`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_branches: bool,
    /// `query`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
}

/// One commit row, with branch-graph lanes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitLogEntry {
    /// `hash`.
    #[serde(default)]
    pub hash: String,
    /// `author`.
    #[serde(default)]
    pub author: String,
    /// `date`.
    #[serde(default)]
    pub date: String,
    /// `subject`.
    #[serde(default)]
    pub subject: String,
    /// `parents`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parents: Vec<String>,
    /// `refs`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    /// `message`.
    #[serde(default)]
    pub message: String,
    /// `lane`.
    #[serde(default)]
    pub lane: u32,
    /// `incoming`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub incoming: Vec<u32>,
    /// `through`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub through: Vec<u32>,
    /// `outgoing`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outgoing: Vec<u32>,
    /// `lane_count`.
    #[serde(default)]
    pub lane_count: u32,
    /// `is_head`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_head: bool,
}

/// Result of `git.log` (newest first).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitLogResult {
    /// `commits`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commits: Vec<GitLogEntry>,
    /// `branch`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// `has_more`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_more: bool,
}

/// Params of `git.commit`; omit message to generate, `include_unstaged` false = staged only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitCommitParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `root_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_id: Option<String>,
    /// `message`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// `include_unstaged`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_unstaged: Option<bool>,
}

/// One member committed in a group thread.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct RepoCommit {
    /// `repo`.
    #[serde(default)]
    pub repo: String,
    /// `commit`.
    #[serde(default)]
    pub commit: String,
    /// `message`.
    #[serde(default)]
    pub message: String,
}

/// Result of `git.commit`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitCommitResult {
    /// `commit`.
    #[serde(default)]
    pub commit: String,
    /// `message`.
    #[serde(default)]
    pub message: String,
    /// `commits`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commits: Vec<RepoCommit>,
    /// `ahead`.
    #[serde(default)]
    pub ahead: u32,
}

/// Params of `git.commit_draft`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitCommitDraftParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `root_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_id: Option<String>,
}

/// Result of `git.commit_draft`: editable draft, nothing committed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitCommitDraftResult {
    /// `message`.
    #[serde(default)]
    pub message: String,
}

/// Params of `git.push`; force needs `confirm_branch+confirm_remote` naming the target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitPushParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `root_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_id: Option<String>,
    /// `force`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub force: bool,
    /// `confirm_branch`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_branch: Option<String>,
    /// `confirm_remote`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_remote: Option<String>,
}

/// One member pushed in a group thread.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct RepoPush {
    /// `repo`.
    #[serde(default)]
    pub repo: String,
    /// `branch`.
    #[serde(default)]
    pub branch: String,
    /// `remote`.
    #[serde(default)]
    pub remote: String,
}

/// Result of `git.push`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitPushResult {
    /// `branch`.
    #[serde(default)]
    pub branch: String,
    /// `remote`.
    #[serde(default)]
    pub remote: String,
    /// `ahead`.
    #[serde(default)]
    pub ahead: u32,
    /// `forced`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub forced: bool,
    /// `repos`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repos: Vec<RepoPush>,
}

/// Params of `git.stage`/`git.unstage`/`git.discard`: repo-relative paths, per-file or bulk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitPathsParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `root_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_id: Option<String>,
    /// `paths`.
    pub paths: Vec<String>,
}

/// Params of `git.stash_create`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitStashCreateParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `message`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// `include_untracked`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_untracked: bool,
}

/// One stash entry (`stash@{index}`, shifts as entries change).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitStash {
    /// `index`.
    #[serde(default)]
    pub index: u32,
    /// `message`.
    #[serde(default)]
    pub message: String,
    /// `created_at`.
    #[serde(default)]
    pub created_at: i64,
}

/// Result of `git.stash_list`, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitStashListResult {
    /// `stashes`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stashes: Vec<GitStash>,
}

/// Params of `git.stash_apply`/`pop`/`drop`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitStashActionParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `index`.
    pub index: u32,
}

/// Armed auto-merge on a pull request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrAutoMerge {
    /// `enabled_by`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled_by: Option<String>,
    /// `merge_method`.
    #[serde(default)]
    pub merge_method: String,
}

/// Merge-queue entry: 1-based position and state (#805).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrMergeQueue {
    /// `position`.
    #[serde(default)]
    pub position: u32,
    /// `state`.
    #[serde(default)]
    pub state: String,
    /// `estimated_time_to_merge`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_time_to_merge: Option<u32>,
    /// `enqueued_by`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enqueued_by: Option<String>,
}

/// A person on a pull request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrPerson {
    /// `login`.
    #[serde(default)]
    pub login: String,
    /// `avatar_url`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    /// `is_bot`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_bot: bool,
}

/// A pull-request label; color is hex without '#'.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrLabel {
    /// `name`.
    #[serde(default)]
    pub name: String,
    /// `color`.
    #[serde(default)]
    pub color: String,
}

/// Checks rollup for list rows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrChecksSummary {
    /// `total`.
    #[serde(default)]
    pub total: u32,
    /// `passed`.
    #[serde(default)]
    pub passed: u32,
    /// `failed`.
    #[serde(default)]
    pub failed: u32,
    /// `pending`.
    #[serde(default)]
    pub pending: u32,
    /// `skipped`.
    #[serde(default)]
    pub skipped: u32,
}

/// A pull request as list/status reads carry it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PullRequest {
    /// `number`.
    #[serde(default)]
    pub number: u64,
    /// `title`.
    #[serde(default)]
    pub title: String,
    /// `url`.
    #[serde(default)]
    pub url: String,
    /// `state`.
    #[serde(default)]
    pub state: String,
    /// `head`.
    #[serde(default)]
    pub head: String,
    /// `base`.
    #[serde(default)]
    pub base: String,
    /// `is_draft`.
    #[serde(default)]
    pub is_draft: bool,
    /// `author`.
    #[serde(default)]
    pub author: String,
    /// `updated_at`.
    #[serde(default)]
    pub updated_at: String,
    /// `author_avatar_url`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_avatar_url: Option<String>,
    /// `author_is_bot`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub author_is_bot: bool,
    /// `created_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// `additions`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additions: Option<u32>,
    /// `deletions`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deletions: Option<u32>,
    /// `review_decision`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_decision: Option<String>,
    /// `mergeable`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mergeable: Option<String>,
    /// `merge_state_status`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_state_status: Option<String>,
    /// `auto_merge`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_merge: Option<PrAutoMerge>,
    /// `merge_queue`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_queue: Option<PrMergeQueue>,
    /// `labels`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<PrLabel>,
    /// `checks_summary`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks_summary: Option<PrChecksSummary>,
    /// `repo`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
}

/// Params of `github.pr.create`; omit title/body to generate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrCreateParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `title`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `body`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// `base`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// `draft`.
    #[serde(default)]
    pub draft: bool,
    /// `commit_first`.
    #[serde(default = "default_true")]
    pub commit_first: bool,
}

/// Params of `github.pr.create_group`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrCreateGroupParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `repos`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repos: Option<Vec<String>>,
    /// `draft`.
    #[serde(default)]
    pub draft: bool,
    /// `commit_first`.
    #[serde(default = "default_true")]
    pub commit_first: bool,
}

/// One member's created pull request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct RepoPullRequest {
    /// `repo`.
    #[serde(default)]
    pub repo: String,
    /// `pull_request`.
    #[serde(default)]
    pub pull_request: PullRequest,
}

/// Result of `github.pr.create_group`; skipped members carry reasons (raw).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrCreateGroupResult {
    /// `pull_requests`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pull_requests: Vec<RepoPullRequest>,
    /// `skipped`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<serde_json::Value>,
}

/// Params of `github.pr.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrListParams {
    /// `project_id`.
    pub project_id: String,
    /// `state`.
    #[serde(default = "default_pr_state")]
    pub state: String,
    /// `limit`.
    #[serde(default = "default_pr_limit")]
    pub limit: u32,
}

/// One member repo in a group `github.pr.list` answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrListRepo {
    /// `repo`.
    #[serde(default)]
    pub repo: String,
    /// `name`.
    #[serde(default)]
    pub name: String,
    /// `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// `skipped`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skipped: bool,
    /// `problem`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<serde_json::Value>,
}

/// Result of `github.pr.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrListResult {
    /// `pull_requests`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pull_requests: Vec<PullRequest>,
    /// `repos`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repos: Vec<PrListRepo>,
}

/// Params of `github.pr.detail`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrDetailParams {
    /// `project_id`.
    pub project_id: String,
    /// `number`.
    pub number: u64,
    /// `repo`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
}

/// One check run / commit status, conclusion never folded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrCheck {
    /// `name`.
    #[serde(default)]
    pub name: String,
    /// `status`.
    #[serde(default)]
    pub status: String,
    /// `conclusion`.
    #[serde(default)]
    pub conclusion: String,
    /// `url`.
    #[serde(default)]
    pub url: String,
    /// `is_required`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_required: Option<bool>,
    /// `allow_failure`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_failure: bool,
    /// `workflow_name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_name: Option<String>,
    /// `started_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    /// `completed_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
}

/// What the signed-in account may do on a pull request (#503/#515/#524).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrViewer {
    /// `can_merge`.
    #[serde(default)]
    pub can_merge: bool,
    /// `can_merge_as_admin`.
    #[serde(default)]
    pub can_merge_as_admin: bool,
    /// `can_update_branch`.
    #[serde(default)]
    pub can_update_branch: bool,
    /// `can_enable_auto_merge`.
    #[serde(default)]
    pub can_enable_auto_merge: bool,
    /// `can_disable_auto_merge`.
    #[serde(default)]
    pub can_disable_auto_merge: bool,
    /// `can_mark_ready`.
    #[serde(default)]
    pub can_mark_ready: bool,
    /// `can_rename`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub can_rename: bool,
    /// `merge_methods`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merge_methods: Vec<String>,
    /// `login`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
    /// `is_author`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_author: bool,
    /// `can_approve`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub can_approve: bool,
    /// `approval_counts`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub approval_counts: bool,
    /// `review_state` (APPROVED | `CHANGES_REQUESTED` | COMMENTED | DISMISSED).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_state: Option<String>,
    /// `review_commit` the latest review was submitted against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_commit: Option<String>,
}

/// Result of `github.pr.detail` (subset fields typed; timeline/reviews stay raw).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrDetailResult {
    /// `pull_request`.
    #[serde(default)]
    pub pull_request: PullRequest,
    /// `body`.
    #[serde(default)]
    pub body: String,
    /// `head_sha`.
    #[serde(default)]
    pub head_sha: String,
    /// `reviewers`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reviewers: Vec<String>,
    /// `checks`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<PrCheck>,
    /// `changed_files`.
    #[serde(default)]
    pub changed_files: u32,
    /// `merge_state_status`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_state_status: Option<String>,
    /// `reviews`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reviews: Vec<serde_json::Value>,
    /// `comment_count`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment_count: Option<u32>,
    /// `merged_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_at: Option<String>,
    /// `merged_by`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_by: Option<String>,
    /// `closed_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_at: Option<String>,
    /// `assignees`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assignees: Vec<PrPerson>,
    /// `viewer`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewer: Option<PrViewer>,
    /// `behind_by`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind_by: Option<u32>,
    /// `checks_truncated`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub checks_truncated: bool,
    /// `timeline_counts`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_counts: Option<serde_json::Value>,
    /// `merge_blockers`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merge_blockers: Vec<String>,
    /// `reviews_truncated`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reviews_truncated: bool,
    /// `merge_queue_required`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub merge_queue_required: bool,
}

/// One inline review comment (side RIGHT/LEFT).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrInlineComment {
    /// `path`.
    pub path: String,
    /// `line`.
    pub line: u32,
    /// `side`.
    pub side: String,
    /// `body`.
    pub body: String,
}

/// Params of `github.pr.action`; `head_sha` guards checkout/review/merge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrActionParams {
    /// `project_id`.
    pub project_id: String,
    /// `number`.
    pub number: u64,
    /// `action`.
    pub action: PrActionKind,
    /// `body`.
    #[serde(default)]
    pub body: String,
    /// `inline_comments`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inline_comments: Vec<PrInlineComment>,
    /// `head_sha`.
    #[serde(default)]
    pub head_sha: String,
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// `for_repair`.
    #[serde(default)]
    pub for_repair: bool,
    /// `repo`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// `merge_method`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_method: Option<String>,
    /// `admin`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub admin: bool,
    /// `title`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// One directory entry for the file explorer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FileEntry {
    /// `name`.
    #[serde(default)]
    pub name: String,
    /// `path`.
    #[serde(default)]
    pub path: String,
    /// `kind`.
    #[serde(default)]
    pub kind: FileEntryKind,
    /// `size`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// Params of `files.list` (empty path = root).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesListParams {
    /// `project_id`.
    pub project_id: String,
    /// `path`.
    #[serde(default)]
    pub path: String,
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// `root_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_id: Option<String>,
}

/// Result of `files.list`: directories first, then files by name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesListResult {
    /// `entries`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<FileEntry>,
}

/// Params of `files.read`; `if_version/encoding` per main (legacy decode #1006).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesReadParams {
    /// `project_id`.
    pub project_id: String,
    /// `path`.
    pub path: String,
    /// `max_bytes`.
    #[serde(default = "default_read_max")]
    pub max_bytes: u64,
    /// `if_version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub if_version: Option<String>,
    /// `root_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_id: Option<String>,
    /// `encoding`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
}

/// Result of `files.read`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesReadResult {
    /// `content`.
    #[serde(default)]
    pub content: String,
    /// `encoding`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    /// `truncated`.
    #[serde(default)]
    pub truncated: bool,
    /// `binary`.
    #[serde(default)]
    pub binary: bool,
    /// `size`.
    #[serde(default)]
    pub size: u64,
    /// `version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// `unchanged`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unchanged: bool,
    /// `read_only`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
}

/// Params of `files.write` (autosave #360 sends `expected_version+encoding`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesWriteParams {
    /// `project_id`.
    pub project_id: String,
    /// `path`.
    pub path: String,
    /// `content`.
    pub content: String,
    /// `expected_version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_version: Option<String>,
    /// `root_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_id: Option<String>,
    /// `encoding`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    /// `convert_to_utf8`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub convert_to_utf8: bool,
}

/// Result of `files.write`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesWriteResult {
    /// `version`.
    #[serde(default)]
    pub version: String,
    /// `size`.
    #[serde(default)]
    pub size: u64,
}

/// Params of `threads.files.read`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct ThreadFileReadParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `path`.
    pub path: String,
    /// `max_bytes`.
    #[serde(default = "default_read_max")]
    pub max_bytes: u64,
    /// `if_version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub if_version: Option<String>,
    /// `encoding`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
}

/// Params of `threads.files.write`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct ThreadFileWriteParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `path`.
    pub path: String,
    /// `content`.
    pub content: String,
    /// `expected_version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_version: Option<String>,
    /// `encoding`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    /// `convert_to_utf8`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub convert_to_utf8: bool,
}

/// Params of `files.send` (dest raw: outbox shape).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesSendParams {
    /// `project_id`.
    pub project_id: String,
    /// `path`.
    pub path: String,
    /// `machine`.
    pub machine: String,
    /// `dest`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dest: Option<serde_json::Value>,
}

/// Result of `files.send` (item raw).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesSendResult {
    /// `item`.
    #[serde(default)]
    pub item: serde_json::Value,
    /// `files`.
    #[serde(default)]
    pub files: u32,
    /// `bytes`.
    #[serde(default)]
    pub bytes: u64,
    /// `skipped`.
    #[serde(default)]
    pub skipped: u32,
}

/// One terminal session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalInfo {
    /// `id`.
    #[serde(default)]
    pub id: String,
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// `cwd`.
    #[serde(default)]
    pub cwd: String,
    /// `cols`.
    #[serde(default)]
    pub cols: u16,
    /// `rows`.
    #[serde(default)]
    pub rows: u16,
    /// `title`.
    #[serde(default)]
    pub title: String,
    /// `alive`.
    #[serde(default)]
    pub alive: bool,
    /// `exit_code`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// `created_at`.
    #[serde(default)]
    pub created_at: String,
}

/// Params of `terminals.create`; command overrides shell (#613).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsCreateParams {
    /// `terminal_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_id: Option<String>,
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// `cwd`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// `root_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_id: Option<String>,
    /// `cols`.
    #[serde(default = "default_cols")]
    pub cols: u16,
    /// `rows`.
    #[serde(default = "default_rows")]
    pub rows: u16,
    /// `command`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<Vec<String>>,
}

/// Params of `terminals.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsListParams {
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

/// Result of `terminals.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsListResult {
    /// `terminals`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terminals: Vec<TerminalInfo>,
}

/// Params of `terminals.input` (data base64).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsInputParams {
    /// `terminal_id`.
    pub terminal_id: String,
    /// `data`.
    pub data: String,
}

/// Params of `terminals.resize`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsResizeParams {
    /// `terminal_id`.
    pub terminal_id: String,
    /// `cols`.
    pub cols: u16,
    /// `rows`.
    pub rows: u16,
}

/// Params of `terminals.close`/`unsubscribe`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsCloseParams {
    /// `terminal_id`.
    pub terminal_id: String,
}

/// Params of `terminals.subscribe` (replay scrollback).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsSubscribeParams {
    /// `terminal_id`.
    pub terminal_id: String,
    /// `replay`.
    #[serde(default = "default_true")]
    pub replay: bool,
}

/// Params of `terminals.visibility`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsVisibilityParams {
    /// `visible`.
    pub visible: bool,
}

/// Result of `terminals.visibility`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsVisibilityResult {
    /// `paused`.
    #[serde(default)]
    pub paused: bool,
}

/// Params of `terminals.activity.set`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsActivitySetParams {
    /// `enabled`.
    pub enabled: bool,
}

/// One recorded command (#184/#327); `display_command` is masked when `secret_like`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct CommandHistoryEntry {
    /// `id`.
    #[serde(default)]
    pub id: i64,
    /// `terminal_id`.
    #[serde(default)]
    pub terminal_id: String,
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// `project_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// `project_name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    /// `cwd`.
    #[serde(default)]
    pub cwd: String,
    /// `command`.
    #[serde(default)]
    pub command: String,
    /// `display_command`.
    #[serde(default)]
    pub display_command: String,
    /// `secret_like`.
    #[serde(default)]
    pub secret_like: bool,
    /// `exit_code`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// `started_at`.
    #[serde(default)]
    pub started_at: String,
    /// `finished_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
}

/// Params of `terminals.history.list` (searchable history).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsHistoryListParams {
    /// `query`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// `project_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// `failures_only`.
    #[serde(default)]
    pub failures_only: bool,
    /// `limit`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// Result of `terminals.history.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsHistoryListResult {
    /// `entries`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<CommandHistoryEntry>,
    /// `total`.
    #[serde(default)]
    pub total: u32,
    /// `cap`.
    #[serde(default)]
    pub cap: u32,
}

/// Result of `terminals.history.clear`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsHistoryClearResult {
    /// `cleared`.
    #[serde(default)]
    pub cleared: u32,
}

/// Params of `terminal.output` (data base64).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalOutputNotification {
    /// `terminal_id`.
    #[serde(default)]
    pub terminal_id: String,
    /// `data`.
    #[serde(default)]
    pub data: String,
}

/// Params of `terminal.exited`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalExitedNotification {
    /// `terminal_id`.
    #[serde(default)]
    pub terminal_id: String,
    /// `exit_code`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}

/// Params of `terminal.activity`: finish/fail notifications, never output text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalActivityNotification {
    /// `terminal_id`.
    #[serde(default)]
    pub terminal_id: String,
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// `title`.
    #[serde(default)]
    pub title: String,
    /// `kind`.
    #[serde(default)]
    pub kind: TerminalActivityKind,
    /// `exit_code`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// `duration_ms`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    /// `output_bytes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_bytes: Option<u64>,
}

/// Params of `previews.open`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewOpenParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `target`.
    pub target: String,
    /// `allow_folder`.
    #[serde(default)]
    pub allow_folder: bool,
    /// `proxy`.
    #[serde(default)]
    pub proxy: bool,
}

/// Folder grant a preview needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewFolderRequest {
    /// `folder`.
    #[serde(default)]
    pub folder: String,
    /// `grantable`.
    #[serde(default)]
    pub grantable: bool,
}

/// Result of `previews.open`/`previews.server.open`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewOpenResult {
    /// `target`.
    #[serde(default)]
    pub target: PreviewTargetInfo,
    /// `ticket`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket: Option<String>,
    /// `path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// `needs_permission`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs_permission: Option<PreviewFolderRequest>,
}

/// Params of `previews.server.open`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewServerOpenParams {
    /// `url`.
    pub url: String,
    /// `proxy`.
    #[serde(default)]
    pub proxy: bool,
}

/// Params of `previews.close`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewCloseParams {
    /// `ticket`.
    pub ticket: String,
}

/// Params of `previews.probe`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewProbeParams {
    /// `url`.
    pub url: String,
}

/// Frame-blocking header found by probe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewFrameBlock {
    /// `header`.
    #[serde(default)]
    pub header: String,
    /// `value`.
    #[serde(default)]
    pub value: String,
}

/// Result of `previews.probe`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewProbeResult {
    /// `reachable`.
    #[serde(default)]
    pub reachable: bool,
    /// `status`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<PreviewProbeError>,
    /// `blocked_by`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_by: Option<PreviewFrameBlock>,
    /// `title`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `location`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
}

/// Params of `previews.servers.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewServersListParams {
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

/// One detected dev server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewServer {
    /// `url`.
    #[serde(default)]
    pub url: String,
    /// `port`.
    #[serde(default)]
    pub port: u16,
    /// `host`.
    #[serde(default)]
    pub host: String,
    /// `pid`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// `process_name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_name: Option<String>,
    /// `cwd`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// `title`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `favicon`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favicon: Option<String>,
    /// `framework`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework: Option<String>,
    /// `in_project`.
    #[serde(default)]
    pub in_project: bool,
}

/// Result of `previews.servers.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewServersListResult {
    /// `servers`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<PreviewServer>,
    /// `scanned_at`.
    #[serde(default)]
    pub scanned_at: String,
    /// `method`.
    #[serde(default)]
    pub method: String,
}

/// Params of `previews.open_requested`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewOpenRequestedNotification {
    /// `thread_id`.
    #[serde(default)]
    pub thread_id: String,
    /// `target`.
    #[serde(default)]
    pub target: String,
    /// `title`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `requested_by_agent`.
    #[serde(default)]
    pub requested_by_agent: bool,
}

/// Params of `ports.forward` (origin raw string: manual/preview).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PortsForwardParams {
    /// `machine`.
    pub machine: String,
    /// `remote_port`.
    pub remote_port: u16,
    /// `local_port`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_port: Option<u16>,
    /// `https`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub https: bool,
    /// `origin`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

/// One port forward (certificate fields raw/omitted typed subset).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PortForward {
    /// `id`.
    #[serde(default)]
    pub id: String,
    /// `machine_id`.
    #[serde(default)]
    pub machine_id: String,
    /// `machine_name`.
    #[serde(default)]
    pub machine_name: String,
    /// `remote_port`.
    #[serde(default)]
    pub remote_port: u16,
    /// `local_port`.
    #[serde(default)]
    pub local_port: u16,
    /// `connections`.
    #[serde(default)]
    pub connections: u32,
    /// `created_at`.
    #[serde(default)]
    pub created_at: String,
    /// `rtt_ms`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rtt_ms: Option<u32>,
    /// `https_available`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub https_available: bool,
    /// `https_port`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub https_port: Option<u16>,
}

/// Result of `ports.list`/`ports.stop`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PortsListResult {
    /// `forwards`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forwards: Vec<PortForward>,
}

/// Params of `ports.stop`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PortsStopParams {
    /// `id`.
    pub id: String,
}

/// Params of `ports.keep` (renew preview forward leases).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PortsKeepParams {
    /// `ids`.
    pub ids: Vec<String>,
}

/// Result of `ports.keep`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PortsKeepResult {
    /// `kept`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
}

impl GitStatus {
    /// Writes pause while a git operation runs or conflicts exist.
    #[must_use]
    pub fn writes_paused(&self) -> bool {
        self.operation.is_some() || self.conflicted_files > 0
    }
}

impl GitFileStatus {
    /// Stage is offered when there is an unstaged/untracked side.
    #[must_use]
    pub fn can_stage(&self) -> bool {
        (self.unstaged || self.untracked) && !self.conflicted
    }
    /// Unstage is offered when the index differs from HEAD.
    #[must_use]
    pub fn can_unstage(&self) -> bool {
        self.staged && !self.conflicted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn git_status_round_trips_per_file_state() {
        let v = json!({"is_git":true,"branch":"feat/x","dirty_files":2,"staged_files":1,
            "unstaged_files":1,"ahead":1,"behind":0,
            "files":[{"path":"a.rs","staged":true},{"path":"b.rs","untracked":true}],
            "future_field":1});
        let s: GitStatus = serde_json::from_value(v).unwrap();
        assert_eq!(s.files.len(), 2);
        assert!(s.files[0].can_unstage() && !s.files[0].can_stage());
        assert!(s.files[1].can_stage());
        let back = serde_json::to_value(&s).unwrap();
        assert_eq!(back["files"][0]["path"], "a.rs");
        assert!(back["files"][0].get("unstaged").is_none());
    }

    #[test]
    fn params_omit_absent_optionals_and_apply_defaults() {
        let p = GitPathsParams {
            thread_id: "t1".into(),
            root_id: None,
            paths: vec!["a.rs".into()],
        };
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            json!({"thread_id":"t1","paths":["a.rs"]})
        );
        let c: TerminalsCreateParams = serde_json::from_value(json!({})).unwrap();
        assert_eq!((c.cols, c.rows), (120, 32));
        let l: PrListParams = serde_json::from_value(json!({"project_id":"p1"})).unwrap();
        assert_eq!((l.state.as_str(), l.limit), ("open", 30));
        let r: FilesReadParams =
            serde_json::from_value(json!({"project_id":"p","path":"a"})).unwrap();
        assert_eq!(r.max_bytes, 512 * 1024);
    }

    #[test]
    fn pr_action_and_preview_target_wire_names() {
        let a = PrActionParams {
            project_id: "p".into(),
            number: 7,
            action: PrActionKind::Enqueue,
            head_sha: "abc".into(),
            ..Default::default()
        };
        let v = serde_json::to_value(&a).unwrap();
        assert_eq!(v["action"], "enqueue");
        assert!(v.get("merge_method").is_none());
        let t: PreviewTargetInfo = serde_json::from_value(
            json!({"kind":"server","url":"http://localhost:5173","port":5173}),
        )
        .unwrap();
        assert!(matches!(t, PreviewTargetInfo::Server { port: 5173, .. }));
    }

    #[test]
    fn history_and_activity_decode_masked() {
        let h: TerminalsHistoryListResult = serde_json::from_value(json!({"entries":[
            {"id":1,"terminal_id":"t","cwd":"/x","command":"export K=1","display_command":"export K=***",
             "secret_like":true,"exit_code":0,"started_at":"2026-12-19T00:00:00Z"}],"total":1,"cap":500})).unwrap();
        assert!(h.entries[0].secret_like);
        let n: TerminalActivityNotification =
            serde_json::from_value(json!({"terminal_id":"t","title":"zsh",
            "kind":"command_finished","exit_code":1,"duration_ms":42}))
            .unwrap();
        assert_eq!(n.kind, TerminalActivityKind::CommandFinished);
    }
}
