use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{MemberStatus, ProjectDetail, RootAccess};
use crate::composer::PermissionMode;
use crate::model::ThreadSearchHit;

/// Live state of one group member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberState {
    /// Member path relative to the group folder.
    pub path: String,
    /// Display name.
    pub name: String,
    /// Live state.
    pub status: MemberStatus,
    /// Current branch or short SHA when detached.
    #[serde(default)]
    pub branch: Option<String>,
    /// HEAD is detached.
    #[serde(default)]
    pub detached: bool,
    /// Uncommitted files.
    #[serde(default)]
    pub dirty_files: u32,
    /// `origin` URL without credentials.
    #[serde(default)]
    pub remote_url: Option<String>,
    /// Member instruction file relative to the group folder.
    #[serde(default)]
    pub instructions: Option<String>,
}

/// A group-folder entry that may go in `worktree_copy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyCandidate {
    /// Top-level entry name.
    pub name: String,
    /// It is a directory.
    pub is_dir: bool,
}

/// A repository another machine added to this group, still arriving.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PendingMember {
    /// Where it goes inside the group folder.
    pub path: String,
    /// Display name.
    pub name: String,
    /// `origin` this machine clones from, without credentials.
    #[serde(default)]
    pub remote_url: Option<String>,
    /// Why the last try failed (raw problem object).
    #[serde(default)]
    pub problem: Option<Value>,
}

/// Result of `projects.members.status`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProjectsMembersStatusResult {
    /// Members in project order.
    pub members: Vec<MemberState>,
    /// Group folder has `AGENTS.md`.
    #[serde(default)]
    pub agents_md: bool,
    /// Group folder has `CLAUDE.md`.
    #[serde(default)]
    pub claude_md: bool,
    /// Worktree-copy picker entries, sorted by name.
    #[serde(default)]
    pub copy_candidates: Vec<CopyCandidate>,
    /// Members still being added from another machine.
    #[serde(default)]
    pub pending: Vec<PendingMember>,
}

/// One repository as the project map saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMapRepo {
    /// Member path; `.` for single/group folder itself.
    pub path: String,
    /// Display name.
    pub name: String,
    /// Branch work lands on.
    #[serde(default)]
    pub default_branch: Option<String>,
    /// Branch checked out when built.
    #[serde(default)]
    pub branch: Option<String>,
    /// Full HEAD commit the map describes.
    pub head: String,
    /// Tracked files counted (at most 20 000).
    pub files: u32,
    /// More files exist than were counted.
    #[serde(default)]
    pub truncated: bool,
}

/// A directory (top two levels) with its tracked-file count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMapArea {
    /// Repository member path.
    pub repo: String,
    /// Directory relative to the repository; `.` is the root.
    pub path: String,
    /// Tracked files under it.
    pub files: u32,
    /// Manifest name (package/module/project).
    #[serde(default)]
    pub name: Option<String>,
    /// `cargo`, `npm`, `go`, or `python`.
    #[serde(default)]
    pub manifest: Option<String>,
}

/// A command the project itself documents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMapCommand {
    /// Repository member path.
    pub repo: String,
    /// Source file relative to the repository.
    pub source: String,
    /// Script/target name or heading text.
    pub name: String,
    /// What running it does.
    pub run: String,
}

/// Commits per directory over the last 30 days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMapBusy {
    /// Repository member path.
    pub repo: String,
    /// Directory relative to the repository.
    pub path: String,
    /// Commits touching it.
    pub commits: u32,
}

/// A file deleted or renamed in the last 14 days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMapChange {
    /// Repository member path.
    pub repo: String,
    /// `deleted` or `renamed`.
    pub kind: String,
    /// Gone path (deleted) or new path (renamed).
    pub path: String,
    /// Old path (renamed only).
    #[serde(default)]
    pub from: Option<String>,
    /// Commit id.
    pub commit: String,
    /// Commit date, ISO 8601.
    pub date: String,
    /// Commit subject.
    pub subject: String,
}

/// The daemon-built project map (git + manifests only, no model).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMap {
    /// RFC 3339 build timestamp.
    pub built_at: String,
    /// Repositories described.
    #[serde(default)]
    pub repos: Vec<ProjectMapRepo>,
    /// Directory layout.
    #[serde(default)]
    pub layout: Vec<ProjectMapArea>,
    /// Documented commands.
    #[serde(default)]
    pub commands: Vec<ProjectMapCommand>,
    /// Busy directories.
    #[serde(default)]
    pub busy: Vec<ProjectMapBusy>,
    /// Recently deleted/renamed files.
    #[serde(default)]
    pub removed: Vec<ProjectMapChange>,
    /// The part sessions receive (at most 6 KiB).
    #[serde(default)]
    pub header: String,
}

