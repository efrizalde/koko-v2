//! The daemon link as a pure state machine: frames in, frames out.
//!
//! Both transports drive this same logic — the tokio transport (dev
//! harness, fake-daemon tests) and Exact's host-run socket (the shell,
//! ADR 0003) — so session behavior cannot drift between them. The link
//! owns request correlation and the M1 session sequence:
//! `daemon.info` (exact protocol-version check) -> `projects.list` +
//! `threads.list` (record `head_seq`) -> `events.subscribe(after_seq)`.
//! After that it is live: notifications fold into [`LinkEvent`]s and
//! `last_seq` tracks the applied head for resubscribe.

use std::collections::HashMap;

use koko_protocol::envelope::{Inbound, Request, RequestId};
use koko_protocol::methods::{self, notifications};
use koko_protocol::model::{
    DaemonInfo, EventNotification, EventsReady, EventsSubscribeParams, EventsSubscribeResult,
    PROTOCOL_VERSION, ProjectSummary, ProjectsListResult, ThreadsListResult,
};
use serde_json::{Value, json};

/// What the link wants its driver to know.
#[derive(Debug, Clone)]
pub enum LinkEvent {
    /// `daemon.info` verified; the session is authenticated.
    Info(Box<DaemonInfo>),
    /// Project list loaded (initial load or refresh; replace).
    Projects(Vec<ProjectSummary>),
    /// Initial thread list loaded; its `head_seq` is the subscribe
    /// cursor. Replace semantics.
    Threads {
        /// Full list result (threads, activity, counts).
        list: Box<ThreadsListResult>,
        /// Org overlay decoded beside each summary (M8).
        org: Vec<koko_protocol::projects::ThreadOrg>,
    },
    /// Incremental `threads.list(since_seq)` result: upsert the
    /// returned threads, replace their activity, drop archived ones.
    ThreadsRefreshed {
        /// Incremental list result.
        list: Box<ThreadsListResult>,
        /// Org overlay decoded beside each summary (M8).
        org: Vec<koko_protocol::projects::ThreadOrg>,
    },
    /// `threads.search` hits for the latest query.
    SearchResults(Vec<koko_protocol::model::ThreadSearchHit>),
    /// A `threads.get` snapshot (first page or older page).
    ThreadSnapshot {
        /// Thread the snapshot belongs to.
        thread_id: String,
        /// The snapshot.
        snapshot: Box<koko_protocol::transcript::ThreadsGetResult>,
        /// True for an older-history page (prepend), false for the
        /// first page (seed).
        page: bool,
    },
    /// A hydrated tool result.
    ToolOutput {
        /// Owning thread.
        thread_id: String,
        /// Tool call hydrated.
        tool_call_id: String,
        /// The result.
        result: Box<koko_protocol::transcript::ThreadsToolOutputResult>,
    },
    /// A surface call answered (`settings.get`, `sessions.list`, …).
    Surface {
        /// Call tag naming the surface method.
        tag: String,
        /// Raw result (decoded by the shell).
        result: Value,
    },
    /// A surface call failed.
    SurfaceFailed {
        /// Call tag naming the surface method.
        tag: String,
        /// Human-readable failure.
        message: String,
    },
    /// The settings document changed (daemon notification).
    SettingsChanged {
        /// The new document (raw).
        settings: Value,
    },
    /// Terminal output arrived.
    TerminalOutput {
        /// Terminal id.
        terminal_id: String,
        /// Output text.
        text: String,
    },
    /// A request call was answered (approval/question/async/act).
    RequestAnswered {
        /// Approval id answered (async: request id).
        approval_id: String,
    },
    /// A request call failed; the card stays and shows `message`.
    RequestFailed {
        /// Approval id that failed.
        approval_id: String,
        /// Human-readable failure.
        message: String,
    },
    /// Live request-card progress (method result or notification).
    RequestProgress {
        /// The progress state.
        progress: Box<koko_protocol::requests::RequestProgress>,
    },
    /// Unresolved approvals from `approvals.list`.
    ApprovalsListed {
        /// The approvals.
        approvals: Vec<koko_protocol::transcript::ApprovalRequest>,
    },
    /// A revert finished.
    Reverted {
        /// Owning thread.
        thread_id: String,
        /// Turn reverted.
        turn_id: String,
        /// The result.
        result: Box<koko_protocol::requests::ThreadsRevertResult>,
    },
    /// A revert failed.
    RevertFailed {
        /// Owning thread.
        thread_id: String,
        /// Turn whose revert failed.
        turn_id: String,
        /// Human-readable failure.
        message: String,
    },
    /// A per-file patch for the edited-files card.
    FilePatch {
        /// Owning thread.
        thread_id: String,
        /// Turn diffed.
        turn_id: String,
        /// File path.
        path: String,
        /// The diff (patch text in `patch`).
        diff: Box<koko_protocol::transcript::ThreadsDiffResult>,
    },
    /// A per-file patch fetch failed.
    FilePatchFailed {
        /// Owning thread.
        thread_id: String,
        /// Turn whose patch failed.
        turn_id: String,
        /// File path.
        path: String,
    },
    /// A turn diff for the edited-files card.
    TurnDiff {
        /// Owning thread.
        thread_id: String,
        /// Turn diffed.
        turn_id: String,
        /// The diff.
        diff: Box<koko_protocol::transcript::ThreadsDiffResult>,
    },
    /// A turn-diff fetch failed. Silent by design: the reference
    /// shows no edited-files card and no banner for a failed diff.
    TurnDiffFailed {
        /// Owning thread.
        thread_id: String,
        /// Turn whose diff failed.
        turn_id: String,
    },
    /// A tool-output hydration fetch failed. Silent: the row keeps
    /// its omitted state and may retry on the next expand.
    ToolOutputFailed {
        /// Owning thread.
        thread_id: String,
        /// Tool call whose hydration failed.
        tool_call_id: String,
    },
    /// A `threads.get` failed. `page` marks an older-page fetch
    /// (surface as the earlier-page retry row); a first-page failure
    /// surfaces `message` as the thread's load failure.
    ThreadLoadFailed {
        /// Thread that failed to load.
        thread_id: String,
        /// Whether this was an older-page fetch.
        page: bool,
        /// Human-readable failure (problem title/message).
        message: String,
    },
    /// The per-thread subscription is established. `snapshot` is
    /// present when the daemon answered a large replay gap with a
    /// gap snapshot instead of replaying.
    ThreadSubscribed {
        /// Subscribed thread.
        thread_id: String,
        /// Subscription id.
        subscription_id: String,
        /// Head seq covered.
        head_seq: i64,
        /// Gap snapshot, when returned.
        snapshot: Option<Box<koko_protocol::transcript::ThreadsGetResult>>,
    },
    /// `threads.create` answered with the new thread.
    ThreadCreated {
        /// The created thread (summary subset).
        thread: Box<koko_protocol::model::ThreadSummary>,
        /// Org overlay from the same payload (M8).
        org: Box<koko_protocol::projects::ThreadOrg>,
    },
    /// A send/steer was accepted (or queued by the daemon).
    SendAccepted {
        /// Owning thread.
        thread_id: String,
        /// Client message id delivered.
        message_id: String,
        /// Turn started (nil when queued).
        turn_id: String,
        /// The daemon queued it instead of starting a turn.
        queued: bool,
    },
    /// A send/steer/create delivery failed; the pending bubble
    /// carries the failure with Retry/Edit.
    SendFailed {
        /// Owning thread (the client-chosen id for creates).
        thread_id: String,
        /// Client message id that failed.
        message_id: String,
        /// Human-readable failure (problem title/message).
        message: String,
    },
    /// `queue.list` answered for one thread.
    QueueChanged {
        /// Owning thread.
        thread_id: String,
        /// Queued messages in delivery order.
        messages: Vec<koko_protocol::composer::QueuedMessage>,
    },
    /// A queue add/update/remove failed; the composer restores
    /// its text with the failure.
    QueueCallFailed {
        /// Owning thread.
        thread_id: String,
        /// Queued message id involved.
        message_id: String,
        /// Human-readable failure.
        message: String,
    },
    /// A composer-side call failed (interrupt, target, update,
    /// pickers...). Surfaces as composer feedback, never the
    /// connection banner.
    ComposerCallFailed {
        /// Thread involved, when the call named one.
        thread_id: Option<String>,
        /// Human-readable failure.
        message: String,
    },
    /// `threads.target.get/set` answered.
    TargetState {
        /// Owning thread.
        thread_id: String,
        /// The target state.
        state: Box<koko_protocol::composer::ThreadTargetState>,
    },
    /// `threads.update` / `threads.permissions.apply` answered.
    ThreadUpdated {
        /// The updated thread (summary subset).
        thread: Box<koko_protocol::model::ThreadSummary>,
        /// Org overlay from the same payload (M8).
        org: Box<koko_protocol::projects::ThreadOrg>,
    },
    /// `providers.list` answered.
    Providers {
        /// Provider statuses + catalogs.
        providers: Vec<koko_protocol::composer::ProviderStatus>,
    },
    /// `providers.accounts.catalog` answered for one account.
    AccountCatalog {
        /// Account resolved.
        provider: koko_protocol::model::ProviderInstance,
        /// Its status + catalog.
        status: Box<koko_protocol::composer::ProviderStatus>,
    },
    /// `providers.accounts.list` answered.
    Accounts {
        /// Configured accounts.
        accounts: Vec<koko_protocol::composer::AccountSummary>,
    },
    /// `files.search` answered (echoes the query for stale-drop).
    FilesFound {
        /// Query answered.
        query: String,
        /// Matching paths, best first.
        files: Vec<String>,
        /// Total files considered.
        total: u32,
    },
    /// `skills.list` answered (echoes the request key).
    SkillsFound {
        /// Request key (project/provider/instance).
        key: String,
        /// Available skills.
        skills: Vec<koko_protocol::composer::SkillInfo>,
    },
    /// Project-scoped `threads.search` for @mentions.
    MentionThreads {
        /// Query answered.
        query: String,
        /// Matching threads.
        hits: Vec<koko_protocol::model::ThreadSearchHit>,
    },
    /// `git.branches` answered.
    Branches {
        /// Project listed.
        project_id: String,
        /// Branch list.
        result: Box<koko_protocol::composer::GitBranchesResult>,
    },
    /// Worktree preparation progress during `threads.create`.
    WorkspaceProgress {
        /// Progress payload.
        progress: Box<koko_protocol::composer::ThreadsWorkspaceProgress>,
    },
    /// `threads.workspace_skip` answered.
    WorkspaceSkipped {
        /// Thread whose seeding was skipped.
        thread_id: String,
        /// A seeding step was in flight.
        skipped: bool,
    },
    /// A `call_raw` succeeded; payload verbatim. Typed calls have
    /// their own events; this is the generic success route so no
    /// caller has to guess whether silence means success.
    CallSucceeded {
        /// Method that answered.
        method: String,
        /// Raw result payload.
        result: Value,
    },
    /// A dock call succeeded, decoded typed (see
    /// [`crate::dock::DockResult`]).
    Dock {
        /// Dock method that answered.
        method: &'static str,
        /// Caller context echoed from `dock_call`.
        context: Option<String>,
        /// Decoded result.
        result: Box<crate::dock::DockResult>,
    },
    /// A dock call failed (RPC error or undecodable payload).
    /// Inline dock error; never the connection banner, never fatal.
    DockFailed {
        /// Dock method that failed.
        method: &'static str,
        /// Caller context echoed from `dock_call`.
        context: Option<String>,
        /// Human-readable failure (problem title/message).
        message: String,
    },
    /// `terminal.exited` notification.
    TerminalExited(Box<koko_protocol::dock::TerminalExitedNotification>),
    /// `terminal.activity` notification (finish/fail, no output text).
    TerminalActivity(Box<koko_protocol::dock::TerminalActivityNotification>),
    /// `previews.open_requested` notification.
    PreviewOpenRequested(Box<koko_protocol::dock::PreviewOpenRequestedNotification>),
    /// Full project rows (multi-folder/group), decoded beside
    /// the M2 summaries from the same `projects.list` payload.
    ProjectDetails(Vec<koko_protocol::projects::ProjectDetail>),
    /// `schedules.list` answered.
    Schedules(Box<koko_protocol::projects::SchedulesListResult>),
    /// `notes.list` answered.
    Notes(Box<koko_protocol::projects::NotesListResult>),
    /// `tasks.items.list` answered.
    Tasks(Box<koko_protocol::projects::TaskItemsListResult>),
    /// `threads.search` history page (palette tabs/cursor).
    HistorySearch(Box<koko_protocol::projects::HistorySearchResult>),
    /// `threads.find` first page for one thread.
    ThreadFind {
        /// Thread searched.
        thread_id: String,
        /// Find page.
        result: Box<koko_protocol::projects::ThreadsFindResult>,
    },
    /// `git.log` first page for one thread's checkout.
    GitLog {
        /// Thread whose checkout was listed.
        thread_id: String,
        /// Graph page.
        result: Box<koko_protocol::projects::GitLogResult>,
    },
    /// `threads.find` next page (offset > 0): appends to the
    /// current search instead of replacing it. First pages
    /// answer [`LinkEvent::ThreadFind`].
    ThreadFindPage {
        /// Thread searched.
        thread_id: String,
        /// Offset the page was fetched at.
        offset: u32,
        /// Find page.
        result: Box<koko_protocol::projects::ThreadsFindResult>,
    },
    /// `git.log` next page (offset > 0): appends to the
    /// current graph instead of replacing it. First pages
    /// answer [`LinkEvent::GitLog`].
    GitLogPage {
        /// Thread whose checkout was listed.
        thread_id: String,
        /// Offset the page was fetched at.
        offset: u32,
        /// Graph page.
        result: Box<koko_protocol::projects::GitLogResult>,
    },
    /// `projects.changed`: full list after the change.
    ProjectsChanged(Vec<koko_protocol::projects::ProjectDetail>),
    /// `schedules.changed` upsert/delete/attention.
    SchedulesChanged(Box<koko_protocol::projects::SchedulesChangedNotification>),
    /// `notes.changed` upsert/purge.
    NotesChanged(Box<koko_protocol::projects::NotesChangedNotification>),
    /// `tasks.items.changed` upsert/delete.
    TasksChanged(Box<koko_protocol::projects::TaskItemsChangedNotification>),
    /// `schedules.preview` answer for the editor.
    SchedulePreview(Box<koko_protocol::projects::SchedulesPreviewResult>),
    /// `projects.roots.preview` answer for the folders editor.
    RootsPreview(Box<koko_protocol::projects::ProjectsRootsPreviewResult>),
    /// `notes.get` answer (full body for the editor).
    NoteDetail(Box<koko_protocol::projects::NotesGetResult>),
    /// `schedules.get` answer (schedule + run history).
    ScheduleDetail(Box<koko_protocol::projects::ScheduleDetail>),
    /// `tasks.items.get` answer.
    TaskDetail(Box<koko_protocol::projects::TaskItemsGetResult>),
    /// `notes.search` hits for the latest query.
    NotesSearch(Box<koko_protocol::projects::NotesSearchResult>),
    /// `notes.tidy_offer` / `notes.tidy_snooze` answer.
    NotesTidyOffer(Box<koko_protocol::projects::TidyOffer>),
    /// `projects.browse` answer (add-project picker).
    ProjectsBrowse(Box<koko_protocol::projects::ProjectsBrowseResult>),
    /// `projects.scan_repos` answer (group candidates).
    ScanRepos(Box<koko_protocol::projects::ProjectsScanReposResult>),
    /// `projects.members.status` answer (live group members).
    MembersStatus(Box<koko_protocol::projects::ProjectsMembersStatusResult>),
    /// `projects.map` answer.
    ProjectMap(Box<koko_protocol::projects::ProjectsMapResult>),
    /// `projects.add` answer: the created (or existing) project
    /// row, group members included when kind is group.
    ProjectAdded(Box<koko_protocol::projects::ProjectDetail>),
    /// An M8 mutation answered; the driver re-lists its surface
    /// (changed notifications also fold when they arrive).
    M8CallDone {
        /// Wire method that answered.
        method: String,
    },
    /// An M8 call failed; surfaces on its page, never the banner.
    M8CallFailed {
        /// Wire method that failed.
        method: String,
        /// Human-readable failure.
        message: String,
    },
    /// Subscription live (replay finished or not required).
    Live {
        /// Subscription id.
        subscription_id: String,
        /// Head seq covered by replay.
        head_seq: i64,
    },
    /// A daemon event arrived (already seq-checked).
    Event(Box<EventNotification>),
    /// The daemon says this consumer fell behind; resubscribe now.
    Lagged,
    /// A call failed. `fatal` ends the session (auth/version); otherwise
    /// the driver may retry the failed step.
    Failed {
        /// Human-readable failure (problem title/message, never raw
        /// transport text).
        message: String,
        /// Whether retrying on this connection is pointless.
        fatal: bool,
    },
}

