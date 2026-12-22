use koko_protocol::model::{DaemonInfo, EventNotification, ProjectSummary, ThreadsListResult};
use serde_json::Value;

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
