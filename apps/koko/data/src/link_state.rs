//! Daemon link lifecycle and list/thread folding (split from `lib.rs`).

use crate::*;

/// Whether a thread list replaces or merges into the known list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListUpdate {
    /// Merge a `since_seq` refresh into the known list.
    Incremental,
    /// Replace the known list wholesale.
    Full,
}

/// Where an upserted thread payload came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ThreadSource {
    /// A live thread event payload.
    Event,
    /// A list or surface-result snapshot.
    Snapshot,
}

impl Koko {
    pub(crate) fn link_value(&self) -> Value {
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

    pub(crate) fn endpoint(&mut self) -> Result<&Endpoint, String> {
        if self.endpoint.is_none() {
            let dir = std::env::var_os("KOKO_DATA_DIR").map(std::path::PathBuf::from);
            match resolve(dir.as_deref()) {
                Ok(ep) => self.endpoint = Some(ep),
                Err(e) => return Err(e.to_string()),
            }
        }
        self.endpoint
            .as_ref()
            .ok_or_else(|| "endpoint resolution produced nothing".to_string())
    }

    pub(crate) fn ticket_request(
        &mut self,
        store: &Store,
        delay_ms: u64,
    ) -> Result<Request, DataError> {
        let ep = self.endpoint().map_err(DataError::Unavailable)?.clone();
        // Exactly one trailing `/ws` segment drops (a daemon
        // mounted under a `/ws` prefix keeps it), matching
        // every other HTTP base derived from the socket URL.
        let session_url = format!("{}/session", daemon_http_base(&ep.ws_url));
        self.attempt_started_ms = crate::host::monotonic_ms(store);
        self.connection = ConnectionState::Connecting;
        // No request deadline: it cannot cross the Rust module
        // seam, so the host carrier owns connect/global timeouts.
        let req = Request::post_json(&session_url, "{}")
            .header("authorization", &format!("Bearer {}", ep.token));
        if delay_ms > 0 {
            let due = (self.attempt_started_ms as u64).saturating_add(delay_ms);
            Ok(req.due(due))
        } else {
            Ok(req)
        }
    }

    pub(crate) fn retry(&mut self, store: &Store) -> Result<Answer, DataError> {
        let delay = if self.reconnect_now {
            self.reconnect_now = false;
            self.backoff.reset();
            0
        } else {
            // Deterministic jitter source: the runner clock's fractional
            // part. Backoff shape (500ms -> 15s) matches the reference.
            let frac = crate::host::monotonic_ms(store).fract().abs();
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

    pub(crate) fn send_frames(&mut self, store: &mut Store, frames: &[String]) {
        if self.socket_open
            && let Some(resource) = self.socket_resource
        {
            for frame in frames {
                store.stage_socket(resource, SocketOp::Text(frame.clone()));
            }
        }
    }

    pub(crate) fn close_socket(&mut self, store: &mut Store, reason: &str) {
        if self.socket_open
            && let Some(resource) = self.socket_resource
        {
            store.stage_socket(
                resource,
                SocketOp::Close {
                    code: 1000,
                    reason: reason.to_string(),
                },
            );
        }
        self.socket_open = false;
    }

    pub(crate) fn announce(&self) {
        self.native.changed(TOPIC);
    }

    pub(crate) fn apply_list(&mut self, list: &ThreadsListResult, update: ListUpdate) {
        if update == ListUpdate::Incremental {
            for t in &list.threads {
                self.upsert_thread(t.clone(), ThreadSource::Snapshot);
            }
            // Activity: replace for returned threads, clear when absent.
            // A thread this page archived was just removed by its
            // upsert; its activity must not resurrect a glyph.
            let returned: HashSet<&str> = list.threads.iter().map(|t| t.id.as_str()).collect();
            let live: HashSet<&str> = self.threads.iter().map(|t| t.id.as_str()).collect();
            for a in &list.activity {
                if live.contains(a.thread_id.as_str()) {
                    self.activity.insert(a.thread_id.clone(), a.clone());
                }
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
    pub(crate) fn upsert_thread(
        &mut self,
        mut thread: ThreadSummary,
        source: ThreadSource,
    ) -> Vec<String> {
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
            if source == ThreadSource::Event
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

    pub(crate) fn remove_thread(&mut self, id: &str) {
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
    pub(crate) fn default_draft_target(&mut self) {
        if self.draft_chosen || self.selected_id.is_some() {
            return;
        }
        self.draft_project_id =
            koko_core::sidebar::order_projects(&self.projects, &self.project_order)
                .into_iter()
                .find(|p| !koko_protocol::model::is_free_chat_project(&p.id))
                .map(|p| p.id.clone());
    }

    pub(crate) fn request_refresh(&mut self) -> Vec<String> {
        if self.refresh_in_flight || !self.link.is_live() {
            return Vec::new();
        }
        self.refresh_in_flight = true;
        self.link.refresh_threads(Some(self.list_head)).send
    }

    /// Folds typed M8 detail/search answers (schedules.get,
    /// tasks.items.get, notes.search/tidy, projects roots/
    /// browse/scan/members/map) into state. True when handled.
    /// List surfaces fold in `fold`; these answers were dropped
    /// to `M8CallDone` before typed events landed.
    pub(crate) fn fold_m8_detail(&mut self, event: &LinkEvent) -> bool {
        match event {
            LinkEvent::ScheduleDetail(detail) => {
                if let Some(existing) = self
                    .m8
                    .schedules
                    .iter_mut()
                    .find(|sc| sc.id == detail.schedule.id)
                {
                    *existing = detail.schedule.clone();
                } else {
                    self.m8.schedules.push(detail.schedule.clone());
                }
                self.m8_schedule_runs = detail.runs.clone();
                self.m8_schedule_runs_for = detail.schedule.id.clone();
            }
            LinkEvent::TaskDetail(detail) => {
                if let Some(task) = &detail.task {
                    if let Some(existing) = self.m8.tasks.iter_mut().find(|t| t.id == task.id) {
                        *existing = task.clone();
                    } else {
                        self.m8.tasks.push(task.clone());
                    }
                }
            }
            LinkEvent::NotesSearch(hits) => {
                self.m8_note_search = hits.results.clone();
                self.m8_note_search_pending = false;
            }
            LinkEvent::NotesTidyOffer(offer) => {
                self.m8_tidy_offer = Some((**offer).clone());
            }
            LinkEvent::RootsPreview(preview) => {
                self.fold_roots_preview(preview);
            }
            LinkEvent::ProjectsBrowse(browse) => {
                self.m8_browse = Some((**browse).clone());
            }
            LinkEvent::ScanRepos(scan) => {
                self.m8_scan = Some((**scan).clone());
                // Preselect current members when this scan can
                // replace them; any other scan clears selection
                // so stale relative paths never apply.
                self.m8_scan_selected = self
                    .scan_group_project()
                    .map(|project| project.members.iter().map(|m| m.path.clone()).collect())
                    .unwrap_or_default();
            }
            LinkEvent::MembersStatus(status) => {
                self.m8_members = Some((**status).clone());
            }
            LinkEvent::ProjectMap(map) => {
                self.m8_project_map = Some((**map).clone());
            }
            _ => return false,
        }
        self.m8_error.clear();
        self.announce();
        true
    }
}