/// Result of `projects.map`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProjectsMapResult {
    /// The project.
    pub project_id: String,
    /// Its map.
    pub map: ProjectMap,
}

/// Result of `projects.instructions.create`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProjectsInstructionsCreateResult {
    /// Files written, e.g. `["AGENTS.md", "CLAUDE.md"]`.
    #[serde(default)]
    pub created: Vec<String>,
}

/// Params of the `projects.changed` notification.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProjectsChangedNotification {
    /// Every project after the change, in list order.
    #[serde(default)]
    pub projects: Vec<ProjectDetail>,
}

// ---- thread organization: settle, tags, snooze, side chats ----

/// Most tags one thread carries.
pub const MAX_THREAD_TAGS: usize = 8;
/// Longest tag, in characters.
pub const MAX_THREAD_TAG_CHARS: usize = 24;

/// A tag list as stored: trimmed, inner whitespace collapsed,
/// empties and case-insensitive duplicates dropped (first spelling
/// wins), each tag cut to [`MAX_THREAD_TAG_CHARS`] characters and
/// the list to [`MAX_THREAD_TAGS`]. Mirrors the daemon so the
/// client can show exactly what will be stored.
#[must_use]
pub fn normalize_thread_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        let cleaned: String = tag
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(MAX_THREAD_TAG_CHARS)
            .collect();
        let cleaned = cleaned.trim_end().to_string();
        if cleaned.is_empty()
            || out
                .iter()
                .any(|kept| kept.to_lowercase() == cleaned.to_lowercase())
        {
            continue;
        }
        out.push(cleaned);
        if out.len() == MAX_THREAD_TAGS {
            break;
        }
    }
    out
}

/// Fork lineage subset that marks side chats.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkLineageSummary {
    /// Source thread id.
    #[serde(default)]
    pub thread_id: String,
    /// Source turn the history ends at.
    #[serde(default)]
    pub turn_id: String,
    /// Source title when the fork was made.
    #[serde(default)]
    pub title: String,
    /// `native` or `reconstructed`.
    #[serde(default)]
    pub conversation: String,
    /// `worktree` or `local`.
    #[serde(default)]
    pub environment: String,
    /// Created as a side chat; absent on older forks.
    #[serde(default)]
    pub side_chat: Option<bool>,
}

/// A group thread's record of one member, fixed at start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadMemberSummary {
    /// Member path relative to the project folder.
    pub path: String,
    /// Display name.
    pub name: String,
    /// Left-out members are read-only at `source_path`.
    #[serde(default)]
    pub included: bool,
    /// Absolute checkout path when the thread started.
    #[serde(default)]
    pub source_path: String,
    /// Branch forked from / checked out at start.
    #[serde(default)]
    pub base_branch: Option<String>,
    /// Member was missing/not a repository at start.
    #[serde(default)]
    pub missing: bool,
}

/// A thread's record of one additional folder, fixed at start and
/// never widened afterwards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadRootSummary {
    /// The project root id at start.
    pub root_id: String,
    /// Alias at start (kept after rename/removal).
    pub alias: String,
    /// Folder the project named at start.
    pub source_path: String,
    /// Where this thread works in it (worktree or source).
    pub effective_path: String,
    /// Access given, never wider than the project's at start.
    #[serde(default)]
    pub access: RootAccess,
    /// Inside a git work tree.
    #[serde(default)]
    pub is_git: bool,
    /// Branch forked from / checked out at start.
    #[serde(default)]
    pub base_branch: Option<String>,
}

/// Organization fields of a thread row that
/// [`crate::model::ThreadSummary`] (M2) does not decode. Decode
/// this from the same thread JSON object; every field defaults,
/// so pre-M8 payloads parse as unorganized.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct ThreadOrg {
    /// Thread id (join key with the summary).
    #[serde(default)]
    pub id: String,
    /// Settled since (the Older/Settled group); see summary too.
    #[serde(default)]
    pub older_at: Option<String>,
    /// "Never auto-settle" exemption.
    #[serde(default)]
    pub keep_out_of_older: bool,
    /// Snoozed until this RFC 3339 deadline.
    #[serde(default)]
    pub snoozed_until: Option<String>,
    /// Snoozed with no deadline (never with `snoozed_until`).
    #[serde(default)]
    pub snoozed_indefinitely: bool,
    /// When the last timed snooze woke the thread.
    #[serde(default)]
    pub snooze_woke_at: Option<String>,
    /// Person's labels; never reach the agent.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Archived because this parent was archived (#457 cascade).
    #[serde(default)]
    pub archived_with: Option<String>,
    /// Read-only mirror (subagent); refuse sends.
    #[serde(default)]
    pub read_only: bool,
    /// Group members this thread started with.
    #[serde(default)]
    pub members: Vec<ThreadMemberSummary>,
    /// Additional folders this thread may use.
    #[serde(default)]
    pub roots: Vec<ThreadRootSummary>,
    /// Fork lineage; `side_chat` marks side chats.
    #[serde(default)]
    pub forked_from: Option<ForkLineageSummary>,
    /// Model-comparison sibling group, when set.
    #[serde(default)]
    pub comparison_group_id: Option<String>,
}

