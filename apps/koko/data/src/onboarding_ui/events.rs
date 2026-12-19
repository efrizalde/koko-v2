//! Onboarding surface-result folds, scan/import application
//! and the poll tick.
//! Split from `onboarding_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

impl Koko {
    /// Folds an onboarding surface result.
    pub fn onboarding_surface_event(&mut self, store: &mut Store, tag: &str, result: &Json) {
        match tag {
            "onboarding.providers" => {
                if let Ok(list) = serde_json::from_value::<
                    koko_protocol::composer::ProvidersListResult,
                >(result.clone())
                {
                    self.onboarding.providers = list.providers;
                    self.onboarding.detected = true;
                }
            }
            "onboarding.accounts" => {
                if let Ok(list) = serde_json::from_value::<
                    koko_protocol::composer::AccountsListResult,
                >(result.clone())
                {
                    self.onboarding.accounts = list.accounts;
                }
            }
            "onboarding.login" => {
                self.onboarding.login_id = json_str(result, "id");
                let phase = json_str(result, "phase");
                let kind = json_str(result, "kind");
                if matches!(phase.as_str(), "signed_in" | "failed" | "canceled") {
                    if let Some(transient) = self.onboarding.transients.get_mut(&kind) {
                        transient.signing_in = false;
                    }
                    self.onboarding_detect(store);
                }
            }
            "onboarding.sign_in" => {
                self.onboarding_detect(store);
            }
            "onboarding.scan" | "onboarding.scan_get" => {
                self.onboarding_apply_scan(result);
            }
            "onboarding.import" | "onboarding.import_get" => {
                self.onboarding_apply_import(store, result);
            }
            "onboarding.browse" => {
                self.onboarding.add_project.loading = false;
                match serde_json::from_value::<ProjectsBrowseResult>(result.clone()) {
                    Ok(browse) => {
                        self.onboarding.add_project.path = browse.path;
                        self.onboarding.add_project.parent = browse.parent.unwrap_or_default();
                        self.onboarding.add_project.has_more = browse.has_more;
                        self.onboarding.add_project.entries = browse
                            .directories
                            .iter()
                            .take(1000)
                            .map(|entry| BrowseEntryView {
                                name: entry.name.clone(),
                                path: entry.path.clone(),
                                // Filled in `add_project_view`.
                                icon: String::new(),
                            })
                            .collect();
                    }
                    Err(_) => {
                        self.onboarding.add_project.problem =
                            "Koko couldn\u{2019}t open that folder.".to_string();
                    }
                }
            }
            "onboarding.scan_repos" => {
                // Only the in-flight scan folds; a late answer
                // after Back/close (scan_loading cleared) drops.
                if self.onboarding.add_project.scan_loading {
                    self.onboarding.add_project.scan_loading = false;
                    match serde_json::from_value::<ProjectsScanReposResult>(result.clone()) {
                        Ok(scan) => {
                            self.onboarding.add_project.scan_requested = scan.path.clone();
                            self.onboarding.add_project.scan = Some(scan);
                            self.onboarding.add_project.scan_selected.clear();
                        }
                        Err(_) => {
                            self.onboarding.add_project.step_scan = false;
                            self.onboarding.add_project.problem =
                                "Koko couldn\u{2019}t scan that folder.".to_string();
                        }
                    }
                }
            }
            "onboarding.projects.add" => {
                self.onboarding.add_project.open = false;
                self.onboarding.add_project.step_scan = false;
                self.onboarding.add_project.scan = None;
                self.onboarding.add_project.scan_selected.clear();
                let out = self.link.refresh_projects();
                self.send_frames(store, &out.send);
                let id = json_str(result, "id");
                if !id.is_empty() {
                    self.draft_project_id = Some(id);
                    self.draft_chosen = true;
                    self.selected_id = None;
                }
            }
            _ => {}
        }
        self.announce();
    }

