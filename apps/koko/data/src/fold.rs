//! Link-event folding into shell state (split from `lib.rs`).

use serde::Deserialize;

use crate::*;

/// Parses a `pr.detail:<project>:<number>` base tag: the
/// project segment must be canonical (a padded/blank one
/// names no project whose cache the answer may fill) and
/// the number a positive canonical spelling.
fn pr_detail_tag(base: &str) -> Option<(String, u64)> {
    let (project, number) = base.strip_prefix("pr.detail:")?.rsplit_once(':')?;
    if !is_canonical_id(project) {
        return None;
    }
    let parsed = number.parse::<u64>().ok()?;
    (parsed > 0 && number == parsed.to_string()).then(|| (project.to_string(), parsed))
}

impl Koko {
    /// Folds link events; returns extra frames to send (refreshes).
    pub(crate) fn fold(&mut self, store: &mut Store, events: Vec<LinkEvent>) -> Vec<String> {
        let mut frames = Vec::new();
        for event in events {
            // Actions taken while disconnected set busy /
            // loading state for calls that were dropped
            // unsent, and no disconnect transition follows
            // to settle them. A fresh Live owns no in-flight
            // calls yet, so settle that state first; the
            // folds below re-issue what reconnect needs.
            if matches!(event, LinkEvent::Live { .. }) {
                self.unwedge_in_flight();
            }
            if self.fold_m8_detail(&event) {
                continue;
            }
            // A superseded detail read's failure settles
            // nothing and paints no error over the newer
            // ask's surface.
            if let LinkEvent::M8CallFailed { method, .. } = &event
                && let Some(slot) = Self::m8_detail_slot(method)
                && !self.m8_detail_answer_current(slot)
            {
                continue;
            }
            frames.extend(self.fold_composer(&event));
            self.fold_settings(&event);
            frames.extend(self.fold_dock(store, &event));
            // Events that can carry fresh thread org: a snooze
            // wake hiding in one owes a one-time reminder.
            let org_scan = match &event {
                LinkEvent::Threads { .. } => Some(shell_ui::OrgScan::Full),
                LinkEvent::ThreadsRefreshed { .. }
                | LinkEvent::ThreadUpdated { .. }
                | LinkEvent::ThreadCreated { .. } => Some(shell_ui::OrgScan::Partial),
                LinkEvent::Event(ev)
                    if matches!(
                        ev.event.kind.as_deref(),
                        Some("thread_created" | "thread_updated")
                    ) =>
                {
                    Some(shell_ui::OrgScan::Partial)
                }
                _ => None,
            };
            match event {
                LinkEvent::Info(info) => {
                    self.connection = ConnectionState::Authenticating;
                    self.daemon_version = info.version.trim().to_string();
                    // Padded machine ids would never match a
                    // request's machine, reading this computer
                    // as remote; blank ones name no machine.
                    self.requests.local_machine_ids = dedupe_by_id(
                        vec![info.machine_id.clone(), info.environment_id.clone()],
                        |id| id,
                    );
                    self.requests.login_handoff_feature = info
                        .features
                        .iter()
                        .any(|feature| feature.trim() == crate::requests::LOGIN_HANDOFF_FEATURE);
                    self.accounts_login_handoff_feature = info.features.iter().any(|feature| {
                        feature.trim() == crate::account_login::ACCOUNTS_LOGIN_HANDOFF_FEATURE
                    });
                    // No endpoint yet reads as local, matching
                    // the reference client.
                    let local = self
                        .endpoint
                        .as_ref()
                        .is_none_or(|ep| endpoint_is_loopback(&ep.ws_url));
                    self.daemon_remote = !local;
                    if !info.hostname.trim().is_empty() && !local {
                        // Loopback keeps the reference "This computer"
                        // label; remote machines show their hostname.
                        self.machine_name = info.hostname.trim().to_string();
                    }
                }
                LinkEvent::Projects(projects) => {
                    // Blank/padded/duplicate project ids would
                    // list junk rows and could seed the draft
                    // target with an identity no row matches.
                    self.projects = dedupe_by_id(
                        projects
                            .into_iter()
                            .map(|mut p| {
                                p.path = p.path.trim().to_string();
                                p.space_id = p.space_id.and_then(|s| canonical_id(&s));
                                p
                            })
                            .collect(),
                        |p| &mut p.id,
                    );
                    self.default_draft_target();
                    self.announce();
                }
                LinkEvent::Threads { list, org } => {
                    self.apply_list(&list, ListUpdate::Full);
                    self.m8.org.clear();
                    for o in org {
                        self.m8.fold_thread_org(canonical_org(o));
                    }
                    self.announce();
                }
                LinkEvent::ThreadsRefreshed { list, org } => {
                    self.refresh_in_flight = false;
                    self.apply_list(&list, ListUpdate::Incremental);
                    for o in org {
                        self.m8.fold_thread_org(canonical_org(o));
                    }
                    self.announce();
                }
                LinkEvent::ProjectDetails(projects) => {
                    self.m8.fold_projects(dedupe_by_id(
                        projects.into_iter().map(canonical_project_detail).collect(),
                        |p| &mut p.id,
                    ));
                    self.adopt_saved_editor_revision();
                    self.announce();
                }
                LinkEvent::ProjectsChanged(projects) => {
                    self.m8.fold_projects(dedupe_by_id(
                        projects.into_iter().map(canonical_project_detail).collect(),
                        |p| &mut p.id,
                    ));
                    self.adopt_saved_editor_revision();
                    frames.extend(self.link.refresh_projects().send);
                    self.announce();
                }
                LinkEvent::Schedules(list) => {
                    self.m8.fold_schedules(dedupe_by_id(
                        list.schedules.into_iter().map(canonical_schedule).collect(),
                        |s| &mut s.id,
                    ));
                    self.m8_error.clear();
                    self.announce();
                }
                LinkEvent::Notes(list) => {
                    self.m8.fold_notes(dedupe_by_id(
                        list.notes.into_iter().map(canonical_note).collect(),
                        |n| &mut n.id,
                    ));
                    self.adopt_saved_editor_revision();
                    self.m8_error.clear();
                    self.announce();
                }
                LinkEvent::Tasks(list) => {
                    self.m8.fold_tasks(dedupe_by_id(
                        list.tasks.into_iter().map(canonical_task).collect(),
                        |t| &mut t.id,
                    ));
                    self.adopt_saved_editor_revision();
                    self.m8_error.clear();
                    self.announce();
                }
                LinkEvent::HistorySearch(page) => {
                    // The cleared palette query's in-flight
                    // answer must not repopulate its results
                    // or cursor.
                    if std::mem::take(&mut self.search_stale_answer) {
                        self.announce();
                        continue;
                    }
                    let hits = dedupe_by_id(
                        page.threads
                            .into_iter()
                            .filter_map(|mut hit| {
                                hit.thread = canonical_thread(hit.thread)?;
                                Some(hit)
                            })
                            .collect(),
                        |hit| &mut hit.thread.id,
                    );
                    if self.search_append {
                        // Cursor page: append, dropping threads that
                        // moved between pages.
                        for hit in hits {
                            if !self
                                .search_results
                                .iter()
                                .any(|h| same_id(&h.thread.id, &hit.thread.id))
                            {
                                self.search_results.push(hit);
                            }
                        }
                    } else {
                        self.search_results = hits;
                    }
                    self.search_append = false;
                    // A blank cursor pages nowhere (load-more
                    // would refetch page one forever); a padded
                    // one is the same cursor trimmed.
                    self.search_cursor = page.next_cursor.and_then(|c| canonical_id(&c));
                    self.announce();
                }
                LinkEvent::SchedulesChanged(note) => {
                    self.m8.fold_schedule_changed(*note);
                    self.announce();
                }
                LinkEvent::NotesChanged(note) => {
                    self.m8.fold_note_changed(*note);
                    self.adopt_saved_editor_revision();
                    self.announce();
                }
                LinkEvent::TasksChanged(note) => {
                    self.m8.fold_task_changed(*note);
                    self.adopt_saved_editor_revision();
                    self.announce();
                }
                LinkEvent::SchedulePreview(preview) => {
                    if self.m8_detail_answer_current("schedules.preview")
                        && self.m8_editor.kind == "schedule"
                    {
                        // A blank error is no error, and blank or
                        // repeated times are not runs to list.
                        let error = preview
                            .error
                            .as_deref()
                            .map(str::trim)
                            .filter(|err| !err.is_empty());
                        let mut seen = std::collections::HashSet::new();
                        let times: Vec<&str> = preview
                            .times
                            .iter()
                            .map(|t| t.trim())
                            .filter(|t| !t.is_empty() && seen.insert(*t))
                            .collect();
                        self.m8_editor.preview = match error {
                            Some(err) => err.to_string(),
                            None if times.is_empty() => "No upcoming runs.".to_string(),
                            None => format!("Next runs: {}", times.join(", ")),
                        };
                    }
                    self.announce();
                }
                LinkEvent::NoteDetail(result) => {
                    // A superseded note's detail (or its
                    // "gone" answer) must not paint over, or
                    // settle as missing, the note since
                    // opened.
                    let current = self.m8_detail_answer_current("notes.get");
                    if current
                        && self.m8_editor.kind == "note"
                        && let Some(note) = &result.note
                        && same_id(&note.summary.id, &self.m8_editor.id)
                    {
                        self.m8_editor.title = note.summary.title.clone();
                        self.m8_editor.body = note.body.clone();
                        self.m8_editor.revision = note.summary.revision;
                        self.m8_editor.loading = false;
                    } else if current && self.m8_editor.kind == "note" && result.note.is_none() {
                        // The note is gone (deleted under the
                        // editor): no detail will ever match, so
                        // the loading line must not stick, and
                        // save must not write the empty body
                        // back. A detail for a different note
                        // leaves a switched-to editor's own
                        // fetch pending.
                        self.m8_editor.loading = false;
                        self.m8_editor.target_missing = true;
                    }
                    self.announce();
                }
                LinkEvent::ProjectAdded(project) => {
                    self.fold_project_added(*project);
                    frames.extend(self.link.refresh_projects().send);
                }
                LinkEvent::M8CallDone { method } => {
                    // A saved editor closes, but only on its
                    // own save's answer: the done names just
                    // the method, and the editor open now may
                    // be a newer draft than the one saved.
                    // Preview/get answer via their own events,
                    // never here; the tags save answers as
                    // `ThreadUpdated`, also never here.
                    if matches!(
                        method.as_str(),
                        "schedules.create"
                            | "schedules.update"
                            | "notes.update"
                            | "tasks.items.update"
                            | "projects.roots.apply"
                            | "threads.update"
                    ) {
                        self.settle_m8_editor_call(&method, true);
                    }
                    if method == "projects.members.retry" || method == "projects.update" {
                        // The done names only the method:
                        // re-ask the members status only
                        // when the open panel is the project
                        // that issued the call. Re-asking a
                        // panel switched since supersedes
                        // its own in-flight ask, dropping
                        // its answer as stale.
                        if let Some((project, _)) = self.settle_m8_mutation_call(&method)
                            && self.m8_detail_kind == "members"
                            && self.m8_detail_project == project
                        {
                            self.m8_members_project = project.clone();
                            if let Some(req) = projects::projects_members_status(&project) {
                                self.note_m8_detail_ask(req.method);
                                frames.extend(self.link.call_m8(req.method, req.params).send);
                            }
                        }
                    }
                    if method == koko_protocol::projects::methods::NOTES_TIDY_START
                        && let Some((project, generation)) = self.settle_m8_mutation_call(&method)
                        && project == self.m8_tidy_project
                        && generation == self.m8_tidy_gen
                    {
                        // Started: the Coordinator thread id is in
                        // the untyped answer, so claim no more
                        // than that the tidy was handed over.
                        // Only the issuing check's own done
                        // claims it: a check switched or
                        // re-issued since keeps its offer.
                        self.m8_tidy_busy = false;
                        self.m8_tidy_offer = None;
                        self.m8_tidy_note = format!(
                            "Tidy started for {} \u{2014} the Coordinator has the stale notes.",
                            self.tidy_project_name()
                        );
                    }
                    // A row run/delete done settles its
                    // counted call, releasing the row's
                    // double-press guard for a later press.
                    if matches!(
                        method.as_str(),
                        "schedules.run"
                            | "schedules.delete"
                            | "notes.delete"
                            | "tasks.items.delete"
                    ) {
                        self.settle_m8_mutation_call(&method);
                    }
                    // Only this call's own done clears the
                    // error line, and only an error that
                    // already showed when it was issued: a
                    // done naming no counted call, or one
                    // issued before the showing error was
                    // raised, must not erase that failure.
                    if self.settle_m8_done_call(&method) {
                        self.m8_error.clear();
                    }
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
                LinkEvent::M8CallFailed { method, message } => {
                    // A failed done-answering call settles
                    // its counted entry the same way: left
                    // counted, a later same-method done
                    // would settle against the failure and
                    // could clear the error it raised.
                    self.settle_m8_done_call(&method);
                    // A failed editor save (or pin/org) settles
                    // its counted call without closing: left
                    // counted, the next same-method answer
                    // would settle against the failure and
                    // could close a draft it never saved.
                    if matches!(
                        method.as_str(),
                        "schedules.create"
                            | "schedules.update"
                            | "notes.update"
                            | "tasks.items.update"
                            | "projects.roots.apply"
                            | "threads.update"
                    ) {
                        self.settle_m8_editor_call(&method, false);
                    }
                    // A failed surface-settling mutation
                    // settles its counted call the same
                    // way; a tidy start's failure hands
                    // its own check's offer back for a
                    // retry, without releasing a newer
                    // check's in-flight guard.
                    if matches!(
                        method.as_str(),
                        "projects.members.retry"
                            | "projects.update"
                            | "projects.add"
                            | "schedules.run"
                            | "schedules.delete"
                            | "notes.delete"
                            | "tasks.items.delete"
                    ) {
                        self.settle_m8_mutation_call(&method);
                    } else if method == koko_protocol::projects::methods::NOTES_TIDY_SNOOZE {
                        // A snooze failure reaching here is
                        // the current tidy ask's (a superseded
                        // one drops above), so it hands its
                        // own check's offer back for a retry.
                        self.m8_tidy_busy = false;
                    } else if method == koko_protocol::projects::methods::NOTES_TIDY_START
                        && let Some((project, generation)) = self.settle_m8_mutation_call(&method)
                        && project == self.m8_tidy_project
                        && generation == self.m8_tidy_gen
                    {
                        self.m8_tidy_busy = false;
                    }
                    // A cleared search's in-flight failure
                    // settles nothing and paints no error
                    // over the cleared surface.
                    if (method == koko_protocol::projects::methods::NOTES_SEARCH
                        && std::mem::take(&mut self.m8_note_search_stale_answer))
                        || (method == koko_protocol::projects::methods::THREADS_SEARCH
                            && std::mem::take(&mut self.search_stale_answer))
                        || (method == koko_protocol::projects::methods::THREADS_FIND
                            && std::mem::take(&mut self.shell.find.stale_answer))
                    {
                        self.announce();
                    } else if method == koko_protocol::projects::methods::GIT_LOG {
                        // Clear loading; paging keeps has_more
                        // and its offset, so the footer retries
                        // the same page.
                        self.m8.git_log_page_failed();
                        self.git_graph_loading = false;
                        self.git_graph_error = message;
                    } else if method == koko_protocol::projects::methods::THREADS_FIND {
                        // Stale find failures drop in the link,
                        // so this is the current search: clear
                        // loading, keep hits/truncated so the
                        // load-more affordance retries the page.
                        self.shell.find.state.fail(message);
                    } else {
                        // A failed detail/search/tidy ask must not
                        // leave a loading line up forever.
                        match method.as_str() {
                            m if m == koko_protocol::projects::methods::NOTES_LIST => {
                                // Settle the notes load so the
                                // dock panel shows the failure,
                                // not a loading line forever.
                                self.m8.notes_list_failed(message.clone());
                            }
                            m if m == koko_protocol::projects::methods::NOTES_SEARCH => {
                                self.m8_note_search_pending = false;
                            }
                            m if m == koko_protocol::projects::methods::SCHEDULES_GET => {
                                if self.m8_schedule_runs_for != self.m8_schedule_detail_id {
                                    self.m8_schedule_detail_id.clear();
                                }
                            }
                            m if m == koko_protocol::projects::methods::NOTES_TIDY_OFFER => {
                                self.m8_tidy_project.clear();
                                self.m8_tidy_offer = None;
                            }
                            m if m == koko_protocol::projects::methods::NOTES_GET => {
                                // The editor holds only the list
                                // title and an empty body: settle
                                // like a \"gone\" detail, or it
                                // spins and blocks save forever
                                // (and clearing loading alone
                                // would let save write the empty
                                // body over the real one).
                                if self.m8_editor.kind == "note" && self.m8_editor.loading {
                                    self.m8_editor.loading = false;
                                    self.m8_editor.target_missing = true;
                                }
                            }
                            m if m == koko_protocol::projects::methods::PROJECTS_MEMBERS_STATUS => {
                                // A first load that fails leaves
                                // the panel on \"Loading…\" for the
                                // session; close it (the error
                                // line stays). A refresh over
                                // loaded rows keeps the panel.
                                if self.m8_detail_kind == "members"
                                    && (self.m8_members.is_none()
                                        || self.m8_members_project != self.m8_detail_project)
                                {
                                    self.m8_detail_kind.clear();
                                    self.m8_detail_project.clear();
                                    self.m8_retry_confirm = false;
                                }
                            }
                            m if m == koko_protocol::projects::methods::PROJECTS_MAP => {
                                if self.m8_detail_kind == "map"
                                    && self
                                        .m8_project_map
                                        .as_ref()
                                        .is_none_or(|r| r.project_id != self.m8_detail_project)
                                {
                                    self.m8_detail_kind.clear();
                                    self.m8_detail_project.clear();
                                    self.m8_retry_confirm = false;
                                }
                            }
                            m if m == koko_protocol::projects::methods::PROJECTS_ROOTS_PREVIEW => {
                                // \"Checking folder…\" must not
                                // outlive the check that failed.
                                if self.m8_editor.kind == "roots" {
                                    if self.m8_editor.preview == "Checking folder\u{2026}" {
                                        self.m8_editor.preview.clear();
                                    }
                                    self.m8_editor.roots_preview_project.clear();
                                }
                            }
                            m if m == koko_protocol::projects::methods::PROJECTS_BROWSE => {
                                // The typed/picked folder changed
                                // before this ask; the previous
                                // folder's listing under it would
                                // offer picks from the wrong place.
                                self.m8_browse = None;
                            }
                            m if m == koko_protocol::projects::methods::PROJECTS_SCAN_REPOS => {
                                // A stale scan stays applicable
                                // (member replace / group create
                                // for the old folder) while the
                                // typed path names the new one.
                                self.m8_scan = None;
                                self.m8_scan_selected.clear();
                            }
                            m if m == koko_protocol::projects::methods::SCHEDULES_PREVIEW => {
                                // A stale \"Next runs\" line must
                                // not read as the failed
                                // preview's answer.
                                if self.m8_editor.kind == "schedule" {
                                    self.m8_editor.preview.clear();
                                }
                            }
                            _ => {}
                        }
                        self.set_m8_error(message);
                    }
                    self.announce();
                }
                LinkEvent::SearchResults(hits) => {
                    self.search_results = dedupe_by_id(
                        hits.into_iter()
                            .filter_map(|mut hit| {
                                hit.thread = canonical_thread(hit.thread)?;
                                Some(hit)
                            })
                            .collect(),
                        |hit| &mut hit.thread.id,
                    );
                    self.announce();
                }
                LinkEvent::ThreadSnapshot {
                    thread_id,
                    snapshot,
                    page,
                } => {
                    if self
                        .selected_id
                        .as_deref()
                        .is_some_and(|id| same_id(id, &thread_id))
                    {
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
                    thread_id,
                    snapshot: Some(snapshot),
                    ..
                } => {
                    // A gap snapshot for a subscription the
                    // person already left must not reseed the
                    // open transcript with another thread.
                    if self
                        .selected_id
                        .as_deref()
                        .is_some_and(|id| same_id(id, &thread_id))
                        || self
                            .transcript
                            .as_ref()
                            .is_some_and(|state| same_id(&state.thread_id, &thread_id))
                    {
                        if let Some(state) = &mut self.transcript
                            && same_id(&state.thread_id, &thread_id)
                        {
                            state.seed(&snapshot);
                        }
                        frames.extend(self.request_missing_diffs());
                        let toasts = self.requests_sync();
                        let _ = toasts; // shell event toasts cover arrivals
                        frames.extend(self.requests_refresh());
                        self.announce();
                    }
                }
                LinkEvent::ToolOutput {
                    thread_id,
                    tool_call_id,
                    result,
                } => {
                    // Another thread's hydration must not paint
                    // over a same-id call in the open transcript;
                    // a padded id is still that call.
                    if let Some(tool_call_id) = canonical_id(&tool_call_id)
                        && let Some(state) = &mut self.transcript
                        && same_id(&state.thread_id, &thread_id)
                    {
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
                                && same_id(&call.id, &tool_call_id)
                            {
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
                    self.announce();
                }
                LinkEvent::TurnDiff {
                    thread_id,
                    turn_id,
                    diff,
                } => {
                    if let Some(turn_id) = canonical_id(&turn_id)
                        && let Some(state) = &mut self.transcript
                        && same_id(&state.thread_id, &thread_id)
                    {
                        // Blank/duplicate file rows are one file
                        // (or none), in the stored diff too; a
                        // padded path keys no patch row.
                        let mut diff = *diff;
                        diff.from = diff.from.trim().to_string();
                        diff.to = diff.to.trim().to_string();
                        diff.files = canonical_diff_files(diff.files);
                        if !diff.patch.is_empty() {
                            for (path, text) in split_patch_files(&diff.patch) {
                                state.patches.insert(
                                    format!("{turn_id}:{path}"),
                                    koko_core::transcript::PatchState::Loaded(text),
                                );
                            }
                        }
                        // Binary files carry no textual patch, so a
                        // binary-only diff arrives with an empty
                        // patch; mark them loaded either way or the
                        // row stays on "Loading changes…" forever.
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
                        let entry = state.diffs.entry(turn_id).or_default();
                        entry.diff = Some(diff);
                    }
                    self.announce();
                }
                LinkEvent::TurnDiffFailed { thread_id, turn_id } => {
                    // Silent: no card, no banner (reference behaviour).
                    // `requested` stays set so the turn is not refetched.
                    if let Some(turn_id) = canonical_id(&turn_id)
                        && let Some(state) = &mut self.transcript
                        && same_id(&state.thread_id, &thread_id)
                    {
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
                LinkEvent::ToolOutputFailed {
                    thread_id,
                    tool_call_id,
                } => {
                    if let Some(tool_call_id) = canonical_id(&tool_call_id)
                        && let Some(state) = &mut self.transcript
                        && same_id(&state.thread_id, &thread_id)
                    {
                        state.hydrating.remove(&tool_call_id);
                    }
                }
                LinkEvent::ThreadLoadFailed {
                    thread_id,
                    page,
                    message,
                } => {
                    let message = if message.trim().is_empty() {
                        "This thread couldn't load. Try again.".to_string()
                    } else {
                        message
                    };
                    if page {
                        if let Some(state) = &mut self.transcript
                            && same_id(&state.thread_id, &thread_id)
                            && let Some(cursor) = state.page_in_flight.take()
                        {
                            state.note_page_failed(cursor, message);
                        }
                        self.announce();
                    } else if self
                        .selected_id
                        .as_deref()
                        .is_some_and(|id| same_id(id, &thread_id))
                        || self
                            .transcript
                            .as_ref()
                            .is_some_and(|state| same_id(&state.thread_id, &thread_id))
                    {
                        // A stale load failure for a thread the
                        // person left must not banner the open one.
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
                    frames.extend(self.requests_on_progress(*progress));
                    self.announce();
                }
                LinkEvent::ApprovalsListed { approvals } => {
                    self.requests_on_listed(approvals);
                    let toasts = self.requests_sync();
                    let _ = toasts; // shell event toasts cover arrivals
                    self.announce();
                }
                LinkEvent::Surface { tag, result } => {
                    // Generation-tagged asks fold only while
                    // current: a superseded PR-detail or
                    // visual-frame answer must not repaint
                    // the older detail/frame URL (a frame
                    // ticket may already be spent) over the
                    // newer ask's.
                    let base = self.surface_tag_current(&tag);
                    if tag.starts_with("pr.detail:") {
                        if let Some((project, number)) = base.as_deref().and_then(pr_detail_tag) {
                            match koko_protocol::surfaces::PullRequestDetail::deserialize(&result)
                                .ok()
                                .and_then(|detail| canonical_pr_detail(detail, number))
                            {
                                Some(detail) => {
                                    self.pr_details.insert((project, number), detail);
                                }
                                // An unreadable detail (or one
                                // naming another PR) settles
                                // like the failure fold: left
                                // marked requested, no later
                                // transcript fold ever retries.
                                None => {
                                    self.pr_requested.remove(&(project, number));
                                }
                            }
                        }
                        self.announce();
                    } else if tag.starts_with("visual.frame:") {
                        let visual_id = base
                            .as_deref()
                            .and_then(|base| base.strip_prefix("visual.frame:"))
                            .and_then(canonical_id);
                        if let Some(visual_id) = visual_id {
                            let url =
                                koko_protocol::surfaces::VisualFrameResult::deserialize(&result)
                                    .ok()
                                    .and_then(|frame| {
                                        let endpoint = self.endpoint().ok()?;
                                        let base = daemon_http_base(&endpoint.ws_url);
                                        let frame_url = frame.url.trim();
                                        let ticket = frame.ticket.trim();
                                        if frame_url.starts_with("http://")
                                            || frame_url.starts_with("https://")
                                        {
                                            Some(frame_url.to_string())
                                        } else if frame_url.starts_with('/') {
                                            Some(format!("{base}{frame_url}"))
                                        } else if !frame_url.is_empty() {
                                            Some(format!("{base}/{frame_url}"))
                                        } else if !ticket.is_empty() {
                                            Some(format!(
                                                "{base}/visual-frame/{}",
                                                url_encode(ticket).replace('/', "%2F")
                                            ))
                                        } else {
                                            None
                                        }
                                    });
                            match url {
                                Some(url) => {
                                    self.visual_urls.insert(visual_id, url);
                                }
                                // An answer naming no frame (or
                                // one this build cannot read)
                                // folded nowhere: the press
                                // looked ignored and the row
                                // kept no way to say why. Settle
                                // like the failure fold; a frame
                                // already shown stays.
                                None => {
                                    self.shell_push_toast(
                                        store,
                                        shell_ui::ToastKind::Notice,
                                        "Unable to load visual".to_string(),
                                        "The daemon returned no visual frame.".to_string(),
                                        self.selected_id.clone(),
                                        shell_ui::ToastAction::None,
                                        Some(shell_ui::DEFAULT_TOAST_TTL_MS),
                                    );
                                }
                            }
                        }
                        self.announce();
                    } else if tag.starts_with("secrets.")
                        || tag == crate::requests::LOGIN_HANDOFF_TAG
                        || tag
                            .strip_prefix(crate::requests::LOGIN_HANDOFF_TAG)
                            .is_some_and(|rest| rest.starts_with('#'))
                    {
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
                    if let Some(key) = self
                        .surface_tag_current(&tag)
                        .as_deref()
                        .and_then(pr_detail_tag)
                    {
                        // A failed detail fetch must not mark
                        // the PR requested forever: the next
                        // transcript fold retries it. A stale
                        // failure clears nothing: the retry it
                        // was superseded by is still in flight.
                        self.pr_requested.remove(&key);
                    }
                    if tag.starts_with("visual.frame:") {
                        // No failure arm anywhere: a refused
                        // frame press looked ignored. A stale
                        // failure (superseded re-open) stays
                        // silent, as its success would.
                        let current = self
                            .surface_tag_current(&tag)
                            .as_deref()
                            .and_then(|base| base.strip_prefix("visual.frame:"))
                            .and_then(canonical_id);
                        if current.is_some() {
                            self.shell_push_toast(
                                store,
                                shell_ui::ToastKind::Notice,
                                "Unable to load visual".to_string(),
                                if message.trim().is_empty() {
                                    "The visual could not be opened.".to_string()
                                } else {
                                    message.clone()
                                },
                                self.selected_id.clone(),
                                shell_ui::ToastAction::None,
                                Some(shell_ui::DEFAULT_TOAST_TTL_MS),
                            );
                        }
                    }
                    if tag.starts_with("secrets.")
                        || tag == crate::requests::LOGIN_HANDOFF_TAG
                        || tag
                            .strip_prefix(crate::requests::LOGIN_HANDOFF_TAG)
                            .is_some_and(|rest| rest.starts_with('#'))
                    {
                        self.requests_on_surface_failed(&tag, &message);
                    } else if tag.starts_with("settings.") {
                        self.settings_surface_failed(store, &tag, &message);
                    } else if tag.starts_with("onboarding.") {
                        self.onboarding_surface_failed(&tag, &message);
                    } else {
                        frames.extend(self.shell_on_surface_failed(store, &tag, &message));
                    }
                    self.announce();
                }
                LinkEvent::SettingsChanged { settings } => {
                    self.settings_changed_event(&settings);
                    self.shell_on_settings_changed(&settings);
                    self.announce();
                }
                LinkEvent::TerminalOutput { terminal_id, text } => {
                    if let Some(terminal_id) = canonical_id(&terminal_id) {
                        self.shell_on_terminal_output(&terminal_id, &text);
                        self.announce();
                    }
                }
                LinkEvent::TerminalExited(note) => {
                    // The exit notification folded nowhere:
                    // the tab kept reading running (and its
                    // input stayed live) after the process
                    // ended. The tab itself stays, like a
                    // finished shell scrollback.
                    if let Some(terminal_id) = canonical_id(&note.terminal_id)
                        && let Some(terminal) = self
                            .shell
                            .terminals
                            .iter_mut()
                            .find(|terminal| same_id(&terminal.id, &terminal_id))
                    {
                        terminal.running = false;
                        self.announce();
                    }
                }
                LinkEvent::Reverted { thread_id, .. } => {
                    // Undo landed: the checkout changed under
                    // the Changes panel, whose status/diff
                    // still show the reverted files.
                    if self
                        .selected_id
                        .as_deref()
                        .is_some_and(|id| same_id(id, &thread_id))
                        && self.shell.dock.open
                        && self.shell.dock.active_panel == shell_ui::ShellPanel::Changes
                    {
                        frames.extend(self.shell_changes_refresh());
                    }
                    self.announce();
                }
                LinkEvent::RevertFailed {
                    thread_id, message, ..
                } => {
                    // A failed undo folded nowhere: the card
                    // looked untouched and the person could
                    // not tell the files were never reverted.
                    self.shell_push_toast(
                        store,
                        shell_ui::ToastKind::Failed,
                        "Unable to undo".to_string(),
                        message,
                        canonical_id(&thread_id),
                        shell_ui::ToastAction::None,
                        Some(shell_ui::DEFAULT_TOAST_TTL_MS),
                    );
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
                    // A share fan-out held over the drop
                    // retries once a fresh network view
                    // lands; ask for it now, or nothing
                    // re-asks while the page stays closed.
                    if self.settings_page.share_base.is_some() {
                        self.surface_call_tagged(
                            store,
                            "settings.network_view",
                            "settings.network_view",
                            json!({}),
                        );
                    }
                    self.onboarding_refresh_gate(store);
                    frames.extend(self.link.refresh_m8_lists().send);
                    // A note editor still loading across the
                    // drop lost its detail fetch; re-ask, or
                    // it spins (and blocks save) forever.
                    if self.m8_editor.kind == "note"
                        && self.m8_editor.loading
                        && is_canonical_id(&self.m8_editor.id)
                        && let Some(req) = projects::notes_get(&self.m8_editor.id.clone())
                    {
                        self.note_m8_detail_ask(req.method);
                        frames.extend(self.link.call_m8(req.method, req.params).send);
                    }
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
                    if let Some(state) = &mut self.transcript
                        && let Some(cursor) = state.page_in_flight.take()
                    {
                        state.note_page_failed(cursor, message.clone());
                    }
                    // The link is dead; every other in-flight
                    // call settles like a socket close.
                    self.unwedge_in_flight();
                    self.failure = Some(message);
                    if fatal {
                        self.fatal = true;
                        self.connection = ConnectionState::NeedsPairing;
                    }
                }
                LinkEvent::ThreadFind { thread_id, result } => {
                    // Typed path folds into the same find state the
                    // surface call uses; stale threads are dropped,
                    // as is the cleared query's in-flight answer.
                    if std::mem::take(&mut self.shell.find.stale_answer) {
                        self.announce();
                    } else if same_id(&self.shell.find.thread_id, &thread_id)
                        || self
                            .selected_id
                            .as_deref()
                            .is_some_and(|id| same_id(id, &thread_id))
                    {
                        let reading = self.shell.find.reading;
                        let result = find_result_surfaces(&result);
                        self.shell.find.state.apply_result(result, reading);
                        frames.extend(self.shell_find_jump());
                        self.announce();
                    }
                }
                LinkEvent::ThreadFindPage {
                    thread_id,
                    offset,
                    result,
                } => {
                    // Append only; the current hit stays put.
                    // The cleared query's page drops likewise.
                    if std::mem::take(&mut self.shell.find.stale_answer)
                        || self.fold_thread_find_page_event(&thread_id, offset, &result)
                    {
                        self.announce();
                    }
                }
                LinkEvent::GitLog { thread_id, result } => {
                    // Only the selected thread's graph folds; a
                    // page for a thread the person left is dropped
                    // rather than shown under the new selection.
                    if self
                        .selected_id
                        .as_deref()
                        .is_some_and(|id| same_id(id, &thread_id))
                    {
                        self.m8.fold_git_log(thread_id.trim().to_string(), *result);
                        self.git_graph_loading = false;
                        self.git_graph_error.clear();
                        self.announce();
                    }
                }
                LinkEvent::GitLogPage {
                    thread_id,
                    offset,
                    result,
                } => {
                    if self.fold_git_log_page_event(thread_id, offset, *result) {
                        self.announce();
                    }
                }
                LinkEvent::ThreadUpdated { .. } => {
                    // The `threads.update` answer (summary +
                    // org already folded by the composer
                    // fold): pin, org, and the tags save all
                    // land here, so it settles the oldest
                    // counted call and closes the tags
                    // editor only for its own save.
                    self.settle_m8_editor_call(
                        koko_protocol::projects::methods::THREADS_UPDATE,
                        true,
                    );
                    self.announce();
                }
                _ => {}
            }
            if let Some(scan) = org_scan {
                for (thread_id, title) in self.snooze_wake_reminders(scan) {
                    self.shell_push_toast(
                        store,
                        shell_ui::ToastKind::Notice,
                        title,
                        "Snooze ended \u{2014} this thread is back.".to_string(),
                        Some(thread_id),
                        shell_ui::ToastAction::OpenThread,
                        Some(shell_ui::TOAST_TTL_MS),
                    );
                }
            }
        }
        frames
    }
}

/// Whether a daemon WebSocket URL names this machine. The host
/// is parsed out and compared exactly: a substring check reads
/// `127.0.0.1.example.com` as local and `[::1]` as remote.
fn endpoint_is_loopback(ws_url: &str) -> bool {
    let rest = ws_url.split_once("://").map_or(ws_url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = if let Some(bracketed) = authority.strip_prefix('[') {
        bracketed.split(']').next().unwrap_or_default()
    } else {
        let host = authority.split(':').next().unwrap_or_default();
        // One root dot is part of the spelling (`localhost.`,
        // `127.0.0.1.`); a doubled dot is not a host at all and
        // must not strip down to one.
        host.strip_suffix('.').unwrap_or(host)
    };
    // Hostnames are case-insensitive; an IP literal in any
    // spelling (`::1` expanded, `127.0.0.1`) is loopback
    // exactly when the address is.
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        // An IPv4-mapped IPv6 loopback (`::ffff:127.0.0.1`)
        // reaches this machine exactly like 127.0.0.1, and
        // the unspecified address connects locally too;
        // `is_loopback` alone names neither.
        let mapped = match ip {
            std::net::IpAddr::V6(v6) => v6.to_ipv4_mapped(),
            std::net::IpAddr::V4(_) => None,
        };
        return ip.is_loopback()
            || ip.is_unspecified()
            || mapped.is_some_and(|v4| v4.is_loopback());
    }
    // The whole 127/8 block is loopback, not just 127.0.0.1.
    // Octets must be canonical decimal: `+1` and `01` are not
    // host spellings a resolver reads as that address.
    let canonical = |o: &str| {
        !o.is_empty()
            && o.bytes().all(|b| b.is_ascii_digit())
            && (o.len() == 1 || !o.starts_with('0'))
            && o.parse::<u8>().is_ok()
    };
    let mut octets = host.split('.');
    matches!(
        (octets.next(), octets.next(), octets.next(), octets.next(), octets.next()),
        (Some("127"), Some(b), Some(c), Some(d), None)
            if [b, c, d].iter().all(|o| canonical(o))
    )
}