impl ThreadOrg {
    /// Whether this thread is a side chat under its source.
    #[must_use]
    pub fn is_side_chat(&self) -> bool {
        self.forked_from
            .as_ref()
            .is_some_and(|f| f.side_chat == Some(true))
    }
    /// Whether any snooze is in force (deadline checked by core,
    /// which owns the clock).
    #[must_use]
    pub fn has_snooze(&self) -> bool {
        self.snoozed_indefinitely || self.snoozed_until.is_some()
    }
}

/// Organization subset of `threads.update`. Absent fields are
/// left as they are. `snoozed_until: Some(None)` wakes the
/// thread; `Some(Some(t))` snoozes until `t` (and clears any
/// indefinite snooze). Setting a deadline and
/// `snooze_indefinitely: Some(true)` together is refused.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct ThreadsUpdateOrgParams {
    /// Thread to update.
    pub thread_id: String,
    /// New title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Pin/unpin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    /// Permission mode (promoting a side chat raises this from
    /// `supervised`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// "Never auto-settle"; setting it reopens a settled thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_out_of_older: Option<bool>,
    /// Settle now (refused for running/waiting/archived/
    /// Coordinator threads; clears the exemption).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settle: bool,
    /// Reopen a settled thread; ignored when not settled.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub move_out_of_older: bool,
    /// Tags replaced whole; empty clears. Daemon normalizes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// Snooze deadline; `Some(None)` wakes.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::present_or_null"
    )]
    pub snoozed_until: Option<Option<String>>,
    /// Snooze with no deadline, or clear an indefinite snooze.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snooze_indefinitely: Option<bool>,
}

impl ThreadsUpdateOrgParams {
    /// Params naming only the thread; set fields after.
    #[must_use]
    pub fn new(thread_id: impl Into<String>) -> Self {
        Self {
            thread_id: thread_id.into(),
            title: None,
            pinned: None,
            permission_mode: None,
            keep_out_of_older: None,
            settle: false,
            move_out_of_older: false,
            tags: None,
            snoozed_until: None,
            snooze_indefinitely: None,
        }
    }
}

/// Params of `threads.fork`. Side chats pass `side_chat: true`
/// and `permission_mode: supervised` so turns ask before
/// mutating until the person promotes the chat.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadsForkParams {
    /// Source thread.
    pub thread_id: String,
    /// Settled turn the history ends at; absent = last settled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// `worktree` or `local`.
    pub environment: String,
    /// Create a side chat under the source thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_chat: Option<bool>,
    /// Title; defaults to source title + " (fork)".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Permission mode; absent inherits the source's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    /// Idempotence key for repeated requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
}

// ---- history search, find, commit graph ----

/// Default `threads.search` page size on the daemon.
pub const THREAD_SEARCH_DEFAULT_LIMIT: u32 = 50;

/// Full `threads.search` params (superset of the M4 subset in
/// [`crate::model::ThreadsSearchParams`]): palette tabs, date
/// range, changed-files filter, and cursor paging (#703).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct HistorySearchParams {
    /// Scope to one project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Search every project.
    #[serde(default)]
    pub all_projects: bool,
    /// Search text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Include archived threads (All tab).
    #[serde(default)]
    pub include_archived: bool,
    /// Only archived threads (Archived tab).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived_only: bool,
    /// Only threads updated at/after this RFC 3339 time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_after: Option<String>,
    /// Only threads updated before this RFC 3339 time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_before: Option<String>,
    /// Only threads that changed files.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_changes: bool,
    /// Page cursor from a previous result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// Maximum hits.
    #[serde(default = "thread_search_default_limit")]
    pub limit: u32,
}

fn thread_search_default_limit() -> u32 {
    THREAD_SEARCH_DEFAULT_LIMIT
}

impl Default for HistorySearchParams {
    fn default() -> Self {
        Self {
            project_id: None,
            all_projects: false,
            query: None,
            include_archived: false,
            archived_only: false,
            updated_after: None,
            updated_before: None,
            has_changes: false,
            cursor: None,
            limit: THREAD_SEARCH_DEFAULT_LIMIT,
        }
    }
}

/// Result of `threads.search` with paging cursor.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct HistorySearchResult {
    /// Hits, best first.
    #[serde(default)]
    pub threads: Vec<ThreadSearchHit>,
    /// Cursor for the next page, when more exist.
    #[serde(default)]
    pub next_cursor: Option<String>,
}

