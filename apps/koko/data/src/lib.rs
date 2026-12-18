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
mod onboarding_ui;
mod requests;
mod settings_ui;
mod shell_ui;
use shapes::{ContractValue, LinkState, Reply, ShellState, SidebarRow as RowShape, TranscriptRow};
pub mod settings;
// M7 dock translation + dispatch (typed link pendings); Contract
// rendering of the dock surface is the remaining UI slice.
mod dock;
mod projects; // M8 (W4)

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
    /// M8 folded state: project details, org overlay (decoded
    /// beside thread summaries by the link), schedules, notes,
    /// tasks. Rows derive in `projects` (data) / core.
    m8: koko_core::projects::ProjectsState,
    /// Sidebar view: Projects grouping or Activity grouping.
    sidebar_view: koko_core::projects::SidebarView,
    /// Palette tab (Active/Archived/All).
    search_tab: koko_core::projects::PaletteTab,
    /// Next history-search cursor, when more pages exist.
    search_cursor: Option<String>,
    /// The in-flight history search is a cursor page to append.
    search_append: bool,
    /// Last M8 call failure, shown on its surface.
    m8_error: String,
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
    daemon_version: String,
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
    /// Latest transcript scroll metrics from the shell tick
    /// (CSS px): top, viewport height, content height. Find
    /// uses them to land on the first hit at/after the reading
    /// position.
    transcript_scroll_top: f64,
    transcript_client_height: f64,
    transcript_scroll_height: f64,
    /// First visible transcript row key (list scroll event):
    /// the find reading position.
    transcript_first_key: String,
    /// Px from that row's start to the viewport top.
    transcript_first_offset: f64,
    /// Monotonic counter mixed into generated client ids (M4).
    id_counter: u64,
    /// Optimistic sends awaiting real events (M4).
    pending_sends: koko_core::composer::PendingSends,
    /// Composer state (M4).
    composer: composer::ComposerUi,
    /// Request-stack state (M5).
    requests: requests::RequestsUi,
    /// Sticky request toasts awaiting the shell toast queue (M5).
    request_toasts: Vec<requests::RequestToast>,
    /// Shell surfaces state (M5).
    shell: shell_ui::ShellUi,
    /// Settings page state (M5).
    settings: settings_ui::SettingsUi,
    /// Onboarding state (M5).
    onboarding: onboarding_ui::OnboardingUi,
    /// Fetched PR details by number (M5).
    pr_details: std::collections::HashMap<u64, koko_protocol::surfaces::PullRequestDetail>,
    /// PR numbers with a detail fetch in flight or done.
    pr_requested: std::collections::HashSet<u64>,
    /// Visual frame URLs by visual id (M5).
    visual_urls: std::collections::HashMap<String, String>,
    /// Settings/usage/privacy panel state (M6).
    settings_ui: settings::SettingsUi,
    /// Dock state (M7): folded from typed dock link events.
    dock: koko_core::dock::DockState,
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
            m8: koko_core::projects::ProjectsState::default(),
            sidebar_view: koko_core::projects::SidebarView::Projects,
            search_tab: koko_core::projects::PaletteTab::Active,
            search_cursor: None,
            search_append: false,
            m8_error: String::new(),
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
            daemon_version: String::new(),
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
            transcript_scroll_top: 0.0,
            transcript_client_height: 0.0,
            transcript_scroll_height: 0.0,
            transcript_first_key: String::new(),
            transcript_first_offset: 0.0,
            id_counter: 0,
            pending_sends: koko_core::composer::PendingSends::default(),
            composer: composer::ComposerUi::default(),
            requests: requests::RequestsUi::default(),
            request_toasts: Vec::new(),
            shell: shell_ui::ShellUi::default(),
            settings: settings_ui::SettingsUi::default(),
            onboarding: onboarding_ui::OnboardingUi::default(),
            pr_details: std::collections::HashMap::new(),
            pr_requested: std::collections::HashSet::new(),
            visual_urls: std::collections::HashMap::new(),
            settings_ui: settings::SettingsUi::default(),
            dock: koko_core::dock::DockState::default(),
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
        self.threads.iter().find(|t| t.id == id).or_else(|| {
            self.shell
                .archived_selected
                .as_ref()
                .filter(|thread| thread.id == id)
        })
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
        if self.sidebar_view == koko_core::projects::SidebarView::Activity {
            return self.activity_rows_value();
        }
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
            org: &self.m8.org,
            now_ms: self.last_now_ms,
        };
        Value::list(build_rows(&input).iter().map(row_shape).collect())
    }

    /// Activity view rows in the SidebarRow shape: a label row,
    /// group rows, then thread rows with project name + tags.
    fn activity_rows_value(&self) -> Value {
        use koko_core::projects::{ActivityInput, ActivityRow, build_activity_rows};
        let input = ActivityInput {
            projects: &self.m8.projects,
            threads: &self.threads,
            org: &self.m8.org,
            activity: &self.activity,
            selected_id: self.selected_id.as_deref(),
            unread: &self.unread,
            tag: None,
            now_ms: self.last_now_ms,
        };
        let mut out = vec![
            RowShape {
                kind: "label".to_string(),
                key: "__activity".to_string(),
                title: "Activity".to_string(),
                ..row_shape_default()
            }
            .to_value(),
        ];
        for row in build_activity_rows(&input) {
            let shape = match row {
                ActivityRow::Group { group, count } => RowShape {
                    kind: "group".to_string(),
                    key: format!("group-{}", group.label()),
                    title: group.label().to_string(),
                    count: count as f64,
                    ..row_shape_default()
                },
                ActivityRow::Thread {
                    id,
                    project_id,
                    project_name,
                    title,
                    provider_kind,
                    glyph,
                    selected,
                    tags,
                    side_chat,
                    snoozed_until,
                } => RowShape {
                    kind: "thread".to_string(),
                    snoozed: snoozed_until.is_some()
                        || self.m8.org.get(&id).is_some_and(|o| o.snoozed_indefinitely),
                    key: id.clone(),
                    id,
                    project_id,
                    project_name,
                    title,
                    provider_kind,
                    glyph: glyph_name(glyph).to_string(),
                    tags: tags.join(", "),
                    side_chat,
                    selected,
                    ..row_shape_default()
                },
            };
            out.push(shape.to_value());
        }
        Value::list(out)
    }

    fn schedule_rows_value(&self) -> Value {
        Value::list(
            koko_core::projects::schedule_rows(&self.m8)
                .into_iter()
                .map(|r| {
                    shapes::ScheduleRow {
                        key: r.id.clone(),
                        id: r.id,
                        name: r.name,
                        project_name: r.project_name,
                        status: r.status.as_str().to_string(),
                        timing: r.timing,
                        time_zone: r.time_zone,
                        enabled: r.enabled,
                        next_run_at: r.next_run_at.unwrap_or_default(),
                        reason: r.reason.unwrap_or_default(),
                        unseen_failed_runs: f64::from(r.unseen_failed_runs),
                        actionable: r.actionable,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    fn project_rows_value(&self) -> Value {
        Value::list(
            koko_core::projects::project_rows(
                &self.m8.projects,
                &self.threads,
                &self.m8.org,
                &self.activity,
                &self.unread,
                self.last_now_ms,
            )
            .into_iter()
            .map(|r| {
                shapes::ProjectRow {
                    key: r.id.clone(),
                    id: r.id,
                    name: r.name,
                    path: r.path,
                    kind: r.kind.to_string(),
                    folder_count: r.folder_count as f64,
                    root_count: r.root_count as f64,
                    thread_count: r.thread_count as f64,
                    attention_count: r.attention_count as f64,
                    empty: r.empty,
                }
                .to_value()
            })
            .collect(),
        )
    }

    fn note_rows_value(&self) -> Value {
        let mut notes: Vec<_> = self.m8.notes.iter().collect();
        koko_core::projects::sort_notes(&mut notes, false);
        Value::list(
            notes
                .into_iter()
                .map(|n| {
                    shapes::NoteRow {
                        key: n.id.clone(),
                        id: n.id.clone(),
                        title: n.title.clone(),
                        preview: n.preview.clone(),
                        scope: format!("{:?}", n.scope).to_lowercase(),
                        pinned: n.pinned,
                        checklist: koko_core::projects::checklist_label(n),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    fn task_rows_value(&self) -> Value {
        Value::list(
            koko_core::projects::TASK_COLUMNS
                .iter()
                .flat_map(|status| {
                    koko_core::projects::tasks_in_column(&self.m8.tasks, *status)
                        .into_iter()
                        .map(|t| {
                            shapes::TaskRow {
                                key: t.id.clone(),
                                id: t.id.clone(),
                                task_key: t.key.clone(),
                                title: t.title.clone(),
                                status: t.status.as_str().to_string(),
                                priority: f64::from(t.priority),
                                live: koko_core::projects::task_is_live(t),
                            }
                            .to_value()
                        })
                        .collect::<Vec<_>>()
                })
                .collect(),
        )
    }

    fn m8_state_value(&self) -> Value {
        shapes::M8State {
            sidebar_view: match self.sidebar_view {
                koko_core::projects::SidebarView::Projects => "projects",
                koko_core::projects::SidebarView::Activity => "activity",
            }
            .to_string(),
            search_tab: match self.search_tab {
                koko_core::projects::PaletteTab::Active => "active",
                koko_core::projects::PaletteTab::Archived => "archived",
                koko_core::projects::PaletteTab::All => "all",
            }
            .to_string(),
            error: self.m8_error.clone(),
            schedule_count: self.m8.schedules.len() as f64,
            note_count: self.m8.notes.len() as f64,
            task_count: self.m8.tasks.len() as f64,
            has_more_search: self.search_cursor.is_some(),
        }
        .to_value()
    }

    /// Issues one M8 request-builder call through the typed link.
    fn send_m8(&mut self, store: &mut Store, req: Option<projects::Request>) {
        if let Some(req) = req {
            let out = self.link.call_m8(req.method, req.params);
            self.send_frames(store, &out.send);
        }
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
            let live: HashSet<&str> = self.threads.iter().map(|t| t.id.as_str()).collect();
            self.m8.org.retain(|id, _| live.contains(id.as_str()));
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
        self.m8.org.remove(id);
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
    fn fold(&mut self, store: &mut Store, events: Vec<LinkEvent>) -> Vec<String> {
        let mut frames = Vec::new();
        for event in events {
            frames.extend(self.fold_composer(&event));
            self.fold_settings(&event);
            frames.extend(self.fold_dock(&event));
            match event {
                LinkEvent::Info(info) => {
                    self.connection = ConnectionState::Authenticating;
                    self.daemon_version = info.version.clone();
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
                LinkEvent::Threads { list, org } => {
                    self.apply_list(&list, false);
                    self.m8.org = org.into_iter().map(|o| (o.id.clone(), o)).collect();
                    self.announce();
                }
                LinkEvent::ThreadsRefreshed { list, org } => {
                    self.refresh_in_flight = false;
                    self.apply_list(&list, true);
                    for o in org {
                        self.m8.fold_thread_org(o);
                    }
                    self.announce();
                }
                LinkEvent::ProjectDetails(projects) => {
                    self.m8.fold_projects(projects);
                    self.announce();
                }
                LinkEvent::ProjectsChanged(projects) => {
                    self.m8.fold_projects(projects);
                    frames.extend(self.link.refresh_projects().send);
                    self.announce();
                }
                LinkEvent::Schedules(list) => {
                    self.m8.fold_schedules(list.schedules);
                    self.m8_error.clear();
                    self.announce();
                }
                LinkEvent::Notes(list) => {
                    self.m8.fold_notes(list.notes);
                    self.m8_error.clear();
                    self.announce();
                }
                LinkEvent::Tasks(list) => {
                    self.m8.fold_tasks(list.tasks);
                    self.m8_error.clear();
                    self.announce();
                }
                LinkEvent::HistorySearch(page) => {
                    if self.search_append {
                        // Cursor page: append, dropping threads that
                        // moved between pages.
                        for hit in page.threads {
                            if !self
                                .search_results
                                .iter()
                                .any(|h| h.thread.id == hit.thread.id)
                            {
                                self.search_results.push(hit);
                            }
                        }
                    } else {
                        self.search_results = page.threads;
                    }
                    self.search_append = false;
                    self.search_cursor = page.next_cursor;
                    self.announce();
                }
                LinkEvent::SchedulesChanged(note) => {
                    self.m8.fold_schedule_changed(*note);
                    self.announce();
                }
                LinkEvent::NotesChanged(note) => {
                    self.m8.fold_note_changed(*note);
                    self.announce();
                }
                LinkEvent::TasksChanged(note) => {
                    self.m8.fold_task_changed(*note);
                    self.announce();
                }
                LinkEvent::M8CallDone { method } => {
                    self.m8_error.clear();
                    // Re-list the mutated surface for exactness.
                    let list_method = if method.starts_with("schedules.") {
                        Some(koko_protocol::projects::methods::SCHEDULES_LIST)
                    } else if method.starts_with("notes.") {
                        Some(koko_protocol::projects::methods::NOTES_LIST)
                    } else if method.starts_with("tasks.") {
                        Some(koko_protocol::projects::methods::TASKS_ITEMS_LIST)
                    } else if method.starts_with("projects.") {
                        frames.extend(self.link.refresh_projects().send);
                        None
                    } else {
                        None
                    };
                    if let Some(list_method) = list_method {
                        frames.extend(self.link.call_m8(list_method, json!({})).send);
                    }
                    self.announce();
                }
                LinkEvent::M8CallFailed { message, .. } => {
                    self.m8_error = message;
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
                        frames.extend(self.request_pr_details());
                        let toasts = self.requests_sync();
                        let _ = toasts; // shell event toasts cover arrivals
                        if page {
                            frames.extend(self.shell_on_transcript_page());
                        } else {
                            frames.extend(self.requests_refresh());
                        }
                        self.announce();
                    }
                }
                LinkEvent::ThreadSubscribed {
                    snapshot: Some(snapshot),
                    ..
                } => {
                    if let Some(state) = &mut self.transcript {
                        state.seed(&snapshot);
                    }
                    frames.extend(self.request_missing_diffs());
                    let toasts = self.requests_sync();
                    let _ = toasts; // shell event toasts cover arrivals
                    frames.extend(self.requests_refresh());
                    self.announce();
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
                        if !diff.patch.is_empty() {
                            for (path, text) in split_patch_files(&diff.patch) {
                                state.patches.insert(
                                    format!("{turn_id}:{path}"),
                                    koko_core::transcript::PatchState::Loaded(text),
                                );
                            }
                            for file in &diff.files {
                                if file.binary {
                                    state.patches.insert(
                                        format!("{turn_id}:{}", file.path),
                                        koko_core::transcript::PatchState::Loaded(
                                            "Binary file".to_string(),
                                        ),
                                    );
                                }
                            }
                        }
                        let entry = state.diffs.entry(turn_id).or_default();
                        entry.diff = Some(*diff);
                    }
                    self.announce();
                }
                LinkEvent::TurnDiffFailed { turn_id, .. } => {
                    // Silent: no card, no banner (reference behaviour).
                    // `requested` stays set so the turn is not refetched.
                    if let Some(state) = &mut self.transcript {
                        let prefix = format!("{turn_id}:");
                        for (patch_key, patch_state) in &mut state.patches {
                            if patch_key.starts_with(&prefix)
                                && *patch_state == koko_core::transcript::PatchState::Loading
                            {
                                *patch_state = koko_core::transcript::PatchState::Failed;
                            }
                        }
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
                LinkEvent::RequestAnswered { approval_id } => {
                    self.requests_on_answered(&approval_id);
                    let toasts = self.requests_sync();
                    let _ = toasts; // shell event toasts cover arrivals
                    self.announce();
                }
                LinkEvent::RequestFailed {
                    approval_id,
                    message,
                } => {
                    self.requests_on_failed(&approval_id, &message);
                    self.announce();
                }
                LinkEvent::RequestProgress { progress } => {
                    self.requests_on_progress(*progress);
                    self.announce();
                }
                LinkEvent::ApprovalsListed { approvals } => {
                    self.requests_on_listed(approvals);
                    let toasts = self.requests_sync();
                    let _ = toasts; // shell event toasts cover arrivals
                    self.announce();
                }
                LinkEvent::Surface { tag, result } => {
                    if let Some(number) = tag
                        .strip_prefix("pr.detail:")
                        .and_then(|n| n.parse::<u64>().ok())
                    {
                        if let Ok(detail) = serde_json::from_value::<
                            koko_protocol::surfaces::PullRequestDetail,
                        >(result.clone())
                        {
                            self.pr_details.insert(number, detail);
                        }
                        self.announce();
                    } else if let Some(visual_id) = tag.strip_prefix("visual.frame:") {
                        if let Ok(frame) = serde_json::from_value::<
                            koko_protocol::surfaces::VisualFrameResult,
                        >(result.clone())
                        {
                            if let Ok(endpoint) = self.endpoint() {
                                let base = endpoint
                                    .ws_url
                                    .replacen("ws://", "http://", 1)
                                    .replacen("wss://", "https://", 1)
                                    .trim_end_matches("/ws")
                                    .to_string();
                                let url = if frame.url.starts_with("http") {
                                    frame.url.clone()
                                } else if !frame.url.is_empty() {
                                    format!("{base}{}", frame.url)
                                } else {
                                    format!("{base}/visual-frame/{}", frame.ticket)
                                };
                                self.visual_urls.insert(visual_id.to_string(), url);
                            }
                        }
                        self.announce();
                    } else if tag.starts_with("secrets.") {
                        self.requests_on_surface(&tag, &result);
                    } else if tag.starts_with("settings.") {
                        self.settings_surface_event(store, &tag, &result);
                    } else if tag.starts_with("onboarding.") {
                        self.onboarding_surface_event(store, &tag, &result);
                    } else {
                        frames.extend(self.shell_on_surface(store, &tag, &result));
                    }
                    self.announce();
                }
                LinkEvent::SurfaceFailed { tag, message } => {
                    if tag.starts_with("secrets.") {
                        self.requests_on_surface_failed(&tag, &message);
                    } else if tag.starts_with("settings.") {
                        self.settings_surface_failed(store, &tag, &message);
                    } else if tag.starts_with("onboarding.") {
                        self.onboarding_surface_failed(&tag, &message);
                    } else {
                        frames.extend(self.shell_on_surface_failed(&tag, &message));
                    }
                    self.announce();
                }
                LinkEvent::SettingsChanged { settings } => {
                    self.settings_changed_event(&settings);
                    self.shell_on_settings_changed(&settings);
                    self.announce();
                }
                LinkEvent::TerminalOutput { terminal_id, text } => {
                    self.shell_on_terminal_output(&terminal_id, &text);
                    self.announce();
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
                    frames.extend(self.shell_on_connected());
                    self.onboarding_refresh_gate(store);
                    frames.extend(self.link.refresh_m8_lists().send);
                    self.announce();
                }
                LinkEvent::Event(ev) => {
                    frames.extend(self.fold_event(&ev.event));
                    frames.extend(self.shell_on_event(store, &ev.event));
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

    fn dock_context(&self) -> dock::DockContext {
        dock::DockContext {
            thread_id: self.selected_id.clone().unwrap_or_default(),
            project_id: self
                .selected_thread()
                .map(|t| t.project_id.clone())
                .or_else(|| self.draft_project_id.clone())
                .unwrap_or_default(),
            root_id: None,
        }
    }

    /// One intent gateway for UI actions and link folds: reduce,
    /// dispatch effects, announce. Shell-side effects (composer
    /// handoff, terminal notify) dispatch to nothing here; their
    /// surfaces mount in later slices.
    fn apply_dock_intent(&mut self, intent: koko_core::dock::DockIntent) -> Vec<String> {
        let effects = koko_core::dock::reduce(&mut self.dock, intent);
        self.announce();
        let ctx = self.dock_context();
        if ctx.thread_id.is_empty() && ctx.project_id.is_empty() {
            return Vec::new();
        }
        let mut frames = Vec::new();
        for effect in &effects {
            frames.extend(dock::dispatch_effect(&mut self.link, effect, &self.dock, &ctx).send);
        }
        frames
    }

    fn export_value(&self) -> Value {
        let title = self
            .selected_thread()
            .map_or_else(String::new, |t| t.title.clone());
        shapes::ExportState {
            markdown: self.transcript.as_ref().map_or_else(String::new, |state| {
                koko_core::transcript::export_markdown(state, &title)
            }),
        }
        .to_value()
    }

    fn m7_dock_value(&self) -> Value {
        shapes::M7DockState {
            branch: self
                .dock
                .git
                .as_ref()
                .and_then(|g| g.branch.clone())
                .unwrap_or_default(),
            operation: self
                .dock
                .git
                .as_ref()
                .and_then(|g| g.operation.clone())
                .unwrap_or_default(),
            writes_allowed: self.dock.git_writes_allowed(),
            loaded: self.dock.git.is_some(),
            commit_draft: self.dock.commit_draft.clone(),
            checked_count: self.dock.checked.len() as f64,
            discard_confirm: self
                .dock
                .discard_confirm
                .as_ref()
                .map(|paths| paths.join(", "))
                .unwrap_or_default(),
            error: self.dock.error.clone().unwrap_or_default(),
            folder: self.dock.folder.clone(),
            history_query: self.dock.history_query.clone(),
            history_failures_only: self.dock.history_failures_only,
            merge_method: if self.dock.merge_method.is_empty() {
                "squash".to_string()
            } else {
                self.dock.merge_method.clone()
            },
            preview_target: self.dock.preview_target.clone().unwrap_or_default(),
        }
        .to_value()
    }

    fn m7_file_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .entries
                .iter()
                .map(|e| {
                    shapes::M7FileRow {
                        key: e.path.clone(),
                        name: e.name.clone(),
                        path: e.path.clone(),
                        is_dir: matches!(e.kind, koko_protocol::dock::FileEntryKind::Directory),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    fn m7_editor_value(&self) -> Value {
        let tab = self.dock.editor_tabs.get(self.dock.active_editor);
        shapes::M7EditorState {
            path: tab.map(|t| t.path.clone()).unwrap_or_default(),
            content: tab.map(|t| t.content.clone()).unwrap_or_default(),
            read_only: tab.is_some_and(|t| t.read_only),
            save_state: match tab.map(|t| t.save) {
                Some(koko_core::dock::SaveState::Dirty) => "dirty",
                Some(koko_core::dock::SaveState::Saving) => "saving",
                Some(koko_core::dock::SaveState::Conflict) => "conflict",
                Some(koko_core::dock::SaveState::Failed) => "failed",
                _ => "clean",
            }
            .to_string(),
        }
        .to_value()
    }

    fn m7_editor_tab_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .editor_tabs
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    shapes::M7EditorTabRow {
                        key: t.path.clone(),
                        path: t.path.clone(),
                        active: i == self.dock.active_editor,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    fn m7_history_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .history_rows()
                .into_iter()
                .map(|e| {
                    shapes::M7HistoryRow {
                        key: format!("history-{}", e.id),
                        command: e.display_command.clone(),
                        cwd: e.cwd.clone(),
                        exit_code: e.exit_code.map_or(-1.0, f64::from),
                        secret_like: e.secret_like,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    fn m7_pull_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .pull_rows()
                .into_iter()
                .map(|pr| {
                    shapes::M7PullRow {
                        key: format!("pr-{}", pr.number),
                        number: pr.number as f64,
                        title: pr.title.clone(),
                        url: pr.url.clone(),
                        is_draft: pr.is_draft,
                        head: pr.head.clone(),
                        base: pr.base.clone(),
                        queue_label: koko_core::dock::DockState::queue_label(pr)
                            .unwrap_or_default(),
                        checks_label: pr.checks_summary.as_ref().map_or_else(String::new, |c| {
                            format!(
                                "{}/{} checks{}",
                                c.passed,
                                c.total,
                                if c.failed > 0 {
                                    format!(", {} failed", c.failed)
                                } else {
                                    String::new()
                                }
                            )
                        }),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    fn m7_preview_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .preview_servers
                .iter()
                .map(|srv| {
                    shapes::M7PreviewRow {
                        key: srv.url.clone(),
                        url: srv.url.clone(),
                        port: f64::from(srv.port),
                        title: srv.title.clone().unwrap_or_default(),
                        framework: srv.framework.clone().unwrap_or_default(),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    fn m7_change_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .change_rows()
                .into_iter()
                .map(|f| {
                    shapes::M7ChangeRow {
                        key: f.path.clone(),
                        path: f.path.clone(),
                        old_path: f.old_path.clone().unwrap_or_default(),
                        staged: f.staged,
                        unstaged: f.unstaged,
                        untracked: f.untracked,
                        conflicted: f.conflicted,
                        checked: self.dock.checked.contains(&f.path),
                        can_stage: f.can_stage(),
                        can_unstage: f.can_unstage(),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    fn m7_stash_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .stashes
                .iter()
                .map(|stash| {
                    shapes::M7StashRow {
                        key: format!("stash-{}", stash.index),
                        index: f64::from(stash.index),
                        message: stash.message.clone(),
                        created_at: stash.created_at as f64,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Folds one link event into dock state (M7): typed dock
    /// results/failures/notifications become reducer intents;
    /// reducer effects and mutation follow-ups dispatch back
    /// through the link's typed dock pendings.
    fn fold_dock(&mut self, event: &LinkEvent) -> Vec<String> {
        let mut frames = Vec::new();
        if let Some(intent) = dock::dock_intent(event) {
            frames.extend(self.apply_dock_intent(intent));
        }
        if let Some(effect) = dock::follow_up_effect(event) {
            let ctx = self.dock_context();
            frames.extend(dock::dispatch_effect(&mut self.link, &effect, &self.dock, &ctx).send);
            self.announce();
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
                    let toasts = self.requests_sync();
                    let _ = toasts; // shell event toasts cover arrivals
                    match &decoded {
                        koko_protocol::transcript::TranscriptEvent::TurnCompleted { .. }
                        | koko_protocol::transcript::TranscriptEvent::TurnFailed { .. } => {
                            frames.extend(self.request_missing_diffs());
                            frames.extend(self.request_pr_details());
                        }
                        _ => {}
                    }
                }
            }
        }
        let kind = event.kind.as_deref().unwrap_or_default();
        match kind {
            "thread_created" | "thread_updated" => {
                if let Some(raw) = event.body.get("thread") {
                    if let Ok(org) =
                        serde_json::from_value::<koko_protocol::projects::ThreadOrg>(raw.clone())
                    {
                        self.m8.fold_thread_org(org);
                    }
                }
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

    /// Fetches `github.pr.detail` for PR markers lacking one.
    fn request_pr_details(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(state) = &self.transcript else {
            return frames;
        };
        let project_id = self
            .selected_thread()
            .map(|thread| thread.project_id.clone())
            .unwrap_or_default();
        let mut numbers: Vec<u64> = Vec::new();
        for block in &state.blocks {
            if let Block::Marker {
                kind: koko_core::transcript::MarkerKind::PullRequest { link },
                ..
            } = block
            {
                if !self.pr_requested.contains(&link.number) {
                    numbers.push(link.number);
                }
            }
        }
        for number in numbers {
            self.pr_requested.insert(number);
            frames.extend(
                self.link
                    .surface_call(
                        &format!("pr.detail:{number}"),
                        koko_protocol::methods::github::PR_DETAIL,
                        json!({ "project_id": project_id, "number": number }),
                    )
                    .send,
            );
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
        // Bottom spacer room: the composer floats over the tail;
        // the request stack and queue tray float with it.
        let spacer_height = 196.0 + self.composer_overlay_extra();
        // Find highlights: hit block seq -> current hit offset
        // in that block. Rows of a hit block render word
        // segments with painted matches (atoms do not paint on
        // Linux/Windows/Android readers).
        let find = &self.shell.find;
        let find_active = find.open && !find.state.query.is_empty() && !find.state.hits.is_empty();
        let mut find_blocks: HashMap<i64, Option<usize>> = HashMap::new();
        if find_active {
            let current = find.state.current().cloned();
            for hit in &find.state.hits {
                let entry = find_blocks.entry(hit.seq).or_default();
                if current.as_ref() == Some(hit) {
                    *entry = Some(hit.offset as usize);
                }
            }
        }
        let find_query = find.state.query.clone();
        let find_case = find.state.case_sensitive;
        let mut find_cursors: HashMap<i64, usize> = HashMap::new();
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
                let r = if r.kind == "pr" {
                    match r
                        .action_params
                        .parse::<u64>()
                        .ok()
                        .and_then(|number| self.pr_details.get(&number))
                    {
                        Some(detail) => {
                            let mut detail_row =
                                koko_core::transcript::pull_request_detail_row(detail);
                            detail_row.key = r.key.clone();
                            detail_row
                        }
                        None => r,
                    }
                } else {
                    r
                };
                if r.kind == "visual" {
                    if let Some(url) = self.visual_urls.get(&r.action_params) {
                        extra = url.clone();
                    }
                }
                let text = r.text.clone();
                let find_segs = if find_active && matches!(r.kind, "prose" | "user") {
                    match crate::shell_ui::find_row_seq(&r, &state.blocks) {
                        Some(seq) if find_blocks.contains_key(&seq) => {
                            let current_offset = find_blocks[&seq];
                            let base = *find_cursors.get(&seq).unwrap_or(&0);
                            let segs = find_segments(
                                &r.text,
                                &find_query,
                                find_case,
                                current_offset,
                                base,
                            );
                            find_cursors.insert(seq, base + r.text.chars().count());
                            segs
                        }
                        _ => String::new(),
                    }
                } else {
                    String::new()
                };
                TranscriptRow {
                    kind: r.kind.to_string(),
                    key: r.key,
                    text,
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
                    action_id: r.action_id,
                    action_params: r.action_params,
                    secondary_id: r.secondary_id,
                    detail_text: r.detail_text,
                    hover_only: r.hover_only,
                    can_copy: r.can_copy,
                    can_save: r.can_save,
                    clamped: r.clamped,
                    depth: r.depth as f64,
                    find_segs,
                    height: if r.kind == "spacer" {
                        spacer_height
                    } else {
                        0.0
                    },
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
            "shell": self.shell_state_json(),
            "attentionDismissals": self.attention_dismissals,
            "childrenExpanded": self.children_expanded,
            "dismissedChildren": self.dismissed_children.iter().collect::<Vec<_>>(),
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
        if let Some(shell) = v.get("shell") {
            self.shell_load_state(shell);
        }
        if let Some(map) = v.get("attentionDismissals").and_then(|m| m.as_object()) {
            self.attention_dismissals = map
                .iter()
                .filter_map(|(id, seq)| seq.as_i64().map(|seq| (id.clone(), seq)))
                .collect();
        }
        if let Some(map) = v.get("childrenExpanded").and_then(|m| m.as_object()) {
            self.children_expanded = map
                .iter()
                .filter_map(|(id, open)| open.as_bool().map(|open| (id.clone(), open)))
                .collect();
        }
        self.dismissed_children = set("dismissedChildren");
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

/// Wraps find matches in `text` as `find:`/`findcur:` atom links
/// (the Contract paints them as highlight pills). `base_offset`
/// is the char offset of this segment inside its block part; the
/// range whose absolute start equals `current_offset` is the
/// current hit. Ranges inside backtick code spans or holding
/// link syntax are left plain.
/// Word segments for find highlighting: pieces joined by
/// `\u{1}`, each prefixed by its kind digit (`0` plain, `1`
/// hit, `2` current hit). Pieces break after spaces and at
/// hit boundaries so a wrapping row of pieces flows like the
/// paragraph. Matches inside backtick code spans stay plain.
fn find_segments(
    text: &str,
    query: &str,
    case_sensitive: bool,
    current_offset: Option<usize>,
    base_offset: usize,
) -> String {
    let ranges = koko_core::find::highlight_ranges(text, query, case_sensitive);
    if ranges.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut pieces: Vec<String> = Vec::new();
    let push_run = |pieces: &mut Vec<String>, run: &[char], kind: char| {
        let mut piece = String::new();
        for c in run {
            piece.push(*c);
            if *c == ' ' || *c == '\n' {
                pieces.push(format!("{kind}{piece}"));
                piece = String::new();
            }
        }
        if !piece.is_empty() {
            pieces.push(format!("{kind}{piece}"));
        }
    };
    let mut cursor = 0usize;
    for (start, end) in ranges {
        let in_code = chars[..start].iter().filter(|c| **c == '`').count() % 2 == 1;
        if in_code {
            continue;
        }
        if start > cursor {
            push_run(&mut pieces, &chars[cursor..start], '0');
        }
        let kind = if current_offset == Some(base_offset + start) {
            '2'
        } else {
            '1'
        };
        push_run(&mut pieces, &chars[start..end], kind);
        cursor = end;
    }
    if cursor < chars.len() {
        push_run(&mut pieces, &chars[cursor..], '0');
    }
    pieces.join("\u{1}")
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

/// Splits a unified diff into per-file sections keyed by the
/// `b/` path of each `diff --git` header.
fn split_patch_files(patch: &str) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = Vec::new();
    let mut current: Option<(String, String)> = None;
    for line in patch.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            if let Some(done) = current.take() {
                files.push(done);
            }
            let path = rest
                .split(" b/")
                .nth(1)
                .unwrap_or_default()
                .trim()
                .to_string();
            current = Some((path, String::new()));
        }
        if let Some((_, text)) = &mut current {
            text.push_str(line);
            text.push('\n');
        }
    }
    if let Some(done) = current.take() {
        files.push(done);
    }
    files
}

fn row_shape_default() -> RowShape {
    RowShape {
        kind: String::new(),
        key: String::new(),
        id: String::new(),
        project_id: String::new(),
        project_name: String::new(),
        title: String::new(),
        provider_kind: String::new(),
        glyph: "none".to_string(),
        badge: String::new(),
        tags: String::new(),
        side_chat: false,
        snoozed: false,
        selected: false,
        pinned: false,
        open: false,
        first: false,
        active: false,
        count: 0.0,
        expanded: false,
        older: false,
        clear_filter: false,
        depth: 0.0,
        attention: String::new(),
        draft: false,
        phase: String::new(),
        leaving: false,
    }
}

fn row_shape(row: &SidebarRow) -> Value {
    let mut shape = row_shape_default();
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
            has_draft,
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
            shape.draft = *has_draft;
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
            tags,
            side_chat,
            snoozed,
            attention,
            older,
            indent_depth,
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
            shape.tags = tags.join(", ");
            shape.side_chat = *side_chat;
            shape.snoozed = *snoozed;
            shape.older = *older;
            shape.count = *child_count as f64;
            shape.expanded = *children_open;
            shape.depth = *indent_depth as f64;
            shape.attention = match attention {
                Some(koko_core::sidebar::AttentionKind::Blocked) => "blocked".to_string(),
                Some(koko_core::sidebar::AttentionKind::Failed) => "failed".to_string(),
                Some(koko_core::sidebar::AttentionKind::Done) => "done".to_string(),
                None => String::new(),
            };
        }
        SidebarRow::Child {
            id,
            project_id,
            title,
            provider_kind,
            glyph,
            badge,
            selected,
            phase_word,
            leaving,
            indent_depth,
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
            shape.depth = *indent_depth as f64;
            shape.phase = phase_word.to_string();
            shape.leaving = *leaving;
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
            | "branchRows" | "quoteRows" | "contextRows" | "stashRows" | "scheduleRows"
            | "projectRows" | "noteRows" | "taskRows" => Ok(Value::list(vec![])),
            // M6 settings panel bake: unloaded, mask off, Anime icons.
            "settingsPanel" => Ok(self.settings_panel_value()),
            "railUsageRows" | "usageSummaryRows" | "accountListRows" | "settingsSearchRows"
            | "iconPackRows" => Ok(Value::list(vec![])),
            "m8State" => Ok(self.m8_state_value()),
            "m7Dock" => Ok(self.m7_dock_value()),
            "m7ChangeRows" | "m7StashRows" | "m7FileRows" | "m7EditorTabRows" | "m7HistoryRows"
            | "m7PullRows" | "m7PreviewRows" => Ok(Value::list(vec![])),
            "m7Editor" => Ok(self.m7_editor_value()),
            "exportState" => Ok(self.export_value()),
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
                                tags: self
                                    .m8
                                    .org
                                    .get(&t.id)
                                    .map(|o| o.tags.join(", "))
                                    .unwrap_or_default(),
                                archived: t.status == koko_protocol::model::ThreadStatus::Archived,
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
                if self.selected_id.as_deref() != Some(id.as_str()) {
                    self.dock = koko_core::dock::DockState::default();
                }
                let mut frames = self.shell_select_thread(&id);
                frames.extend(self.requests_refresh());
                self.send_frames(store, &frames);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "newDraft" => {
                let project = arg_str(args, 0);
                let frames = self.shell_open_draft(
                    if project.is_empty() {
                        None
                    } else {
                        Some(project)
                    },
                    koko_core::coordinator::DraftPurpose::Thread,
                );
                self.send_frames(store, &frames);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "toggleDisclosure" => {
                // args: disclosure key, current expanded state.
                let key = arg_str(args, 0);
                let expanded = matches!(args.get(1), Some(Value::Bool(true)));
                let mut fetch_patch: Option<(String, String)> = None;
                let mut fetch_tool: Option<(String, String)> = None;
                if let Some(state) = &mut self.transcript {
                    state.disclosures.insert(key.clone(), !expanded);
                    // Expanding a file patch fetches the turn patch once.
                    if !expanded {
                        if let Some(rest) = key.strip_prefix("patch:") {
                            if let Some((turn_id, path)) = rest.split_once(':') {
                                let patch_key = format!("{turn_id}:{path}");
                                if let std::collections::hash_map::Entry::Vacant(entry) =
                                    state.patches.entry(patch_key)
                                {
                                    entry.insert(koko_core::transcript::PatchState::Loading);
                                    fetch_patch =
                                        Some((state.thread_id.clone(), turn_id.to_string()));
                                }
                            }
                        }
                    }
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
                                fetch_tool = Some((state.thread_id.clone(), tool_id.to_string()));
                            }
                        }
                    }
                }
                if let Some((thread_id, turn_id)) = fetch_patch {
                    let out = self.link.turn_diff(&thread_id, &turn_id, true);
                    self.send_frames(store, &out.send);
                }
                if let Some((thread_id, tool_id)) = fetch_tool {
                    let out = self.link.tool_output(&thread_id, &tool_id, None);
                    self.send_frames(store, &out.send);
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
            "transcriptAction" => {
                // args: action id, action params, row key.
                let action = arg_str(args, 0);
                let params = arg_str(args, 1);
                let key = arg_str(args, 2);
                let mut frames: Vec<String> = Vec::new();
                match action.as_str() {
                    "retry-earlier" => {
                        if let Some(state) = &mut self.transcript {
                            if let Some(before) = state.next_before_seq {
                                if state.page_in_flight.is_none() {
                                    state.note_page_started(before);
                                    let thread_id = state.thread_id.clone();
                                    let through = state.through_seq;
                                    let out = self.link.load_older(&thread_id, before, through);
                                    frames.extend(out.send);
                                }
                            }
                        }
                    }
                    "files-show-all" => {
                        if let Some(turn_id) = key.strip_prefix("files:") {
                            let all_key = format!("files-all:{turn_id}");
                            if let Some(state) = &mut self.transcript {
                                let current = state.disclosure(&all_key, false);
                                state.disclosures.insert(all_key, !current);
                            }
                        }
                    }
                    "undo" => {
                        if let (Some(thread_id), Some(turn_id)) = (
                            self.selected_id.clone(),
                            key.strip_prefix("files:").map(str::to_string),
                        ) {
                            frames.extend(self.link.revert(&thread_id, &turn_id).send);
                        }
                    }
                    "review" => {
                        let turn_id = key.strip_prefix("files:").unwrap_or_default().to_string();
                        frames.extend(self.shell_dock_open_tab(
                            shell_ui::TabKind::Diff,
                            "Changes".to_string(),
                            turn_id,
                        ));
                    }
                    "pr-detail" => {
                        let number = params.clone();
                        frames.extend(self.shell_dock_open_tab(
                            shell_ui::TabKind::Pr,
                            format!("#{number}"),
                            number,
                        ));
                        frames.extend(self.request_pr_details());
                    }
                    "merge" => {
                        if let (Some(thread), Ok(number)) =
                            (self.selected_thread(), params.parse::<u64>())
                        {
                            self.shell.confirm = Some(shell_ui::Confirm::MergePr {
                                project_id: thread.project_id.clone(),
                                number,
                            });
                        }
                    }
                    "open-browser" => {
                        if let Some(thread_id) = self.selected_id.clone() {
                            frames.extend(
                                self.link
                                    .surface_call(
                                        &format!("visual.frame:{params}"),
                                        koko_protocol::methods::threads::VISUALS_FRAME,
                                        json!({ "thread_id": thread_id, "visual_id": params }),
                                    )
                                    .send,
                            );
                        }
                    }
                    "save-note" => {
                        frames.extend(self.shell_dock_choose_panel(shell_ui::ShellPanel::Notes));
                    }
                    "install_tool" | "update_agent" => {
                        self.settings_open(store, "agents", "acp-agents");
                    }
                    "sign_in" | "use_another_account" => {
                        self.settings_open(store, "accounts", "");
                    }
                    "open_settings" => self.settings_open(store, "general", ""),
                    "open_machines" => self.settings_open(store, "machines", ""),
                    "update" | "report-problem" => self.settings_open(store, "about", ""),
                    "retry" => {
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
                        if let (Some(message), Some(thread_id)) =
                            (message, self.selected_id.clone())
                        {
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
                                frames.extend(
                                    self.link
                                        .send_message(&thread_id, &message, &message_id)
                                        .send,
                                );
                            }
                        }
                    }
                    _ => {}
                }
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "tick" => {
                self.last_now_ms = exact_data::time::unix_ms(store) as i64;
                // Editor autosave debounce (M7): only ticks while a
                // buffer is dirty, so idle stays event-driven.
                if self
                    .dock
                    .editor_tabs
                    .iter()
                    .any(|t| t.save == koko_core::dock::SaveState::Dirty)
                {
                    let frames = self.apply_dock_intent(koko_core::dock::DockIntent::EditorTick);
                    self.send_frames(store, &frames);
                }
                if self.shell_tick(store) {
                    self.announce();
                }
                self.onboarding_tick(store);
                // OS notices have no platform poster yet; the
                // in-app toast is the fallback.
                let _ = self.shell_take_os_notice();
                if let Some(request) = self.settings_tick(store) {
                    return Ok(Answer::Later(request));
                }
                if self.shell.persist_dirty {
                    self.shell.persist_dirty = false;
                    return Ok(self.persist_ui());
                }
                // Flush paced transcript announces; elapsed labels
                // re-derive on the announce. The tick carries the
                // framework clock's UTC offset so row times render in
                // local time; an offset change re-renders the rows.
                let offset = arg_f64(args, 0) as i64;
                self.transcript_scroll_top = arg_f64(args, 1);
                self.transcript_client_height = arg_f64(args, 2);
                self.transcript_scroll_height = arg_f64(args, 3);
                self.transcript_first_key = arg_str(args, 4);
                self.transcript_first_offset = arg_f64(args, 5);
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
                self.search_append = false;
                self.search = arg_str(args, 0);
                if self.search.trim().is_empty()
                    && self.search_tab == koko_core::projects::PaletteTab::Active
                {
                    self.search_results.clear();
                    self.search_cursor = None;
                } else if self.link.is_live() {
                    let params = koko_core::projects::palette_params(self.search_tab, &self.search);
                    if let Ok(value) = serde_json::to_value(&params) {
                        let out = self
                            .link
                            .call_m8(koko_protocol::projects::methods::THREADS_SEARCH, value);
                        self.send_frames(store, &out.send);
                    }
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "scheduleRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.schedule_rows_value()))
            }
            "projectRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.project_rows_value()))
            }
            "noteRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.note_rows_value()))
            }
            "taskRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.task_rows_value()))
            }
            "m8State" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m8_state_value()))
            }
            "refreshM8" => {
                if self.link.is_live() {
                    let out = self.link.refresh_m8_lists();
                    self.send_frames(store, &out.send);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "setSidebarView" => {
                self.sidebar_view = if arg_str(args, 0) == "activity" {
                    koko_core::projects::SidebarView::Activity
                } else {
                    koko_core::projects::SidebarView::Projects
                };
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "setSearchTab" => {
                self.search_tab = match arg_str(args, 0).as_str() {
                    "archived" => koko_core::projects::PaletteTab::Archived,
                    "all" => koko_core::projects::PaletteTab::All,
                    _ => koko_core::projects::PaletteTab::Active,
                };
                self.search = arg_str(args, 1);
                if self.link.is_live() {
                    let params = koko_core::projects::palette_params(self.search_tab, &self.search);
                    if let Ok(value) = serde_json::to_value(&params) {
                        let out = self
                            .link
                            .call_m8(koko_protocol::projects::methods::THREADS_SEARCH, value);
                        self.send_frames(store, &out.send);
                    }
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "scheduleSetEnabled" => {
                let req = projects::schedules_set_enabled(
                    &arg_str(args, 0),
                    matches!(args.get(1), Some(Value::Bool(true))),
                );
                self.send_m8(store, req);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "scheduleRun" => {
                let req = projects::schedules_run(&arg_str(args, 0));
                self.send_m8(store, req);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "scheduleDelete" => {
                let req = projects::schedules_delete(&arg_str(args, 0));
                self.send_m8(store, req);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "notePin" => {
                let req = projects::notes_pin(
                    &arg_str(args, 0),
                    matches!(args.get(1), Some(Value::Bool(true))),
                );
                self.send_m8(store, req);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "noteDelete" => {
                let req = projects::notes_delete(&arg_str(args, 0));
                self.send_m8(store, req);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "taskDelete" => {
                let req = projects::tasks_delete(&arg_str(args, 0));
                self.send_m8(store, req);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "noteCreate" => {
                let title = arg_str(args, 0);
                if !title.trim().is_empty() {
                    let req = projects::notes_create(&koko_protocol::projects::NotesCreateParams {
                        scope: koko_protocol::projects::NoteScope::Global,
                        project_id: None,
                        title: Some(title.trim().to_string()),
                        body: None,
                        project_role: None,
                        category: None,
                    });
                    self.send_m8(store, req);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "taskCreate" => {
                let title = arg_str(args, 0);
                if !title.trim().is_empty() {
                    let req =
                        projects::tasks_create(&koko_protocol::projects::TaskItemsCreateParams {
                            scope: koko_protocol::projects::TaskScope::Global,
                            project_id: None,
                            title: title.trim().to_string(),
                            body: None,
                            status: None,
                            priority: None,
                            note_ids: None,
                            source: None,
                        });
                    self.send_m8(store, req);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "loadMoreSearch" => {
                if self.link.is_live()
                    && let Some(cursor) = self.search_cursor.clone()
                {
                    let mut params =
                        koko_core::projects::palette_params(self.search_tab, &self.search);
                    params.cursor = Some(cursor);
                    if let Ok(value) = serde_json::to_value(&params) {
                        self.search_append = true;
                        let out = self
                            .link
                            .call_m8(koko_protocol::projects::methods::THREADS_SEARCH, value);
                        self.send_frames(store, &out.send);
                    }
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "threadOrgAction" => {
                use koko_core::projects::OrgAction;
                let action = match arg_str(args, 1).as_str() {
                    "reopen" => Some(OrgAction::Reopen),
                    "wake" => Some(OrgAction::Wake),
                    "promote" => Some(OrgAction::PromoteSideChat),
                    "snooze" => Some(OrgAction::SnoozeIndefinitely),
                    _ => Some(OrgAction::Settle),
                };
                if let Some(effect) =
                    action.and_then(|a| koko_core::projects::org_effect(&arg_str(args, 0), a, None))
                {
                    let out = self.link.call_m8(effect.method, effect.params);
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
            "stashRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.stash_rows_value()))
            }
            "shellBell" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_bell_value()))
            }
            "shellToasts" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_toasts_value()))
            }
            "shellMenu" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_menu_value()))
            }
            "shellMenuRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_menu_rows_value()))
            }
            "shellRename" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_rename_value()))
            }
            "shellConfirm" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_confirm_value()))
            }
            "shellHandoff" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_handoff_value()))
            }
            "shellHandoffRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_handoff_rows_value()))
            }
            "shellWorktree" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_worktree_value()))
            }
            "shellArchivedBar" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_archived_bar_value()))
            }
            "shellArchived" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_archived_value()))
            }
            "shellArchivedRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_archived_rows_value()))
            }
            "shellPalette" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_palette_value()))
            }
            "shellPaletteRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_palette_rows_value()))
            }
            "shellCoordinator" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_coordinator_value()))
            }
            "shellSessions" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_sessions_value()))
            }
            "shellSessionRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_session_rows_value()))
            }
            "shellSessionAgents" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_session_agent_rows_value()))
            }
            "shellSessionProjects" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_session_project_rows_value()))
            }
            "shellDock" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_dock_value()))
            }
            "shellDockPanels" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_dock_panels_value()))
            }
            "shellDockTabs" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_dock_tabs_value()))
            }
            "shellDockRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_dock_rows_value()))
            }
            "shellChanges" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_changes_value()))
            }
            "shellTerminal" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_terminal_value()))
            }
            "shellTerminalRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_terminal_rows_value()))
            }
            "shellUsage" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_usage_value()))
            }
            "shellUsageRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_usage_rows_value()))
            }
            "shellUsageLimits" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_usage_limit_rows_value()))
            }
            "shellFind" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_find_value()))
            }
            "shellMachine" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_machine_value()))
            }
            "shellEnvironment" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_environment_value()))
            }
            "shellFork" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_fork_value()))
            }
            "shellSpaces" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_spaces_value()))
            }
            "shellShell" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_shell_value()))
            }
            "requestStack" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.requests_stack_value()))
            }
            "requestCard" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.requests_card_value()))
            }
            "requestToasts" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(Value::list(
                    self.request_toasts
                        .iter()
                        .map(requests::RequestToast::to_value)
                        .collect(),
                )))
            }
            "secretCatch" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.secret_catch_value()))
            }
            "requestCancelTurn" => {
                let frames = self.requests_key(store, "Escape");
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestKey" => {
                let frames = self.requests_key(store, &arg_str(args, 0));
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestChoose" => {
                let frames = self.requests_choose(store, arg_f64(args, 0) as usize);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestPrimary" => {
                let frames = self.requests_primary(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestSecondary" => {
                let frames = self.requests_secondary(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestDeclineOpen" => {
                self.requests_decline_open();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestDeclineNote" => {
                self.requests_decline_note(arg_str(args, 0));
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestDeclineSubmit" => {
                let frames = self.requests_decline_submit(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestDeclineCancel" => {
                self.requests_decline_cancel();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestToggleWell" => {
                self.requests_toggle_well();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestOpen" => {
                self.requests_open();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestToggleCollapsed" => {
                self.requests_toggle_collapsed();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "questionCustom" => {
                self.question_custom(arg_str(args, 0));
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "questionNext" => {
                let frames = self.question_next(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "questionBack" => {
                self.question_back();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "questionEditStep" => {
                self.question_edit_step(arg_f64(args, 0) as usize);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "questionHold" => {
                let frames = self.question_hold(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "asyncCustom" => {
                self.async_custom(arg_str(args, 0));
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "asyncNext" => {
                let frames = self.async_next(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "asyncBack" => {
                self.async_back();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretValue" => {
                self.secret_value(arg_str(args, 0));
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretToggleReveal" => {
                self.secret_toggle_reveal();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretSubmit" => {
                let frames = self.secret_submit(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretKeep" => {
                self.secret_keep();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretStoreOpen" => {
                self.secret_store_open();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretStoreCancel" => {
                self.secret_store_cancel();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretManualValue" => {
                self.secret_manual_value_set(arg_str(args, 0));
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretManualCancel" => {
                self.secret_manual_cancel();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretName" => {
                self.secret_name(arg_str(args, 0));
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretFile" => {
                let frames = self.secret_file(store, arg_str(args, 0));
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretConfirm" => {
                let frames = self.secret_confirm(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "loginCode" => {
                self.login_code(arg_str(args, 0));
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "loginSubmitCode" => {
                let frames = self.login_submit_code(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "proposalToggle" => {
                self.proposal_toggle(&arg_str(args, 0));
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "proposalBrief" => {
                self.proposal_brief(arg_str(args, 0));
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "proposalAccept" => {
                let frames = self.proposal_accept(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "proposalDecline" => {
                let frames = self.proposal_decline(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "visualSend" => {
                let frames = self.visual_send(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "visualSkip" => {
                let frames = self.visual_skip(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "visualReply" => {
                let frames = self.visual_reply(store, &arg_str(args, 0));
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "recordChangeAnswer" => {
                let frames = self.record_change_answer(
                    store,
                    &arg_str(args, 0),
                    &arg_str(args, 1),
                    &arg_str(args, 2),
                );
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "recordReplyInChat" => {
                let frames = self.record_reply_in_chat(store, &arg_str(args, 0), &arg_str(args, 1));
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "settingsFire" => {
                // args: action, action arg, text, number, flag.
                let action = arg_str(args, 0);
                let arg = arg_str(args, 1);
                let text = arg_str(args, 2);
                let number = arg_f64(args, 3);
                let flag = matches!(args.get(4), Some(Value::Bool(true)));
                let fire_args: Vec<Value> = match action.as_str() {
                    "settingsEdit" => vec![Value::str(&arg), Value::str(&text)],
                    "settingsToggle" => vec![Value::str(&arg), Value::Bool(flag)],
                    "settingsNumber" | "settingsMixedUse" => {
                        vec![Value::str(&arg), Value::Number(number)]
                    }
                    "settingsLocal" => vec![
                        Value::str(&arg),
                        Value::str(&text),
                        Value::Number(number),
                        Value::Bool(flag),
                    ],
                    // Handlers that read the switch value at args[0].
                    "accountAddAdvanced"
                    | "accountAddMakeDefault"
                    | "pairingElevated"
                    | "exposureToggle"
                    | "machinesEnabled"
                    | "machinesFollowUpdates"
                    | "machinesKeepReachable"
                    | "machineRemoveStolen"
                    | "accountLoginFinish" => {
                        vec![Value::Bool(flag), Value::str(&text), Value::Number(number)]
                    }
                    // Handlers that read (id, switch) at args[0..2].
                    "accountSuggest" => vec![Value::str(&arg), Value::Bool(flag)],
                    // Select rows whose handler reads a number at args[0].
                    "pairingExpiry" => {
                        vec![Value::Number(text.parse().unwrap_or(number))]
                    }
                    _ => vec![
                        Value::str(if arg.is_empty() { &text } else { &arg }),
                        Value::str(&text),
                        Value::Number(number),
                        Value::Bool(flag),
                    ],
                };
                self.settings_answer(store, &action, &fire_args)
            }
            "requestToastDismiss" => {
                let key = arg_str(args, 0);
                self.request_toasts.retain(|toast| toast.key != key);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "exportState" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.export_value()))
            }
            "m7Dock" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_dock_value()))
            }
            "m7ChangeRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_change_rows_value()))
            }
            "m7StashRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_stash_rows_value()))
            }
            "m7FileRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_file_rows_value()))
            }
            "m7Editor" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_editor_value()))
            }
            "m7EditorTabRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_editor_tab_rows_value()))
            }
            "m7HistoryRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_history_rows_value()))
            }
            "m7PullRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_pull_rows_value()))
            }
            "m7PreviewRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_preview_rows_value()))
            }
            "dockM7Panel"
            | "dockM7Refresh"
            | "dockM7ToggleChecked"
            | "dockM7Stage"
            | "dockM7Unstage"
            | "dockM7Discard"
            | "dockM7DiscardConfirm"
            | "dockM7DiscardCancel"
            | "dockM7Stash"
            | "dockM7StashAction"
            | "dockM7CommitDraft"
            | "dockM7Commit"
            | "dockM7Push"
            | "dockM7OpenFolder"
            | "dockM7OpenFile"
            | "dockM7EditorEdited"
            | "dockM7EditorClose"
            | "dockM7HistoryFilter"
            | "dockM7PullAction"
            | "dockM7MergeMethod"
            | "dockM7PreviewOpen"
            | "dockM7Draft" => {
                use koko_core::dock::{DockIntent, DockTab, StashAction};
                let path = arg_str(args, 0);
                let some_path = (!path.is_empty()).then_some(path.clone());
                let intent = match source {
                    "dockM7Panel" => match path.as_str() {
                        "changes" => DockIntent::SelectTab(DockTab::Changes),
                        "explorer" => DockIntent::SelectTab(DockTab::Files),
                        _ => return Ok(Answer::Now(Reply { ok: true }.to_value())),
                    },
                    "dockM7Refresh" => DockIntent::SelectTab(DockTab::Changes),
                    "dockM7ToggleChecked" => DockIntent::ToggleChecked(path),
                    "dockM7Stage" => DockIntent::Stage(some_path),
                    "dockM7Unstage" => DockIntent::Unstage(some_path),
                    "dockM7Discard" => DockIntent::RequestDiscard(some_path),
                    "dockM7DiscardConfirm" => DockIntent::ConfirmDiscard,
                    "dockM7DiscardCancel" => DockIntent::CancelDiscard,
                    "dockM7Stash" => DockIntent::StashChecked {
                        include_untracked: matches!(args.get(0), Some(Value::Bool(true))),
                    },
                    "dockM7StashAction" => DockIntent::StashAction {
                        index: arg_f64(args, 0) as u32,
                        action: match arg_str(args, 1).as_str() {
                            "pop" => StashAction::Pop,
                            "drop" => StashAction::Drop,
                            _ => StashAction::Apply,
                        },
                    },
                    "dockM7CommitDraft" => DockIntent::EditCommitDraft(path),
                    "dockM7Commit" => DockIntent::Commit {
                        include_unstaged: matches!(args.get(0), Some(Value::Bool(true))),
                    },
                    "dockM7OpenFolder" => DockIntent::OpenFolder(path),
                    "dockM7OpenFile" => DockIntent::OpenFile(path),
                    "dockM7EditorEdited" => DockIntent::EditorEdited(path),
                    "dockM7EditorClose" => DockIntent::EditorClosed(path),
                    "dockM7HistoryFilter" => DockIntent::SetHistoryFilter {
                        query: path,
                        failures_only: matches!(args.get(1), Some(Value::Bool(true))),
                    },
                    "dockM7PullAction" => DockIntent::PullAction {
                        number: arg_f64(args, 0) as u64,
                        action: match arg_str(args, 1).as_str() {
                            "approve" => koko_protocol::dock::PrActionKind::Approve,
                            "enqueue" => koko_protocol::dock::PrActionKind::Enqueue,
                            _ => koko_protocol::dock::PrActionKind::Merge,
                        },
                    },
                    "dockM7MergeMethod" => DockIntent::SetMergeMethod(path),
                    "dockM7PreviewOpen" => DockIntent::PreviewOpened(path),
                    "dockM7Draft" => DockIntent::RequestCommitDraft,
                    _ => DockIntent::Push { force: false },
                };
                let frames = self.apply_dock_intent(intent);
                self.send_frames(store, &frames);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "settingsPanel"
            | "railUsageRows"
            | "usageSummaryRows"
            | "accountListRows"
            | "settingsSearchRows"
            | "iconPackRows"
            | "settingsPanelOpen"
            | "settingsRefresh"
            | "settingsPanelSearch"
            | "setPrivacyMask"
            | "pickIconPack" => self.m6_settings_answer(store, source, args),
            _ => {
                const ONBOARDING: &[&str] = &[
                    "onboarding",
                    "agentsContinue",
                    "agent",
                    "projectsMode",
                    "projectToggle",
                    "projectsRescan",
                    "projectsChooseFolder",
                    "projectsPrimary",
                    "projectsFreeChat",
                    "skipped",
                    "prefs",
                    "addProject",
                    "welcome",
                ];
                const SETTINGS: &[&str] = &[
                    "settings",
                    "account",
                    "acp",
                    "pairing",
                    "token",
                    "exposure",
                    "storage",
                    "daemonUpdate",
                    "harness",
                    "outbox",
                    "integrations",
                    "skills",
                    "plugins",
                    "projectsSelect",
                    "computer",
                    "antigravity",
                    "notificationAccess",
                    "appUpdate",
                    "cli",
                    "machines",
                    "machinePause",
                    "machineRename",
                    "machineRemove",
                    "machineDoctor",
                    "machineShowCode",
                    "machineJoin",
                    "machineAddFound",
                    "machineMergeFound",
                ];
                if (source == "onboardingTerminalClose" && self.onboarding.terminal.is_some())
                    || ONBOARDING.iter().any(|prefix| source.starts_with(prefix))
                {
                    self.onboarding_answer(store, source, args)
                } else if let Some(result) = self.shell_answer(store, source, args) {
                    result
                } else if SETTINGS.iter().any(|prefix| source.starts_with(prefix)) {
                    self.settings_answer(store, source, args)
                } else {
                    self.composer_answer(store, source, args)
                }
            }
        }
    }

    fn parse(
        &mut self,
        store: &mut Store,
        source: &str,
        _args: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        if source == "tick" {
            if let Some(answer) = self.settings_parse("settingsPersist", outcome) {
                return Ok(answer);
            }
            return Ok(Answer::Now(Reply { ok: true }.to_value()));
        }
        if matches!(source, "settingsPanel" | "setPrivacyMask" | "pickIconPack") {
            return self.m6_settings_parse(source, outcome);
        }
        if source.starts_with("settings") || source.starts_with("onboarding") {
            match self.settings_parse(source, outcome) {
                Some(Answer::Later(request)) => return Ok(Answer::Later(request)),
                Some(_) if source.starts_with("onboarding") => {
                    return Ok(Answer::Now(self.onboarding_state_view().to_value()));
                }
                Some(answer) => return Ok(answer),
                None => return Ok(Answer::Now(Reply { ok: true }.to_value())),
            }
        }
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
            "settingsPanel" | "setPrivacyMask" | "pickIconPack" => {
                self.m6_settings_parse(source, outcome)
            }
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
                let extra = self.fold(store, out.events);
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
