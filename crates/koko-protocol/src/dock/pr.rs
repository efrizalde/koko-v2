use serde::{Deserialize, Serialize};

/// Pull-request action (`github.pr.action`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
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

crate::trimmed_wire_enum!(strict PrActionKind {
    "comment" => Comment,
    "approve" => Approve,
    "request_changes" => RequestChanges,
    "checkout" => Checkout,
    "merge" => Merge,
    "close" => Close,
    "enable_auto_merge" => EnableAutoMerge,
    "disable_auto_merge" => DisableAutoMerge,
    "enqueue" => Enqueue,
    "dequeue" => Dequeue,
    "update_branch" => UpdateBranch,
    "mark_ready" => MarkReady,
    "rename" => Rename
});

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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    #[serde(default = "super::default_true")]
    pub commit_first: bool,
}

impl Default for PrCreateParams {
    /// Matches the serde field defaults, so `..Default::default()`
    /// construction sends the same params as an empty object.
    fn default() -> Self {
        Self {
            thread_id: String::new(),
            title: None,
            body: None,
            base: None,
            draft: false,
            commit_first: super::default_true(),
        }
    }
}

/// Params of `github.pr.create_group`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    #[serde(default = "super::default_true")]
    pub commit_first: bool,
}

impl Default for PrCreateGroupParams {
    /// Matches the serde field defaults, so `..Default::default()`
    /// construction sends the same params as an empty object.
    fn default() -> Self {
        Self {
            thread_id: String::new(),
            repos: None,
            draft: false,
            commit_first: super::default_true(),
        }
    }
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PrListParams {
    /// `project_id`.
    pub project_id: String,
    /// `state`.
    #[serde(default = "super::default_pr_state")]
    pub state: String,
    /// `limit`.
    #[serde(default = "super::default_pr_limit")]
    pub limit: u32,
}

impl Default for PrListParams {
    /// Matches the serde field defaults, so `..Default::default()`
    /// construction sends the same params as an empty object.
    fn default() -> Self {
        Self {
            project_id: String::new(),
            state: super::default_pr_state(),
            limit: super::default_pr_limit(),
        }
    }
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