/// Params of `threads.find` (find in thread, whole history).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadsFindParams {
    /// Thread to search.
    pub thread_id: String,
    /// Plain substring, at most 1000 chars, never crosses a line.
    /// Empty only with a date range.
    #[serde(default)]
    pub query: String,
    /// Case-insensitive unless true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_sensitive: Option<bool>,
    /// Most hits to return (1..=1000, default 500).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// Skip this many matches (paging; total still counted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u32>,
    /// Only rows at/after this RFC 3339 instant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_at: Option<String>,
    /// Only rows before this RFC 3339 instant (exclusive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_at: Option<String>,
}

/// Which side of the conversation a find hit came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadFindRole {
    /// The person.
    User,
    /// The agent.
    Assistant,
    /// A tool.
    Tool,
    /// A role this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(ThreadFindRole {
    "user" => User,
    "assistant" => Assistant,
    "tool" => Tool
});

/// Which text of a transcript row a find hit is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadFindPart {
    /// Prompt or assistant message text.
    Message,
    /// Assistant reasoning.
    Reasoning,
    /// Tool call input text values.
    ToolInput,
    /// Tool call result text.
    ToolOutput,
    /// A part this client predates.
    Unknown,
}

crate::trimmed_wire_enum!(ThreadFindPart {
    "message" => Message,
    "reasoning" => Reasoning,
    "tool_input" => ToolInput,
    "tool_output" => ToolOutput
});

/// One `threads.find` hit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadFindHit {
    /// Transcript row seq (a `threads.get` paging cursor).
    pub seq: i64,
    /// Turn the row belongs to.
    #[serde(default)]
    pub turn_id: Option<String>,
    /// Which text matched.
    pub part: ThreadFindPart,
    /// Message id or tool call id.
    pub item_id: String,
    /// Match start in UTF-16 code units.
    pub offset: u32,
    /// Match length in UTF-16 code units.
    pub length: u32,
    /// Match with surrounding text, one line.
    pub snippet: String,
    /// Who wrote the row; older daemons omit it.
    #[serde(default)]
    pub role: Option<ThreadFindRole>,
    /// When the row was written; older daemons omit it.
    #[serde(default)]
    pub at: Option<String>,
}

/// Result of `threads.find`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ThreadsFindResult {
    /// Hits in transcript order.
    #[serde(default)]
    pub hits: Vec<ThreadFindHit>,
    /// More matches exist beyond this page.
    #[serde(default)]
    pub truncated: bool,
    /// Every match in the searched history.
    #[serde(default)]
    pub total: Option<u32>,
    /// Event seq the search read through.
    #[serde(default)]
    pub through_seq: i64,
}

/// Params of `git.log` (commit graph with search).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitLogParams {
    /// Thread whose checkout is listed.
    pub thread_id: String,
    /// Most commits to return.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// Skip this many commits (paging).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u32>,
    /// All branches, not just the current one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_branches: bool,
    /// Search text (subject/author/hash on the daemon).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
}

/// One commit in the branch graph. Lanes are daemon-assigned:
/// `incoming`/`through`/`outgoing` are the lanes crossing this
/// row, `lane` is the commit's own lane.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct GitLogEntry {
    /// Full commit hash.
    pub hash: String,
    /// Author name.
    #[serde(default)]
    pub author: String,
    /// Commit date as the daemon formats it.
    #[serde(default)]
    pub date: String,
    /// Subject line.
    #[serde(default)]
    pub subject: String,
    /// Parent hashes.
    #[serde(default)]
    pub parents: Vec<String>,
    /// Ref names pointing here.
    #[serde(default)]
    pub refs: Vec<String>,
    /// Full message.
    #[serde(default)]
    pub message: String,
    /// This commit's graph lane.
    #[serde(default)]
    pub lane: u32,
    /// Lanes entering this row from above.
    #[serde(default)]
    pub incoming: Vec<u32>,
    /// Lanes passing straight through.
    #[serde(default)]
    pub through: Vec<u32>,
    /// Lanes leaving this row downward.
    #[serde(default)]
    pub outgoing: Vec<u32>,
    /// Total lanes in the graph at this row.
    #[serde(default)]
    pub lane_count: u32,
    /// This commit is HEAD.
    #[serde(default)]
    pub is_head: bool,
}

/// Result of `git.log`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct GitLogResult {
    /// Commits, newest first.
    #[serde(default)]
    pub commits: Vec<GitLogEntry>,
    /// Current branch, when on one.
    #[serde(default)]
    pub branch: Option<String>,
    /// More commits exist beyond this page.
    #[serde(default)]
    pub has_more: bool,
}

// ---- schedules ----
