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
                if !id.is_empty() {
                    Self::toggle(&mut self.collapsed, &id);
                }
                Ok(self.persist_ui())
            }
            "toggleMore" => {
                // An empty id names no row; toggling it would
                // persist a junk "" entry in the UI state.
                let id = arg_str(args, 0);
                if !id.is_empty() {
                    Self::toggle(&mut self.show_all, &id);
                }
                Ok(self.persist_ui())
            }
            "toggleOlder" => {
                // An empty id names no row; toggling it would
                // persist a junk "" entry in the UI state.
                let id = arg_str(args, 0);
                if !id.is_empty() {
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
                // The old cursor pages the old query; keeping it
                // would let load-more append that query's next
                // page under the new one (and show has-more).
                self.search_cursor = None;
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
                self.git_graph_query = arg_str(args, 0);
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
                // A tab switch is a new search: the previous
                // tab's cursor must not page into this one.
                self.search_append = false;
                self.search_cursor = None;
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
                // A missing/non-bool state arg names no state:
                // defaulting to Disabled would pause a schedule
                // nobody chose to pause. An empty id names no
                // schedule either.
                let id = arg_str(args, 0);
                if !id.is_empty()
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
                if !id.is_empty() {
                    let req = projects::schedules_run(&id);
                    self.send_m8(store, req);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "scheduleDelete" => {
                let id = arg_str(args, 0);
                if !id.is_empty() {
                    let req = projects::schedules_delete(&id);
                    self.send_m8(store, req);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "scheduleRuns" => {
                let id = arg_str(args, 0);
                if self.m8_schedule_detail_id == id {
                    self.m8_schedule_detail_id.clear();
                } else if !id.is_empty() {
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
                self.m8_note_search_query = arg_str(args, 0);
                if self.m8_note_search_query.trim().is_empty() {
                    self.m8_note_search.clear();
                    self.m8_note_search_pending = false;
                } else {
                    self.m8_note_search_pending = true;
                    let req = projects::notes_search(&self.m8_note_search_query);
                    self.send_m8(store, req);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "tidyCheck" => {
                let id = arg_str(args, 0);
                if !id.is_empty() {
                    self.m8_tidy_project = id.clone();
                    self.m8_tidy_offer = None;
                    self.m8_tidy_note.clear();
                    let req = projects::notes_tidy_offer(&id);
                    self.send_m8(store, req);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "tidyStart" => {
                if !self.m8_tidy_project.is_empty()
                    && self.m8_tidy_offer.as_ref().is_some_and(|o| o.offer)
                {
                    let req = projects::notes_tidy_start(&self.m8_tidy_project);
                    self.send_m8(store, req);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "tidySnooze" => {
                if !self.m8_tidy_project.is_empty()
                    && self.m8_tidy_offer.as_ref().is_some_and(|o| o.offer)
                {
                    let req = projects::notes_tidy_snooze(&self.m8_tidy_project);
                    self.send_m8(store, req);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "notePin" => {
                // As scheduleSetEnabled: a non-bool arg names
                // no pin state, and an empty id names no note.
                let id = arg_str(args, 0);
                if !id.is_empty()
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
                if !id.is_empty() {
                    let req = projects::notes_delete(&id);
                    self.send_m8(store, req);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "taskDelete" => {
                let id = arg_str(args, 0);
                if !id.is_empty() {
                    let req = projects::tasks_delete(&id);
                    self.send_m8(store, req);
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