    /// Folds an onboarding surface failure.
    pub fn onboarding_surface_failed(&mut self, tag: &str, message: &str) {
        match tag {
            "onboarding.scan" | "onboarding.scan_get" => {
                self.onboarding.projects.scan = ScanState::Failed(message.to_string());
            }
            "onboarding.import" | "onboarding.import_get" => {
                self.onboarding.projects.import_running = false;
                self.onboarding
                    .toast("onboarding-import", IMPORT_NO_CLIENT_ERROR, message);
            }
            "onboarding.browse" => {
                self.onboarding.add_project.loading = false;
                self.onboarding.add_project.problem =
                    "Koko couldn\u{2019}t open that folder.".to_string();
            }
            "onboarding.scan_repos" => {
                if self.onboarding.add_project.scan_loading {
                    self.onboarding.add_project.scan_loading = false;
                    self.onboarding.add_project.step_scan = false;
                    self.onboarding.add_project.problem =
                        "Koko couldn\u{2019}t scan that folder.".to_string();
                }
            }
            "onboarding.projects.add" => {
                self.onboarding.add_project.problem =
                    "Koko couldn\u{2019}t add that folder.".to_string();
            }
            "onboarding.login" => {
                for transient in self.onboarding.transients.values_mut() {
                    transient.signing_in = false;
                }
                self.onboarding
                    .toast("onboarding-login", "Unable to sign in", message);
            }
            _ => {}
        }
        self.announce();
    }