/// Frames to send plus events to fold, produced by one link step.
#[derive(Debug, Default)]
pub struct LinkOutput {
    /// JSON text frames to write to the socket, in order.
    pub send: Vec<String>,
    /// Events for the driver (core store / data crate) to fold.
    pub events: Vec<LinkEvent>,
}

/// Minimal standard-base64 decoder for `terminal.output` payloads.
/// No new dependency for one notification; rejects bad padding.
fn base64_decode(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some(u32::from(b - b'A')),
            b'a'..=b'z' => Some(u32::from(b - b'a' + 26)),
            b'0'..=b'9' => Some(u32::from(b - b'0' + 52)),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let (chunks, _) = bytes.as_chunks::<4>();
    let mut out = Vec::with_capacity(chunks.len() * 3);
    for chunk in chunks {
        let pad = match chunk {
            [_, _, b'=', b'='] => 2,
            [_, _, _, b'='] => 1,
            _ if chunk.contains(&b'=') => return None,
            _ => 0,
        };
        let mut acc: u32 = 0;
        for (i, &b) in chunk.iter().enumerate() {
            if b != b'=' {
                acc |= val(b)? << (18 - 6 * i);
            }
        }
        out.push(u8::try_from((acc >> 16) & 0xff).ok()?);
        if pad < 2 {
            out.push(u8::try_from((acc >> 8) & 0xff).ok()?);
        }
        if pad < 1 {
            out.push(u8::try_from(acc & 0xff).ok()?);
        }
    }
    Some(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Pending {
    Info,
    Projects,
    ProjectsRefresh,
    Threads,
    ThreadsRefresh,
    Search,
    Subscribe,
    Heartbeat,
    /// Generic `call_raw`; success delivers `CallSucceeded`.
    Call {
        method: String,
    },
    /// Fire-and-forget (unsubscribe): both outcomes dropped.
    FireAndForget,
    /// Typed dock call; see [`crate::dock`].
    Dock(crate::dock::DockPending),
    Surface {
        tag: String,
    },
    GetThread {
        thread_id: String,
        page: bool,
    },
    ToolOutput {
        thread_id: String,
        tool_call_id: String,
    },
    TurnDiff {
        thread_id: String,
        turn_id: String,
    },
    FilePatch {
        thread_id: String,
        turn_id: String,
        path: String,
    },
    ApprovalRespond {
        approval_id: String,
    },
    ApprovalsList,
    ThreadAnswer {
        request_id: String,
    },
    RequestsProgress,
    RequestsAct {
        approval_id: String,
    },
    Revert {
        thread_id: String,
        turn_id: String,
    },
    ThreadSubscribe {
        thread_id: String,
    },
    CreateThread {
        thread_id: String,
        message_id: String,
    },
    SendMessage {
        thread_id: String,
        message_id: String,
    },
    SteerMessage {
        thread_id: String,
        message_id: String,
    },
    QueueAdd {
        thread_id: String,
        message_id: String,
    },
    QueueUpdate {
        thread_id: String,
        message_id: String,
    },
    QueueList {
        thread_id: String,
    },
    QueueRemove {
        thread_id: String,
        message_id: String,
    },
    Interrupt {
        thread_id: String,
    },
    UpdateThread {
        thread_id: String,
    },
    TargetGet {
        thread_id: String,
    },
    TargetSet {
        thread_id: String,
    },
    PermissionsApply {
        thread_id: String,
    },
    ProvidersList,
    AccountsCatalog {
        provider: koko_protocol::model::ProviderInstance,
    },
    AccountsList,
    FilesSearch {
        query: String,
    },
    SkillsList {
        key: String,
    },
    MentionSearch {
        query: String,
    },
    GitBranches {
        project_id: String,
    },
    WorkspaceSkip {
        thread_id: String,
    },
    Compact {
        thread_id: String,
    },
    SessionClear {
        thread_id: String,
    },
    M8 {
        method: String,
        thread_id: Option<String>,
        seq: u64,
        /// Paging offset from the params (`git.log` /
        /// `threads.find`), echoed on the page event so the
        /// shell can append instead of replace.
        offset: Option<u32>,
    },
}

/// Whether a queue call enqueues a new follow-up or replaces one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QueueOp {
    Add,
    Update,
}

/// Whether a link failure kills the connection or is recoverable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FailureSeverity {
    Fatal,
    Recoverable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    AwaitingInfo,
    AwaitingLists,
    AwaitingSubscribe,
    Live,
    Dead,
}

/// One daemon connection's protocol state.
#[derive(Debug)]
pub struct Link {
    next_id: i64,
    pending: HashMap<i64, Pending>,
    stage: Stage,
    lists_done: u8,
    head_seq: i64,
    last_seq: i64,
    subscription_id: Option<String>,
    thread_subscription: Option<(String, String)>, // (thread_id, subscription_id)
    m8_next_seq: u64,
    latest_search_seq: u64,
    latest_git_log_seq: u64,
    latest_find_seq: u64,
    latest_notes_search_seq: u64,
    /// Daemon info once verified.
    pub info: Option<DaemonInfo>,
}

impl Default for Link {
    fn default() -> Self {
        Self::new()
    }
}

impl Link {
    /// A fresh link; call [`Link::on_open`] when the socket opens.
    pub fn new() -> Self {
        Self {
            next_id: 1,
            pending: HashMap::new(),
            stage: Stage::AwaitingInfo,
            lists_done: 0,
            head_seq: 0,
            last_seq: 0,
            subscription_id: None,
            thread_subscription: None,
            m8_next_seq: 0,
            latest_search_seq: 0,
            latest_git_log_seq: 0,
            latest_find_seq: 0,
            latest_notes_search_seq: 0,
            info: None,
        }
    }

    /// Socket opened: probe `daemon.info` (scope-free; auth already
    /// happened at the upgrade).
    pub fn on_open(&mut self) -> LinkOutput {
        let mut out = LinkOutput::default();
        self.call(&mut out, Pending::Info, methods::daemon::INFO, json!({}));
        out
    }

