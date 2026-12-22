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

    /// The slot a typed M8 detail read folds into, when it
    /// is one of the single-slot reads whose answer must
    /// not fold over a newer ask. Tidy offer and snooze
    /// share the offer slot. Search/find/graph answers
    /// already drop stale in the link; list answers
    /// replace wholesale and mutations answer done.
    pub(crate) fn m8_detail_slot(method: &str) -> Option<&'static str> {
        use koko_protocol::projects::methods as m8;
        Some(match method {
            m8::SCHEDULES_GET => "schedules.get",
            m8::SCHEDULES_PREVIEW => "schedules.preview",
            m8::NOTES_GET => "notes.get",
            m8::NOTES_TIDY_OFFER | m8::NOTES_TIDY_SNOOZE => "notes.tidy",
            m8::PROJECTS_BROWSE => "projects.browse",
            m8::PROJECTS_SCAN_REPOS => "projects.scan_repos",
            m8::PROJECTS_MEMBERS_STATUS => "projects.members.status",
            m8::PROJECTS_MAP => "projects.map",
            m8::PROJECTS_ROOTS_PREVIEW => "projects.roots.preview",
            _ => return None,
        })
    }

    /// Counts one detail read as issued. A call the link
    /// drops unsent (not live) never answers, so it must
    /// not count: the next real answer would read stale.
    pub(crate) fn note_m8_detail_ask(&mut self, method: &str) {
        if !self.link.is_live() {
            return;
        }
        if let Some(slot) = Self::m8_detail_slot(method) {
            let asks = self.m8_detail_asks.entry(slot).or_insert((0, 0, 0));
            asks.0 = asks.0.saturating_add(1);
        }
    }

    /// Whether the detail answer now arriving is the
    /// latest ask's: answers settle in issue order, so an
    /// answer arriving while a newer ask is outstanding
    /// (or after its slot was invalidated) is the
    /// superseded ask's and drops. Untracked answers (no
    /// ask counted) fold as before.
    pub(crate) fn m8_detail_answer_current(&mut self, slot: &str) -> bool {
        let Some(asks) = self.m8_detail_asks.get_mut(slot) else {
            return true;
        };
        if asks.0 == 0 {
            return true;
        }
        asks.1 = asks.1.saturating_add(1);
        asks.1 == asks.0 && asks.1 > asks.2
    }

    /// Invalidates detail answers still in flight for the
    /// slots (their surface closed or its context moved
    /// on), without issuing a new ask.
    pub(crate) fn invalidate_m8_detail(&mut self, slots: &[&'static str]) {
        for slot in slots {
            if let Some(asks) = self.m8_detail_asks.get_mut(slot) {
                asks.2 = asks.0;
            }
        }
    }

    /// The editor's detail reads: closing or switching
    /// the editor invalidates them all, so a browse/scan/
    /// preview/note answer for the old editor cannot fold
    /// into the new one.
    pub(crate) fn invalidate_m8_editor_asks(&mut self) {
        self.invalidate_m8_detail(&[
            "projects.browse",
            "projects.scan_repos",
            "projects.roots.preview",
            "notes.get",
            "schedules.preview",
        ]);
    }

    /// Replaces the editor wholesale (open, close, saved
    /// close), bumping its generation so saves counted
    /// against the replaced editor settle nothing here.
    pub(crate) fn replace_m8_editor(&mut self, editor: M8Editor) {
        self.m8_editor_gen = self.m8_editor_gen.wrapping_add(1);
        self.m8_editor = editor;
    }

    /// Counts one editor-save-method call as issued: an
    /// editor save names its (kind, id, generation), the
    /// same method from another surface (pin/org) names
    /// none. A call the link drops unsent (not live)
    /// never answers, so it must not count: the next real
    /// answer would settle against it instead of its own.
    pub(crate) fn note_m8_editor_call(&mut self, method: &'static str, save: Option<M8EditorSave>) {
        if self.link.is_live() {
            self.m8_editor_calls.push((method, save));
        }
    }

    /// Settles the oldest in-flight call of `method`
    /// against its answer: closes the editor only when
    /// that call was the open editor's own save. An
    /// unrelated or superseded editor's answer (the
    /// person switched editors, or pin/org rode the same
    /// method) leaves the open draft alone; a failure
    /// settles the call the same way without closing.
    pub(crate) fn settle_m8_editor_call(&mut self, method: &str, answered: bool) {
        let Some(pos) = self
            .m8_editor_calls
            .iter()
            .position(|(sent, _)| *sent == method)
        else {
            return;
        };
        let (_, save) = self.m8_editor_calls.remove(pos);
        if !answered {
            return;
        }
        let Some(save) = save else {
            return;
        };
        if save.kind != self.m8_editor.kind
            || save.id != self.m8_editor.id
            || save.generation != self.m8_editor_gen
        {
            return;
        }
        // Edits made while the save was in flight are
        // not in what landed: closing would discard
        // them silently, so the editor stays open
        // holding them. A schedule create is the
        // exception — it has no id to update, and a
        // second save would create a duplicate — so
        // it closes as before.
        if save.snapshot != self.m8_editor_snapshot()
            && !(save.kind == "schedule" && save.id.is_empty())
        {
            self.m8_editor.problems =
                "Saved. Edits made while saving are still unsaved.".to_string();
            if matches!(save.kind.as_str(), "note" | "task" | "roots") {
                // The landed save bumped the revision;
                // adopt the re-listed row's before the
                // next save writes against the stale one.
                self.m8_editor.saved_revision_pending = true;
                self.adopt_saved_editor_revision();
            }
            return;
        }
        let kind = save.kind;
        self.replace_m8_editor(M8Editor::default());
        self.invalidate_m8_editor_asks();
        if kind != "tags" {
            self.m8_browse = None;
            self.m8_scan = None;
            self.m8_scan_selected.clear();
        }
    }

    /// Adopts the re-listed row's revision into an
    /// editor kept open by edits made during its save,
    /// once the list carries a newer one than the
    /// editor holds. Until then the pending flag stays:
    /// the row showing the pre-save revision is not
    /// yet the refresh the save asked for.
    pub(crate) fn adopt_saved_editor_revision(&mut self) {
        if !self.m8_editor.saved_revision_pending {
            return;
        }
        let id = self.m8_editor.id.clone();
        match self.m8_editor.kind.as_str() {
            "note" => {
                if let Some(note) = self.m8.notes.iter().find(|n| same_id(&n.id, &id))
                    && note.revision != self.m8_editor.revision
                {
                    self.m8_editor.revision = note.revision;
                    self.m8_editor.saved_revision_pending = false;
                }
            }
            "task" => {
                if let Some(task) = self.m8.tasks.iter().find(|t| same_id(&t.id, &id))
                    && task.revision != self.m8_editor.revision
                {
                    self.m8_editor.revision = task.revision;
                    self.m8_editor.saved_revision_pending = false;
                }
            }
            "roots" => {
                if let Some(project) = self.m8.projects.iter().find(|p| same_id(&p.id, &id))
                    && project.roots_revision != self.m8_editor.roots_revision
                {
                    self.m8_editor.roots_revision = project.roots_revision;
                    self.m8_editor.saved_revision_pending = false;
                }
            }
            _ => self.m8_editor.saved_revision_pending = false,
        }
    }

    /// Counts one surface-settling mutation call as
    /// issued, naming the project (and tidy-check
    /// generation) it was issued for. A call the link
    /// drops unsent (not live) never answers, so it must
    /// not count: the next real answer would settle
    /// against it instead of its own.
    pub(crate) fn note_m8_mutation_call(
        &mut self,
        method: &'static str,
        project: &str,
        generation: u64,
    ) {
        if self.link.is_live() {
            self.m8_mutation_calls
                .push((method, project.to_string(), generation));
        }
    }

    /// Settles the oldest in-flight mutation call of
    /// `method` against its answer, returning the
    /// (project, generation) it was issued for. `None`
    /// when no counted call names the method: the answer
    /// is no live surface's to settle.
    pub(crate) fn settle_m8_mutation_call(&mut self, method: &str) -> Option<(String, u64)> {
        let pos = self
            .m8_mutation_calls
            .iter()
            .position(|(sent, _, _)| *sent == method)?;
        let (_, project, generation) = self.m8_mutation_calls.remove(pos);
        Some((project, generation))
    }

    /// Whether a counted surface-settling mutation of
    /// `method` for `project` is still in flight: the
    /// surface stays live until it answers, so a second
    /// press must not send a duplicate behind it.
    pub(crate) fn m8_mutation_in_flight(&self, method: &str, project: &str) -> bool {
        self.m8_mutation_calls
            .iter()
            .any(|(sent, issued_for, _)| *sent == method && issued_for == project)
    }

    /// Whether the open editor's own save is still in
    /// flight: the editor stays open until it answers,
    /// so a second save press must not send a duplicate
    /// (a second create would duplicate the row).
    pub(crate) fn m8_editor_save_in_flight(&self) -> bool {
        self.m8_editor_calls.iter().any(|(_, save)| {
            save.as_ref().is_some_and(|save| {
                save.kind == self.m8_editor.kind
                    && save.id == self.m8_editor.id
                    && save.generation == self.m8_editor_gen
            })
        })
    }

    /// Raises the M8 error line, bumping its generation
    /// so calls counted against an older error cannot
    /// clear this one when their done lands.
    pub(crate) fn set_m8_error(&mut self, message: String) {
        self.m8_error_gen = self.m8_error_gen.wrapping_add(1);
        self.m8_error = message;
    }

    /// Whether `method` answers as `M8CallDone` rather
    /// than a typed event (mirrors the link's decode:
    /// list/detail/search/org/add answers are typed,
    /// mutations and unknown methods answer done).
    fn m8_answers_done(method: &str) -> bool {
        use koko_protocol::projects::methods as m8;
        !matches!(
            method,
            m8::PROJECTS_LIST
                | m8::SCHEDULES_LIST
                | m8::NOTES_LIST
                | m8::TASKS_ITEMS_LIST
                | m8::THREADS_SEARCH
                | m8::THREADS_FIND
                | m8::GIT_LOG
                | m8::SCHEDULES_PREVIEW
                | m8::PROJECTS_ROOTS_PREVIEW
                | m8::NOTES_GET
                | m8::THREADS_UPDATE
                | m8::THREADS_FORK
                | m8::SCHEDULES_GET
                | m8::TASKS_ITEMS_GET
                | m8::NOTES_SEARCH
                | m8::NOTES_TIDY_OFFER
                | m8::NOTES_TIDY_SNOOZE
                | m8::PROJECTS_BROWSE
                | m8::PROJECTS_SCAN_REPOS
                | m8::PROJECTS_MEMBERS_STATUS
                | m8::PROJECTS_MAP
                | m8::PROJECTS_ADD
        )
    }

    /// Counts one done-answering call as issued, tagged
    /// with the error generation showing now. A call the
    /// link drops unsent (not live) never answers, so it
    /// must not count: the next real done would settle
    /// against it instead of its own.
    pub(crate) fn note_m8_done_call(&mut self, method: &'static str) {
        if self.link.is_live() && Self::m8_answers_done(method) {
            self.m8_done_calls.push((method, self.m8_error_gen));
        }
    }

    /// Settles the oldest in-flight done-answering call
    /// of `method` against its answer. True only when a
    /// counted call settled and the error generation is
    /// still the one showing at its issue: that done may
    /// clear the error line. An uncounted done, or one
    /// issued before the showing error was raised,
    /// clears nothing.
    pub(crate) fn settle_m8_done_call(&mut self, method: &str) -> bool {
        let Some(pos) = self
            .m8_done_calls
            .iter()
            .position(|(sent, _)| *sent == method)
        else {
            return false;
        };
        let (_, generation) = self.m8_done_calls.remove(pos);
        generation == self.m8_error_gen
    }

    /// The socket died (or a fresh one replaced the link):
    /// every call that was in flight on it will never answer,
    /// and no failure event names them. Settle the loading /
    /// busy / requested state those calls owned, mirroring
    /// each surface's failure fold, so the next user action
    /// retries instead of spinning or staying disabled for
    /// the whole session. Optimistic sends and the create
    /// pending stay: their outcome is unknown, not failed,
    /// and the reconnect snapshot/list sync settles them.
    pub(crate) fn unwedge_in_flight(&mut self) {
        // Detail reads in flight died with the socket and
        // never answer; their counts must not stale the
        // first ask after reconnect.
        self.m8_detail_asks.clear();
        // Editor saves in flight died too; their settles
        // must not close an editor opened after reconnect.
        self.m8_editor_calls.clear();
        // Surface-settling mutations died too; their
        // settles must not clear an offer checked after
        // reconnect or re-ask a panel opened since, and
        // the tidy-start guard they held clears with them.
        self.m8_mutation_calls.clear();
        self.m8_tidy_busy = false;
        // Dock mutations died too; their double-press
        // guards must not wedge the dock after reconnect.
        self.dock_mutation_calls.clear();
        // Queue mutations in flight died too, outcome
        // unknown: their overlays must not fight the
        // reconnect queue list, which is authoritative
        // for what actually landed. A steer whose
        // bubble still stands (sending, about to fail
        // below, or already failed) keeps its record
        // as suppression: clearing it returned the
        // still-queued daemon row on the reconnect
        // list beside the failed bubble. If the steer
        // did land, the row is absent from that list
        // and the record settles there.
        let standing: Vec<(String, String)> = self
            .pending_sends
            .sends
            .iter()
            .filter(|send| {
                matches!(
                    send.state,
                    koko_core::composer::PendingState::Sending
                        | koko_core::composer::PendingState::Failed { .. }
                )
            })
            .map(|send| (send.thread_id.clone(), send.message_id.clone()))
            .collect();
        self.composer.queue_pending.retain(|op| {
            op.kind == crate::composer::QueuePendingKind::Steer
                && standing.iter().any(|(thread_id, id)| {
                    same_id(thread_id, &op.row.thread_id) && same_id(id, &op.row.id)
                })
        });
        // A generated commit draft in flight died too;
        // its stale-answer guard must not drop the next
        // ask's answer after reconnect.
        self.dock_commit_draft_asked.clear();
        // Done-answering calls died too; a done after
        // reconnect is no dead call's and must not clear
        // an error raised since.
        self.m8_done_calls.clear();
        // Cleared searches' in-flight answers died too;
        // their stale flags must not drop the first
        // answer after reconnect.
        self.search_stale_answer = false;
        self.m8_note_search_stale_answer = false;
        self.shell.find.stale_answer = false;
        self.refresh_in_flight = false;
        self.git_graph_loading = false;
        self.m8.git_log_page_failed();
        self.m8_note_search_pending = false;
        // Detail surfaces still loading across the drop get
        // no answer and no re-ask on reconnect (the list
        // refresh does not re-issue them), so they settle
        // like their failure folds: a runs panel whose
        // history never landed closes, a members/map panel
        // with nothing loaded closes, and a roots check
        // stops reading \"Checking folder…\". Loaded panels
        // and previews stay.
        if self.m8_schedule_runs_for != self.m8_schedule_detail_id {
            self.m8_schedule_detail_id.clear();
        }
        if (self.m8_detail_kind == "members"
            && (self.m8_members.is_none() || self.m8_members_project != self.m8_detail_project))
            || (self.m8_detail_kind == "map"
                && self
                    .m8_project_map
                    .as_ref()
                    .is_none_or(|r| r.project_id != self.m8_detail_project))
        {
            self.m8_detail_kind.clear();
            self.m8_detail_project.clear();
            self.m8_retry_confirm = false;
        }
        if self.m8_editor.kind == "roots" && !self.m8_editor.roots_preview_project.is_empty() {
            if self.m8_editor.preview == "Checking folder\u{2026}" {
                self.m8_editor.preview.clear();
            }
            self.m8_editor.roots_preview_project.clear();
        }
        // A tidy check in flight reads "Checking stale
        // notes…" until its offer lands; reconnect never
        // re-asks it, so the banner would check forever. A
        // landed offer (or the started note) stays.
        if !self.m8_tidy_project.is_empty()
            && self.m8_tidy_offer.is_none()
            && self.m8_tidy_note.is_empty()
        {
            self.m8_tidy_project.clear();
        }
        // PR details still in flight retry on the next fold;
        // ones already cached stay requested.
        self.pr_requested
            .retain(|key| self.pr_details.contains_key(key));
        if let Some(state) = &mut self.transcript {
            state.page_in_flight = None;
            state.hydrating.clear();
            // A patch row left Loading never refetches (the
            // expand arm only fetches a vacant entry); drop
            // it so re-expanding asks again.
            state
                .patches
                .retain(|_, patch| *patch != koko_core::transcript::PatchState::Loading);
            // A turn diff still in flight (or failed before
            // the drop) refetches once after reconnect; a
            // loaded diff stays.
            for entry in state.diffs.values_mut() {
                if entry.diff.is_none() {
                    entry.requested = false;
                }
            }
        }
        // Composer pickers, as the unscoped-failure fold.
        self.composer.files_query = None;
        self.composer.files_loading = false;
        self.composer.mention_query = None;
        self.composer.mention_loading = false;
        self.composer.skills_key = None;
        self.composer.skills_loading = false;
        self.composer.catalog_requested.clear();
        self.composer.workspace_line.clear();
        // Composer sends in flight died with the socket and
        // no SendFailed follows: a pending create left
        // counted disables the send gate for the session
        // (its draft already cleared), and a Sending bubble
        // wedges its thread the same way. Settle both like
        // their failure folds — the create's message back
        // into its draft, bubbles failed with their
        // retry/edit affordance. Accepted sends keep their
        // state: their real event may still land.
        if let Some(create) = self.composer.create_pending.take() {
            self.pending_sends.remove(&create.message_id);
            self.restore_failed_create(
                create,
                "Connection lost. Your message is saved.".to_string(),
            );
        }
        let sending: Vec<String> = self
            .pending_sends
            .sends
            .iter()
            .filter(|send| matches!(send.state, koko_core::composer::PendingState::Sending))
            .map(|send| send.message_id.clone())
            .collect();
        for message_id in sending {
            self.pending_sends
                .fail(&message_id, "Connection lost.".to_string());
        }
        // Request card answer in flight: the card stays in
        // the stack, so it must be answerable again.
        self.requests.sending_id.clear();
        // An act step in flight died too; its row must be
        // pressable again after reconnect.
        self.requests.act_pending_id.clear();
        self.requests.act_pending_action.clear();
        // A secret store in flight died too; its guard
        // must not wedge the strip after reconnect.
        self.requests.secret_storing = false;
        if let Some(state) = &mut self.requests.question {
            state.sending = false;
        }
        if let Some(state) = &mut self.requests.async_state {
            state.sending = false;
        }
        // Shell surfaces.
        self.shell.usage.loading = false;
        self.shell.archived.loading = false;
        self.shell.tasks_loading = false;
        self.shell.explorer_loading = false;
        self.shell.changes.loading = false;
        if self.shell.changes.patch_state == "loading" {
            self.shell.changes.patch_state = "failed";
        }
        self.shell.changes.commit_busy = false;
        self.shell.changes.pr_busy = false;
        self.shell.agents_checking = false;
        self.shell.palette.searching = false;
        // Terminal input in flight died with the socket:
        // its outcome is unknown, not refused, so the
        // stashed line is not restored (re-sending could
        // run it twice); the connection failure itself
        // is the surface.
        self.shell.terminal_pending_inputs.clear();
        // Terminal subscriptions died with the socket
        // too: clear the flag (and stale any subscribe
        // answer still naming the old socket) so the
        // next list re-subscribes instead of leaving
        // every known tab silent after reconnect.
        let terminal_ids: Vec<String> = self
            .shell
            .terminals
            .iter()
            .map(|terminal| terminal.id.clone())
            .collect();
        for terminal in &mut self.shell.terminals {
            terminal.subscribed = false;
        }
        for terminal_id in terminal_ids {
            self.invalidate_surface(&format!("terminals.subscribe:{terminal_id}"));
        }
        // A sessions fetch whose provider queries died
        // settles like every provider failing: partial rows
        // stay, the dialog stops loading. A resume in flight
        // re-enables its primary the same way.
        if self.shell.sessions.outstanding > 0 {
            self.shell.sessions.outstanding = 0;
            self.shell
                .sessions
                .errors
                .push("connection lost".to_string());
            self.shell_sessions_finish();
        }
        self.shell.sessions.dialog.opening = false;
        // Dialog mutations whose answers died with the
        // socket: a late fold after reconnect must not
        // consume a retry's pending slot, close a reopened
        // dialog/sheet/entry, clear a retry's busy flag, or
        // select over the current thread. The retry re-asks
        // under a fresh generation.
        for surface in [
            "settings.get",
            "settings.update",
            "settings.share",
            "settings.panel.summary",
            "settings.panel.accounts",
            "coordinator.open",
            "coordinator.switch",
            "sessions.resume",
            "spaces.create",
            "fork.confirm",
            "github.pr.create",
            "dock.commit",
            "threads.release",
        ] {
            self.invalidate_surface(surface);
        }
        // Archive/undo slots are per thread: invalidate
        // every thread one could be in flight for (listed,
        // behind the archived bar, in the archived dialog,
        // or named by an Undo toast — the optimistic
        // archive already removed its row from the list).
        let mut archive_ids: Vec<String> = self
            .threads
            .iter()
            .map(|thread| thread.id.clone())
            .collect();
        if let Some(thread) = &self.shell.archived_selected {
            archive_ids.push(thread.id.clone());
        }
        archive_ids.extend(self.shell.archived.rows.iter().map(|row| row.id.clone()));
        archive_ids.extend(self.shell.toasts.iter().filter_map(|toast| {
            if let shell_ui::ToastAction::UndoArchive { thread_id } = &toast.action {
                Some(thread_id.clone())
            } else {
                None
            }
        }));
        for thread_id in archive_ids {
            self.invalidate_surface(&format!("threads.archive:{thread_id}"));
        }
        if let Some(entry) = &mut self.shell.new_space {
            entry.sending = false;
        }
        // Project updates in flight died with the socket:
        // a late answer must not restore the name/space/
        // overrides the user has since re-edited.
        let project_ids: Vec<String> = self
            .projects
            .iter()
            .map(|project| project.id.clone())
            .collect();
        for project_id in project_ids {
            self.invalidate_surface(&format!("projects.update:{project_id}"));
        }
        self.shell.coord_pending = None;
        self.shell.coord_refreshing = false;
        self.shell.find.state.loading = false;
        // A release whose answer died must not toast for the
        // next release that happens to land.
        self.shell.pending_release = false;
        if let Some(fork) = &mut self.shell.fork {
            fork.note_loading = false;
            // Confirm stays disabled while sending; the dead
            // confirm must be retryable, not wedged.
            fork.sending = false;
        }
        // A hand-off create in flight died too: left
        // pending, a later unrelated send failure naming
        // that thread would settle a dialog it never
        // asked, and the dialog itself stays sending.
        if self.shell.pending_handoff_thread.take().is_some()
            && let Some(handoff) = &mut self.shell.handoff
        {
            handoff.sending = false;
            if handoff.error.is_empty() {
                handoff.error = "Connection lost. Try again.".to_string();
            }
        } else if let Some(handoff) = &mut self.shell.handoff {
            handoff.sending = false;
        }
        // A login catch in flight falls back to the
        // paste-the-address path, as its failure fold does.
        if let Some(login) = &mut self.requests.login
            && login.catching
        {
            login.catching = false;
            if login.url.is_empty() {
                login.fallback = Some(requests::CallbackFallback::Unreachable);
            }
        }
        if let Some(entry) = &mut self.shell.new_space {
            entry.sending = false;
        }
        if let Some(worktree) = &mut self.shell.worktree {
            worktree.busy = false;
        }
        // Dock editor saves (current and parked docks): the
        // buffer is kept, the save reads failed, not saving
        // forever.
        for dock in std::iter::once(&mut self.dock).chain(self.dock_cache.values_mut()) {
            for tab in &mut dock.editor_tabs {
                if matches!(tab.save, koko_core::dock::SaveState::Saving) {
                    tab.save = koko_core::dock::SaveState::Failed;
                }
            }
        }
        // Settings page and panel.
        self.settings_panel.loading = false;
        let page = &mut self.settings_page;
        page.loading = false;
        page.daemon_update_busy = false;
        page.daemon_update_running = false;
        page.doctor_busy = false;
        page.integrations_busy.clear();
        page.integrations_login_busy.clear();
        page.tokens_revoke_all_busy = false;
        page.machine_join_busy = false;
        page.notification_busy = false;
        page.app_update_busy = false;
        page.cli_busy = false;
        page.harness_busy.clear();
        page.harness_update_all_busy = false;
        page.pairing.creating = false;
        if matches!(
            page.storage_phase,
            settings_ui::StoragePhase::Loading | settings_ui::StoragePhase::Reclaiming
        ) {
            page.storage_phase = settings_ui::StoragePhase::Failed;
        }
        page.share_waiting.clear();
        page.share_in_flight.clear();
        // A pending share base stays: its fan-out never
        // sent (a sent share already took the base), so
        // the reconnect fold retries it against the
        // confirmed document instead of dropping the
        // changed fields for good. The machine list is
        // stale across the drop, so the retry waits for
        // a fresh network view instead of trusting it.
        if page.share_base.is_some() {
            page.network_loaded = false;
        }
        // Settings first loads in flight die with the
        // socket and nothing re-asks them while the page
        // stays open: settle them like their failure folds
        // (loaded rows stay, no problem line over them),
        // or their sections read "Loading…" for the session.
        if !page.accounts_loaded {
            page.accounts_loaded = true;
            page.accounts_problem = "connection lost".to_string();
        }
        if !page.providers_loaded {
            page.providers_loaded = true;
            page.providers_problem = "connection lost".to_string();
        }
        if !page.acp_loaded {
            page.acp_loaded = true;
            page.acp_problem = "connection lost".to_string();
        }
        if !page.acp_registry_loaded {
            page.acp_registry_loaded = true;
            if page.acp_registry_problem.is_empty() {
                page.acp_registry_problem = "connection lost".to_string();
            }
        }
        if !page.tokens_loaded {
            page.tokens_loaded = true;
            page.tokens_problem = "connection lost".to_string();
        }
        if !page.integrations_loaded {
            page.integrations_loaded = true;
            page.integrations_problem = "connection lost".to_string();
        }
        if page.skills.is_none() && page.skills_problem.is_empty() {
            page.skills_problem = "connection lost".to_string();
        }
        if page.plugins.is_none() && page.plugins_problem.is_empty() {
            page.plugins_problem = "connection lost".to_string();
        }
        if page.computer.is_none() && page.computer_problem.is_empty() {
            page.computer_problem = "connection lost".to_string();
        }
        // `waiting`/`verifying` are daemon-driven too: left
        // set, they block restarting sign-in (the start
        // guard refuses while a login reads in flight).
        if matches!(
            page.add_account.phase.as_str(),
            "starting" | "waiting" | "verifying" | "finishing"
        ) {
            page.add_account.phase = "failed".to_string();
        }
        // An optimistic settings write in flight would queue
        // every later edit behind a flight that never lands;
        // roll back like a failed write (a write that did
        // land re-syncs via `settings.changed`).
        if let Some(store) = &mut page.store
            && store.write_in_flight()
        {
            store.write_failed();
        }
        // Onboarding picker and sign-in transients. The
        // scan/import polls resume on the tick after
        // reconnect, and terminal installs are local, so
        // those stay.
        self.onboarding.add_project.loading = false;
        // An add in flight died too; its guard must not
        // block the retry after reconnect.
        self.onboarding.add_project.adding = false;
        if self.onboarding.add_project.scan_loading {
            self.onboarding.add_project.scan_loading = false;
            self.onboarding.add_project.step_scan = false;
            self.onboarding.add_project.problem =
                "Koko couldn\u{2019}t scan that folder.".to_string();
        }
        for transient in self.onboarding.transients.values_mut() {
            transient.signing_in = false;
        }
    }

    pub(crate) fn announce(&self) {
        self.native.changed(TOPIC);
    }

    pub(crate) fn apply_list(&mut self, list: &ThreadsListResult, update: ListUpdate) {
        // Wire identities fold canonical: a padded id is the
        // same thread/project, a blank one names nothing, and
        // a repeated identity keeps its first mention. Raw
        // storage keyed junk twins beside the real rows.
        if update == ListUpdate::Incremental {
            for t in &list.threads {
                self.upsert_thread(t.clone(), ThreadSource::Snapshot);
            }
            // Activity: replace for returned threads, clear when absent.
            // A thread this page archived was just removed by its
            // upsert; its activity must not resurrect a glyph.
            let returned: HashSet<String> = list
                .threads
                .iter()
                .filter_map(|t| canonical_id(&t.id))
                .collect();
            let live: HashSet<String> = self
                .threads
                .iter()
                .filter_map(|t| canonical_id(&t.id))
                .collect();
            let mut inserted: HashSet<String> = HashSet::new();
            for a in &list.activity {
                if let Some(id) = canonical_id(&a.thread_id)
                    && live.contains(&id)
                    && inserted.insert(id.clone())
                {
                    let mut summary = a.clone();
                    summary.thread_id = id.clone();
                    self.activity.insert(id, summary);
                }
            }
            for id in returned {
                if !list.activity.iter().any(|a| same_id(&a.thread_id, &id)) {
                    self.activity.retain(|key, _| !same_id(key, &id));
                }
            }
        } else {
            self.threads = dedupe_by_id(
                list.threads
                    .iter()
                    .cloned()
                    .filter_map(canonical_thread)
                    .collect(),
                |t| &mut t.id,
            );
            let live: HashSet<&str> = self.threads.iter().map(|t| t.id.as_str()).collect();
            self.m8.org = std::mem::take(&mut self.m8.org)
                .into_iter()
                .filter_map(|(id, org)| {
                    let id = canonical_id(&id)?;
                    live.contains(id.as_str()).then(|| {
                        let mut org = canonical_org(org);
                        org.id = id.clone();
                        (id, org)
                    })
                })
                .collect();
            // Activity only for threads this list carries: a
            // summary for an absent thread would badge a row
            // that is not there (the incremental fold's rule).
            let mut activity: HashMap<String, ThreadActivitySummary> = HashMap::new();
            for a in &list.activity {
                if let Some(id) = canonical_id(&a.thread_id)
                    && live.contains(id.as_str())
                {
                    activity.entry(id.clone()).or_insert_with(|| {
                        let mut summary = a.clone();
                        summary.thread_id = id;
                        summary
                    });
                }
            }
            self.activity = activity;
        }
        let counts = |rows: &[koko_protocol::model::ProjectThreadCount]| {
            let mut map: HashMap<String, u32> = HashMap::new();
            for row in rows {
                if let Some(id) = canonical_id(&row.project_id) {
                    map.entry(id).or_insert(row.count);
                }
            }
            map
        };
        self.archived_counts = counts(&list.archived);
        self.omitted = counts(&list.omitted);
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
        thread: ThreadSummary,
        source: ThreadSource,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        // A blank id names no thread; a padded spelling is
        // the canonical thread, not a second row beside it
        // (and an archived padded spelling still removes it).
        let Some(mut thread) = canonical_thread(thread) else {
            return frames;
        };
        if thread.status == ThreadStatus::Archived {
            self.remove_thread(&thread.id);
            return frames;
        }
        if let Some(existing) = self.threads.iter_mut().find(|t| same_id(&t.id, &thread.id)) {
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
        if !thread.project_id.is_empty()
            && !koko_protocol::model::is_free_chat_project(&thread.project_id)
            && !self
                .projects
                .iter()
                .any(|p| same_id(&p.id, &thread.project_id))
        {
            frames.extend(self.link.refresh_projects().send);
        }
        frames
    }

    pub(crate) fn remove_thread(&mut self, id: &str) {
        // A blank id names no thread and removes nothing; a
        // padded spelling removes the canonical row and its
        // keyed state, not just an exact-spelling twin.
        if id.trim().is_empty() {
            return;
        }
        self.threads.retain(|t| !same_id(&t.id, id));
        self.m8.org.retain(|key, _| !same_id(key, id));
        self.activity.retain(|key, _| !same_id(key, id));
        self.unread.retain(|key| !same_id(key, id));
        if self.selected_id.as_deref().is_some_and(|s| same_id(s, id)) {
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
        // Only an answer that actually applied clears
        // the error line: a superseded detail (or one
        // naming nothing) clearing it erased the newer
        // ask's failure while its panel stayed broken.
        let applied = match event {
            LinkEvent::ScheduleDetail(detail) => {
                // The schedule row upserts either way, but
                // only the latest ask's history may become
                // the open panel's: a superseded answer
                // flipping the owner back leaves the open
                // schedule loading forever.
                let current = self.m8_detail_answer_current("schedules.get");
                // A blank id names no schedule: pushing it
                // would list a junk row and key the runs to
                // nothing the detail pane can match. A
                // current answer naming no (or another)
                // schedule settles like the failure fold:
                // left open, the pane read "Loading run
                // history…" forever and the error cleared.
                let answered = canonical_id(&detail.schedule.id);
                if current
                    && !self.m8_schedule_detail_id.is_empty()
                    && answered
                        .as_deref()
                        .is_none_or(|id| !same_id(id, &self.m8_schedule_detail_id))
                {
                    if self.m8_schedule_runs_for != self.m8_schedule_detail_id {
                        self.m8_schedule_detail_id.clear();
                    }
                    self.set_m8_error("Unable to load run history.".to_string());
                    self.announce();
                    return true;
                }
                let answered_some = answered.is_some();
                if let Some(id) = answered {
                    let mut schedule = canonical_schedule(detail.schedule.clone());
                    schedule.id = id.clone();
                    if let Some(existing) =
                        self.m8.schedules.iter_mut().find(|sc| same_id(&sc.id, &id))
                    {
                        *existing = schedule;
                    } else {
                        self.m8.schedules.push(schedule);
                    }
                    if current {
                        self.m8_schedule_runs = dedupe_by_id(
                            detail
                                .runs
                                .iter()
                                .filter(|run| {
                                    run.schedule_id.trim().is_empty()
                                        || same_id(&run.schedule_id, &id)
                                })
                                .cloned()
                                .map(|mut run| {
                                    run.schedule_id = run.schedule_id.trim().to_string();
                                    run.machine_id = run.machine_id.trim().to_string();
                                    run.thread_id = run.thread_id.and_then(|id| canonical_id(&id));
                                    run
                                })
                                .collect(),
                            |run| &mut run.id,
                        );
                        self.m8_schedule_runs_for = id;
                    }
                }
                current && answered_some
            }
            LinkEvent::TaskDetail(detail) => {
                let mut applied = false;
                if let Some(task) = &detail.task
                    && let Some(id) = canonical_id(&task.id)
                {
                    applied = true;
                    let mut task = canonical_task(task.clone());
                    task.id = id.clone();
                    if let Some(existing) = self.m8.tasks.iter_mut().find(|t| same_id(&t.id, &id)) {
                        *existing = task;
                    } else {
                        self.m8.tasks.push(task);
                    }
                }
                applied
            }
            LinkEvent::NotesSearch(hits) => {
                // The cleared query's in-flight answer: it
                // must not repopulate the search (or clear
                // an error since raised).
                if std::mem::take(&mut self.m8_note_search_stale_answer) {
                    self.announce();
                    return true;
                }
                self.m8_note_search = dedupe_by_id(hits.results.clone(), |hit| &mut hit.id);
                self.m8_note_search_pending = false;
                true
            }
            LinkEvent::NotesTidyOffer(offer) => {
                // The offer carries no project id: a
                // superseded check's offer must not show
                // (or start/snooze) under the project
                // since switched.
                let current = self.m8_detail_answer_current("notes.tidy");
                if current {
                    self.m8_tidy_offer = Some(canonical_tidy((**offer).clone()));
                    // A current answer while a snooze holds
                    // the guard is that snooze's own (a
                    // newer check would have reset the
                    // guard and staled this answer, and a
                    // start's check already answered before
                    // the offer could arm it): release it.
                    self.m8_tidy_busy = false;
                }
                current
            }
            LinkEvent::RootsPreview(preview) => {
                let current = self.m8_detail_answer_current("projects.roots.preview");
                if current {
                    self.fold_roots_preview(preview);
                }
                current
            }
            LinkEvent::ProjectsBrowse(browse) => {
                let current = self.m8_detail_answer_current("projects.browse");
                if current {
                    self.m8_browse = Some(canonical_browse((**browse).clone()));
                }
                current
            }
            LinkEvent::ScanRepos(scan) => {
                if !self.m8_detail_answer_current("projects.scan_repos") {
                    self.announce();
                    return true;
                }
                self.m8_scan = Some(canonical_scan((**scan).clone()));
                // Preselect current members when this scan can
                // replace them; any other scan clears selection
                // so stale relative paths never apply.
                self.m8_scan_selected = self
                    .scan_group_project()
                    .map(|project| project.members.iter().map(|m| m.path.clone()).collect())
                    .unwrap_or_default();
                true
            }
            LinkEvent::MembersStatus(status) => {
                // No project id rides the answer: a
                // superseded panel's members must not
                // paint (or arm retry) under the project
                // since opened.
                let current = self.m8_detail_answer_current("projects.members.status");
                if current {
                    self.m8_members = Some(canonical_members((**status).clone()));
                }
                current
            }
            LinkEvent::ProjectMap(map) => {
                let current = self.m8_detail_answer_current("projects.map");
                if !current {
                    return true;
                }
                // An answer naming no (or another) project
                // settles like the failure fold: stored, it
                // matched no panel, so the open map read
                // "Loading…" forever and the error cleared.
                // A loaded map for the open project stays,
                // as on a refused refresh.
                let map = canonical_map((**map).clone());
                if self.m8_detail_kind == "map"
                    && !same_id(&map.project_id, &self.m8_detail_project)
                {
                    if self
                        .m8_project_map
                        .as_ref()
                        .is_none_or(|cached| cached.project_id != self.m8_detail_project)
                    {
                        self.m8_detail_kind.clear();
                        self.m8_detail_project.clear();
                        self.m8_retry_confirm = false;
                    }
                    self.set_m8_error("Unable to load project map.".to_string());
                    self.announce();
                    return true;
                }
                self.m8_project_map = Some(map);
                true
            }
            _ => return false,
        };
        if applied {
            self.m8_error.clear();
        }
        self.announce();
        true
    }
}