    pub(crate) fn onboarding_apply_scan(&mut self, result: &Json) {
        self.onboarding.scan_id = json_str(result, "scan_id");
        let state = json_str(result, "state");
        self.onboarding.chips = result
            .get("providers")
            .and_then(Json::as_array)
            .map(|list| {
                list.iter()
                    .map(|entry| {
                        let kind = json_str(entry, "provider");
                        HarnessChipView {
                            label: koko_core::composer::provider_label(&kind),
                            kind,
                            state: json_str(entry, "state"),
                            sessions: json_u64(entry, "sessions") as u32,
                            error: json_str(entry, "error"),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(projects) = result.get("projects").and_then(Json::as_array) {
            let hand_added: Vec<ProjectCandidate> = self
                .onboarding
                .projects
                .candidates
                .iter()
                .filter(|candidate| {
                    self.onboarding
                        .candidate_extra
                        .get(&candidate.id)
                        .is_some_and(|extra| extra.hand_added)
                })
                .cloned()
                .collect();
            let mut candidates = hand_added;
            for project in projects {
                let (candidate, extra) = candidate_from_scan(project);
                self.onboarding
                    .candidate_extra
                    .insert(candidate.id.clone(), extra);
                candidates.push(candidate);
            }
            self.onboarding.projects.candidates = candidates;
        }
        self.onboarding.projects.scan = match state.as_str() {
            "done" => ScanState::Done,
            "failed" => ScanState::Failed(json_str(result, "error")),
            _ => ScanState::Scanning,
        };
    }

    pub(crate) fn onboarding_apply_import(&mut self, store: &mut Store, result: &Json) {
        let job_id = json_str(result, "job_id");
        if !job_id.is_empty() {
            self.onboarding.import_job_id = job_id;
        }
        let state = json_str(result, "state");
        let mode_limit_zero = self.onboarding.projects.mode == ImportMode::DontImport;
        let mut done_projects = 0u32;
        let mut skipped_total = 0u32;
        let mut skipped_groups: Vec<SkippedGroupView> = Vec::new();
        if let Some(projects) = result.get("projects").and_then(Json::as_array) {
            for entry in projects {
                let root = json_str(entry, "root");
                let entry_state = json_str(entry, "state");
                if matches!(entry_state.as_str(), "done" | "failed") {
                    done_projects += 1;
                }
                skipped_total += json_u64(entry, "skipped_count") as u32;
                if let Some(project_id) = entry.get("project_id").and_then(Json::as_str) {
                    self.onboarding
                        .imported_projects
                        .insert(root.clone(), project_id.to_string());
                }
                let hand_added = self
                    .onboarding
                    .candidate_extra
                    .get(&root)
                    .is_some_and(|extra| extra.hand_added);
                if let Some(candidate) = self
                    .onboarding
                    .projects
                    .candidates
                    .iter_mut()
                    .find(|candidate| candidate.id == root)
                {
                    candidate.import_state = import_row_state(
                        entry,
                        if mode_limit_zero || hand_added {
                            ZeroImportOutcome::Added
                        } else {
                            ZeroImportOutcome::Imported
                        },
                    );
                    candidate.imported_count = json_u64(entry, "imported") as u32
                        + json_u64(entry, "already_imported") as u32;
                }
                if let Some(skipped) = entry.get("skipped").and_then(Json::as_array) {
                    for chat in skipped {
                        let provider = json_str(chat, "provider");
                        let group = match skipped_groups
                            .iter_mut()
                            .find(|group| group.provider == provider)
                        {
                            Some(group) => group,
                            None => {
                                skipped_groups.push(SkippedGroupView {
                                    label: koko_core::composer::provider_label(&provider),
                                    provider: provider.clone(),
                                    chats: Vec::new(),
                                });
                                match skipped_groups.last_mut() {
                                    Some(group) => group,
                                    None => continue,
                                }
                            }
                        };
                        group.chats.push(SkippedChatView {
                            session_id: json_str(chat, "session_id"),
                            title: json_str(chat, "title"),
                            detail: json_str(chat, "detail"),
                        });
                    }
                }
            }
        }
        self.onboarding.projects.import_done_projects = done_projects;
        self.onboarding.projects.skipped_count = skipped_total;
        self.onboarding.skipped = skipped_groups;
        let finished = matches!(state.as_str(), "done" | "failed" | "canceled");
        if finished && self.onboarding.projects.import_running {
            self.onboarding.projects.import_running = false;
            let imported = self.onboarding.imported_projects.len() as u32;
            let (title, detail) = import_handoff_toast(imported, skipped_total);
            self.onboarding
                .toast("onboarding-imported", &title, &detail);
            self.onboarding.announcer = title;
            let out = self.link.refresh_projects();
            self.send_frames(store, &out.send);
            let out = self.link.refresh_threads(None);
            self.send_frames(store, &out.send);
        }
    }

    /// Retries a failed preferences permission save (cap 6).
    pub fn onboarding_permission_write_failed(&mut self, store: &mut Store) {
        if !self.onboarding.visible() {
            return;
        }
        let wanted = self.onboarding.prefs.permission_mode;
        if self.settings_page.doc().default_permission_mode == wanted {
            return;
        }
        if self.onboarding.permission_attempts >= 6 {
            let (title, detail) = PREFS_SAVE_FAILED;
            self.onboarding.toast("prefs-save", title, detail);
            return;
        }
        self.onboarding.permission_attempts += 1;
        self.settings_edit(
            store,
            "default_permission_mode",
            Json::String(wanted.as_str().to_string()),
        );
    }

    /// Onboarding tick: scan/import polling (1 s cadence).
    pub fn onboarding_tick(&mut self, store: &mut Store) {
        let scanning = matches!(self.onboarding.projects.scan, ScanState::Scanning)
            && !self.onboarding.scan_id.is_empty();
        let importing =
            self.onboarding.projects.import_running && !self.onboarding.import_job_id.is_empty();
        if !scanning && !importing {
            return;
        }
        let now = crate::host::monotonic_ms(store);
        if now - self.onboarding.last_poll_ms < 1000.0 {
            return;
        }
        self.onboarding.last_poll_ms = now;
        if scanning {
            let scan_id = self.onboarding.scan_id.clone();
            self.surface_call(
                store,
                "onboarding.scan_get",
                "sessions.scan_get",
                json!({ "scan_id": scan_id }),
            );
        }
        if importing {
            let job_id = self.onboarding.import_job_id.clone();
            self.surface_call(
                store,
                "onboarding.import_get",
                "sessions.import_get",
                json!({ "job_id": job_id }),
            );
        }
    }
}
