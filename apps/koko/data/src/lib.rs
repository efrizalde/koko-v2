//! The shell's data source: owns the daemon link through Exact's
//! host-run two-way socket (ADR 0003) and folds daemon state into
//! shell + sidebar view state (M2).
//!
//! Flow: the `link` resource answers `Later` with a ticket fetch
//! (`POST /session` with the stored bearer token — kokod's existing
//! header-less auth), then `Later` with the socket itself. `parse` is
//! the frame mapper: it feeds every frame to [`koko_client::link::Link`]
//! (the same pure state machine the tokio transport drives), sends the
//! frames the link emits, folds events into state, and wakes the view
//! resources through the `daemon` topic. Reconnects mint a fresh
//! ticket after jittered backoff; a `heartbeat` mutation (driven by a
//! Contract `every` timer) probes `daemon.info` every 20s.
//!
//! Sidebar state: thread/project lists fold from `threads.list`
//! (initial replace, then incremental `since_seq` refreshes) and from
//! `thread_created` / `thread_updated` / `thread_archived` events
//! (full-thread payloads). Activity-affecting events trigger an
//! incremental list refresh so glyphs and counts stay exact. Row
//! derivation lives in `koko_core::sidebar`; this crate only maps it
//! to Contract shapes. Sidebar UI state (collapsed projects, row
//! caps, Older groups, project order, filter) persists to app
//! storage (`app:/data/sidebar.json`); selection and search are
//! session state.
//!
//! Credentials: resolves the local endpoint from the daemon data dir
//! files / env (desktop dev path). The paired-device token in the
//! platform secret store lands with the settings milestone; tickets
//! are single-use and never logged.

use std::collections::{HashMap, HashSet};

use exact_runner::{
    Answer, Changed, DataError, DataSource, Outcome, Request, Socket, Store, Value,
};
use koko_client::backoff::Backoff;
use koko_client::connection::ConnectionState;
use koko_client::discovery::{Endpoint, resolve};
use koko_client::link::{Link, LinkEvent};
use koko_core::shell::{Banner, ShellInputs, ShellPhase, banner, phase};
use koko_core::sidebar::{
    GlyphState, SidebarFilter, SidebarInput, SidebarRow, SidebarSignals, ThreadFilterKind,
    build_rows,
};
use koko_core::transcript::{
    Block, RowContext, TranscriptState, build_rows as build_transcript_rows,
};
use koko_protocol::model::{
    ProjectSummary, ThreadActivitySummary, ThreadStatus, ThreadSummary, ThreadsListResult,
};
use serde_json::json;

#[allow(dead_code, clippy::all)]
mod shapes {
    include!(concat!(env!("OUT_DIR"), "/shapes.rs"));
}

mod composer;
use shapes::{ContractValue, LinkState, Reply, ShellState, SidebarRow as RowShape, TranscriptRow};

/// Topic the view resources observe; announced when daemon data changes.
const TOPIC: &str = "daemon";
/// App-storage file holding persisted sidebar UI state.
const SIDEBAR_STATE_PATH: &str = "app:/data/sidebar.json";

/// The shell's data source.
pub struct Koko {
    link: Link,
    socket: Option<Socket>,
    changed: Option<Changed>,
    endpoint: Option<Endpoint>,
    connection: ConnectionState,
    projects: Vec<ProjectSummary>,
    threads: Vec<ThreadSummary>,
    activity: HashMap<String, ThreadActivitySummary>,
    archived_counts: HashMap<String, u32>,
    omitted: HashMap<String, u32>,
    list_head: i64,
    refresh_in_flight: bool,
    lists_loaded: bool,
    ever_connected: bool,
    failure: Option<String>,
    fatal: bool,
    reconnect_now: bool,
    backoff: Backoff,
    attempt_started_ms: f64,
    machine_name: String,
    // Sidebar UI state.
    selected_id: Option<String>,
    draft_project_id: Option<String>,
    /// The user picked a draft target or thread; stop defaulting.
    draft_chosen: bool,
    collapsed: HashSet<String>,
    show_all: HashSet<String>,
    older_open: HashSet<String>,
    project_order: Vec<String>,
    filter: SidebarFilter,
    search: String,
    search_results: Vec<koko_protocol::model::ThreadSearchHit>,
    unread: HashSet<String>,
    /// Bell dismissals: thread id to dismissed `last_seq` (M5).
    attention_dismissals: HashMap<String, i64>,
    /// Explicit child-branch expansion by parent thread id (M5).
    children_expanded: HashMap<String, bool>,
    /// Child rows the reader dismissed from the sidebar (M5).
    dismissed_children: HashSet<String>,
    ui_loaded: bool,
    // Transcript state (M3).
    transcript: Option<TranscriptState>,
    /// Image cache: source key → data URL or `error:{status}`.
    image_cache: HashMap<String, String>,
    /// Image fetch currently in flight (source key).
    image_in_flight: Option<String>,
    /// A transcript announce is pending the next tick (66ms pacing).
    transcript_dirty: bool,
    last_transcript_announce_ms: f64,
    /// Last per-second elapsed-label announce for a running turn.
    last_elapsed_announce_ms: f64,
    /// Local UTC offset in minutes, from the framework clock.
    utc_offset_min: i64,
    /// Monotonic counter mixed into generated client ids (M4).
    id_counter: u64,
    /// Optimistic sends awaiting real events (M4).
    pending_sends: koko_core::composer::PendingSends,
    /// Composer state (M4).
    composer: composer::ComposerUi,
    /// Last unix-ms reading (for folds without a store).
    last_now_ms: i64,
}

impl Default for Koko {
    fn default() -> Self {
        Self {
            link: Link::new(),
            socket: None,
            changed: None,
            endpoint: None,
            connection: ConnectionState::Disconnected,
            projects: Vec::new(),
            threads: Vec::new(),
            activity: HashMap::new(),
            archived_counts: HashMap::new(),
            omitted: HashMap::new(),
            list_head: 0,
            refresh_in_flight: false,
            lists_loaded: false,
            ever_connected: false,
            failure: None,
            fatal: false,
            reconnect_now: false,
            backoff: Backoff::new(),
            attempt_started_ms: 0.0,
            machine_name: "This computer".to_string(),
            selected_id: None,
            draft_project_id: None,
            draft_chosen: false,
            collapsed: HashSet::new(),
            show_all: HashSet::new(),
            older_open: HashSet::new(),
            project_order: Vec::new(),
            filter: SidebarFilter::default(),
            search: String::new(),
            search_results: Vec::new(),
            unread: HashSet::new(),
            attention_dismissals: HashMap::new(),
            children_expanded: HashMap::new(),
            dismissed_children: HashSet::new(),
            ui_loaded: false,
            transcript: None,
            image_cache: HashMap::new(),
            image_in_flight: None,
            transcript_dirty: false,
            last_transcript_announce_ms: 0.0,
            last_elapsed_announce_ms: 0.0,
            utc_offset_min: 0,
            id_counter: 0,
            pending_sends: koko_core::composer::PendingSends::default(),
            composer: composer::ComposerUi::default(),
            last_now_ms: 0,
        }
    }
}

impl Koko {
    fn shell_inputs(&self, store: &Store) -> ShellInputs {
        ShellInputs {
            lists_loaded: self.lists_loaded,
            project_count: self
                .projects
                .iter()
                .filter(|p| !koko_protocol::model::is_free_chat_project(&p.id))
                .count(),
            thread_count: self.threads.len(),
            selected_thread: self.selected_id.clone(),
            // The onboarding surface lands in M5; until then the shell
            // behaves as post-onboarding (Draft), matching the
            // reference steady-state captures.
            onboarding_finished: true,
            ever_connected: self.ever_connected,
            connecting_for_ms: (exact_data::time::monotonic_ms(store) - self.attempt_started_ms)
                .max(0.0) as u64,
        }
    }

