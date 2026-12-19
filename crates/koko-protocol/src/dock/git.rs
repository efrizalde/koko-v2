use super::PullRequest;
use serde::{Deserialize, Serialize};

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

    #[test]
    fn writes_pause_on_operation_or_conflicts() {
        let clean = GitStatus {
            is_git: true,
            ..GitStatus::default()
        };
        assert!(!clean.writes_paused());
        let operating = GitStatus {
            operation: Some("rebase".to_string()),
            ..clean.clone()
        };
        assert!(operating.writes_paused());
        let conflicted = GitStatus {
            conflicted_files: 1,
            ..clean
        };
        assert!(conflicted.writes_paused());
    }

    #[test]
    fn stage_and_unstage_offer_matrix() {
        let file = |staged, unstaged, untracked, conflicted| GitFileStatus {
            path: "a.rs".to_string(),
            staged,
            unstaged,
            untracked,
            conflicted,
            ..GitFileStatus::default()
        };
        assert!(file(false, true, false, false).can_stage());
        assert!(file(false, false, true, false).can_stage());
        assert!(!file(true, false, false, false).can_stage());
        assert!(!file(false, false, false, false).can_stage());
        // Conflicted files offer neither direction.
        assert!(!file(true, true, false, true).can_stage());
        assert!(!file(true, true, false, true).can_unstage());
        assert!(file(true, false, false, false).can_unstage());
        assert!(file(true, true, false, false).can_unstage());
        assert!(!file(false, true, false, false).can_unstage());
    }
}
