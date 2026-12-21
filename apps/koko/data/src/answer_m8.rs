//! Sidebar and M8 list/action answer arms.

use crate::*;

impl Koko {
    /// Answers the sources this module owns; `None` falls through
    /// to the next answer module (split from `lib.rs` `answer`).
    pub(crate) fn answer_m8(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Option<Result<Answer, DataError>> {
        let result = match source {
            "toggleProject" => {
                // An empty id names no row; toggling it would
                // persist a junk "" entry in the UI state.
                let id = arg_str(args, 0);
                if is_canonical_id(&id) {
                    Self::toggle(&mut self.collapsed, &id);
                }
                Ok(self.persist_ui())
            }
            "toggleMore" => {
                // An empty id names no row; toggling it would
                // persist a junk "" entry in the UI state.
                let id = arg_str(args, 0);
                if is_canonical_id(&id) {
                    Self::toggle(&mut self.show_all, &id);
                }
                Ok(self.persist_ui())
            }
            "toggleOlder" => {
                // An empty id names no row; toggling it would
                // persist a junk "" entry in the UI state.
                let id = arg_str(args, 0);
                if is_canonical_id(&id) {
                    Self::toggle(&mut self.older_open, &id);
                }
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
                    // Saturating: a bogus huge direction casts to
                    // i64::MIN/MAX and plain addition overflows.
                    let target = (pos as i64)
                        .saturating_add(dir)
                        .clamp(0, order.len() as i64 - 1) as usize;
                    let moved = order.remove(pos);
                    order.insert(target, moved);
                    self.project_order = order;
                }
                Ok(self.persist_ui())
            }
            "setFilter" => {
                // args: kind ("all"|"pinned"|"working"), agent ("" = none).
                // An unknown kind (or a missing/non-string agent)
                // names no filter: defaulting to All/no-agent
                // would clear a filter nobody chose to clear.
                let kind = match arg_str(args, 0).as_str() {
                    "all" => Some(ThreadFilterKind::All),
                    "pinned" => Some(ThreadFilterKind::Pinned),
                    "working" => Some(ThreadFilterKind::Working),
                    _ => None,
                };
                if let (Some(kind), Some(agent)) = (
                    kind,
                    arg_str_opt(args, 1).filter(|agent| agent.is_empty() || is_canonical_id(agent)),
                ) {
                    self.filter.threads = kind;
                    self.filter.agent = if agent.is_empty() { None } else { Some(agent) };
                }
                Ok(self.persist_ui())
            }
            "setSearch" => {
                // A missing/non-string query names no search:
                // reading it as "" would wipe the live query,
                // its results, and its paging cursor.
                let Some(query) = arg_str_opt(args, 0) else {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                };
                self.search_append = false;
                // The old cursor pages the old query; keeping it
                // would let load-more append that query's next
                // page under the new one (and show has-more).
                self.search_cursor = None;
                self.search = query;
                if self.search.trim().is_empty()
                    && self.search_tab == koko_core::projects::PaletteTab::Active
                {
                    self.search_results.clear();
                    self.search_cursor = None;
                    // No new ask issues, so an answer still
                    // in flight would repopulate the cleared
                    // search; invalidate it here.
                    self.search_stale_answer = true;
                } else if self.link.is_live() {
                    self.search_stale_answer = false;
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
            "editorProjectRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.editor_project_rows_value()))
            }
            "editorProviderRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.editor_provider_rows_value()))
            }
            "editorModelRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.editor_model_rows_value()))
            }
            "rootsRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.roots_rows_value()))
            }
            "browseRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(Value::list(
                    self.browse_rows().iter().map(|r| r.to_value()).collect(),
                )))
            }
            "scanRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(Value::list(
                    self.scan_rows().iter().map(|r| r.to_value()).collect(),
                )))
            }
            "memberRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(Value::list(
                    self.member_rows().iter().map(|r| r.to_value()).collect(),
                )))
            }
            "mapRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(Value::list(
                    self.map_rows().iter().map(|r| r.to_value()).collect(),
                )))
            }
            "scheduleRunRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(Value::list(
                    self.schedule_run_rows()
                        .iter()
                        .map(|r| r.to_value())
                        .collect(),
                )))
            }
            "noteSearchRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(Value::list(
                    self.note_search_rows()
                        .iter()
                        .map(|r| r.to_value())
                        .collect(),
                )))
            }
            "gitGraphRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.git_graph_rows_value()))
            }
            "gitGraphSearch" => {
                // As setSearch: a missing/non-string query
                // keeps the live one and fetches nothing.
                let Some(query) = arg_str_opt(args, 0) else {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                };
                self.git_graph_query = query;
                let frames = self.git_graph_fetch();
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "gitGraphRefresh" => {
                let frames = self.git_graph_fetch();
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "gitGraphLoadMore" => {
                let frames = self.git_graph_load_more();
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "refreshM8" => {
                if self.link.is_live() {
                    let out = self.link.refresh_m8_lists();
                    self.send_frames(store, &out.send);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "setSidebarView" => {
                // Only the two contract views name a view; an
                // unknown value keeps the chosen one instead
                // of resetting Activity back to Projects.
                match arg_str(args, 0).as_str() {
                    "activity" => {
                        self.sidebar_view = koko_core::projects::SidebarView::Activity;
                    }
                    "projects" => {
                        self.sidebar_view = koko_core::projects::SidebarView::Projects;
                    }
                    _ => return Some(Ok(Answer::Now(Reply { ok: true }.to_value()))),
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "setSearchTab" => {
                // As setSidebarView, plus the query arg: an
                // unknown tab or missing/non-string query
                // keeps tab, query, and cursor, sends nothing.
                let tab = match arg_str(args, 0).as_str() {
                    "active" => Some(koko_core::projects::PaletteTab::Active),
                    "archived" => Some(koko_core::projects::PaletteTab::Archived),
                    "all" => Some(koko_core::projects::PaletteTab::All),
                    _ => None,
                };
                let (Some(tab), Some(query)) = (tab, arg_str_opt(args, 1)) else {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                };
                self.search_tab = tab;
                self.search = query;
                // A tab switch is a new search: the previous
                // tab's cursor must not page into this one.
                self.search_append = false;
                self.search_cursor = None;
                if self.link.is_live() {
                    self.search_stale_answer = false;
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
                // A missing/non-bool state arg names no state:
                // defaulting to Disabled would pause a schedule
                // nobody chose to pause. An empty id names no
                // schedule either.
                let id = arg_str(args, 0);
                if is_canonical_id(&id)
                    && let Some(Value::Bool(enabled)) = args.get(1)
                {
                    let req = projects::schedules_set_enabled(
                        &id,
                        if *enabled {
                            projects::ScheduleState::Enabled
                        } else {
                            projects::ScheduleState::Disabled
                        },
                    );
                    self.send_m8(store, req);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "scheduleRun" => {
                let id = arg_str(args, 0);
                if is_canonical_id(&id) {
                    let req = projects::schedules_run(&id);
                    self.send_m8_row_mutation(store, req, &id);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "scheduleDelete" => {
                let id = arg_str(args, 0);
                if is_canonical_id(&id) {
                    let req = projects::schedules_delete(&id);
                    self.send_m8_row_mutation(store, req, &id);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "scheduleRuns" => {
                let id = arg_str(args, 0);
                if self.m8_schedule_detail_id == id {
                    self.m8_schedule_detail_id.clear();
                    self.invalidate_m8_detail(&["schedules.get"]);
                } else if is_canonical_id(&id) {
                    self.m8_schedule_detail_id = id.clone();
                    // A reopened panel re-asks; rows gate on the
                    // owner, so the old history never flashes.
                    let req = projects::schedules_get(&id, 20);
                    self.send_m8(store, req);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "noteSearch" => {
                // As setSearch: a missing/non-string query
                // keeps the live one, its hits, and pending.
                let Some(query) = arg_str_opt(args, 0) else {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                };
                self.m8_note_search_query = query;
                if self.m8_note_search_query.trim().is_empty() {
                    self.m8_note_search.clear();
                    self.m8_note_search_pending = false;
                    // No new ask issues, so an answer still
                    // in flight would repopulate the cleared
                    // search; invalidate it here.
                    self.m8_note_search_stale_answer = true;
                } else {
                    self.m8_note_search_stale_answer = false;
                    self.m8_note_search_pending = true;
                    let req = projects::notes_search(&self.m8_note_search_query);
                    self.send_m8(store, req);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "tidyCheck" => {
                let id = arg_str(args, 0);
                if is_canonical_id(&id) {
                    self.m8_tidy_project = id.clone();
                    self.m8_tidy_offer = None;
                    self.m8_tidy_note.clear();
                    // A new check supersedes any start the
                    // previous check issued: its done must
                    // not settle this check's offer, and
                    // its in-flight guard no longer holds
                    // this check's start/snooze.
                    self.m8_tidy_gen = self.m8_tidy_gen.wrapping_add(1);
                    self.m8_tidy_busy = false;
                    let req = projects::notes_tidy_offer(&id);
                    self.send_m8(store, req);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "tidyStart" => {
                if !self.m8_tidy_busy
                    && !self.m8_tidy_project.is_empty()
                    && self.m8_tidy_offer.as_ref().is_some_and(|o| o.offer)
                {
                    let req = projects::notes_tidy_start(&self.m8_tidy_project);
                    if req.is_some() && self.link.is_live() {
                        // The offer stays live until the
                        // start answers; hold the guard so
                        // a second press sends nothing, and
                        // count the call so its done settles
                        // this check, not a later one. An
                        // unsent start (link down) holds
                        // nothing: it never answers.
                        self.m8_tidy_busy = true;
                        self.note_m8_mutation_call(
                            koko_protocol::projects::methods::NOTES_TIDY_START,
                            &self.m8_tidy_project.clone(),
                            self.m8_tidy_gen,
                        );
                    }
                    self.send_m8(store, req);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "tidySnooze" => {
                if !self.m8_tidy_busy
                    && !self.m8_tidy_project.is_empty()
                    && self.m8_tidy_offer.as_ref().is_some_and(|o| o.offer)
                {
                    let req = projects::notes_tidy_snooze(&self.m8_tidy_project);
                    if req.is_some() && self.link.is_live() {
                        // As tidyStart: the offer stays live
                        // until the snoozed offer answers,
                        // so hold the guard against a second
                        // snooze (or a start) behind it. An
                        // unsent snooze holds nothing.
                        self.m8_tidy_busy = true;
                    }
                    self.send_m8(store, req);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "notePin" => {
                // As scheduleSetEnabled: a non-bool arg names
                // no pin state, and an empty id names no note.
                let id = arg_str(args, 0);
                if is_canonical_id(&id)
                    && let Some(Value::Bool(pinned)) = args.get(1)
                {
                    let req = projects::notes_pin(
                        &id,
                        if *pinned {
                            projects::NotePin::Pinned
                        } else {
                            projects::NotePin::Unpinned
                        },
                    );
                    self.send_m8(store, req);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "noteDelete" => {
                let id = arg_str(args, 0);
                if is_canonical_id(&id) {
                    let req = projects::notes_delete(&id);
                    self.send_m8_row_mutation(store, req, &id);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "taskDelete" => {
                let id = arg_str(args, 0);
                if is_canonical_id(&id) {
                    let req = projects::tasks_delete(&id);
                    self.send_m8_row_mutation(store, req, &id);
                }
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
            _ => return None,
        };
        Some(result)
    }
}