    /// Heartbeat probe (drivers call this every 20s while live).
    pub fn heartbeat(&mut self) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::Heartbeat,
                methods::daemon::INFO,
                json!({}),
            );
        }
        out
    }

    /// Issues an arbitrary call; success arrives as
    /// [`LinkEvent::CallSucceeded`] with the raw payload, error as
    /// [`LinkEvent::Failed`]. Prefer a typed call where one exists
    /// (dock methods: [`Link::dock_call`]).
    pub fn call_raw(&mut self, method: &str, params: Value) -> LinkOutput {
        let mut out = LinkOutput::default();
        self.call(
            &mut out,
            Pending::Call {
                method: method.to_string(),
            },
            method,
            params,
        );
        out
    }

    /// Issues a typed dock call (M7). `method` must be a dock
    /// method ([`crate::dock::dock_method`]); anything else sends
    /// nothing and returns an empty output, so a dock dispatch bug
    /// cannot silently degrade to an untyped call. `context` is
    /// echoed back on the result event (editor path, folder, ...).
    /// Success arrives as [`LinkEvent::Dock`] decoded into
    /// [`crate::dock::DockResult`]; RPC errors and undecodable
    /// payloads arrive as [`LinkEvent::DockFailed`]. Like the
    /// other typed calls, only issued while live.
    pub fn dock_call(
        &mut self,
        method: &str,
        params: Value,
        context: Option<String>,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live
            && let Some(pending) = crate::dock::DockPending::new(method, context)
        {
            let method = pending.method;
            self.call(&mut out, Pending::Dock(pending), method, params);
        }
        out
    }

    /// One generic surface call (`settings.get`, `usage.limits`,
    /// …); the shell decodes `result` by tag. Mirrors PR #5.
    pub fn surface_call(&mut self, tag: &str, method: &str, params: Value) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::Surface {
                    tag: tag.to_string(),
                },
                method,
                params,
            );
        }
        out
    }

    /// Issues a typed M8 call (projects/schedules/notes/tasks/
    /// search/find/graph). List/search/find/graph answers fold
    /// into their `LinkEvent`s; mutations answer `M8CallDone`
    /// and failures `M8CallFailed` — responses are no longer
    /// dropped like `call_raw`. No-op before live.
    pub fn call_m8(&mut self, method: &str, params: Value) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let thread_id = params
                .get("thread_id")
                .and_then(Value::as_str)
                .map(str::to_string);
            self.m8_next_seq += 1;
            let seq = self.m8_next_seq;
            if method == koko_protocol::projects::methods::THREADS_SEARCH {
                self.latest_search_seq = seq;
            }
            if method == koko_protocol::projects::methods::GIT_LOG {
                self.latest_git_log_seq = seq;
            }
            if method == koko_protocol::projects::methods::THREADS_FIND {
                self.latest_find_seq = seq;
            }
            let offset = params
                .get("offset")
                .and_then(Value::as_u64)
                .and_then(|o| u32::try_from(o).ok());
            if method == koko_protocol::projects::methods::NOTES_SEARCH {
                self.latest_notes_search_seq = seq;
            }
            self.call(
                &mut out,
                Pending::M8 {
                    method: method.to_string(),
                    thread_id,
                    seq,
                    offset,
                },
                method,
                params,
            );
        }
        out
    }

    /// Whether an M8 answer is stale: a slow earlier palette
    /// query, commit-graph search, or find must not overwrite
    /// (or error over) the newer one — including a next-page
    /// fetch issued for a search that has since restarted.
    /// Other M8 calls never stale.
    fn m8_stale(&self, method: &str, seq: u64) -> bool {
        (method == koko_protocol::projects::methods::THREADS_SEARCH
            && seq != self.latest_search_seq)
            || (method == koko_protocol::projects::methods::GIT_LOG
                && seq != self.latest_git_log_seq)
            || (method == koko_protocol::projects::methods::THREADS_FIND
                && seq != self.latest_find_seq)
            || (method == koko_protocol::projects::methods::NOTES_SEARCH
                && seq != self.latest_notes_search_seq)
    }

    /// Loads every M8 list surface (project details ride the
    /// projects refresh; schedules/notes/tasks list here).
    pub fn refresh_m8_lists(&mut self) -> LinkOutput {
        use koko_protocol::projects::methods as m8;
        let mut out = self.refresh_projects();
        for method in [m8::SCHEDULES_LIST, m8::NOTES_LIST, m8::TASKS_ITEMS_LIST] {
            let listed = self.call_m8(method, json!({}));
            out.send.extend(listed.send);
            out.events.extend(listed.events);
        }
        out
    }

    /// Re-reads the project list (replace semantics).
    pub fn refresh_projects(&mut self) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::ProjectsRefresh,
                methods::projects::LIST,
                json!({}),
            );
        }
        out
    }

    /// Incrementally re-reads threads changed after `since_seq`
    /// (the last list head). The result upserts; see
    /// [`LinkEvent::ThreadsRefreshed`].
    pub fn refresh_threads(&mut self, since_seq: Option<i64>) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::model::ThreadsListParams {
                since_seq,
                settled_limit: None,
            };
            if let Ok(params) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::ThreadsRefresh,
                    methods::threads::LIST,
                    params,
                );
            }
        }
        out
    }

    /// Full-text thread search across all projects.
    pub fn search_threads(&mut self, query: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::model::ThreadsSearchParams {
                project_id: None,
                all_projects: true,
                query: Some(query.to_string()),
                include_archived: false,
                cursor: None,
                limit: 50,
            };
            if let Ok(params) = serde_json::to_value(params) {
                self.call(&mut out, Pending::Search, methods::threads::SEARCH, params);
            }
        }
        out
    }

    /// Opens a thread: fetches the first transcript page and starts
    /// a per-thread subscription (large gaps answer with a gap
    /// snapshot). Any previous thread subscription is replaced.
    pub fn open_thread(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage != Stage::Live {
            return out;
        }
        self.close_thread_subscription(&mut out);
        let params = koko_protocol::transcript::ThreadsGetParams {
            thread_id: thread_id.to_string(),
            include_tool_output: Some(false),
            defer_tool_stream: true,
            page_budget: Some(koko_protocol::transcript::TranscriptPageBudget {
                turns: 10,
                max_rows: 500,
                max_bytes: 1024 * 1024,
            }),
            ..Default::default()
        };
        if let Ok(value) = serde_json::to_value(&params) {
            self.call(
                &mut out,
                Pending::GetThread {
                    thread_id: thread_id.to_string(),
                    page: false,
                },
                methods::threads::GET,
                value,
            );
        }
        let sub = EventsSubscribeParams {
            thread_id: Some(thread_id.to_string()),
            after_seq: Some(self.last_seq),
            include_tool_output: Some(false),
            gap_snapshot: Some(params),
        };
        if let Ok(value) = serde_json::to_value(sub) {
            self.call(
                &mut out,
                Pending::ThreadSubscribe {
                    thread_id: thread_id.to_string(),
                },
                methods::events::SUBSCRIBE,
                value,
            );
        }
        out
    }

    /// Closes the per-thread subscription (thread deselected).
    pub fn close_thread(&mut self) -> LinkOutput {
        let mut out = LinkOutput::default();
        self.close_thread_subscription(&mut out);
        out
    }

    fn close_thread_subscription(&mut self, out: &mut LinkOutput) {
        if let Some((_, subscription_id)) = self.thread_subscription.take() {
            self.call(
                out,
                Pending::FireAndForget,
                methods::events::UNSUBSCRIBE,
                json!({ "subscription_id": subscription_id }),
            );
        }
    }

    /// Fetches the next older transcript page (whole turns, frozen
    /// at `through_seq`).
    pub fn load_older(&mut self, thread_id: &str, before_seq: i64, through_seq: i64) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::transcript::ThreadsGetParams {
                thread_id: thread_id.to_string(),
                transcript_limit: Some(120),
                before_seq: Some(before_seq),
                through_seq: Some(through_seq),
                include_tool_output: Some(false),
                defer_tool_stream: true,
                whole_turns: true,
                transcript_only: true,
                ..Default::default()
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::GetThread {
                        thread_id: thread_id.to_string(),
                        page: true,
                    },
                    methods::threads::GET,
                    value,
                );
            }
        }
        out
    }

    /// Hydrates one omitted tool result.
    pub fn tool_output(
        &mut self,
        thread_id: &str,
        tool_call_id: &str,
        start_seq: Option<i64>,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::transcript::ThreadsToolOutputParams {
                thread_id: thread_id.to_string(),
                tool_call_id: tool_call_id.to_string(),
                start_seq,
                through_seq: None,
                include_tool_stream: Some(true),
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::ToolOutput {
                        thread_id: thread_id.to_string(),
                        tool_call_id: tool_call_id.to_string(),
                    },
                    methods::threads::TOOL_OUTPUT,
                    value,
                );
            }
        }
        out
    }

    /// Fetches one turn's diff for the edited-files card.
    pub fn turn_diff(&mut self, thread_id: &str, turn_id: &str, include_patch: bool) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::TurnDiff {
                    thread_id: thread_id.to_string(),
                    turn_id: turn_id.to_string(),
                },
                methods::threads::DIFF,
                json!({
                    "thread_id": thread_id,
                    "turn_id": turn_id,
                    "include_patch": include_patch,
                }),
            );
        }
        out
    }

    /// Fetches one file's patch for the edited-files card.
    pub fn file_patch(&mut self, thread_id: &str, turn_id: &str, path: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::FilePatch {
                    thread_id: thread_id.to_string(),
                    turn_id: turn_id.to_string(),
                    path: path.to_string(),
                },
                methods::threads::DIFF,
                json!({
                    "thread_id": thread_id,
                    "turn_id": turn_id,
                    "include_patch": true,
                    "path": path,
                }),
            );
        }
        out
    }

    /// Answers a pending approval/question.
    pub fn approval_respond(
        &mut self,
        params: &koko_protocol::requests::ApprovalsRespondParams,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::ApprovalRespond {
                    approval_id: params.approval_id.clone(),
                },
                methods::approvals::RESPOND,
                serde_json::to_value(params).unwrap_or(Value::Null),
            );
        }
        out
    }

    /// Lists unresolved approvals (optionally for one thread).
    pub fn approvals_list(&mut self, thread_id: Option<&str>) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::ApprovalsList,
                methods::approvals::LIST,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }

    /// Answers async questions.
    pub fn thread_answer(
        &mut self,
        thread_id: &str,
        request_id: &str,
        answers: &[String],
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::ThreadAnswer {
                    request_id: request_id.to_string(),
                },
                methods::threads::ANSWER,
                json!({
                    "thread_id": thread_id,
                    "request_id": request_id,
                    "answers": answers,
                }),
            );
        }
        out
    }

    /// Fetches live request-card progress.
    pub fn requests_progress(&mut self, thread_id: Option<&str>) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::RequestsProgress,
                methods::requests::PROGRESS,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }

    /// Drives one request-card step.
    pub fn requests_act(
        &mut self,
        params: &koko_protocol::requests::RequestsActParams,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::RequestsAct {
                    approval_id: params.approval_id.clone(),
                },
                methods::requests::ACT,
                serde_json::to_value(params).unwrap_or(Value::Null),
            );
        }
        out
    }

    /// Reverts a turn's workspace changes (edited-files Undo).
    pub fn revert(&mut self, thread_id: &str, turn_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::Revert {
                    thread_id: thread_id.to_string(),
                    turn_id: turn_id.to_string(),
                },
                methods::threads::REVERT,
                json!({ "thread_id": thread_id, "turn_id": turn_id }),
            );
        }
        out
    }

    /// Interrupts the thread's running turn.
    pub fn interrupt(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::Interrupt {
                    thread_id: thread_id.to_string(),
                },
                methods::threads::INTERRUPT,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }

    /// Sends a user message to an idle thread. `message_id` is the
    /// client's stable id: a retry after a lost response returns
    /// the original delivery instead of starting a second turn.
    /// While a turn runs the daemon rejects this — use
    /// [`Link::queue_add`] or [`Link::steer_message`].
    pub fn send_message(
        &mut self,
        thread_id: &str,
        message: &koko_protocol::transcript::UserMessage,
        message_id: &str,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::ThreadsSendParams {
                thread_id: thread_id.to_string(),
                message: message.clone(),
                message_id: Some(message_id.to_string()),
            };
            if let Ok(params) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::SendMessage {
                        thread_id: thread_id.to_string(),
                        message_id: message_id.to_string(),
                    },
                    methods::threads::SEND,
                    params,
                );
            }
        }
        out
    }

    /// Creates a thread (with the first message, when given).
    /// Client ids in `params` make the create idempotent.
    pub fn create_thread(
        &mut self,
        params: &koko_protocol::composer::ThreadsCreateParams,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live
            && let Ok(value) = serde_json::to_value(params)
        {
            self.call(
                &mut out,
                Pending::CreateThread {
                    thread_id: params.thread_id.clone().unwrap_or_default(),
                    message_id: params.message_id.clone().unwrap_or_default(),
                },
                methods::threads::CREATE,
                value,
            );
        }
        out
    }

    /// Steers the running turn with a follow-up message.
    pub fn steer_message(
        &mut self,
        message: &koko_protocol::composer::QueuedMessage,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live
            && let Ok(value) = serde_json::to_value(message)
        {
            self.call(
                &mut out,
                Pending::SteerMessage {
                    thread_id: message.thread_id.clone(),
                    message_id: message.id.clone(),
                },
                methods::threads::STEER,
                value,
            );
        }
        out
    }

    /// Enqueues a follow-up for delivery when the thread settles.
    pub fn queue_add(&mut self, message: &koko_protocol::composer::QueuedMessage) -> LinkOutput {
        self.queue_call(message, QueueOp::Add)
    }

    /// Replaces a queued follow-up.
    pub fn queue_update(&mut self, message: &koko_protocol::composer::QueuedMessage) -> LinkOutput {
        self.queue_call(message, QueueOp::Update)
    }

    fn queue_call(
        &mut self,
        message: &koko_protocol::composer::QueuedMessage,
        op: QueueOp,
    ) -> LinkOutput {
        let add = op == QueueOp::Add;
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live
            && let Ok(value) = serde_json::to_value(message)
        {
            let pending = if add {
                Pending::QueueAdd {
                    thread_id: message.thread_id.clone(),
                    message_id: message.id.clone(),
                }
            } else {
                Pending::QueueUpdate {
                    thread_id: message.thread_id.clone(),
                    message_id: message.id.clone(),
                }
            };
            let method = if add {
                methods::queue::ADD
            } else {
                methods::queue::UPDATE
            };
            self.call(&mut out, pending, method, value);
        }
        out
    }

    /// Lists one thread's queued follow-ups.
    pub fn queue_list(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::QueueListParams {
                thread_id: Some(thread_id.to_string()),
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::QueueList {
                        thread_id: thread_id.to_string(),
                    },
                    methods::queue::LIST,
                    value,
                );
            }
        }
        out
    }

    /// Removes a queued follow-up.
    pub fn queue_remove(&mut self, thread_id: &str, message_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::QueueRemoveParams {
                thread_id: thread_id.to_string(),
                id: message_id.to_string(),
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::QueueRemove {
                        thread_id: thread_id.to_string(),
                        message_id: message_id.to_string(),
                    },
                    methods::queue::REMOVE,
                    value,
                );
            }
        }
        out
    }

    /// Updates thread fields (title, pin, permission mode).
    pub fn update_thread(
        &mut self,
        params: &koko_protocol::composer::ThreadsUpdateParams,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live
            && let Ok(value) = serde_json::to_value(params)
        {
            self.call(
                &mut out,
                Pending::UpdateThread {
                    thread_id: params.thread_id.clone(),
                },
                methods::threads::UPDATE,
                value,
            );
        }
        out
    }

    /// Reads the thread's next-message target state.
    pub fn target_get(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::TargetGet {
                    thread_id: thread_id.to_string(),
                },
                methods::threads::TARGET_GET,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }

    /// Sets the thread's next-message target.
    pub fn target_set(
        &mut self,
        params: &koko_protocol::composer::ThreadTargetParams,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live
            && let Ok(value) = serde_json::to_value(params)
        {
            self.call(
                &mut out,
                Pending::TargetSet {
                    thread_id: params.thread_id.clone(),
                },
                methods::threads::TARGET_SET,
                value,
            );
        }
        out
    }

    /// Applies a pending permission-mode change.
    pub fn permissions_apply(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::PermissionsApply {
                    thread_id: thread_id.to_string(),
                },
                methods::threads::PERMISSIONS_APPLY,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }

    /// Loads provider statuses + catalogs.
    pub fn providers_list(&mut self, project_id: Option<&str>, force_refresh: bool) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::ProvidersListParams {
                project_id: project_id.map(str::to_string),
                force_refresh,
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::ProvidersList,
                    methods::providers::LIST,
                    value,
                );
            }
        }
        out
    }

    /// Resolves one account's catalog.
    pub fn accounts_catalog(
        &mut self,
        provider: &koko_protocol::model::ProviderInstance,
        project_id: Option<&str>,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::AccountsCatalogParams {
                provider: provider.clone(),
                project_id: project_id.map(str::to_string),
                force_refresh: false,
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::AccountsCatalog {
                        provider: provider.clone(),
                    },
                    methods::providers::ACCOUNTS_CATALOG,
                    value,
                );
            }
        }
        out
    }

    /// Loads configured accounts.
    pub fn accounts_list(&mut self) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::AccountsListParams::default();
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::AccountsList,
                    methods::providers::ACCOUNTS_LIST,
                    value,
                );
            }
        }
        out
    }

    /// Fuzzy file search for @mentions (echoes `query` back).
    pub fn files_search(
        &mut self,
        project_id: &str,
        query: &str,
        thread_id: Option<&str>,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::FilesSearchParams {
                project_id: project_id.to_string(),
                query: query.to_string(),
                limit: 30,
                thread_id: thread_id.map(str::to_string),
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::FilesSearch {
                        query: query.to_string(),
                    },
                    methods::files::SEARCH,
                    value,
                );
            }
        }
        out
    }

    /// Skills for one project/provider (`key` echoes back so the
    /// caller can drop stale answers).
    pub fn skills_list(
        &mut self,
        key: &str,
        params: &koko_protocol::composer::SkillsListParams,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live
            && let Ok(value) = serde_json::to_value(params)
        {
            self.call(
                &mut out,
                Pending::SkillsList {
                    key: key.to_string(),
                },
                methods::skills::LIST,
                value,
            );
        }
        out
    }

    /// Project-scoped thread search for @mentions.
    pub fn search_threads_scoped(&mut self, project_id: &str, query: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::model::ThreadsSearchParams {
                project_id: Some(project_id.to_string()),
                all_projects: false,
                query: Some(query.to_string()),
                include_archived: false,
                cursor: None,
                limit: 20,
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::MentionSearch {
                        query: query.to_string(),
                    },
                    methods::threads::SEARCH,
                    value,
                );
            }
        }
        out
    }

    /// Branch list for the draft checkout chip.
    pub fn git_branches(&mut self, project_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::GitBranchesParams {
                project_id: project_id.to_string(),
                repo: None,
                fetch: false,
                include_remote: false,
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::GitBranches {
                        project_id: project_id.to_string(),
                    },
                    methods::git::BRANCHES,
                    value,
                );
            }
        }
        out
    }

    /// Skips the rest of a worktree seeding step.
    pub fn workspace_skip(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::WorkspaceSkip {
                    thread_id: thread_id.to_string(),
                },
                methods::threads::WORKSPACE_SKIP,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }

    /// Compacts the thread's context (`/compact`).
    pub fn compact(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::Compact {
                    thread_id: thread_id.to_string(),
                },
                methods::threads::COMPACT,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }

    /// Starts a fresh provider session (`/clear`).
    pub fn session_clear(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::SessionClear {
                    thread_id: thread_id.to_string(),
                },
                methods::threads::SESSION_CLEAR,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }

    /// One inbound text frame.
    pub fn on_frame(&mut self, text: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Dead {
            return out;
        }
        let Ok(inbound) = serde_json::from_str::<Inbound>(text) else {
            return out; // Unparseable frame: ignore, never fatal.
        };
        match inbound {
            Inbound::Response(resp) => self.on_response(resp, &mut out),
            Inbound::Notification(n) => self.on_notification(&n.method, n.params, &mut out),
        }
        out
    }

    /// Whether the session sequence completed.
    pub fn is_live(&self) -> bool {
        self.stage == Stage::Live
    }

    /// Last applied event seq (the resubscribe cursor).
    pub fn last_seq(&self) -> i64 {
        self.last_seq
    }

    fn call(&mut self, out: &mut LinkOutput, kind: Pending, method: &str, params: Value) {
        let id = self.next_id;
        self.next_id += 1;
        self.pending.insert(id, kind);
        let req = Request::new(RequestId::Number(id), method, params);
        if let Ok(frame) = serde_json::to_string(&req) {
            out.send.push(frame);
        }
    }

    fn fail(&mut self, out: &mut LinkOutput, message: String, severity: FailureSeverity) {
        let fatal = severity == FailureSeverity::Fatal;
        if fatal {
            self.stage = Stage::Dead;
        }
        out.events.push(LinkEvent::Failed { message, fatal });
    }

    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )] // one arm per pending kind, by design
    fn on_response(&mut self, resp: koko_protocol::envelope::Response, out: &mut LinkOutput) {
        let RequestId::Number(id) = resp.id else {
            return;
        };
        let Some(kind) = self.pending.remove(&id) else {
            return;
        };
        if let Some(err) = resp.error {
            self.on_call_error(kind, err, out);
            return;
        }
        let Some(result) = resp.result else { return };
        match kind {
            Pending::Info => self.on_info(result, out),
            Pending::Projects => {
                if let Ok(details) = serde_json::from_value::<
                    koko_protocol::projects::ProjectsListDetailResult,
                >(result.clone())
                {
                    out.events.push(LinkEvent::ProjectDetails(details.projects));
                }
                if let Ok(list) = serde_json::from_value::<ProjectsListResult>(result) {
                    out.events.push(LinkEvent::Projects(list.projects));
                    self.list_done(out);
                }
            }
            Pending::ProjectsRefresh => {
                if let Ok(details) = serde_json::from_value::<
                    koko_protocol::projects::ProjectsListDetailResult,
                >(result.clone())
                {
                    out.events.push(LinkEvent::ProjectDetails(details.projects));
                }
                if let Ok(list) = serde_json::from_value::<ProjectsListResult>(result) {
                    out.events.push(LinkEvent::Projects(list.projects));
                }
            }
            Pending::Threads => {
                let org = decode_org_list(&result);
                if let Ok(list) = serde_json::from_value::<ThreadsListResult>(result) {
                    self.head_seq = list.head_seq.unwrap_or(0);
                    self.last_seq = self.head_seq;
                    out.events.push(LinkEvent::Threads {
                        list: Box::new(list),
                        org,
                    });
                    self.list_done(out);
                }
            }
            Pending::ThreadsRefresh => {
                let org = decode_org_list(&result);
                if let Ok(list) = serde_json::from_value::<ThreadsListResult>(result) {
                    if let Some(head) = list.head_seq {
                        self.head_seq = head;
                        self.last_seq = self.last_seq.max(head);
                    }
                    out.events.push(LinkEvent::ThreadsRefreshed {
                        list: Box::new(list),
                        org,
                    });
                }
            }
            Pending::Search => {
                if let Ok(result) =
                    serde_json::from_value::<koko_protocol::model::ThreadsSearchResult>(result)
                {
                    out.events.push(LinkEvent::SearchResults(result.threads));
                }
            }
            Pending::Subscribe => {
                if let Ok(sub) = serde_json::from_value::<EventsSubscribeResult>(result) {
                    self.subscription_id = Some(sub.subscription_id.clone());
                    self.head_seq = sub.head_seq;
                    if !sub.replay_ready {
                        self.stage = Stage::Live;
                        out.events.push(LinkEvent::Live {
                            subscription_id: sub.subscription_id,
                            head_seq: sub.head_seq,
                        });
                    }
                }
            }
            Pending::GetThread { .. }
            | Pending::ToolOutput { .. }
            | Pending::TurnDiff { .. }
            | Pending::FilePatch { .. }
            | Pending::ThreadSubscribe { .. } => {
                self.on_transcript_response(kind, result, out);
            }
            Pending::Surface { .. } => {
                Self::on_surface_response(kind, result, out);
            }
            Pending::ApprovalRespond { .. }
            | Pending::ApprovalsList
            | Pending::ThreadAnswer { .. }
            | Pending::RequestsProgress
            | Pending::RequestsAct { .. }
            | Pending::Revert { .. } => {
                Self::on_request_response(kind, result, out);
            }
            Pending::CreateThread { .. }
            | Pending::SendMessage { .. }
            | Pending::SteerMessage { .. }
            | Pending::QueueAdd { .. }
            | Pending::QueueUpdate { .. }
            | Pending::QueueList { .. }
            | Pending::QueueRemove { .. }
            | Pending::Interrupt { .. }
            | Pending::UpdateThread { .. }
            | Pending::TargetGet { .. }
            | Pending::TargetSet { .. }
            | Pending::PermissionsApply { .. }
            | Pending::ProvidersList
            | Pending::AccountsCatalog { .. }
            | Pending::AccountsList
            | Pending::FilesSearch { .. }
            | Pending::SkillsList { .. }
            | Pending::MentionSearch { .. }
            | Pending::GitBranches { .. }
            | Pending::WorkspaceSkip { .. }
            | Pending::Compact { .. }
            | Pending::SessionClear { .. } => {
                self.on_composer_response(kind, result, out);
            }
            Pending::Call { method } => {
                out.events.push(LinkEvent::CallSucceeded { method, result });
            }
            Pending::Dock(pending) => Self::on_dock_response(pending, result, out),
            Pending::M8 {
                method,
                thread_id,
                seq,
                offset,
            } => {
                if !self.m8_stale(&method, seq) {
                    on_m8_response(&method, thread_id, offset, result, out);
                }
            }
            Pending::Heartbeat | Pending::FireAndForget => {}
        }
    }

    /// Delivers a dock success typed, or as an inline
    /// `DockFailed` when the payload does not decode.
    fn on_dock_response(pending: crate::dock::DockPending, result: Value, out: &mut LinkOutput) {
        match crate::dock::decode_dock_result(pending.method, result) {
            Ok(result) => out.events.push(LinkEvent::Dock {
                method: pending.method,
                context: pending.context,
                result: Box::new(result),
            }),
            Err(err) => out.events.push(LinkEvent::DockFailed {
                method: pending.method,
                context: pending.context,
                message: err.to_string(),
            }),
        }
    }

    /// Routes a call's error. Transcript support fetches fail
    /// silently, like the reference: a failed diff is no card, a
    /// failed hydration keeps the omitted row, a failed older page
    /// becomes the retry row. None of them is a connection failure.
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    fn on_call_error(
        &mut self,
        kind: Pending,
        err: koko_protocol::envelope::RpcError,
        out: &mut LinkOutput,
    ) {
        let problem = err.problem();
        let fatal = matches!(err.code, -32001 | -32002)
            || problem
                .as_ref()
                .is_some_and(|p| p.kind == "permission" && !p.retryable);
        let message = problem
            .and_then(|p| p.title.or(p.hint))
            .unwrap_or(err.message);
        match kind {
            Pending::TurnDiff { thread_id, turn_id } => {
                out.events
                    .push(LinkEvent::TurnDiffFailed { thread_id, turn_id });
            }
            Pending::FilePatch {
                thread_id,
                turn_id,
                path,
            } => {
                out.events.push(LinkEvent::FilePatchFailed {
                    thread_id,
                    turn_id,
                    path,
                });
            }
            Pending::ApprovalRespond { approval_id } | Pending::RequestsAct { approval_id } => {
                out.events.push(LinkEvent::RequestFailed {
                    approval_id,
                    message,
                });
            }
            Pending::ThreadAnswer { request_id } => {
                out.events.push(LinkEvent::RequestFailed {
                    approval_id: request_id,
                    message,
                });
            }
            Pending::Revert { thread_id, turn_id } => {
                out.events.push(LinkEvent::RevertFailed {
                    thread_id,
                    turn_id,
                    message,
                });
            }
            Pending::ApprovalsList | Pending::RequestsProgress | Pending::FireAndForget => {}
            Pending::Surface { tag } => {
                out.events.push(LinkEvent::SurfaceFailed { tag, message });
            }
            Pending::ToolOutput {
                thread_id,
                tool_call_id,
            } => {
                out.events.push(LinkEvent::ToolOutputFailed {
                    thread_id,
                    tool_call_id,
                });
            }
            Pending::GetThread { thread_id, page } => {
                out.events.push(LinkEvent::ThreadLoadFailed {
                    thread_id,
                    page,
                    message,
                });
            }
            Pending::CreateThread {
                thread_id,
                message_id,
            }
            | Pending::SendMessage {
                thread_id,
                message_id,
            }
            | Pending::SteerMessage {
                thread_id,
                message_id,
            } => {
                out.events.push(LinkEvent::SendFailed {
                    thread_id,
                    message_id,
                    message,
                });
            }
            Pending::QueueAdd {
                thread_id,
                message_id,
            }
            | Pending::QueueUpdate {
                thread_id,
                message_id,
            }
            | Pending::QueueRemove {
                thread_id,
                message_id,
            } => {
                out.events.push(LinkEvent::QueueCallFailed {
                    thread_id,
                    message_id,
                    message,
                });
            }
            Pending::QueueList { thread_id }
            | Pending::Interrupt { thread_id }
            | Pending::UpdateThread { thread_id }
            | Pending::TargetGet { thread_id }
            | Pending::TargetSet { thread_id }
            | Pending::PermissionsApply { thread_id }
            | Pending::WorkspaceSkip { thread_id }
            | Pending::Compact { thread_id }
            | Pending::SessionClear { thread_id } => {
                out.events.push(LinkEvent::ComposerCallFailed {
                    thread_id: Some(thread_id),
                    message,
                });
            }
            Pending::M8 { method, seq, .. } => {
                if !self.m8_stale(&method, seq) {
                    out.events.push(LinkEvent::M8CallFailed { method, message });
                }
            }
            Pending::GitBranches { .. }
            | Pending::ProvidersList
            | Pending::AccountsCatalog { .. }
            | Pending::AccountsList
            | Pending::FilesSearch { .. }
            | Pending::SkillsList { .. }
            | Pending::MentionSearch { .. } => {
                out.events.push(LinkEvent::ComposerCallFailed {
                    thread_id: None,
                    message,
                });
            }
            Pending::Dock(pending) => {
                out.events.push(LinkEvent::DockFailed {
                    method: pending.method,
                    context: pending.context,
                    message,
                });
            }
            _ => self.fail(
                out,
                message,
                if fatal {
                    FailureSeverity::Fatal
                } else {
                    FailureSeverity::Recoverable
                },
            ),
        }
    }

    /// Handles transcript-call responses (split from `on_response`).
    fn on_transcript_response(&mut self, kind: Pending, result: Value, out: &mut LinkOutput) {
        match kind {
            Pending::GetThread { thread_id, page } => {
                if let Ok(snapshot) =
                    serde_json::from_value::<koko_protocol::transcript::ThreadsGetResult>(result)
                {
                    out.events.push(LinkEvent::ThreadSnapshot {
                        thread_id,
                        snapshot: Box::new(snapshot),
                        page,
                    });
                }
            }
            Pending::ToolOutput {
                thread_id,
                tool_call_id,
            } => {
                if let Ok(result) = serde_json::from_value::<
                    koko_protocol::transcript::ThreadsToolOutputResult,
                >(result)
                {
                    out.events.push(LinkEvent::ToolOutput {
                        thread_id,
                        tool_call_id,
                        result: Box::new(result),
                    });
                }
            }
            Pending::TurnDiff { thread_id, turn_id } => {
                if let Ok(diff) =
                    serde_json::from_value::<koko_protocol::transcript::ThreadsDiffResult>(result)
                {
                    out.events.push(LinkEvent::TurnDiff {
                        thread_id,
                        turn_id,
                        diff: Box::new(diff),
                    });
                }
            }
            Pending::FilePatch {
                thread_id,
                turn_id,
                path,
            } => {
                if let Ok(diff) =
                    serde_json::from_value::<koko_protocol::transcript::ThreadsDiffResult>(result)
                {
                    out.events.push(LinkEvent::FilePatch {
                        thread_id,
                        turn_id,
                        path,
                        diff: Box::new(diff),
                    });
                }
            }
            Pending::ThreadSubscribe { thread_id } => {
                if let Ok(sub) = serde_json::from_value::<EventsSubscribeResult>(result) {
                    self.thread_subscription =
                        Some((thread_id.clone(), sub.subscription_id.clone()));
                    out.events.push(LinkEvent::ThreadSubscribed {
                        thread_id,
                        subscription_id: sub.subscription_id,
                        head_seq: sub.head_seq,
                        snapshot: sub.snapshot,
                    });
                }
            }
            _ => {}
        }
    }

    /// Handles surface-call responses.
    fn on_surface_response(kind: Pending, result: Value, out: &mut LinkOutput) {
        if let Pending::Surface { tag } = kind {
            out.events.push(LinkEvent::Surface { tag, result });
        }
    }

    /// Handles request-call responses.
    fn on_request_response(kind: Pending, result: Value, out: &mut LinkOutput) {
        use koko_protocol::requests as r;
        match kind {
            Pending::ApprovalRespond { approval_id } | Pending::RequestsAct { approval_id } => {
                out.events.push(LinkEvent::RequestAnswered { approval_id });
            }
            Pending::ThreadAnswer { request_id } => {
                out.events.push(LinkEvent::RequestAnswered {
                    approval_id: request_id,
                });
            }
            Pending::ApprovalsList => {
                if let Ok(list) = serde_json::from_value::<r::ApprovalsListResult>(result) {
                    out.events.push(LinkEvent::ApprovalsListed {
                        approvals: list.approvals,
                    });
                }
            }
            Pending::RequestsProgress => {
                if let Ok(progress) = serde_json::from_value::<r::RequestsProgressResult>(result) {
                    for item in progress.items {
                        out.events.push(LinkEvent::RequestProgress {
                            progress: Box::new(item),
                        });
                    }
                }
            }
            Pending::Revert { thread_id, turn_id } => {
                let parsed =
                    serde_json::from_value::<r::ThreadsRevertResult>(result).unwrap_or_default();
                out.events.push(LinkEvent::Reverted {
                    thread_id,
                    turn_id,
                    result: Box::new(parsed),
                });
            }
            _ => {}
        }
    }

    /// Handles composer-call responses (split from `on_response`).
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    fn on_composer_response(&mut self, kind: Pending, result: Value, out: &mut LinkOutput) {
        use koko_protocol::composer as c;
        match kind {
            Pending::CreateThread { .. } => {
                let org = decode_org(&result);
                if let Ok(thread) =
                    serde_json::from_value::<koko_protocol::model::ThreadSummary>(result)
                {
                    out.events.push(LinkEvent::ThreadCreated {
                        thread: Box::new(thread),
                        org: Box::new(org),
                    });
                }
            }
            Pending::SendMessage {
                thread_id,
                message_id,
            }
            | Pending::SteerMessage {
                thread_id,
                message_id,
            } => {
                if let Ok(sent) = serde_json::from_value::<c::ThreadsSendResult>(result) {
                    out.events.push(LinkEvent::SendAccepted {
                        thread_id,
                        message_id: if sent.message_id.is_empty() {
                            message_id
                        } else {
                            sent.message_id
                        },
                        turn_id: sent.turn_id,
                        queued: sent.queued,
                    });
                }
            }
            Pending::QueueAdd { thread_id, .. }
            | Pending::QueueUpdate { thread_id, .. }
            | Pending::QueueRemove { thread_id, .. } => {
                // The queue events carry the new state; re-list to
                // reconcile ordering after our own mutation.
                let listed = self.queue_list(&thread_id);
                out.send.extend(listed.send);
                out.events.extend(listed.events);
            }
            Pending::QueueList { thread_id } => {
                if let Ok(list) = serde_json::from_value::<c::QueueListResult>(result) {
                    out.events.push(LinkEvent::QueueChanged {
                        thread_id,
                        messages: list.messages,
                    });
                }
            }
            Pending::UpdateThread { .. } | Pending::PermissionsApply { .. } => {
                let org = decode_org(&result);
                if let Ok(thread) =
                    serde_json::from_value::<koko_protocol::model::ThreadSummary>(result)
                {
                    out.events.push(LinkEvent::ThreadUpdated {
                        thread: Box::new(thread),
                        org: Box::new(org),
                    });
                }
            }
            Pending::TargetGet { thread_id } | Pending::TargetSet { thread_id } => {
                if let Ok(state) = serde_json::from_value::<c::ThreadTargetState>(result) {
                    out.events.push(LinkEvent::TargetState {
                        thread_id,
                        state: Box::new(state),
                    });
                }
            }
            Pending::ProvidersList => {
                if let Ok(list) = serde_json::from_value::<c::ProvidersListResult>(result) {
                    out.events.push(LinkEvent::Providers {
                        providers: list.providers,
                    });
                }
            }
            Pending::AccountsCatalog { provider } => {
                if let Ok(status) = serde_json::from_value::<c::ProviderStatus>(result) {
                    out.events.push(LinkEvent::AccountCatalog {
                        provider,
                        status: Box::new(status),
                    });
                }
            }
            Pending::AccountsList => {
                if let Ok(list) = serde_json::from_value::<c::AccountsListResult>(result) {
                    out.events.push(LinkEvent::Accounts {
                        accounts: list.accounts,
                    });
                }
            }
            Pending::FilesSearch { query } => {
                if let Ok(found) = serde_json::from_value::<c::FilesSearchResult>(result) {
                    out.events.push(LinkEvent::FilesFound {
                        query,
                        files: found.files,
                        total: found.total,
                    });
                }
            }
            Pending::SkillsList { key } => {
                if let Ok(list) = serde_json::from_value::<c::SkillsListResult>(result) {
                    out.events.push(LinkEvent::SkillsFound {
                        key,
                        skills: list.skills,
                    });
                }
            }
            Pending::MentionSearch { query } => {
                if let Ok(result) =
                    serde_json::from_value::<koko_protocol::model::ThreadsSearchResult>(result)
                {
                    out.events.push(LinkEvent::MentionThreads {
                        query,
                        hits: result.threads,
                    });
                }
            }
            Pending::GitBranches { project_id } => {
                if let Ok(branches) = serde_json::from_value::<c::GitBranchesResult>(result) {
                    out.events.push(LinkEvent::Branches {
                        project_id,
                        result: Box::new(branches),
                    });
                }
            }
            Pending::WorkspaceSkip { thread_id } => {
                if let Ok(skipped) = serde_json::from_value::<c::ThreadsWorkspaceSkipResult>(result)
                {
                    out.events.push(LinkEvent::WorkspaceSkipped {
                        thread_id,
                        skipped: skipped.skipped,
                    });
                }
            }
            Pending::Compact { thread_id } => {
                if let Ok(sent) = serde_json::from_value::<c::ThreadsSendResult>(result) {
                    out.events.push(LinkEvent::SendAccepted {
                        thread_id,
                        message_id: sent.message_id,
                        turn_id: sent.turn_id,
                        queued: sent.queued,
                    });
                }
            }
            _ => {}
        }
    }

    fn on_info(&mut self, result: Value, out: &mut LinkOutput) {
        let Ok(info) = serde_json::from_value::<DaemonInfo>(result) else {
            self.fail(
                out,
                "The daemon sent an unexpected reply.".to_string(),
                FailureSeverity::Fatal,
            );
            return;
        };
        if info.protocol_version != PROTOCOL_VERSION {
            self.fail(
                out,
                format!(
                    "This daemon speaks protocol {}, this app speaks {}. Update one of them.",
                    info.protocol_version, PROTOCOL_VERSION
                ),
                FailureSeverity::Fatal,
            );
            return;
        }
        self.stage = Stage::AwaitingLists;
        self.info = Some(info.clone());
        out.events.push(LinkEvent::Info(Box::new(info)));
        self.call(out, Pending::Projects, methods::projects::LIST, json!({}));
        self.call(out, Pending::Threads, methods::threads::LIST, json!({}));
    }

    fn list_done(&mut self, out: &mut LinkOutput) {
        self.lists_done += 1;
        if self.lists_done >= 2 && self.stage == Stage::AwaitingLists {
            self.stage = Stage::AwaitingSubscribe;
            let params = EventsSubscribeParams {
                thread_id: None,
                after_seq: Some(self.head_seq),
                include_tool_output: None,
                gap_snapshot: None,
            };
            if let Ok(params) = serde_json::to_value(params) {
                self.call(out, Pending::Subscribe, methods::events::SUBSCRIBE, params);
            }
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )] // one arm per notification, by design
    fn on_notification(&mut self, method: &str, params: Value, out: &mut LinkOutput) {
        match method {
            notifications::EVENT => {
                if let Ok(ev) = serde_json::from_value::<EventNotification>(params) {
                    if ev.event.seq > self.last_seq {
                        self.last_seq = ev.event.seq;
                    }
                    out.events.push(LinkEvent::Event(Box::new(ev)));
                }
            }
            notifications::EVENTS_READY => {
                if let Ok(ready) = serde_json::from_value::<EventsReady>(params) {
                    let is_thread_sub = self
                        .thread_subscription
                        .as_ref()
                        .is_some_and(|(_, id)| *id == ready.subscription_id);
                    if !is_thread_sub {
                        self.stage = Stage::Live;
                        out.events.push(LinkEvent::Live {
                            subscription_id: ready.subscription_id,
                            head_seq: ready.head_seq,
                        });
                    }
                }
            }
            notifications::EVENTS_LAGGED => out.events.push(LinkEvent::Lagged),
            methods::settings::CHANGED => {
                let settings = params.get("settings").cloned().unwrap_or(params);
                out.events.push(LinkEvent::SettingsChanged { settings });
            }
            methods::terminals::OUTPUT => {
                let terminal_id = params
                    .get("terminal_id")
                    .or_else(|| params.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let text = params
                    .get("text")
                    .or_else(|| params.get("data"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                out.events
                    .push(LinkEvent::TerminalOutput { terminal_id, text });
            }
            methods::usage::LIMITS_CHANGED => {
                out.events.push(LinkEvent::Surface {
                    tag: "usage.limits.changed".to_string(),
                    result: params,
                });
            }
            methods::requests::PROGRESS => {
                if let Ok(progress) =
                    serde_json::from_value::<koko_protocol::requests::RequestProgress>(params)
                {
                    out.events.push(LinkEvent::RequestProgress {
                        progress: Box::new(progress),
                    });
                }
            }
            notifications::WORKSPACE_PROGRESS => {
                if let Ok(progress) = serde_json::from_value::<
                    koko_protocol::composer::ThreadsWorkspaceProgress,
                >(params)
                {
                    out.events.push(LinkEvent::WorkspaceProgress {
                        progress: Box::new(progress),
                    });
                }
            }
            notifications::TERMINAL_OUTPUT => {
                // `terminal.output` carries base64 bytes; the shell
                // buffer consumes text, so decode here (lossy: a
                // split multi-byte sequence must not drop output).
                if let Ok(n) = serde_json::from_value::<
                    koko_protocol::dock::TerminalOutputNotification,
                >(params)
                {
                    let text = base64_decode(&n.data)
                        .map_or_default(|bytes| String::from_utf8_lossy(&bytes).into_owned());
                    out.events.push(LinkEvent::TerminalOutput {
                        terminal_id: n.terminal_id,
                        text,
                    });
                }
            }
            notifications::TERMINAL_EXITED => {
                if let Ok(n) = serde_json::from_value::<
                    koko_protocol::dock::TerminalExitedNotification,
                >(params)
                {
                    out.events.push(LinkEvent::TerminalExited(Box::new(n)));
                }
            }
            notifications::TERMINAL_ACTIVITY => {
                if let Ok(n) = serde_json::from_value::<
                    koko_protocol::dock::TerminalActivityNotification,
                >(params)
                {
                    out.events.push(LinkEvent::TerminalActivity(Box::new(n)));
                }
            }
            notifications::PREVIEW_OPEN_REQUESTED => {
                if let Ok(n) = serde_json::from_value::<
                    koko_protocol::dock::PreviewOpenRequestedNotification,
                >(params)
                {
                    out.events
                        .push(LinkEvent::PreviewOpenRequested(Box::new(n)));
                }
            }
            koko_protocol::projects::notifications::PROJECTS_CHANGED => {
                if let Ok(note) = serde_json::from_value::<
                    koko_protocol::projects::ProjectsChangedNotification,
                >(params)
                {
                    out.events.push(LinkEvent::ProjectsChanged(note.projects));
                }
            }
            koko_protocol::projects::notifications::SCHEDULES_CHANGED => {
                if let Ok(note) = serde_json::from_value::<
                    koko_protocol::projects::SchedulesChangedNotification,
                >(params)
                {
                    out.events.push(LinkEvent::SchedulesChanged(Box::new(note)));
                }
            }
            koko_protocol::projects::notifications::NOTES_CHANGED => {
                if let Ok(note) = serde_json::from_value::<
                    koko_protocol::projects::NotesChangedNotification,
                >(params)
                {
                    out.events.push(LinkEvent::NotesChanged(Box::new(note)));
                }
            }
            koko_protocol::projects::notifications::TASK_ITEMS_CHANGED => {
                if let Ok(note) = serde_json::from_value::<
                    koko_protocol::projects::TaskItemsChangedNotification,
                >(params)
                {
                    out.events.push(LinkEvent::TasksChanged(Box::new(note)));
                }
            }
            _ => {} // Unknown notifications are ignored, never fatal.
        }
    }
}

/// Org overlay from one thread payload; malformed org fields
/// fall back to unorganized (the summary row is never lost).
fn decode_org(value: &Value) -> koko_protocol::projects::ThreadOrg {
    let mut org: koko_protocol::projects::ThreadOrg =
        serde_json::from_value(value.clone()).unwrap_or_default();
    if org.id.is_empty()
        && let Some(id) = value.get("id").and_then(Value::as_str)
    {
        org.id = id.to_string();
    }
    org
}

/// Org overlays beside a `threads.list` result's summaries.
fn decode_org_list(result: &Value) -> Vec<koko_protocol::projects::ThreadOrg> {
    result
        .get("threads")
        .and_then(Value::as_array)
        .map_or_default(|rows| rows.iter().map(decode_org).collect())
}

/// Decodes one typed M8 answer into its event. Unknown/mutation
/// methods answer `M8CallDone` so the driver re-lists.
fn on_m8_response(
    method: &str,
    thread_id: Option<String>,
    offset: Option<u32>,
    result: Value,
    out: &mut LinkOutput,
) {
    use koko_protocol::projects as m8;
    // Undecodable payloads surface as M8CallFailed, never silent
    // empty pages: protocol drift must be visible on its surface.
    macro_rules! decode {
        ($t:ty) => {
            match serde_json::from_value::<$t>(result) {
                Ok(value) => value,
                Err(err) => {
                    out.events.push(LinkEvent::M8CallFailed {
                        method: method.to_string(),
                        message: format!("{method} response did not decode: {err}"),
                    });
                    return;
                }
            }
        };
    }
    match method {
        m8::methods::PROJECTS_LIST => {
            let list = decode!(m8::ProjectsListDetailResult);
            out.events.push(LinkEvent::ProjectDetails(list.projects));
        }
        m8::methods::SCHEDULES_LIST => {
            let list = decode!(m8::SchedulesListResult);
            out.events.push(LinkEvent::Schedules(Box::new(list)));
        }
        m8::methods::NOTES_LIST => {
            let list = decode!(m8::NotesListResult);
            out.events.push(LinkEvent::Notes(Box::new(list)));
        }
        m8::methods::TASKS_ITEMS_LIST => {
            let list = decode!(m8::TaskItemsListResult);
            out.events.push(LinkEvent::Tasks(Box::new(list)));
        }
        m8::methods::THREADS_SEARCH => {
            let page = decode!(m8::HistorySearchResult);
            out.events.push(LinkEvent::HistorySearch(Box::new(page)));
        }
        m8::methods::THREADS_FIND => {
            let page = decode!(m8::ThreadsFindResult);
            let thread_id = thread_id.unwrap_or_default();
            // Offset pages append; first pages replace. The
            // offset rides the event so core can drop a page
            // that does not continue the current search.
            match offset {
                Some(offset) if offset > 0 => out.events.push(LinkEvent::ThreadFindPage {
                    thread_id,
                    offset,
                    result: Box::new(page),
                }),
                _ => out.events.push(LinkEvent::ThreadFind {
                    thread_id,
                    result: Box::new(page),
                }),
            }
        }
        m8::methods::GIT_LOG => {
            let page = decode!(m8::GitLogResult);
            let thread_id = thread_id.unwrap_or_default();
            match offset {
                Some(offset) if offset > 0 => out.events.push(LinkEvent::GitLogPage {
                    thread_id,
                    offset,
                    result: Box::new(page),
                }),
                _ => out.events.push(LinkEvent::GitLog {
                    thread_id,
                    result: Box::new(page),
                }),
            }
        }
        m8::methods::SCHEDULES_PREVIEW => {
            let preview = decode!(m8::SchedulesPreviewResult);
            out.events
                .push(LinkEvent::SchedulePreview(Box::new(preview)));
        }
        m8::methods::PROJECTS_ROOTS_PREVIEW => {
            let preview = decode!(m8::ProjectsRootsPreviewResult);
            out.events.push(LinkEvent::RootsPreview(Box::new(preview)));
        }
        m8::methods::NOTES_GET => {
            let note = decode!(m8::NotesGetResult);
            out.events.push(LinkEvent::NoteDetail(Box::new(note)));
        }
        _ => on_m8_detail_response(method, result, out),
    }
}

/// Detail/search M8 answers (split from `on_m8_response`):
/// schedules/tasks get, notes search/tidy, project roots/
/// browse/scan/members/map, and thread org answers. Mutations
/// and unknown methods answer `M8CallDone` so the driver
/// re-lists.
fn on_m8_detail_response(method: &str, result: Value, out: &mut LinkOutput) {
    use koko_protocol::projects as m8;
    macro_rules! decode {
        ($t:ty) => {
            match serde_json::from_value::<$t>(result) {
                Ok(value) => value,
                Err(err) => {
                    out.events.push(LinkEvent::M8CallFailed {
                        method: method.to_string(),
                        message: format!("{method} response did not decode: {err}"),
                    });
                    return;
                }
            }
        };
    }
    match method {
        m8::methods::THREADS_UPDATE => {
            // Org actions answer the full thread; fold summary +
            // org now instead of waiting on `thread_updated`.
            let org = decode_org(&result);
            let thread = decode!(koko_protocol::model::ThreadSummary);
            out.events.push(LinkEvent::ThreadUpdated {
                thread: Box::new(thread),
                org: Box::new(org),
            });
        }
        m8::methods::THREADS_FORK => {
            let org = decode_org(&result);
            let thread = decode!(koko_protocol::model::ThreadSummary);
            out.events.push(LinkEvent::ThreadCreated {
                thread: Box::new(thread),
                org: Box::new(org),
            });
        }
        m8::methods::SCHEDULES_GET => {
            let detail = decode!(m8::ScheduleDetail);
            out.events.push(LinkEvent::ScheduleDetail(Box::new(detail)));
        }
        m8::methods::TASKS_ITEMS_GET => {
            let detail = decode!(m8::TaskItemsGetResult);
            out.events.push(LinkEvent::TaskDetail(Box::new(detail)));
        }
        m8::methods::NOTES_SEARCH => {
            let hits = decode!(m8::NotesSearchResult);
            out.events.push(LinkEvent::NotesSearch(Box::new(hits)));
        }
        m8::methods::NOTES_TIDY_OFFER | m8::methods::NOTES_TIDY_SNOOZE => {
            let offer = decode!(m8::TidyOffer);
            out.events.push(LinkEvent::NotesTidyOffer(Box::new(offer)));
        }
        m8::methods::PROJECTS_BROWSE => {
            let browse = decode!(m8::ProjectsBrowseResult);
            out.events.push(LinkEvent::ProjectsBrowse(Box::new(browse)));
        }
        m8::methods::PROJECTS_SCAN_REPOS => {
            let scan = decode!(m8::ProjectsScanReposResult);
            out.events.push(LinkEvent::ScanRepos(Box::new(scan)));
        }
        m8::methods::PROJECTS_MEMBERS_STATUS => {
            let status = decode!(m8::ProjectsMembersStatusResult);
            out.events.push(LinkEvent::MembersStatus(Box::new(status)));
        }
        m8::methods::PROJECTS_MAP => {
            let map = decode!(m8::ProjectsMapResult);
            out.events.push(LinkEvent::ProjectMap(Box::new(map)));
        }
        m8::methods::PROJECTS_ADD => {
            let project = decode!(m8::ProjectDetail);
            out.events.push(LinkEvent::ProjectAdded(Box::new(project)));
        }
        _ => out.events.push(LinkEvent::M8CallDone {
            method: method.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info_frame(id: i64) -> String {
        json!({
            "jsonrpc": "2.0", "id": id,
            "result": {
                "version": "0.1.6", "protocol_version": 1,
                "environment_id": "env-1", "hostname": "box", "os": "linux",
                "arch": "x86_64", "data_dir": "/tmp/k", "scopes": ["orchestration:read"],
                "started_at": "2026-12-09T00:00:00Z"
            }
        })
        .to_string()
    }

    #[test]
    fn session_sequence_reaches_live() {
        let mut link = Link::new();
        let out = link.on_open();
        assert_eq!(out.send.len(), 1);
        assert!(out.send[0].contains("daemon.info"));

        let out = link.on_frame(&info_frame(1));
        assert!(matches!(out.events[0], LinkEvent::Info(_)));
        assert_eq!(out.send.len(), 2); // projects + threads

        let out = link.on_frame(
            &json!({"id": 2, "result": {"projects": [{"id": "p1", "name": "Koko"}]}}).to_string(),
        );
        assert!(matches!(out.events[0], LinkEvent::ProjectDetails(_)));
        assert!(matches!(out.events[1], LinkEvent::Projects(_)));
        assert_eq!(out.send.len(), 0);

        let out =
            link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 41}}).to_string());
        assert!(matches!(
            &out.events[0],
            LinkEvent::Threads { list, .. } if list.head_seq == Some(41)
        ));
        assert_eq!(out.send.len(), 1);
        assert!(out.send[0].contains("events.subscribe"));
        assert!(out.send[0].contains("\"after_seq\":41"));

        let out = link.on_frame(
            &json!({"id": 4, "result": {"subscription_id": "s1", "head_seq": 41, "replay_ready": true}})
                .to_string(),
        );
        assert_eq!(out.events.len(), 0); // waits for events.ready

        let out = link.on_frame(
            &json!({"method": "events.ready", "params": {"subscription_id": "s1", "head_seq": 41}})
                .to_string(),
        );
        assert!(matches!(out.events[0], LinkEvent::Live { .. }));
        assert!(link.is_live());
    }

    #[test]
    fn protocol_mismatch_is_fatal() {
        let mut link = Link::new();
        link.on_open();
        let mut frame: Value = serde_json::from_str(&info_frame(1)).unwrap();
        frame["result"]["protocol_version"] = json!(2);
        let out = link.on_frame(&frame.to_string());
        assert!(matches!(
            out.events[0],
            LinkEvent::Failed { fatal: true, .. }
        ));
    }

    #[test]
    fn surface_calls_and_settings_notifications_fold() {
        let mut link = Link::new();
        link.on_open();
        link.on_frame(&info_frame(1));
        link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
        link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 5}}).to_string());
        link.on_frame(
            &json!({"id": 4, "result": {"subscription_id": "s1", "head_seq": 5, "replay_ready": false}})
                .to_string(),
        );
        assert!(link.is_live());
        let out = link.surface_call("settings.get", "settings.get", json!({}));
        assert_eq!(out.send.len(), 1);
        assert!(out.send[0].contains("settings.get"));
        let out = link.on_frame(&json!({"id": 5, "result": {"notifications": true}}).to_string());
        assert!(matches!(
            &out.events[0],
            LinkEvent::Surface { tag, result }
                if tag == "settings.get" && result["notifications"] == true
        ));
        let out = link.on_frame(
            &json!({"method": "settings.changed", "params": {"settings": {"notifications": false}}})
                .to_string(),
        );
        assert!(matches!(
            &out.events[0],
            LinkEvent::SettingsChanged { settings } if settings["notifications"] == false
        ));
        let out = link.on_frame(
            &json!({"method": "usage.limits.changed", "params": {"providers": []}}).to_string(),
        );
        assert!(matches!(
            &out.events[0],
            LinkEvent::Surface { tag, .. } if tag == "usage.limits.changed"
        ));
        link.surface_call("usage.limits", "usage.limits", json!({}));
        let out = link
            .on_frame(&json!({"id": 6, "error": {"code": -32000, "message": "nope"}}).to_string());
        assert!(matches!(
            &out.events[0],
            LinkEvent::SurfaceFailed { tag, .. } if tag == "usage.limits"
        ));
    }

    #[test]
    fn events_advance_last_seq_and_unknowns_are_ignored() {
        let mut link = Link::new();
        link.on_open();
        link.on_frame(&info_frame(1));
        link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
        link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 5}}).to_string());
        let out = link.on_frame(
            &json!({"method": "event", "params": {"subscription_id": "s1", "event": {"seq": 9, "kind": "thread.updated"}}})
                .to_string(),
        );
        assert!(matches!(out.events[0], LinkEvent::Event(_)));
        assert_eq!(link.last_seq(), 9);
        let out = link.on_frame(&json!({"method": "future.thing", "params": {}}).to_string());
        assert_eq!(out.events.len(), 0);
        let out = link.on_frame("not json");
        assert_eq!(out.events.len(), 0);
    }

    fn live_link() -> Link {
        let mut link = Link::new();
        link.on_open();
        link.on_frame(&info_frame(1));
        link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
        link.on_frame(
            &json!({"id": 3, "result": {"threads": [{
                "id": "t1", "title": "Work", "tags": ["urgent"],
                "snoozed_indefinitely": true
            }], "head_seq": 5}})
            .to_string(),
        );
        link.on_frame(
            &json!({"id": 4, "result": {"subscription_id": "s1", "head_seq": 5, "replay_ready": false}})
                .to_string(),
        );
        link.on_frame(
            &json!({"method": "events.ready",
                    "params": {"subscription_id": "s1", "head_seq": 5}})
            .to_string(),
        );
        assert!(link.is_live());
        link
    }

    #[test]
    fn dock_call_delivers_typed_result_with_context() {
        let mut link = live_link();
        let out = link.dock_call(
            "files.write",
            json!({"project_id": "p1", "path": "a.txt", "content": "hi"}),
            Some("a.txt".into()),
        );
        assert_eq!(out.send.len(), 1);
        assert!(out.send[0].contains("files.write"));
        let out =
            link.on_frame(&json!({"id": 5, "result": {"version": "v2", "size": 2}}).to_string());
        assert!(matches!(
            &out.events[0],
            LinkEvent::Dock { method, context, result }
                if *method == "files.write"
                    && context.as_deref() == Some("a.txt")
                    && matches!(&**result, crate::dock::DockResult::FilesWrite(w) if w.version == "v2")
        ));
    }

    #[test]
    fn dock_error_and_malformed_payload_are_inline_not_fatal() {
        let mut link = live_link();
        link.dock_call(
            "git.stage",
            json!({"thread_id": "t1", "paths": ["a.rs"]}),
            None,
        );
        let out = link.on_frame(
            &json!({"id": 5, "error": {"code": -32000, "message": "index locked"}}).to_string(),
        );
        assert!(matches!(
            &out.events[0],
            LinkEvent::DockFailed { method, message, .. }
                if *method == "git.stage" && message == "index locked"
        ));
        assert!(link.is_live());
        link.dock_call("git.status", json!({"thread_id": "t1"}), None);
        let out = link.on_frame(&json!({"id": 6, "result": {"is_git": "nope"}}).to_string());
        assert!(matches!(
            &out.events[0],
            LinkEvent::DockFailed { method, .. } if *method == "git.status"
        ));
        assert!(link.is_live());
    }

    #[test]
    fn dock_call_rejects_non_dock_methods_and_pre_live() {
        let mut link = Link::new();
        assert_eq!(link.dock_call("git.status", json!({}), None).send.len(), 0);
        let mut link = live_link();
        // Composer-typed and generic methods do not degrade to dock.
        assert_eq!(
            link.dock_call("git.branches", json!({}), None).send.len(),
            0
        );
        assert_eq!(
            link.dock_call("threads.archive", json!({}), None)
                .send
                .len(),
            0
        );
    }

    #[test]
    fn call_raw_delivers_success_payload() {
        let mut link = live_link();
        let out = link.call_raw("threads.archive", json!({"thread_id": "t1"}));
        assert_eq!(out.send.len(), 1);
        let out = link.on_frame(&json!({"id": 5, "result": {"archived": true}}).to_string());
        assert!(matches!(
            &out.events[0],
            LinkEvent::CallSucceeded { method, result }
                if method == "threads.archive" && result["archived"] == true
        ));
    }

    #[test]
    fn dock_notifications_are_typed() {
        let mut link = live_link();
        let out = link.on_frame(
            &json!({"method": "terminal.activity", "params": {"terminal_id": "term-1", "kind": "command_finished", "exit_code": 0}})
                .to_string(),
        );
        assert!(matches!(
            &out.events[0],
            LinkEvent::TerminalActivity(n) if n.terminal_id == "term-1"
        ));
        let out = link.on_frame(
            &json!({"method": "previews.open_requested", "params": {"thread_id": "t1", "target": "http://localhost:3000"}})
                .to_string(),
        );
        assert!(matches!(
            &out.events[0],
            LinkEvent::PreviewOpenRequested(n) if n.thread_id == "t1"
        ));
    }

    #[test]
    fn m8_calls_and_notifications_fold_typed() {
        let mut link = live_link();
        // Org rode beside the initial thread list.
        // (Asserted via a refresh round-trip below.)
        let out = link.refresh_m8_lists();
        assert_eq!(out.send.len(), 4);
        assert!(out.send[1].contains("schedules.list"));
        // ids: 5 projects, 6 schedules, 7 notes, 8 tasks
        let out = link.on_frame(
            &json!({"id": 6, "result": {"schedules": [{
                "id": "s1", "name": "Daily", "prompt": "p",
                "project_id": "p1",
                "provider": {"kind": "codex", "instance": "default"},
                "machine": {"kind": "home"},
                "timing": {"kind": "daily", "time": "09:00"},
                "enabled": true
            }]}})
            .to_string(),
        );
        assert!(matches!(&out.events[0], LinkEvent::Schedules(list)
            if list.schedules[0].name == "Daily"));
        // Mutation answers done; failure surfaces typed.
        let out = link.call_m8("schedules.run", json!({"id": "s1"}));
        assert_eq!(out.send.len(), 1);
        let out = link.on_frame(&json!({"id": 9, "result": {}}).to_string());
        assert!(matches!(&out.events[0], LinkEvent::M8CallDone { method }
            if method == "schedules.run"));
        link.call_m8("schedules.delete", json!({"id": "s1"}));
        let out = link
            .on_frame(&json!({"id": 10, "error": {"code": -32000, "message": "nope"}}).to_string());
        assert!(
            matches!(&out.events[0], LinkEvent::M8CallFailed { method, .. }
            if method == "schedules.delete")
        );
        // Changed notifications fold; unknown ones still ignored.
        let out = link.on_frame(
            &json!({"method": "schedules.changed",
                    "params": {"deleted_id": "s1", "attention": "paused"}})
            .to_string(),
        );
        assert!(matches!(&out.events[0], LinkEvent::SchedulesChanged(note)
            if note.deleted_id.as_deref() == Some("s1")));
        // History search page keeps its cursor.
        link.call_m8(
            "threads.search",
            json!({"all_projects": true, "archived_only": true}),
        );
        let out = link.on_frame(
            &json!({"id": 11, "result": {"threads": [], "next_cursor": "c2"}}).to_string(),
        );
        assert!(matches!(&out.events[0], LinkEvent::HistorySearch(page)
            if page.next_cursor.as_deref() == Some("c2")));
    }

    #[test]
    fn projects_add_group_answer_folds_typed() {
        let mut link = live_link();
        link.call_m8(
            "projects.add",
            json!({"path": "/home/u/group", "kind": "group",
                   "members": ["api", "web"]}),
        );
        let out = link.on_frame(
            &json!({"id": 5, "result": {
                "id": "p9", "name": "group", "path": "/home/u/group",
                "kind": "group",
                "members": [{"path": "api", "name": "api"},
                            {"path": "web", "name": "web"}]
            }})
            .to_string(),
        );
        assert!(matches!(&out.events[0], LinkEvent::ProjectAdded(project)
            if project.id == "p9"
                && project.kind == koko_protocol::projects::ProjectKind::Group
                && project.members.len() == 2));
        // A malformed add answer surfaces, never drops silently.
        link.call_m8("projects.add", json!({"path": "/x"}));
        let out = link.on_frame(&json!({"id": 6, "result": {"nope": true}}).to_string());
        assert!(
            matches!(&out.events[0], LinkEvent::M8CallFailed { method, .. }
            if method == "projects.add")
        );
    }

    #[test]
    fn terminal_output_notifications_decode_to_text() {
        let mut link = live_link();
        // `terminal.output` data is base64 ("hi\n").
        let out = link.on_frame(
            &json!({"method": "terminal.output",
                    "params": {"terminal_id": "t1", "data": "aGkK"}})
            .to_string(),
        );
        assert!(matches!(&out.events[0],
            LinkEvent::TerminalOutput { terminal_id, text }
            if terminal_id == "t1" && text == "hi\n"));
        // Legacy `terminals.output` carries plain text.
        let out = link.on_frame(
            &json!({"method": "terminals.output",
                    "params": {"terminal_id": "t1", "text": "yo"}})
            .to_string(),
        );
        assert!(matches!(&out.events[0],
            LinkEvent::TerminalOutput { text, .. } if text == "yo"));
        assert_eq!(base64_decode("aGk="), Some(b"hi".to_vec()));
        assert_eq!(base64_decode("aGk"), None);
        assert_eq!(base64_decode("a!=="), None);
    }

    #[test]
    fn m8_decode_failure_and_stale_search_surface_honestly() {
        let mut link = live_link();
        link.call_m8("schedules.list", json!({}));
        let out = link.on_frame(&json!({"id": 5, "result": {"schedules": "nope"}}).to_string());
        assert!(matches!(&out.events[0],
            LinkEvent::M8CallFailed { method, message }
            if method == "schedules.list" && message.contains("did not decode")));
        // Two palette queries: the older answer arriving last is dropped.
        link.call_m8("threads.search", json!({"query": "a"}));
        link.call_m8("threads.search", json!({"query": "ab"}));
        let out = link.on_frame(
            &json!({"id": 7, "result": {"threads": [], "next_cursor": "new"}}).to_string(),
        );
        assert!(matches!(&out.events[0], LinkEvent::HistorySearch(page)
            if page.next_cursor.as_deref() == Some("new")));
        let out = link.on_frame(
            &json!({"id": 6, "result": {"threads": [], "next_cursor": "old"}}).to_string(),
        );
        assert!(out.events.is_empty());
        // Same for commit-graph searches: only the latest page folds.
        link.call_m8("git.log", json!({"thread_id": "t1", "query": "a"}));
        link.call_m8("git.log", json!({"thread_id": "t1", "query": "ab"}));
        let out = link
            .on_frame(&json!({"id": 9, "result": {"commits": [], "branch": "new"}}).to_string());
        assert!(
            matches!(&out.events[0], LinkEvent::GitLog { thread_id, result }
            if thread_id == "t1" && result.branch.as_deref() == Some("new"))
        );
        let out = link
            .on_frame(&json!({"id": 8, "result": {"commits": [], "branch": "old"}}).to_string());
        assert!(out.events.is_empty());
    }

    #[test]
    fn m8_offset_pages_answer_page_events_and_find_stale_drops() {
        let mut link = live_link();
        // Next git.log page: offset rides the event so core
        // appends instead of replacing the graph.
        link.call_m8(
            "git.log",
            json!({"thread_id": "t1", "limit": 100, "offset": 100}),
        );
        let out = link
            .on_frame(&json!({"id": 5, "result": {"commits": [], "has_more": true}}).to_string());
        assert!(matches!(&out.events[0],
            LinkEvent::GitLogPage { thread_id, offset, result }
            if thread_id == "t1" && *offset == 100 && result.has_more));
        // First page (no offset) keeps the replace event.
        link.call_m8("git.log", json!({"thread_id": "t1", "limit": 100}));
        let out = link.on_frame(&json!({"id": 6, "result": {"commits": []}}).to_string());
        assert!(matches!(&out.events[0], LinkEvent::GitLog { .. }));
        // A restarted graph search stales an in-flight next
        // page from the previous search.
        link.call_m8("git.log", json!({"thread_id": "t1", "offset": 200}));
        link.call_m8("git.log", json!({"thread_id": "t1", "query": "new"}));
        let out = link.on_frame(&json!({"id": 7, "result": {"commits": []}}).to_string());
        assert!(out.events.is_empty(), "stale next page dropped");
        let out = link.on_frame(&json!({"id": 8, "result": {"commits": []}}).to_string());
        assert!(matches!(&out.events[0], LinkEvent::GitLog { .. }));
        // threads.find: stale query answers and errors drop
        // like palette/graph; offset pages answer page events.
        link.call_m8("threads.find", json!({"thread_id": "t1", "query": "a"}));
        link.call_m8(
            "threads.find",
            json!({"thread_id": "t1", "query": "ab", "offset": 500}),
        );
        let out = link
            .on_frame(&json!({"id": 9, "error": {"code": -32000, "message": "old"}}).to_string());
        assert!(out.events.is_empty(), "stale find error dropped");
        let out = link.on_frame(
            &json!({"id": 10, "result": {"hits": [], "truncated": true,
                    "total": 900, "through_seq": 3}})
            .to_string(),
        );
        assert!(matches!(&out.events[0],
            LinkEvent::ThreadFindPage { thread_id, offset, result }
            if thread_id == "t1" && *offset == 500
                && result.total == Some(900)));
        link.call_m8("threads.find", json!({"thread_id": "t1", "query": "ab"}));
        let out =
            link.on_frame(&json!({"id": 11, "result": {"hits": [], "through_seq": 3}}).to_string());
        assert!(matches!(&out.events[0], LinkEvent::ThreadFind { .. }));
    }

    #[test]
    fn m8_detail_and_org_answers_fold_typed() {
        let mut link = live_link();
        // schedules.get: detail + runs, not dropped to M8CallDone.
        link.call_m8("schedules.get", json!({"id": "s1"}));
        let out = link.on_frame(
            &json!({"id": 5, "result": {"schedule": {
                "id": "s1", "name": "Daily", "prompt": "p",
                "project_id": "p1",
                "provider": {"kind": "codex", "instance": "default"},
                "machine": {"kind": "home"},
                "timing": {"kind": "daily", "time": "09:00"},
                "enabled": true
            }, "runs": []}})
            .to_string(),
        );
        assert!(matches!(&out.events[0], LinkEvent::ScheduleDetail(d)
            if d.schedule.name == "Daily"));
        // threads.update (org action): summary + org fold at once.
        link.call_m8(
            "threads.update",
            json!({"thread_id": "t1", "tags": ["urgent"]}),
        );
        let out = link.on_frame(
            &json!({"id": 6, "result": {
                "id": "t1", "title": "Work", "tags": ["urgent"],
                "snoozed_indefinitely": true
            }})
            .to_string(),
        );
        assert!(matches!(&out.events[0],
            LinkEvent::ThreadUpdated { thread, org }
            if thread.id == "t1" && org.tags == ["urgent"]
                && org.snoozed_indefinitely));
        // notes.search: stale query answer dropped like palette.
        link.call_m8("notes.search", json!({"query": "a"}));
        link.call_m8("notes.search", json!({"query": "ab"}));
        let out = link.on_frame(
            &json!({"id": 8, "result": {"results": [
                {"id": "n1", "snippet": "ab"}]}})
            .to_string(),
        );
        assert!(matches!(&out.events[0], LinkEvent::NotesSearch(h)
            if h.results[0].id == "n1"));
        let out = link.on_frame(&json!({"id": 7, "result": {"results": []}}).to_string());
        assert!(out.events.is_empty());
        // tasks.items.get + roots preview decode typed.
        link.call_m8("tasks.items.get", json!({"id": "k1"}));
        let out = link.on_frame(&json!({"id": 9, "result": {"task": null}}).to_string());
        assert!(matches!(&out.events[0], LinkEvent::TaskDetail(d)
            if d.task.is_none()));
        link.call_m8("projects.roots.preview", json!({"project_id": "p1"}));
        let out = link
            .on_frame(&json!({"id": 10, "result": {"candidates": [], "revision": 3}}).to_string());
        assert!(matches!(&out.events[0], LinkEvent::RootsPreview(p)
            if p.revision == 3));
    }
}