    fn selected_thread(&self) -> Option<&ThreadSummary> {
        let id = self.selected_id.as_deref()?;
        self.threads.iter().find(|t| t.id == id)
    }

    /// Next client-generated UUIDv7 (time + counter-mixed entropy;
    /// ids only need local uniqueness + daemon idempotence).
    fn next_id(&mut self, store: &Store) -> String {
        self.id_counter = self.id_counter.wrapping_add(1);
        let now_ms = exact_data::time::unix_ms(store) as u64;
        let mono = exact_data::time::monotonic_ms(store) as u64;
        let mut seed =
            now_ms ^ mono.rotate_left(17) ^ self.id_counter.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut bytes = [0u8; 10];
        for chunk in bytes.chunks_mut(8) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            chunk.copy_from_slice(&seed.to_le_bytes()[..chunk.len()]);
        }
        koko_core::composer::uuid_v7(now_ms, bytes)
    }

    fn shell_value(&self, store: &Store) -> Value {
        let inputs = self.shell_inputs(store);
        let show_spinner = matches!(
            phase(&self.connection, &inputs),
            ShellPhase::Connecting { show_spinner: true }
        );
        let phase = match phase(&self.connection, &inputs) {
            ShellPhase::Connecting { .. } => "connecting",
            ShellPhase::WelcomeEmpty => "welcome",
            ShellPhase::Draft => "draft",
            ShellPhase::ThreadOpen { .. } => "thread",
            ShellPhase::Unavailable => "unavailable",
        };
        let (banner, banner_message) =
            match banner(&self.connection, &inputs, self.failure.as_deref()) {
                Banner::Hidden => ("hidden", String::new()),
                Banner::Reconnecting => ("reconnecting", String::new()),
                Banner::Failed { message } => ("failed", message),
            };
        let connection = match self.connection {
            ConnectionState::Ready => "ready",
            ConnectionState::NeedsPairing => "needs-pairing",
            ConnectionState::Backoff { .. } => "backoff",
            _ => "connecting",
        };
        let draft_label = self
            .draft_project_id
            .as_deref()
            .and_then(|id| self.projects.iter().find(|p| p.id == id))
            .map_or_else(|| "Free chat".to_string(), |p| p.name.clone());
        let draft_project = self
            .draft_project_id
            .as_deref()
            .is_some_and(|id| self.projects.iter().any(|p| p.id == id));
        // Transcript scroll anchors for the rail + scroll-to-bottom
        // button: last row key, first/last user row keys.
        let (transcript_tail, transcript_first_user, transcript_last_user) = match &self.transcript
        {
            Some(state) => {
                let ctx = RowContext {
                    now_ms: exact_data::time::unix_ms(store) as i64,
                    utc_offset_min: self.utc_offset_min,
                    provider_label: self.selected_thread().map_or_else(String::new, |t| {
                        koko_core::sidebar::provider_label(&t.provider.kind).to_string()
                    }),
                    machine: None,
                    pending: self
                        .pending_sends
                        .for_thread(&state.thread_id)
                        .into_iter()
                        .cloned()
                        .collect(),
                    thread_is_subagent: self
                        .selected_thread()
                        .is_some_and(|t| t.subagent.is_some() || t.parent_thread_id.is_some()),
                    selected_thread_id: state.thread_id.clone(),
                };
                let rows = build_transcript_rows(state, &ctx);
                let tail = rows.last().map_or_else(String::new, |r| r.key.clone());
                let first_user = rows
                    .iter()
                    .find(|r| r.kind == "user")
                    .map_or_else(String::new, |r| r.key.clone());
                let last_user = rows
                    .iter()
                    .rev()
                    .find(|r| r.kind == "user")
                    .map_or_else(String::new, |r| r.key.clone());
                (tail, first_user, last_user)
            }
            None => (String::new(), String::new(), String::new()),
        };
        ShellState {
            phase: phase.to_string(),
            banner: banner.to_string(),
            banner_message,
            machine_name: self.machine_name.clone(),
            model_label: self.model_label(),
            connection: connection.to_string(),
            show_spinner,
            selected_id: self.selected_id.clone().unwrap_or_default(),
            selected_title: self
                .selected_thread()
                .map_or_else(String::new, |t| t.title.clone()),
            selected_provider: self.selected_thread().map_or_else(String::new, |t| {
                koko_core::sidebar::provider_label(&t.provider.kind).to_string()
            }),
            selected_running: self.selected_thread().is_some_and(|t| {
                matches!(
                    t.status,
                    koko_protocol::model::ThreadStatus::Running
                        | koko_protocol::model::ThreadStatus::AwaitingApproval
                )
            }),
            transcript_tail,
            transcript_first_user,
            transcript_last_user,
            draft_label,
            draft_project,
            filter_summary: koko_core::sidebar::filter_summary(&self.filter),
            agents: self.agent_kinds().join(","),
        }
        .to_value()
    }

    /// The draft page's Continue list: the draft target's most
    /// recent threads (free chats for a free-chat draft), top 3.
    fn continue_value(&self, store: &Store) -> Value {
        let now_ms = exact_data::time::unix_ms(store) as i64;
        let target = self.draft_project_id.as_deref();
        let mut threads: Vec<&koko_protocol::model::ThreadSummary> = self
            .threads
            .iter()
            .filter(|t| {
                t.status != koko_protocol::model::ThreadStatus::Archived
                    && !t.is_child()
                    && match target {
                        Some(id) => t.project_id == id,
                        None => koko_protocol::model::is_free_chat_project(&t.project_id),
                    }
            })
            .collect();
        threads.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| b.last_seq.cmp(&a.last_seq))
                .then_with(|| a.id.cmp(&b.id))
        });
        Value::list(
            threads
                .iter()
                .take(3)
                .map(|t| {
                    shapes::ContinueItem {
                        id: t.id.clone(),
                        title: if t.title.is_empty() {
                            "Untitled".to_string()
                        } else {
                            t.title.clone()
                        },
                        provider_kind: t.provider.kind.clone(),
                        time_label: koko_core::sidebar::relative_label(&t.updated_at, now_ms),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    fn agent_kinds(&self) -> Vec<String> {
        let mut kinds: Vec<String> = self
            .threads
            .iter()
            .map(|t| t.provider.kind.clone())
            .filter(|k| !k.is_empty())
            .collect();
        if let Some(agent) = &self.filter.agent {
            kinds.push(agent.clone());
        }
        kinds.sort();
        kinds.dedup();
        kinds.sort_by(|a, b| {
            koko_core::sidebar::provider_label(a).cmp(koko_core::sidebar::provider_label(b))
        });
        kinds
    }

    fn rows_value(&self) -> Value {
        let draft_projects: HashSet<String> = self
            .composer
            .drafts
            .iter()
            .filter(|(_, draft)| !draft.is_empty())
            .filter_map(|(key, _)| {
                if let Some(project) = key
                    .strip_prefix("project:")
                    .or_else(|| key.strip_prefix("coordinator:"))
                {
                    Some(project.to_string())
                } else if let Some(thread) = key.strip_prefix("thread:") {
                    self.threads
                        .iter()
                        .find(|t| t.id == thread)
                        .map(|t| t.project_id.clone())
                } else {
                    None
                }
            })
            .collect();
        let input = SidebarInput {
            projects: &self.projects,
            threads: &self.threads,
            activity: &self.activity,
            selected_id: self.selected_id.as_deref(),
            draft_project_id: self.draft_project_id.as_deref(),
            collapsed: &self.collapsed,
            show_all: &self.show_all,
            older_open: &self.older_open,
            project_order: &self.project_order,
            filter: &self.filter,
            // Search is the command palette, not a sidebar filter.
            search: "",
            unread: &self.unread,
            archived_counts: &self.archived_counts,
            omitted: &self.omitted,
            space_name: None,
            signals: SidebarSignals {
                attention_dismissals: &self.attention_dismissals,
                children_expanded: &self.children_expanded,
                dismissed_children: &self.dismissed_children,
                draft_projects: &draft_projects,
                now_ms: self.last_now_ms,
            },
        };
        Value::list(build_rows(&input).iter().map(row_shape).collect())
    }

    fn link_value(&self) -> Value {
        let connection = match self.connection {
            ConnectionState::Ready => "ready",
            ConnectionState::NeedsPairing => "needs-pairing",
            ConnectionState::Backoff { .. } => "backoff",
            _ => "connecting",
        };
        LinkState {
            connection: connection.to_string(),
        }
        .to_value()
    }

    fn endpoint(&mut self) -> Result<&Endpoint, String> {
        if self.endpoint.is_none() {
            let dir = std::env::var_os("KOKO_DATA_DIR").map(std::path::PathBuf::from);
            match resolve(dir.as_deref()) {
                Ok(ep) => self.endpoint = Some(ep),
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(self.endpoint.as_ref().expect("resolved above"))
    }

    fn ticket_request(&mut self, store: &Store, delay_ms: u64) -> Result<Request, DataError> {
        let ep = self.endpoint().map_err(DataError::Unavailable)?.clone();
        let http_base = ep
            .ws_url
            .replacen("ws://", "http://", 1)
            .replacen("wss://", "https://", 1);
        let session_url = format!("{}/session", http_base.trim_end_matches("/ws"));
        self.attempt_started_ms = exact_data::time::monotonic_ms(store);
        self.connection = ConnectionState::Connecting;
        let req = Request::post_json(&session_url, "{}")
            .header("authorization", &format!("Bearer {}", ep.token))
            .timeout(10_000);
        if delay_ms > 0 {
            let due = (self.attempt_started_ms as u64).saturating_add(delay_ms);
            Ok(req.due(due))
        } else {
            Ok(req)
        }
    }

    fn retry(&mut self, store: &Store) -> Result<Answer, DataError> {
        let delay = if self.reconnect_now {
            self.reconnect_now = false;
            self.backoff.reset();
            0
        } else {
            // Deterministic jitter source: the runner clock's fractional
            // part. Backoff shape (500ms -> 15s) matches the reference.
            let frac = exact_data::time::monotonic_ms(store).fract().abs();
            self.backoff.next_delay(frac).as_millis() as u64
        };
        self.connection = ConnectionState::Backoff { delay_ms: delay };
        match self.ticket_request(store, delay) {
            Ok(req) => Ok(Answer::Later(req)),
            Err(_) => {
                self.endpoint = None;
                self.failure = Some("Koko's daemon isn't running on this computer.".to_string());
                Ok(Answer::Now(self.link_value()))
            }
        }
    }

    fn send_frames(&mut self, store: &mut Store, frames: &[String]) {
        if let Some(socket) = self.socket {
            for frame in frames {
                let _ = socket.send_text(store, frame);
            }
        }
    }

    fn announce(&self) {
        if let Some(changed) = &self.changed {
            changed.topic(TOPIC);
        }
    }

    fn apply_list(&mut self, list: &ThreadsListResult, incremental: bool) {
        if incremental {
            for t in &list.threads {
                self.upsert_thread(t.clone(), false);
            }
            // Activity: replace for returned threads, clear when absent.
            let returned: HashSet<&str> = list.threads.iter().map(|t| t.id.as_str()).collect();
            for a in &list.activity {
                self.activity.insert(a.thread_id.clone(), a.clone());
            }
            for id in returned {
                if !list.activity.iter().any(|a| a.thread_id == id) {
                    self.activity.remove(id);
                }
            }
        } else {
            self.threads = list.threads.clone();
            self.activity = list
                .activity
                .iter()
                .map(|a| (a.thread_id.clone(), a.clone()))
                .collect();
        }
        self.archived_counts = list
            .archived
            .iter()
            .map(|c| (c.project_id.clone(), c.count))
            .collect();
        self.omitted = list
            .omitted
            .iter()
            .map(|c| (c.project_id.clone(), c.count))
            .collect();
        if let Some(head) = list.head_seq {
            self.list_head = head;
        }
        self.lists_loaded = true;
    }

    /// Inserts or replaces a thread. Event payloads never carry
    /// `latest_reply_preview`; keep the listed one when the incoming
    /// copy lacks it. Returns frames to send (project refresh when
    /// the thread names an unknown project).
    fn upsert_thread(&mut self, mut thread: ThreadSummary, from_event: bool) -> Vec<String> {
        let mut frames = Vec::new();
        if thread.status == ThreadStatus::Archived {
            self.remove_thread(&thread.id);
            return frames;
        }
        if let Some(existing) = self.threads.iter_mut().find(|t| t.id == thread.id) {
            let was_busy = matches!(
                existing.status,
                ThreadStatus::Running | ThreadStatus::AwaitingApproval
            );
            if thread.latest_reply_preview.is_none() {
                thread.latest_reply_preview = existing.latest_reply_preview.clone();
            }
            let now_settled = matches!(thread.status, ThreadStatus::Idle | ThreadStatus::Failed);
            *existing = thread.clone();
            if from_event
                && was_busy
                && now_settled
                && self.selected_id.as_deref() != Some(thread.id.as_str())
            {
                self.unread.insert(thread.id.clone());
            }
        } else {
            self.threads.push(thread.clone());
        }
        if !koko_protocol::model::is_free_chat_project(&thread.project_id)
            && !self.projects.iter().any(|p| p.id == thread.project_id)
        {
            frames.extend(self.link.refresh_projects().send);
        }
        frames
    }

    fn remove_thread(&mut self, id: &str) {
        self.threads.retain(|t| t.id != id);
        self.activity.remove(id);
        self.unread.remove(id);
        if self.selected_id.as_deref() == Some(id) {
            self.selected_id = None;
        }
    }

    /// Until the user picks a thread or draft target, the Draft
    /// surface targets the first project (the reference steady
    /// state); with no projects it is a free chat.
    fn default_draft_target(&mut self) {
        if self.draft_chosen || self.selected_id.is_some() {
            return;
        }
        self.draft_project_id =
            koko_core::sidebar::order_projects(&self.projects, &self.project_order)
                .into_iter()
                .find(|p| !koko_protocol::model::is_free_chat_project(&p.id))
                .map(|p| p.id.clone());
    }

    fn request_refresh(&mut self) -> Vec<String> {
        if self.refresh_in_flight || !self.link.is_live() {
            return Vec::new();
        }
        self.refresh_in_flight = true;
        self.link.refresh_threads(Some(self.list_head)).send
    }

    /// Folds link events; returns extra frames to send (refreshes).
    fn fold(&mut self, events: Vec<LinkEvent>) -> Vec<String> {
        let mut frames = Vec::new();
        for event in events {
            frames.extend(self.fold_composer(&event));
            match event {
                LinkEvent::Info(info) => {
                    self.connection = ConnectionState::Authenticating;
                    if !info.hostname.is_empty() {
                        // Loopback keeps the reference "This computer"
                        // label; remote machines show their hostname.
                        let local = self.endpoint.as_ref().is_some_and(|ep| {
                            ep.ws_url.contains("127.0.0.1") || ep.ws_url.contains("localhost")
                        });
                        if !local {
                            self.machine_name = info.hostname.clone();
                        }
                    }
                }
                LinkEvent::Projects(projects) => {
                    self.projects = projects;
                    self.default_draft_target();
                    self.announce();
                }
                LinkEvent::Threads { list } => {
                    self.apply_list(&list, false);
                    self.announce();
                }
                LinkEvent::ThreadsRefreshed { list } => {
                    self.refresh_in_flight = false;
                    self.apply_list(&list, true);
                    self.announce();
                }
                LinkEvent::SearchResults(hits) => {
                    self.search_results = hits;
                    self.announce();
                }
                LinkEvent::ThreadSnapshot {
                    thread_id,
                    snapshot,
                    page,
                } => {
                    if self.selected_id.as_deref() == Some(thread_id.as_str()) {
                        if let Some(state) = &mut self.transcript {
                            if page {
                                state.prepend_page(&snapshot);
                            } else {
                                state.seed(&snapshot);
                            }
                        }
                        frames.extend(self.request_missing_diffs());
                        self.announce();
                    }
                }
                LinkEvent::ThreadSubscribed { snapshot, .. } => {
                    if let Some(snapshot) = snapshot {
                        if let Some(state) = &mut self.transcript {
                            state.seed(&snapshot);
                        }
                        frames.extend(self.request_missing_diffs());
                        self.announce();
                    }
                }
                LinkEvent::ToolOutput {
                    tool_call_id,
                    result,
                    ..
                } => {
                    if let Some(state) = &mut self.transcript {
                        state.hydrating.remove(&tool_call_id);
                        for block in &mut state.blocks {
                            if let Block::Tool {
                                call,
                                output,
                                stream,
                                output_omitted,
                                stream_omitted,
                                is_error,
                                ..
                            } = block
                            {
                                if call.id == tool_call_id {
                                    *output = Some(result.output.clone());
                                    *output_omitted = false;
                                    *stream_omitted = result.stream_omitted;
                                    *is_error = result.is_error;
                                    if let Some(s) = &result.stream {
                                        *stream = s.clone();
                                    }
                                }
                            }
                        }
                    }
                    self.announce();
                }
                LinkEvent::TurnDiff { turn_id, diff, .. } => {
                    if let Some(state) = &mut self.transcript {
                        let entry = state.diffs.entry(turn_id).or_default();
                        entry.diff = Some(*diff);
                    }
                    self.announce();
                }
                LinkEvent::TurnDiffFailed { turn_id, .. } => {
                    // Silent: no card, no banner (reference behaviour).
                    // `requested` stays set so the turn is not refetched.
                    if let Some(state) = &mut self.transcript {
                        let entry = state.diffs.entry(turn_id).or_default();
                        entry.requested = true;
                        entry.diff = None;
                    }
                }
                LinkEvent::ToolOutputFailed { tool_call_id, .. } => {
                    if let Some(state) = &mut self.transcript {
                        state.hydrating.remove(&tool_call_id);
                    }
                }
                LinkEvent::ThreadLoadFailed { page, message, .. } => {
                    if page {
                        if let Some(state) = &mut self.transcript {
                            if let Some(cursor) = state.page_in_flight.take() {
                                state.note_page_failed(cursor, message.clone());
                            }
                        }
                        self.announce();
                    } else {
                        self.failure = Some(message);
                    }
                }
                LinkEvent::Live { .. } => {
                    self.connection = ConnectionState::Ready;
                    self.ever_connected = true;
                    self.failure = None;
                    self.backoff.reset();
                    // Reopen the selected thread on a fresh session.
                    if let Some(id) = self.selected_id.clone() {
                        if self.transcript.is_none() {
                            self.transcript = Some(TranscriptState::new(&id));
                        }
                        let out = self.link.open_thread(&id);
                        frames.extend(out.send);
                    }
                    self.announce();
                }
                LinkEvent::Event(ev) => {
                    frames.extend(self.fold_event(&ev.event));
                }
                LinkEvent::Lagged => {
                    // Resubscribe by restarting the link on the same
                    // socket is not possible (subscribe is one-shot per
                    // link); reconnect for a fresh subscription.
                    self.reconnect_now = true;
                }
                LinkEvent::Failed { message, fatal } => {
                    self.refresh_in_flight = false;
                    if let Some(state) = &mut self.transcript {
                        if let Some(cursor) = state.page_in_flight.take() {
                            state.note_page_failed(cursor, message.clone());
                        }
                        state.hydrating.clear();
                    }
                    self.failure = Some(message);
                    if fatal {
                        self.fatal = true;
                        self.connection = ConnectionState::NeedsPairing;
                    }
                }
                _ => {}
            }
        }
        frames
    }

    fn fold_event(&mut self, event: &koko_protocol::model::RawEvent) -> Vec<String> {
        let mut frames = Vec::new();
        self.fold_composer_event(event);
        // Transcript fold for the open thread.
        if let Some(state) = &mut self.transcript {
            if event.thread_id.as_deref() == Some(state.thread_id.as_str()) {
                let decoded = koko_protocol::transcript::decode_event(&event.body);
                let turn_id = event
                    .body
                    .get("turn_id")
                    .and_then(serde_json::Value::as_str);
                let changed = state.apply_event(
                    event.seq,
                    turn_id,
                    event.at.as_deref().unwrap_or_default(),
                    &decoded,
                );
                if changed {
                    self.transcript_dirty = true;
                    match &decoded {
                        koko_protocol::transcript::TranscriptEvent::TurnCompleted { .. }
                        | koko_protocol::transcript::TranscriptEvent::TurnFailed { .. } => {
                            frames.extend(self.request_missing_diffs());
                        }
                        _ => {}
                    }
                }
            }
        }
        let kind = event.kind.as_deref().unwrap_or_default();
        match kind {
            "thread_created" | "thread_updated" => {
                if let Some(thread) = event.thread_payload() {
                    frames.extend(self.upsert_thread(thread, true));
                }
                self.announce();
                frames
            }
            "thread_archived" => {
                if let Some(id) = &event.thread_id {
                    self.remove_thread(id);
                }
                self.announce();
                // Counts change with archiving; refresh for exactness.
                frames.extend(self.request_refresh());
                frames
            }
            // Activity, pending requests, and reply previews move with
            // these; an incremental list read keeps glyphs exact.
            "runtime_task_updated"
            | "turn_started"
            | "turn_completed"
            | "turn_failed"
            | "request_created"
            | "request_resolved"
            | "message_queued"
            | "message_removed"
            | "message_queue_updated" => {
                frames.extend(self.request_refresh());
                frames
            }
            _ => frames,
        }
    }

    /// Requests turn diffs for settled turns that lack one
    /// (newest first, bounded).
    fn request_missing_diffs(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(state) = &mut self.transcript else {
            return frames;
        };
        let thread_id = state.thread_id.clone();
        let mut turns: Vec<String> = state
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::TurnEnd { turn_id, .. } => Some(turn_id.clone()),
                _ => None,
            })
            .collect();
        turns.reverse();
        let mut requested = 0;
        for turn_id in turns {
            if requested >= 10 {
                break;
            }
            let entry = state.diffs.entry(turn_id.clone()).or_default();
            if !entry.requested {
                entry.requested = true;
                requested += 1;
                let out = self.link.turn_diff(&thread_id, &turn_id, false);
                frames.extend(out.send);
            }
        }
        frames
    }

    /// Transcript rows for the shell, with image sources resolved
    /// through the cache (`extra` becomes a data URL or error
    /// marker). Returns the first unfetched image key, if any.
    fn transcript_value(&self, store: &Store) -> (Value, Option<String>) {
        let Some(state) = &self.transcript else {
            return (Value::list(vec![]), None);
        };
        let ctx = RowContext {
            now_ms: exact_data::time::unix_ms(store) as i64,
            utc_offset_min: self.utc_offset_min,
            provider_label: self.selected_thread().map_or_else(String::new, |t| {
                koko_core::sidebar::provider_label(&t.provider.kind).to_string()
            }),
            machine: None,
            pending: self
                .pending_sends
                .for_thread(&state.thread_id)
                .into_iter()
                .cloned()
                .collect(),
            thread_is_subagent: self
                .selected_thread()
                .is_some_and(|t| t.subagent.is_some() || t.parent_thread_id.is_some()),
            selected_thread_id: state.thread_id.clone(),
        };
        let mut missing = None;
        let rows = build_transcript_rows(state, &ctx)
            .into_iter()
            .map(|r| {
                let mut extra = r.extra.clone();
                let mut icon = r.icon.to_string();
                let mut detail = r.detail.clone();
                if r.kind == "image" || r.kind == "userimage" {
                    match self.resolve_image(&extra) {
                        Some(resolved) => {
                            if let Some(status) = resolved.strip_prefix("error:") {
                                icon = "error".to_string();
                                detail = match status {
                                    "404" => "Image not found. Retry once the agent has saved it."
                                        .to_string(),
                                    "413" => "Image is over 50 MB.".to_string(),
                                    "415" => "Unsupported image format.".to_string(),
                                    "401" | "403" => {
                                        "This computer's access was revoked. Pair it again."
                                            .to_string()
                                    }
                                    _ => "Couldn't load this image.".to_string(),
                                };
                                extra = String::new();
                            } else {
                                icon = "ready".to_string();
                                extra = resolved;
                            }
                        }
                        None => {
                            if missing.is_none() {
                                missing = Some(extra.clone());
                            }
                            icon = "loading".to_string();
                            extra = String::new();
                        }
                    }
                }
                TranscriptRow {
                    kind: r.kind.to_string(),
                    key: r.key,
                    text: r.text,
                    detail,
                    meta: r.meta,
                    toggle: r.toggle,
                    expanded: r.expanded,
                    live: r.live,
                    error: r.error,
                    icon,
                    extra,
                    tone: r.tone.to_string(),
                    indent: r.indent,
                }
                .to_value()
            })
            .collect();
        (Value::list(rows), missing)
    }

    /// Resolves an image source to a data URL / passthrough URL /
    /// error marker; `None` means a fetch is needed.
    fn resolve_image(&self, source: &str) -> Option<String> {
        if source.starts_with("data:")
            || source.starts_with("http://")
            || source.starts_with("https://")
        {
            return Some(source.to_string());
        }
        self.image_cache.get(source).cloned()
    }

    /// Builds the daemon HTTP request for an image source key
    /// (`asset:{id}` or a thread-file path).
    fn image_request(&mut self, source: &str) -> Option<Request> {
        let endpoint = self.endpoint().ok()?;
        let token = endpoint.token.clone();
        let base = endpoint
            .ws_url
            .replacen("ws://", "http://", 1)
            .replacen("wss://", "https://", 1)
            .trim_end_matches("/ws")
            .to_string();
        let url = if let Some(asset) = source.strip_prefix("asset:") {
            format!("{base}/assets/{asset}")
        } else {
            let thread_id = self.transcript.as_ref()?.thread_id.clone();
            format!(
                "{base}/threads/{thread_id}/image?path={}",
                url_encode(source)
            )
        };
        Some(
            Request::get(&url)
                .header("Authorization", &format!("Bearer {token}"))
                .timeout(30_000),
        )
    }

    fn ui_state_json(&self) -> String {
        json!({
            "collapsed": self.collapsed.iter().collect::<Vec<_>>(),
            "showAll": self.show_all.iter().collect::<Vec<_>>(),
            "olderOpen": self.older_open.iter().collect::<Vec<_>>(),
            "order": self.project_order,
            "filterKind": match self.filter.threads {
                ThreadFilterKind::All => "all",
                ThreadFilterKind::Pinned => "pinned",
                ThreadFilterKind::Working => "working",
            },
            "agent": self.filter.agent,
        })
        .to_string()
    }

    fn load_ui_state(&mut self, text: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
            return;
        };
        let set = |key: &str| -> HashSet<String> {
            v.get(key)
                .and_then(|a| a.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        self.collapsed = set("collapsed");
        self.show_all = set("showAll");
        self.older_open = set("olderOpen");
        self.project_order = v
            .get("order")
            .and_then(|a| a.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        self.filter.threads = match v.get("filterKind").and_then(|k| k.as_str()) {
            Some("pinned") => ThreadFilterKind::Pinned,
            Some("working") => ThreadFilterKind::Working,
            _ => ThreadFilterKind::All,
        };
        self.filter.agent = v.get("agent").and_then(|a| a.as_str()).map(str::to_string);
    }

    fn persist_ui(&self) -> Answer {
        Answer::Later(exact_data::storage::request(
            "fs.atomicWriteFile",
            json!({ "path": SIDEBAR_STATE_PATH, "text": self.ui_state_json() }),
        ))
    }

    fn toggle(set: &mut HashSet<String>, id: &str) {
        if !set.remove(id) {
            set.insert(id.to_string());
        }
    }
}

fn glyph_name(g: GlyphState) -> &'static str {
    match g {
        GlyphState::Pending => "pending",
        GlyphState::Working => "working",
        GlyphState::Failed => "failed",
        GlyphState::Monitoring => "monitoring",
        GlyphState::Unread => "unread",
        GlyphState::Pinned => "pinned",
        GlyphState::None => "none",
    }
}

fn row_shape(row: &SidebarRow) -> Value {
    let mut shape = RowShape {
        kind: String::new(),
        key: String::new(),
        id: String::new(),
        project_id: String::new(),
        title: String::new(),
        provider_kind: String::new(),
        glyph: "none".to_string(),
        badge: String::new(),
        selected: false,
        pinned: false,
        open: false,
        first: false,
        active: false,
        count: 0.0,
        expanded: false,
        older: false,
        clear_filter: false,
    };
    match row {
        SidebarRow::Label { space_name } => {
            shape.kind = "label".to_string();
            shape.key = "__projects".to_string();
            shape.title = space_name.clone().unwrap_or_else(|| "Projects".to_string());
        }
        SidebarRow::Message { text, clear_filter } => {
            shape.kind = "message".to_string();
            shape.key = "__message".to_string();
            shape.title = text.clone();
            shape.clear_filter = *clear_filter;
        }
        SidebarRow::Project {
            id,
            name,
            first,
            open,
            active,
            glyph,
            ..
        } => {
            shape.kind = "project".to_string();
            shape.key = id.clone();
            shape.id = id.clone();
            shape.project_id = id.clone();
            shape.title = name.clone();
            shape.first = *first;
            shape.open = *open;
            shape.active = *active;
            shape.glyph = glyph_name(*glyph).to_string();
        }
        SidebarRow::Thread {
            id,
            project_id,
            title,
            provider_kind,
            glyph,
            badge,
            selected,
            pinned,
            older,
            child_count,
            children_open,
            ..
        } => {
            shape.kind = "thread".to_string();
            shape.key = id.clone();
            shape.id = id.clone();
            shape.project_id = project_id.clone();
            shape.title = title.clone();
            shape.provider_kind = provider_kind.clone();
            shape.glyph = glyph_name(*glyph).to_string();
            shape.badge = badge.unwrap_or_default().to_string();
            shape.selected = *selected;
            shape.pinned = *pinned;
            shape.older = *older;
            shape.count = *child_count as f64;
            shape.expanded = *children_open;
        }
        SidebarRow::Child {
            id,
            project_id,
            title,
            provider_kind,
            glyph,
            badge,
            selected,
            child_count,
            children_open,
            ..
        } => {
            shape.kind = "child".to_string();
            shape.key = id.clone();
            shape.id = id.clone();
            shape.project_id = project_id.clone();
            shape.title = title.clone();
            shape.provider_kind = provider_kind.clone();
            shape.glyph = glyph_name(*glyph).to_string();
            shape.badge = badge.unwrap_or_default().to_string();
            shape.selected = *selected;
            shape.count = *child_count as f64;
            shape.expanded = *children_open;
        }
        SidebarRow::More {
            project_id,
            count,
            expanded,
            older,
        } => {
            shape.kind = "more".to_string();
            shape.key = format!(
                "{project_id}:{}",
                if *older { "older-more" } else { "more" }
            );
            shape.project_id = project_id.clone();
            shape.count = f64::from(*count);
            shape.expanded = *expanded;
            shape.older = *older;
        }
        SidebarRow::Older { project_id, open } => {
            shape.kind = "older".to_string();
            shape.key = format!("{project_id}:older");
            shape.project_id = project_id.clone();
            shape.open = *open;
        }
        SidebarRow::Archived { project_id } => {
            shape.kind = "archived".to_string();
            shape.key = format!("{project_id}:archived");
            shape.project_id = project_id.clone();
        }
        SidebarRow::NoThreads { project_id } => {
            shape.kind = "nothreads".to_string();
            shape.key = format!("{project_id}:empty");
            shape.project_id = project_id.clone();
        }
        SidebarRow::CreateCoordinator { project_id } => {
            shape.kind = "coordinator".to_string();
            shape.key = format!("{project_id}:coordinator");
            shape.project_id = project_id.clone();
            shape.title = "Create coordinator".to_string();
        }
        SidebarRow::Recents { open } => {
            shape.kind = "recents".to_string();
            shape.key = "__recents".to_string();
            shape.open = *open;
        }
    }
    shape.to_value()
}

fn arg_str(args: &[Value], index: usize) -> String {
    args.get(index)
        .map(|v| v.text().to_string())
        .unwrap_or_default()
}

fn arg_f64(args: &[Value], index: usize) -> f64 {
    match args.get(index) {
        Some(Value::Number(n)) => *n,
        _ => 0.0,
    }
}

impl DataSource for Koko {
    fn app_id(&self) -> &str {
        "day.efri.koko"
    }

    fn grants(&self) -> &str {
        "net.fetch http:\nnet.fetch https:\nnet.websocket ws:\nnet.websocket wss:\nsecret.keep daemon-token\nfs.read app:/data\nfs.write app:/data\nfs.read doc:/"
    }

    fn changes(&mut self, changed: Changed) {
        self.changed = Some(changed);
    }

    fn query(&mut self, source: &str, _args: &[Value]) -> Result<Value, DataError> {
        match source {
            // Bake/first frame: the connecting shell, no I/O.
            "shellState" => Ok(ShellState {
                phase: "connecting".to_string(),
                banner: "hidden".to_string(),
                banner_message: String::new(),
                machine_name: "This computer".to_string(),
                model_label: "GPT-6.1-Sol".to_string(),
                connection: "connecting".to_string(),
                show_spinner: false,
                selected_running: false,
                transcript_tail: String::new(),
                transcript_first_user: String::new(),
                transcript_last_user: String::new(),
                selected_id: String::new(),
                selected_title: String::new(),
                selected_provider: String::new(),
                draft_label: "Free chat".to_string(),
                draft_project: false,
                filter_summary: String::new(),
                agents: String::new(),
            }
            .to_value()),
            "link" => Ok(LinkState {
                connection: "connecting".to_string(),
            }
            .to_value()),
            "sidebarRows" => Ok(Value::list(vec![])),
            "transcriptRows" => Ok(Value::list(vec![])),
            "searchResults" => Ok(Value::list(vec![])),
            "continueItems" => Ok(Value::list(vec![])),
            "composerState" => Ok(self.composer_value()),
            "completionRows" | "attachmentRows" | "queueRows" | "modelRows" | "permissionRows"
            | "branchRows" | "quoteRows" | "contextRows" => Ok(Value::list(vec![])),
            _ => Err(DataError::UnknownSource(source.into())),
        }
    }

    fn answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        match source {
            "link" => {
                // Owns the ticket fetch + socket stream. Never
                // observes the topic, and a re-ask always restarts
                // the flow: answering Now while the stream is in
                // flight would make the runner forget it. Re-asks
                // come only from boot and the reconnect mutation.
                if self.fatal {
                    return Ok(Answer::Now(self.link_value()));
                }
                self.socket = None;
                match self.ticket_request(store, 0) {
                    Ok(req) => Ok(Answer::Later(req)),
                    Err(_) => {
                        // No daemon to talk to: the shell renders
                        // Unavailable (never fail the resource —
                        // bake and boot need a value). Reconnect
                        // refreshes this resource to retry.
                        self.endpoint = None;
                        self.connection = ConnectionState::Backoff { delay_ms: 0 };
                        self.failure =
                            Some("Koko's daemon isn't running on this computer.".to_string());
                        self.announce();
                        Ok(Answer::Now(self.link_value()))
                    }
                }
            }
            "shellState" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_value(store)))
            }
            "sidebarRows" => {
                store.observe_topic(TOPIC);
                if !self.ui_loaded {
                    // First ask loads persisted sidebar state; the
                    // parse returns the rows with it applied. Storage
                    // absent (build, storeless drive) reads as
                    // nothing kept.
                    return Ok(Answer::Later(exact_data::storage::request(
                        "fs.readFile",
                        json!({ "path": SIDEBAR_STATE_PATH }),
                    )));
                }
                Ok(Answer::Now(self.rows_value()))
            }
            "transcriptRows" => {
                store.observe_topic(TOPIC);
                let (value, missing) = self.transcript_value(store);
                // Fetch one missing image at a time; parse stores it
                // and re-answers, fetching the next.
                if let Some(source) = missing {
                    if self.image_in_flight.is_none() {
                        if let Some(request) = self.image_request(&source) {
                            self.image_in_flight = Some(source);
                            return Ok(Answer::Later(request));
                        }
                        self.image_cache.insert(source, "error:0".to_string());
                    }
                }
                Ok(Answer::Now(value))
            }
            "continueItems" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.continue_value(store)))
            }
            "searchResults" => {
                store.observe_topic(TOPIC);
                let now_ms = exact_data::time::unix_ms(store) as i64;
                Ok(Answer::Now(Value::list(
                    self.search_results
                        .iter()
                        .enumerate()
                        .map(|(index, hit)| {
                            let t = &hit.thread;
                            // The palette's relative formatter is
                            // lowercase ("now"), unlike Continue's.
                            let label = koko_core::sidebar::relative_label(&t.updated_at, now_ms);
                            let time_label = if label == "Now" {
                                "now".to_string()
                            } else {
                                label
                            };
                            shapes::SearchHit {
                                id: t.id.clone(),
                                title: if t.title.is_empty() {
                                    "Untitled".to_string()
                                } else {
                                    t.title.clone()
                                },
                                project_name: self
                                    .projects
                                    .iter()
                                    .find(|p| p.id == t.project_id)
                                    .map_or_else(String::new, |p| p.name.clone()),
                                provider_kind: t.provider.kind.clone(),
                                time_label,
                                snippet: hit.snippet.clone().unwrap_or_default(),
                                selected: index == 0,
                            }
                            .to_value()
                        })
                        .collect(),
                )))
            }
            "reconnect" => {
                self.reconnect_now = true;
                self.fatal = false;
                self.failure = None;
                if let Some(socket) = self.socket.take() {
                    // Closing ends the stream; parse(Closed) retries
                    // immediately because reconnect_now is set.
                    let _ = socket.close(store, 1000, "reconnect");
                } else {
                    // No live stream: the mutation refreshes the
                    // link resource, whose answer restarts the flow
                    // (and re-resolves the endpoint).
                    self.endpoint = None;
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "heartbeat" => {
                if self.socket.is_some() && self.link.is_live() {
                    let out = self.link.heartbeat();
                    self.send_frames(store, &out.send);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "sendDraft" => {
                let frames = self.composer_send(store, false);
                self.send_frames(store, &frames);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "selectThread" => {
                let id = arg_str(args, 0);
                self.unread.remove(&id);
                self.selected_id = Some(id.clone());
                self.draft_project_id = None;
                self.draft_chosen = true;
                self.transcript = Some(TranscriptState::new(&id));
                self.transcript_dirty = false;
                if self.link.is_live() {
                    let out = self.link.open_thread(&id);
                    self.send_frames(store, &out.send);
                }
                let frames = self.on_surface_changed();
                self.send_frames(store, &frames);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "newDraft" => {
                let project = arg_str(args, 0);
                self.selected_id = None;
                self.draft_chosen = true;
                self.transcript = None;
                if self.link.is_live() {
                    let out = self.link.close_thread();
                    self.send_frames(store, &out.send);
                }
                self.draft_project_id = if project.is_empty() {
                    None
                } else {
                    Some(project)
                };
                let frames = self.on_surface_changed();
                self.send_frames(store, &frames);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "toggleDisclosure" => {
                // args: disclosure key, current expanded state.
                let key = arg_str(args, 0);
                let expanded = matches!(args.get(1), Some(Value::Bool(true)));
                if let Some(state) = &mut self.transcript {
                    state.disclosures.insert(key.clone(), !expanded);
                    // Expanding a tool row hydrates an omitted result.
                    if !expanded {
                        if let Some(tool_id) = key.strip_prefix("tool:") {
                            let needs = state.blocks.iter().any(|b| match b {
                                Block::Tool {
                                    call,
                                    output_omitted,
                                    stream_omitted,
                                    ..
                                } => call.id == tool_id && (*output_omitted || *stream_omitted),
                                _ => false,
                            });
                            if needs && state.hydrating.insert(tool_id.to_string()) {
                                let thread_id = state.thread_id.clone();
                                let out = self.link.tool_output(&thread_id, tool_id, None);
                                self.send_frames(store, &out.send);
                            }
                        }
                    }
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "loadOlder" => {
                if let Some(state) = &mut self.transcript {
                    if let Some(before) = state.next_before_seq {
                        if state.page_in_flight.is_none() {
                            state.note_page_started(before);
                            let thread_id = state.thread_id.clone();
                            let through = state.through_seq;
                            let out = self.link.load_older(&thread_id, before, through);
                            self.send_frames(store, &out.send);
                        }
                    }
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "retryTurn" => {
                // Resend the failed turn's prompt as a new send.
                let message = self.transcript.as_ref().and_then(|state| {
                    state.blocks.iter().rev().find_map(|b| match b {
                        Block::User { message, .. } => {
                            Some(koko_protocol::transcript::UserMessage {
                                parts: message
                                    .parts
                                    .iter()
                                    .filter(|p| {
                                        !matches!(
                                            p,
                                            koko_protocol::transcript::ContentPart::Unknown
                                        )
                                    })
                                    .cloned()
                                    .collect(),
                            })
                        }
                        _ => None,
                    })
                });
                if let (Some(message), Some(thread_id)) = (message, self.selected_id.clone()) {
                    if self.link.is_live() {
                        let message_id = self.next_id(store);
                        self.pending_sends.add(koko_core::composer::PendingSend {
                            thread_id: thread_id.clone(),
                            message_id: message_id.clone(),
                            parts: message.parts.clone(),
                            delivery: koko_core::composer::Delivery::Send,
                            state: koko_core::composer::PendingState::Sending,
                            created_ms: exact_data::time::unix_ms(store) as i64,
                        });
                        let out = self.link.send_message(&thread_id, &message, &message_id);
                        self.send_frames(store, &out.send);
                    }
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "stopTurn" => {
                if let Some(thread_id) = self.selected_id.clone() {
                    if self.link.is_live() {
                        let out = self.link.interrupt(&thread_id);
                        self.send_frames(store, &out.send);
                    }
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "tick" => {
                self.last_now_ms = exact_data::time::unix_ms(store) as i64;
                // Flush paced transcript announces; elapsed labels
                // re-derive on the announce. The tick carries the
                // framework clock's UTC offset so row times render in
                // local time; an offset change re-renders the rows.
                let offset = arg_f64(args, 0) as i64;
                if offset != self.utc_offset_min {
                    self.utc_offset_min = offset;
                    self.transcript_dirty = true;
                }
                let now = exact_data::time::monotonic_ms(store);
                if self.transcript_dirty && now - self.last_transcript_announce_ms >= 66.0 {
                    self.transcript_dirty = false;
                    self.last_transcript_announce_ms = now;
                    self.last_elapsed_announce_ms = now;
                    self.announce();
                } else if self.selected_thread().is_some_and(|t| {
                    matches!(
                        t.status,
                        koko_protocol::model::ThreadStatus::Running
                            | koko_protocol::model::ThreadStatus::AwaitingApproval
                    )
                }) && now - self.last_elapsed_announce_ms >= 1000.0
                {
                    // A running turn's elapsed/silence labels advance
                    // once a second even when no events arrive. The
                    // tick mutation itself refreshes nothing: a
                    // per-tick row re-ask re-anchors the list to its
                    // end and fights the reader's scroll.
                    self.last_elapsed_announce_ms = now;
                    self.announce();
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "toggleProject" => {
                let id = arg_str(args, 0);
                Self::toggle(&mut self.collapsed, &id);
                Ok(self.persist_ui())
            }
            "toggleMore" => {
                let id = arg_str(args, 0);
                Self::toggle(&mut self.show_all, &id);
                Ok(self.persist_ui())
            }
            "toggleOlder" => {
                let id = arg_str(args, 0);
                Self::toggle(&mut self.older_open, &id);
                Ok(self.persist_ui())
            }
            "moveProject" => {
                // args: project id, direction (-1 up / +1 down).
                let id = arg_str(args, 0);
                let dir = match args.get(1) {
                    Some(Value::Number(n)) => *n as i64,
                    _ => 0,
                };
                let mut order: Vec<String> =
                    koko_core::sidebar::order_projects(&self.projects, &self.project_order)
                        .iter()
                        .map(|p| p.id.clone())
                        .collect();
                if let Some(pos) = order.iter().position(|p| p == &id) {
                    let target = (pos as i64 + dir).clamp(0, order.len() as i64 - 1) as usize;
                    let moved = order.remove(pos);
                    order.insert(target, moved);
                    self.project_order = order;
                }
                Ok(self.persist_ui())
            }
            "setFilter" => {
                // args: kind ("all"|"pinned"|"working"), agent ("" = none).
                self.filter.threads = match arg_str(args, 0).as_str() {
                    "pinned" => ThreadFilterKind::Pinned,
                    "working" => ThreadFilterKind::Working,
                    _ => ThreadFilterKind::All,
                };
                let agent = arg_str(args, 1);
                self.filter.agent = if agent.is_empty() { None } else { Some(agent) };
                Ok(self.persist_ui())
            }
            "setSearch" => {
                self.search = arg_str(args, 0);
                if self.search.trim().is_empty() {
                    self.search_results.clear();
                } else if self.link.is_live() {
                    let out = self.link.search_threads(&self.search);
                    self.send_frames(store, &out.send);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "pinThread" => {
                // args: thread id, pinned ("true"/"false" via bool arg).
                let id = arg_str(args, 0);
                let pinned = matches!(args.get(1), Some(Value::Bool(true)));
                if self.link.is_live() {
                    let out = self.link.call_raw(
                        "threads.update",
                        json!({ "thread_id": id, "pinned": pinned }),
                    );
                    self.send_frames(store, &out.send);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "archiveThread" => {
                let id = arg_str(args, 0);
                if self.link.is_live() {
                    let out = self
                        .link
                        .call_raw("threads.archive", json!({ "thread_id": id }));
                    self.send_frames(store, &out.send);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "composerState" => {
                store.observe_topic(TOPIC);
                if !self.composer.loaded {
                    return Ok(Answer::Later(exact_data::storage::request(
                        "fs.readFile",
                        json!({ "path": composer::COMPOSER_STATE_PATH }),
                    )));
                }
                Ok(Answer::Now(self.composer_value()))
            }
            "completionRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.completion_value()))
            }
            "attachmentRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.attachments_value()))
            }
            "queueRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.queue_value()))
            }
            "modelRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.models_value()))
            }
            "permissionRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.permissions_value()))
            }
            "contextRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.context_rows_value()))
            }
            "branchRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.branches_value()))
            }
            "quoteRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.quotes_value()))
            }
            _ => self.composer_answer(store, source, args),
        }
    }

    fn parse(
        &mut self,
        store: &mut Store,
        source: &str,
        _args: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        match source {
            "sidebarRows" => {
                // The persisted-state read. No storage here (build,
                // storeless drive): nothing kept.
                self.ui_loaded = true;
                if let Ok(result) = exact_data::storage::response(outcome) {
                    if let Some(b64) = result.get("base64").and_then(|b| b.as_str()) {
                        if let Ok(bytes) = base64_decode(b64) {
                            if let Ok(text) = String::from_utf8(bytes) {
                                self.load_ui_state(&text);
                            }
                        }
                    }
                }
                Ok(Answer::Now(self.rows_value()))
            }
            "toggleProject" | "toggleMore" | "toggleOlder" | "moveProject" | "setFilter" => {
                // Persist write landed (or storage is absent; the
                // in-memory state stands either way).
                let _ = exact_data::storage::response(outcome);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "transcriptRows" => {
                // An image fetch landed.
                if let Some(source) = self.image_in_flight.take() {
                    let resolved = match outcome {
                        Outcome::Response(resp) if resp.status == 200 => {
                            if resp.body.len() > 8 * 1024 * 1024 {
                                "error:413".to_string()
                            } else {
                                format!(
                                    "data:{};base64,{}",
                                    image_media_type(&resp.body),
                                    base64_encode(&resp.body)
                                )
                            }
                        }
                        Outcome::Response(resp) => format!("error:{}", resp.status),
                        _ => "error:0".to_string(),
                    };
                    self.image_cache.insert(source, resolved);
                }
                let (value, missing) = self.transcript_value(store);
                if let Some(next) = missing {
                    if let Some(request) = self.image_request(&next) {
                        self.image_in_flight = Some(next);
                        return Ok(Answer::Later(request));
                    }
                    self.image_cache.insert(next, "error:0".to_string());
                    let (value, _) = self.transcript_value(store);
                    return Ok(Answer::Now(value));
                }
                Ok(Answer::Now(value))
            }
            "link" => self.parse_link(store, outcome),
            _ => self.composer_parse(store, source, outcome),
        }
    }
}

impl Koko {
    fn parse_link(&mut self, store: &mut Store, outcome: Outcome) -> Result<Answer, DataError> {
        match outcome {
            Outcome::Response(resp) => {
                // The ticket exchange.
                if resp.status == 401 || resp.status == 403 {
                    self.fatal = true;
                    self.connection = ConnectionState::NeedsPairing;
                    self.failure = Some(
                        "Access to this computer was revoked or is no longer valid. Pair it again."
                            .to_string(),
                    );
                    return Ok(Answer::Now(self.link_value()));
                }
                if resp.status != 200 {
                    self.failure = Some(format!("Connection setup failed ({}).", resp.status));
                    return self.retry(store);
                }
                let ticket = serde_json::from_slice::<serde_json::Value>(&resp.body)
                    .ok()
                    .and_then(|v| v.get("ticket").and_then(|t| t.as_str()).map(str::to_string));
                let Some(ticket) = ticket else {
                    self.failure = Some(
                        "This computer sent an unexpected reply. Update Koko on it, then reconnect."
                            .to_string(),
                    );
                    return Ok(Answer::Now(self.link_value()));
                };
                let ws_url = format!(
                    "{}?ticket={}",
                    self.endpoint().map_err(DataError::Unavailable)?.ws_url,
                    ticket
                );
                self.connection = ConnectionState::Connecting;
                Ok(Answer::Later(Request::socket(&ws_url).idle_timeout(45_000)))
            }
            Outcome::Message(msg) if msg.event == "open" => {
                self.socket = store.socket();
                self.link = Link::new();
                self.refresh_in_flight = false;
                let out = self.link.on_open();
                self.send_frames(store, &out.send);
                Ok(Answer::Now(self.link_value()))
            }
            Outcome::Message(msg) => {
                let out = self.link.on_frame(&msg.data);
                let extra = self.fold(out.events);
                self.send_frames(store, &out.send);
                self.send_frames(store, &extra);
                if self.reconnect_now {
                    self.reconnect_now = false;
                    if let Some(socket) = self.socket.take() {
                        let _ = socket.close(store, 1000, "resubscribe");
                    }
                }
                Ok(Answer::Now(self.link_value()))
            }
            Outcome::Closed { .. } | Outcome::Failed { .. } => {
                self.socket = None;
                self.refresh_in_flight = false;
                if self.fatal {
                    return Ok(Answer::Now(self.link_value()));
                }
                self.retry(store)
            }
            other => Err(DataError::Unavailable(other.summary())),
        }
    }
}

/// Percent-encodes a query value (path segments keep `/` readable
/// for the daemon's path handling; only reserved bytes encode).
fn url_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Sniffs an image media type from magic bytes.
fn image_media_type(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/png"
    }
}

/// Standard base64 encoder (image data URLs).
fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        out.push(TABLE[(b[0] >> 2) as usize] as char);
        out.push(TABLE[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(b[2] & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Minimal standard base64 decoder for storage read replies (the
/// payload is our own small JSON file).
fn base64_decode(input: &str) -> Result<Vec<u8>, ()> {
    fn val(c: u8) -> Result<u32, ()> {
        match c {
            b'A'..=b'Z' => Ok(u32::from(c - b'A')),
            b'a'..=b'z' => Ok(u32::from(c - b'a') + 26),
            b'0'..=b'9' => Ok(u32::from(c - b'0') + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(()),
        }
    }
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        if chunk.len() < 2 {
            return Err(());
        }
        let mut acc: u32 = 0;
        let mut pad = 0;
        for (i, &c) in chunk.iter().enumerate() {
            acc <<= 6;
            if c == b'=' {
                pad += 1;
            } else {
                acc |= val(c)?;
            }
            let _ = i;
        }
        acc <<= 6 * (4 - chunk.len());
        out.push((acc >> 16) as u8);
        if chunk.len() > 2 && pad < 2 {
            out.push((acc >> 8) as u8);
        }
        if chunk.len() > 3 && pad < 1 {
            out.push(acc as u8);
        }
    }
    Ok(out)
}
