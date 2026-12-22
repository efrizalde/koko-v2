//! M8 editor/roots/detail answer arms.

use crate::*;

/// Thread-org verb from the Contract; an unknown verb names
/// no action (defaulting to settle would bury a thread for a
/// verb nobody chose).
pub(crate) fn org_action(verb: &str) -> Option<koko_core::projects::OrgAction> {
    use koko_core::projects::OrgAction;
    match verb {
        "settle" => Some(OrgAction::Settle),
        "reopen" => Some(OrgAction::Reopen),
        "wake" => Some(OrgAction::Wake),
        "promote" => Some(OrgAction::PromoteSideChat),
        "snooze" => Some(OrgAction::SnoozeIndefinitely),
        _ => None,
    }
}

impl Koko {
    /// Answers the sources this module owns; `None` falls through
    /// to the next answer module (split from `lib.rs` `answer`).
    pub(crate) fn answer_m8_editor(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Option<Result<Answer, DataError>> {
        let result = match source {
            "m8EditorOpen" => {
                let kind = arg_str(args, 0);
                // An unknown kind names no editor: opening it
                // used to wipe the open editor (draft included)
                // plus the browse/scan state under it.
                if !matches!(
                    kind.as_str(),
                    "schedule" | "tags" | "roots" | "note" | "task"
                ) {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                }
                // A missing/non-string id is not the explicit
                // "" new-editor form: reading it as "" would
                // wipe the open editor (draft included) plus
                // the browse/scan state under it.
                let Some(id) = arg_str_opt(args, 1) else {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                };
                // A whitespace-only id is not the "" new form
                // either: it names no row, and opening it
                // wipes the open editor (a note editor then
                // loads forever on a detail that never lands).
                if !id.is_empty() && !is_canonical_id(&id) {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                }
                self.invalidate_m8_editor_asks();
                self.m8_browse = None;
                self.m8_scan = None;
                self.m8_scan_selected.clear();
                self.replace_m8_editor(M8Editor {
                    kind: kind.clone(),
                    id: id.clone(),
                    time: "09:00".to_string(),
                    ..M8Editor::default()
                });
                match kind.as_str() {
                    "schedule" if is_canonical_id(&id) => {
                        if let Some(sc) = self.m8.schedules.iter().find(|sc| sc.id == id) {
                            self.m8_editor.title = sc.name.clone();
                            self.m8_editor.body = sc.prompt.clone();
                            self.m8_editor.project_id = sc.project_id.clone();
                            use koko_protocol::projects::ScheduleTiming as T;
                            let (kind, value, days) = match &sc.timing {
                                T::Daily { time } => ("daily", time.clone(), String::new()),
                                T::Weekly { days, time } => (
                                    "weekly",
                                    time.clone(),
                                    days.iter().map(u8::to_string).collect::<Vec<_>>().join(","),
                                ),
                                T::Cron { expr } => ("cron", expr.clone(), String::new()),
                                T::Once { at } => ("once", at.clone(), String::new()),
                                T::EveryHours { hours, .. } => {
                                    ("every_hours", hours.to_string(), String::new())
                                }
                                T::AfterFinish { minutes } => {
                                    ("after_finish", minutes.to_string(), String::new())
                                }
                                T::Unknown => ("unknown", String::new(), String::new()),
                            };
                            self.m8_editor.timing_kind = kind.to_string();
                            self.m8_editor.time = value;
                            self.m8_editor.days = days;
                            // Nested wire identities fold
                            // canonical like top-level ids: a
                            // padded provider/model matches no
                            // picker row yet would ride the
                            // save verbatim.
                            self.m8_editor.provider_kind =
                                canonical_id(&sc.provider.kind).unwrap_or_default();
                            self.m8_editor.provider_instance =
                                canonical_id(&sc.provider.instance).unwrap_or_default();
                            self.m8_editor.model = sc
                                .model
                                .as_deref()
                                .and_then(canonical_id)
                                .unwrap_or_default();
                            self.m8_editor.schedule_base =
                                Some(koko_protocol::projects::ScheduleDraft {
                                    name: sc.name.clone(),
                                    prompt: sc.prompt.clone(),
                                    pre_run_check: sc.pre_run_check.clone(),
                                    script: sc.script.clone(),
                                    project_id: sc.project_id.clone(),
                                    provider: sc.provider.clone(),
                                    model: sc.model.clone(),
                                    effort: sc.effort.clone(),
                                    permission_mode: sc.permission_mode,
                                    machine: sc.machine.clone(),
                                    timing: sc.timing.clone(),
                                    time_zone: sc.time_zone.clone(),
                                    thread_policy: sc.thread_policy,
                                    delivery: sc.delivery,
                                    missed: sc.missed,
                                    enabled: sc.enabled,
                                });
                        }
                    }
                    "schedule" => {
                        // New schedule defaults to the first project;
                        // provider/machine stay daemon defaults via
                        // empty provider + home machine.
                        self.m8_editor.project_id = self
                            .m8
                            .projects
                            .first()
                            .map(|p| p.id.clone())
                            .unwrap_or_default();
                        self.m8_editor.timing_kind = "daily".to_string();
                        if let Some(p) = self.composer.providers.iter().find(|p| p.available) {
                            self.m8_editor.provider_kind =
                                canonical_id(&p.kind).unwrap_or_default();
                            self.m8_editor.provider_instance = p
                                .instances
                                .first()
                                .and_then(|instance| canonical_id(instance))
                                .unwrap_or_else(|| "default".to_string());
                        }
                    }
                    "tags" => {
                        self.m8_editor.title = self
                            .m8
                            .org
                            .get(&id)
                            .map(|o| o.tags.join(", "))
                            .unwrap_or_default();
                    }
                    "roots" => {
                        if let Some(project) = self.m8.projects.iter().find(|p| p.id == id) {
                            self.m8_editor.roots_revision = project.roots_revision;
                            // Nested root identities fold
                            // canonical: a blank id serializes
                            // as a junk Some(""), and a padded
                            // path/alias twins the real root
                            // on save. First mention wins.
                            let mut seen_paths: Vec<String> = Vec::new();
                            self.m8_editor.roots = project
                                .roots
                                .iter()
                                .filter_map(|r| {
                                    let path = r.path.trim().to_string();
                                    if path.is_empty() || seen_paths.contains(&path) {
                                        return None;
                                    }
                                    seen_paths.push(path.clone());
                                    Some(koko_protocol::projects::RootDraft {
                                        id: canonical_id(&r.id),
                                        path,
                                        alias: canonical_id(&r.alias),
                                        access: r.access,
                                    })
                                })
                                .collect();
                        }
                    }
                    "note" => {
                        if let Some(note) = self.m8.notes.iter().find(|n| n.id == id) {
                            self.m8_editor.title = note.title.clone();
                            self.m8_editor.revision = note.revision;
                        }
                        // An empty id names no note: fetching it
                        // would leave the editor loading forever
                        // on a detail that can never match.
                        if is_canonical_id(&id) {
                            self.m8_editor.loading = true;
                            let req = projects::notes_get(&id);
                            self.send_m8(store, req);
                        }
                    }
                    "task" => {
                        if let Some(task) = self.m8.tasks.iter().find(|t| t.id == id) {
                            self.m8_editor.title = task.title.clone();
                            self.m8_editor.body = task.body.clone();
                            self.m8_editor.revision = task.revision;
                        }
                    }
                    _ => self.replace_m8_editor(M8Editor::default()),
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "m8EditorEdit" => {
                // A missing/non-string value names no edit:
                // reading it as "" would wipe the field (and,
                // for provider, the chosen model with it). An
                // explicit "" still clears text/model fields.
                let Some(value) = arg_str_opt(args, 1) else {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                };
                match arg_str(args, 0).as_str() {
                    "title" => self.m8_editor.title = value,
                    "body" => self.m8_editor.body = value,
                    "time" => self.m8_editor.time = value,
                    // No picker row names an empty project or
                    // provider; "" there is a bogus arg, not a
                    // choice (model "" is the default row).
                    "project" if is_canonical_id(&value) => self.m8_editor.project_id = value,
                    "timing"
                        if matches!(
                            value.as_str(),
                            "daily" | "weekly" | "cron" | "once" | "every_hours" | "after_finish"
                        ) =>
                    {
                        // Sensible value when switching kinds.
                        self.m8_editor.time = match value.as_str() {
                            "cron" => "0 9 * * 1".to_string(),
                            "every_hours" => "4".to_string(),
                            "after_finish" => "30".to_string(),
                            "once" => String::new(),
                            _ => "09:00".to_string(),
                        };
                        if value == "weekly" && self.m8_editor.days.is_empty() {
                            self.m8_editor.days = "1,2,3,4,5".to_string();
                        }
                        self.m8_editor.timing_kind = value;
                    }
                    "days" => self.m8_editor.days = value,
                    "provider" if is_canonical_id(&value) => {
                        self.m8_editor.provider_kind = value;
                        self.m8_editor.model.clear();
                        self.m8_editor.provider_instance = self
                            .composer
                            .providers
                            .iter()
                            .find(|p| p.kind == self.m8_editor.provider_kind)
                            .and_then(|p| p.instances.first().cloned())
                            .unwrap_or_else(|| "default".to_string());
                    }
                    "model" if value.is_empty() || is_canonical_id(&value) => {
                        self.m8_editor.model = value;
                    }
                    _ => {}
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "m8EditorClose" => {
                self.replace_m8_editor(M8Editor::default());
                self.invalidate_m8_editor_asks();
                self.m8_browse = None;
                self.m8_scan = None;
                self.m8_scan_selected.clear();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "m8SchedulePreview" => {
                if let Some(draft) = self.schedule_editor_draft() {
                    let req = projects::schedules_preview(&draft);
                    self.send_m8(store, req);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "rootsPreview" => {
                let path = self.m8_editor.body.trim().to_string();
                // An empty project id names no project to
                // preview roots for.
                if self.m8_editor.kind == "roots"
                    && !self.m8_editor.id.trim().is_empty()
                    && !path.is_empty()
                {
                    self.m8_editor.preview = "Checking folder\u{2026}".to_string();
                    let draft = self
                        .m8_editor
                        .roots
                        .iter()
                        .map(|r| r.path.clone())
                        .collect();
                    self.m8_editor.roots_preview_project = self.m8_editor.id.clone();
                    let req = projects::roots_preview(&self.m8_editor.id, &path, draft);
                    self.send_m8(store, req);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "rootsRemove" => {
                // Row keys are canonical indices; "+0"/"00"
                // name no row and must not remove root 0.
                let key = arg_str(args, 0);
                if let Ok(i) = key.parse::<usize>()
                    && key == i.to_string()
                    && i < self.m8_editor.roots.len()
                {
                    self.m8_editor.roots.remove(i);
                    self.m8_editor.roots_problems.clear();
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "rootsToggleAccess" => {
                let key = arg_str(args, 0);
                if let Ok(i) = key.parse::<usize>()
                    && key == i.to_string()
                    && let Some(root) = self.m8_editor.roots.get_mut(i)
                {
                    use koko_protocol::projects::RootAccess;
                    // Unknown is an access level this build
                    // predates and treats as read-only; toggling
                    // it must not widen it to read-write.
                    root.access = match root.access {
                        RootAccess::ReadWrite => RootAccess::ReadOnly,
                        RootAccess::ReadOnly => RootAccess::ReadWrite,
                        RootAccess::Unknown => RootAccess::Unknown,
                    };
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "rootsBrowse" => {
                if self.m8_editor.kind == "roots" {
                    let path = self.m8_editor.body.trim().to_string();
                    let req = projects::projects_browse((!path.is_empty()).then_some(path));
                    self.send_m8(store, req);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "rootsBrowsePick" => {
                let path = arg_str(args, 0);
                if self.m8_editor.kind == "roots" && !path.trim().is_empty() {
                    // Picking a directory both fills the path field
                    // (Check folder previews it) and lists inside it.
                    self.m8_editor.body = path.clone();
                    self.m8_editor.problems.clear();
                    let req = projects::projects_browse(Some(path));
                    self.send_m8(store, req);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "rootsScan" => {
                if self.m8_editor.kind == "roots" {
                    let path = self.m8_editor.body.trim().to_string();
                    if path.is_empty() {
                        self.m8_editor.problems =
                            "Type or browse to a folder first, then scan it.".to_string();
                    } else {
                        self.m8_editor.problems.clear();
                        let req = projects::projects_scan_repos(&path);
                        self.send_m8(store, req);
                    }
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "rootsScanPick" => {
                // An empty/missing pick names no candidate;
                // joining it would replace the typed path with
                // the scan root plus a stray slash.
                let rel = arg_str(args, 0);
                // Only a listed candidate (or "." for the
                // scan root) names a pick: a bogus or padded
                // relative path would replace the typed path
                // with a folder nobody chose and clear its
                // problems (member toggle checks membership
                // the same way).
                if self.m8_editor.kind == "roots"
                    && let Some(scan) = &self.m8_scan
                    && (rel == "." || scan.candidates.iter().any(|c| c.path == rel))
                {
                    self.m8_editor.body = if rel == "." {
                        scan.path.clone()
                    } else {
                        format!("{}/{rel}", scan.path.trim_end_matches('/'))
                    };
                    self.m8_editor.problems.clear();
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "rootsScanToggleMember" => {
                self.toggle_scan_member(&arg_str(args, 0));
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "rootsScanApplyMembers" => {
                // A member update's done re-asks the
                // members panel only when that panel is
                // this project's; count which project
                // issued it. A group create answers as
                // `ProjectAdded`, never a done, and counts
                // against its scan folder. Either way the
                // selection stays applicable until the
                // answer lands, so a second press sends
                // no duplicate update (or second group).
                if let Some(req) = self.scan_confirm_request() {
                    let issued_for = if req.method == "projects.update" {
                        self.m8_editor.id.clone()
                    } else {
                        self.m8_scan
                            .as_ref()
                            .map(|scan| scan.path.clone())
                            .unwrap_or_default()
                    };
                    if !self.m8_mutation_in_flight(req.method, &issued_for) {
                        self.note_m8_mutation_call(req.method, &issued_for, 0);
                        self.send_m8(store, Some(req));
                    }
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "projectMembers" => {
                let id = arg_str(args, 0);
                if self.m8_detail_kind == "members" && self.m8_detail_project == id {
                    self.m8_retry_confirm = false;
                    self.m8_detail_kind.clear();
                    self.m8_detail_project.clear();
                    self.invalidate_m8_detail(&["projects.members.status", "projects.map"]);
                } else if is_canonical_id(&id) {
                    let req = self.begin_project_members(&id);
                    self.send_m8(store, req);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "projectMap" => {
                let id = arg_str(args, 0);
                // A bogus id names no panel: it must not
                // dismiss a pending copy-large confirm either.
                if !is_canonical_id(&id) {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                }
                self.m8_retry_confirm = false;
                if self.m8_detail_kind == "map" && self.m8_detail_project == id {
                    self.m8_detail_kind.clear();
                    self.m8_detail_project.clear();
                    self.invalidate_m8_detail(&["projects.members.status", "projects.map"]);
                } else {
                    self.m8_detail_kind = "map".to_string();
                    self.m8_detail_project = id.clone();
                    let req = projects::projects_map(&id);
                    self.send_m8(store, req);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "projectMembersRetry" => {
                // The panel stays retryable until the
                // retry answers; a second press sends no
                // duplicate behind the first.
                if !self.m8_mutation_in_flight("projects.members.retry", &self.m8_detail_project) {
                    let req = self.members_retry_request(projects::LargeCopy::Skip);
                    if req.is_some() {
                        self.note_m8_mutation_call(
                            "projects.members.retry",
                            &self.m8_detail_project.clone(),
                            0,
                        );
                    }
                    self.send_m8(store, req);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "projectMembersRetryLarge" => {
                if self.detail_can_retry() {
                    self.m8_retry_confirm = true;
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "projectMembersRetryConfirm" => {
                // As projectMembersRetry; the confirm
                // stays armed while a retry is in flight.
                if !self.m8_mutation_in_flight("projects.members.retry", &self.m8_detail_project) {
                    let req = self.members_retry_request(projects::LargeCopy::Copy);
                    if req.is_some() {
                        self.note_m8_mutation_call(
                            "projects.members.retry",
                            &self.m8_detail_project.clone(),
                            0,
                        );
                    }
                    self.send_m8(store, req);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "projectMembersRetryCancel" => {
                self.m8_retry_confirm = false;
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "projectDetailClose" => {
                self.m8_retry_confirm = false;
                self.m8_detail_kind.clear();
                self.m8_detail_project.clear();
                self.invalidate_m8_detail(&["projects.members.status", "projects.map"]);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "m8EditorSave" => {
                self.save_m8_editor(store);
                self.announce();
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
                        self.search_stale_answer = false;
                        let out = self
                            .link
                            .call_m8(koko_protocol::projects::methods::THREADS_SEARCH, value);
                        self.send_frames(store, &out.send);
                    }
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "threadOrgAction" => {
                let action = org_action(&arg_str(args, 1));
                let id = arg_str(args, 0);
                if let Some(effect) = action
                    .filter(|_| is_canonical_id(&id))
                    .and_then(|a| koko_core::projects::org_effect(&id, a, None))
                {
                    // Same method as the tags save: count it
                    // as no editor's, so its answer settles
                    // against itself, not a later save.
                    self.note_m8_editor_call(effect.method, None);
                    let out = self.link.call_m8(effect.method, effect.params);
                    self.send_frames(store, &out.send);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "pinThread" => {
                // args: thread id, pinned ("true"/"false" via bool arg).
                let id = arg_str(args, 0);
                // A missing/non-bool arg names no pin state:
                // defaulting to false would unpin a thread
                // nobody chose to unpin.
                let Some(Value::Bool(pinned)) = args.get(1) else {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                };
                let pinned = *pinned;
                if is_canonical_id(&id) && self.link.is_live() {
                    // Typed M8 route: the answer folds summary +
                    // org, failures surface on the M8 surface.
                    // Counted as no editor's save (above).
                    self.note_m8_editor_call(
                        koko_protocol::projects::methods::THREADS_UPDATE,
                        None,
                    );
                    let out = self.link.call_m8(
                        koko_protocol::projects::methods::THREADS_UPDATE,
                        json!({ "thread_id": id, "pinned": pinned }),
                    );
                    self.send_frames(store, &out.send);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "archiveThread" => {
                let id = arg_str(args, 0);
                if is_canonical_id(&id) && self.link.is_live() {
                    // The sidebar archive button takes the
                    // shell archive path (tagged surface,
                    // optimistic row removal, archived bar,
                    // Undo toast) like the menu/shortcut
                    // archives. The raw call it used before
                    // folded nowhere: the row stayed until a
                    // list refresh, no Undo was offered, and
                    // a failure escalated to the global
                    // connection failure (unwedge + banner).
                    let frames = self.shell_archive_thread(store, &id);
                    self.send_frames(store, &frames);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            _ => return None,
        };
        Some(result)
    }
}
