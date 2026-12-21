//! M8 state value and the item-editor save/send path (split from `lib.rs`).

use crate::*;

impl Koko {
    pub(crate) fn m8_state_value(&self) -> Value {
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
            git_graph_query: self.git_graph_query.clone(),
            git_graph_loading: self.git_graph_loading,
            git_graph_error: self.git_graph_error.clone(),
            git_graph_branch: self
                .git_graph_page()
                .and_then(|page| page.branch.clone())
                .unwrap_or_default(),
            git_graph_has_more: self.git_graph_can_load_more(),
            git_graph_empty: self.git_graph_empty_text(),
            editor_kind: self.m8_editor.kind.clone(),
            editor_id: self.m8_editor.id.clone(),
            editor_title: self.m8_editor.title.clone(),
            editor_body: self.m8_editor.body.clone(),
            editor_time: self.m8_editor.time.clone(),
            editor_project_id: self.m8_editor.project_id.clone(),
            editor_preview: self.m8_editor.preview.clone(),
            editor_problems: self.m8_editor.problems.clone(),
            editor_loading: self.m8_editor.loading,
            editor_timing_kind: self.m8_editor.timing_kind.clone(),
            editor_days: self.m8_editor.days.clone(),
            editor_provider_kind: self.m8_editor.provider_kind.clone(),
            editor_model: self.m8_editor.model.clone(),
            editor_roots_revision: self.m8_editor.roots_revision as f64,
            browse_path: if self.m8_editor.kind == "roots" {
                self.m8_browse
                    .as_ref()
                    .map_or_else(String::new, |b| b.path.clone())
            } else {
                String::new()
            },
            browse_parent: if self.m8_editor.kind == "roots" {
                self.m8_browse
                    .as_ref()
                    .and_then(|b| b.parent.clone())
                    .unwrap_or_default()
            } else {
                String::new()
            },
            browse_has_more: self.m8_editor.kind == "roots"
                && self.m8_browse.as_ref().is_some_and(|b| b.has_more),
            scan_path: if self.m8_editor.kind == "roots" {
                self.m8_scan
                    .as_ref()
                    .map_or_else(String::new, |scan| scan.path.clone())
            } else {
                String::new()
            },
            scan_summary: self.scan_summary(),
            scan_members_note: self.scan_members_note(),
            scan_members_eligible: self.scan_selection_eligible(),
            scan_can_apply_members: self.scan_can_apply_members() || self.scan_can_confirm_group(),
            scan_selected_count: self.m8_scan_selected.len() as f64,
            detail_kind: self.m8_detail_kind.clone(),
            detail_title: self.detail_title(),
            detail_summary: self.detail_summary(),
            detail_can_retry: self.detail_can_retry(),
            detail_retry_confirm: self.m8_retry_confirm && self.detail_can_retry(),
            schedule_detail_id: self.m8_schedule_detail_id.clone(),
            schedule_detail_title: if self.m8_schedule_detail_id.is_empty() {
                String::new()
            } else {
                let name = self
                    .m8
                    .schedules
                    .iter()
                    .find(|sc| sc.id == self.m8_schedule_detail_id)
                    .map_or_else(|| self.m8_schedule_detail_id.clone(), |sc| sc.name.clone());
                format!("{name} runs")
            },
            schedule_runs_empty: self.schedule_runs_empty(),
            note_search_query: self.m8_note_search_query.clone(),
            note_search_empty: self.note_search_empty(),
            notes_empty: self.notes_empty(),
            tidy_project_name: self.tidy_project_name(),
            tidy_summary: self.tidy_summary(),
            tidy_offer: self.m8_tidy_note.is_empty()
                && self.m8_tidy_offer.as_ref().is_some_and(|o| o.offer),
        }
        .to_value()
    }

    /// Schedule draft from the editor: base (edit) or defaults
    /// (create), with name/prompt/project/daily-time applied.
    /// Non-daily timing on an existing schedule is preserved.
    pub(crate) fn schedule_editor_draft(&self) -> Option<koko_protocol::projects::ScheduleDraft> {
        use koko_protocol::projects as m8p;
        if self.m8_editor.kind != "schedule" {
            return None;
        }
        // An existing schedule whose base never loaded (stale
        // id at open) has no draft: defaulting one would let
        // save/preview rewrite provider/machine/timing the
        // editor never showed.
        if !self.m8_editor.id.is_empty() && self.m8_editor.schedule_base.is_none() {
            return None;
        }
        let mut draft = self
            .m8_editor
            .schedule_base
            .clone()
            .unwrap_or(m8p::ScheduleDraft {
                name: String::new(),
                prompt: String::new(),
                pre_run_check: None,
                script: None,
                project_id: String::new(),
                provider: koko_protocol::model::ProviderInstance {
                    kind: String::new(),
                    instance: String::new(),
                },
                model: None,
                effort: None,
                permission_mode: None,
                machine: m8p::ScheduleMachine::Home,
                timing: m8p::ScheduleTiming::Daily {
                    time: self.m8_editor.time.clone(),
                },
                time_zone: String::new(),
                thread_policy: m8p::ScheduleThreadPolicy::default(),
                delivery: m8p::ScheduleDelivery::default(),
                missed: m8p::ScheduleMissed::default(),
                enabled: true,
            });
        draft.name = self.m8_editor.title.trim().to_string();
        draft.prompt = self.m8_editor.body.clone();
        draft.project_id = self.m8_editor.project_id.trim().to_string();
        // The editor owns provider/model: a blank kind is
        // the daemon default (empty provider, no model),
        // never the base draft's padded spelling riding
        // through untouched.
        match canonical_id(&self.m8_editor.provider_kind) {
            Some(kind) => {
                draft.provider = koko_protocol::model::ProviderInstance {
                    kind,
                    instance: canonical_id(&self.m8_editor.provider_instance)
                        .unwrap_or_else(|| "default".to_string()),
                };
                draft.model = canonical_id(&self.m8_editor.model);
            }
            None => {
                draft.provider = koko_protocol::model::ProviderInstance {
                    kind: String::new(),
                    instance: String::new(),
                };
                draft.model = None;
            }
        }
        let value = self.m8_editor.time.trim().to_string();
        draft.timing = match self.m8_editor.timing_kind.as_str() {
            "weekly" => m8p::ScheduleTiming::Weekly {
                days: {
                    // Toggle order/duplicates in the editor
                    // string are not schedule meaning.
                    let mut days: Vec<u8> = self
                        .m8_editor
                        .days
                        .split(',')
                        .filter_map(|d| d.trim().parse::<u8>().ok())
                        .collect();
                    days.sort_unstable();
                    days.dedup();
                    days
                },
                time: value,
            },
            "cron" => m8p::ScheduleTiming::Cron { expr: value },
            "once" => m8p::ScheduleTiming::Once { at: value },
            "every_hours" => m8p::ScheduleTiming::EveryHours {
                hours: value.parse().unwrap_or(0),
                // Keep an existing anchor; new schedules count
                // from the epoch (same cadence, no clock needed).
                from: match &draft.timing {
                    m8p::ScheduleTiming::EveryHours { from, .. } => from.clone(),
                    _ => "1970-01-01T00:00:00Z".to_string(),
                },
            },
            "after_finish" => m8p::ScheduleTiming::AfterFinish {
                minutes: value.parse().unwrap_or(0),
            },
            // A timing this build cannot represent round-trips
            // untouched; save refuses it with the newer-app
            // copy instead of silently rewriting it as daily.
            "unknown" => draft.timing.clone(),
            _ => m8p::ScheduleTiming::Daily { time: value },
        };
        Some(draft)
    }

    /// Saves the open editor through its update/create method.
    /// Validation problems surface in the editor, nothing sends.
    pub(crate) fn save_m8_editor(&mut self, store: &mut Store) {
        use koko_protocol::projects as m8p;
        self.m8_editor.problems.clear();
        match self.m8_editor.kind.as_str() {
            "schedule" => {
                let Some(draft) = self.schedule_editor_draft() else {
                    self.m8_editor.problems =
                        "This schedule is no longer available. Close and reopen it.".to_string();
                    return;
                };
                let problems = koko_core::projects::schedule_draft_problems(&draft);
                if !problems.is_empty() {
                    self.m8_editor.problems = problems.join(" ");
                    return;
                }
                let req = if self.m8_editor.id.is_empty() {
                    projects::schedules_create(&draft)
                } else {
                    projects::schedules_update(&self.m8_editor.id, draft)
                };
                self.send_m8_editor_save(store, req);
            }
            "tags" => {
                // An empty id names no thread; sending would
                // write tags onto a thread that cannot exist.
                if self.m8_editor.id.trim().is_empty() {
                    self.m8_editor.problems =
                        "This thread is no longer available. Close and reopen it.".to_string();
                    return;
                }
                let tags: Vec<String> = self
                    .m8_editor
                    .title
                    .split(',')
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .collect();
                if !self.m8_editor_save_in_flight()
                    && let Some(effect) = koko_core::projects::org_effect(
                        &self.m8_editor.id,
                        koko_core::projects::OrgAction::SetTags(tags),
                        None,
                    )
                {
                    self.note_m8_editor_call(effect.method, Some(self.m8_editor_save()));
                    let out = self.link.call_m8(effect.method, effect.params);
                    self.send_frames(store, &out.send);
                }
            }
            "roots" => {
                // The draft only means something for a loaded
                // project: a stale/empty id would apply an
                // unloaded (possibly empty) root list at
                // revision 0 over the real one.
                if !self.m8.projects.iter().any(|p| p.id == self.m8_editor.id) {
                    self.m8_editor.problems =
                        "This project is no longer available. Close and reopen it.".to_string();
                    return;
                }
                let problems = koko_core::projects::root_draft_problems(&self.m8_editor.roots);
                if !problems.is_empty() {
                    self.m8_editor.roots_problems = vec![String::new(); self.m8_editor.roots.len()];
                    for (i, problem) in &problems {
                        if let Some(slot) = self.m8_editor.roots_problems.get_mut(*i) {
                            *slot = problem.message.clone();
                        }
                    }
                    self.m8_editor.problems = problems
                        .iter()
                        .map(|(_, p)| p.message.clone())
                        .collect::<Vec<_>>()
                        .join(" ");
                    return;
                }
                let req = projects::roots_apply(
                    &self.m8_editor.id,
                    self.m8_editor.roots_revision,
                    self.m8_editor.roots.clone(),
                );
                self.send_m8_editor_save(store, req);
            }
            "note" => {
                // Saving before the detail lands (or after it
                // answered "gone") would write the empty body
                // over the real one; an empty id names no note.
                if self.m8_editor.id.trim().is_empty() || self.m8_editor.target_missing {
                    self.m8_editor.problems =
                        "This note is no longer available. Close and reopen it.".to_string();
                    return;
                }
                if self.m8_editor.loading {
                    self.m8_editor.problems =
                        "Still loading this note; save once it appears.".to_string();
                    return;
                }
                if self.m8_editor.title.trim().is_empty() {
                    self.m8_editor.problems = "Give the note a title.".to_string();
                    return;
                }
                let req = projects::notes_update(&m8p::NotesUpdateParams {
                    id: Some(self.m8_editor.id.clone()),
                    thread_id: None,
                    expected_revision: self.m8_editor.revision,
                    title: Some(self.m8_editor.title.trim().to_string()),
                    body: Some(self.m8_editor.body.clone()),
                    category: None,
                    clear_category: false,
                });
                self.send_m8_editor_save(store, req);
            }
            "task" => {
                // As roots: an unloaded/stale task id would
                // update at revision 0 with a blank body.
                if !self.m8.tasks.iter().any(|t| t.id == self.m8_editor.id) {
                    self.m8_editor.problems =
                        "This task is no longer available. Close and reopen it.".to_string();
                    return;
                }
                if self.m8_editor.title.trim().is_empty() {
                    self.m8_editor.problems = "Give the task a title.".to_string();
                    return;
                }
                let req = projects::tasks_update(&m8p::TaskItemsUpdateParams {
                    id: self.m8_editor.id.clone(),
                    expected_revision: Some(self.m8_editor.revision),
                    title: Some(self.m8_editor.title.trim().to_string()),
                    body: Some(self.m8_editor.body.clone()),
                    status: None,
                    priority: None,
                    scope: None,
                    project_id: None,
                    note_ids: None,
                    before_id: None,
                    pending_followup: None,
                });
                self.send_m8_editor_save(store, req);
            }
            _ => {}
        }
    }

    /// The open editor's editable fields right now.
    pub(crate) fn m8_editor_snapshot(&self) -> M8EditorSnapshot {
        M8EditorSnapshot {
            title: self.m8_editor.title.clone(),
            body: self.m8_editor.body.clone(),
            time: self.m8_editor.time.clone(),
            project_id: self.m8_editor.project_id.clone(),
            timing_kind: self.m8_editor.timing_kind.clone(),
            days: self.m8_editor.days.clone(),
            provider_kind: self.m8_editor.provider_kind.clone(),
            provider_instance: self.m8_editor.provider_instance.clone(),
            model: self.m8_editor.model.clone(),
            roots: self.m8_editor.roots.clone(),
        }
    }

    /// The open editor's save as counted: (kind, id,
    /// generation) plus the fields being sent.
    pub(crate) fn m8_editor_save(&self) -> M8EditorSave {
        M8EditorSave {
            kind: self.m8_editor.kind.clone(),
            id: self.m8_editor.id.clone(),
            generation: self.m8_editor_gen,
            snapshot: self.m8_editor_snapshot(),
        }
    }

    /// Sends an editor save, counting it against the open
    /// editor so its answer (and only its answer) closes
    /// that editor. A request that never built sends and
    /// counts nothing; a save already in flight for this
    /// editor sends no duplicate behind it.
    pub(crate) fn send_m8_editor_save(
        &mut self,
        store: &mut Store,
        req: Option<projects::Request>,
    ) {
        if self.m8_editor_save_in_flight() {
            return;
        }
        if let Some(req) = &req {
            self.note_m8_editor_call(req.method, Some(self.m8_editor_save()));
        }
        self.send_m8(store, req);
    }

    /// Sends one row mutation (run/delete) whose row stays
    /// live until the answer re-lists it: a second press
    /// while the same call for the same row is in flight
    /// sends no duplicate behind it (a second run would
    /// run the schedule twice; a second delete would fail
    /// against the row the first already removed and paint
    /// that failure over the success). The done/failure
    /// fold settles the counted call, so a later press
    /// after the answer sends again.
    pub(crate) fn send_m8_row_mutation(
        &mut self,
        store: &mut Store,
        req: Option<projects::Request>,
        id: &str,
    ) {
        if let Some(req) = &req {
            if self.m8_mutation_in_flight(req.method, id) {
                return;
            }
            self.note_m8_mutation_call(req.method, id, 0);
        }
        self.send_m8(store, req);
    }

    /// Issues one M8 request-builder call through the typed link.
    pub(crate) fn send_m8(&mut self, store: &mut Store, req: Option<projects::Request>) {
        if let Some(req) = req {
            self.note_m8_detail_ask(req.method);
            self.note_m8_done_call(req.method);
            let out = self.link.call_m8(req.method, req.params);
            self.send_frames(store, &out.send);
        }
    }
}
