//! Onboarding surface-result folds, scan/import application
//! and the poll tick.
//! Split from `onboarding_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use serde::Deserialize;

use super::*;

impl Koko {
    /// Folds an onboarding surface result.
    pub fn onboarding_surface_event(&mut self, store: &mut Store, tag: &str, result: &Json) {
        // A superseded picker ask drops: a browse answer
        // for a folder since left would repaint the picker
        // (and the add target) with that folder, and a
        // scan for a folder since backed out of would arm
        // its members under the new scan. A superseded
        // providers/accounts detect likewise drops
        // instead of reverting the tiles to the older list.
        let Some(base) = self.surface_tag_current(tag) else {
            return;
        };
        let tag = base.as_str();
        match tag {
            "onboarding.providers" => {
                match koko_protocol::composer::ProvidersListResult::deserialize(result) {
                    Ok(list) => {
                        // Kinds key tiles/transients verbatim:
                        // padded twins, blank names no harness.
                        self.onboarding.providers = crate::dedupe_by_id(
                            list.providers
                                .into_iter()
                                .map(|mut provider| {
                                    provider.display_name =
                                        provider.display_name.trim().to_string();
                                    provider.binary_path = provider
                                        .binary_path
                                        .and_then(|path| crate::canonical_id(&path));
                                    provider.version = provider
                                        .version
                                        .and_then(|version| crate::canonical_id(&version));
                                    provider
                                })
                                .collect(),
                            |provider| &mut provider.kind,
                        );
                        self.onboarding.detected = true;
                        self.onboarding
                            .toasts
                            .retain(|toast| toast.id != "onboarding-providers");
                    }
                    // An unreadable list folded nowhere: the
                    // tiles read as no agents installed and a
                    // recheck looked ignored. Keep any cache,
                    // settle detection, and say so.
                    Err(_) => {
                        self.onboarding.detected = true;
                        self.onboarding.toast(
                            "onboarding-providers",
                            "Couldn\u{2019}t check your agents",
                            "Koko couldn\u{2019}t read the agent list. Try again.",
                        );
                    }
                }
            }
            "onboarding.accounts" => {
                match koko_protocol::composer::AccountsListResult::deserialize(result) {
                    Ok(list) => {
                        // `kind:instance` is the account identity
                        // tiles/actions send, as in settings.
                        let mut seen = std::collections::HashSet::new();
                        self.onboarding.accounts = list
                            .accounts
                            .into_iter()
                            .filter_map(|mut account| {
                                account.name = account.name.trim().to_string();
                                account.provider.kind =
                                    crate::canonical_id(&account.provider.kind)?;
                                account.provider.instance =
                                    crate::canonical_id(&account.provider.instance)?;
                                let id = format!(
                                    "{}:{}",
                                    account.provider.kind, account.provider.instance
                                );
                                seen.insert(id).then_some(account)
                            })
                            .collect();
                        self.onboarding
                            .toasts
                            .retain(|toast| toast.id != "onboarding-accounts");
                    }
                    Err(_) => {
                        self.onboarding.toast(
                            "onboarding-accounts",
                            "Couldn\u{2019}t check your accounts",
                            "Koko couldn\u{2019}t read the account list. Try again.",
                        );
                    }
                }
            }
            "onboarding.login" => {
                // A phase update without an id keeps the live
                // login (scan/job ids guard the same way); a
                // padded spelling folds to the canonical id
                // input/cancel will send.
                if let Some(id) = crate::canonical_id(&json_str(result, "id")) {
                    self.onboarding.login_id = id;
                }
                // The phase word compares verbatim: a
                // padded `signed_in` never settled the
                // signing-in transient or re-detected.
                let phase = json_str(result, "phase").trim().to_string();
                let kind = crate::canonical_id(&json_str(result, "kind")).unwrap_or_default();
                if matches!(phase.as_str(), "signed_in" | "failed" | "canceled") {
                    // A settled session is no longer the
                    // one input/cancel may name. A settled
                    // answer naming no kind settles the one
                    // live slot, not a transient keyed "".
                    self.onboarding.login_id.clear();
                    if kind.is_empty() {
                        for transient in self.onboarding.transients.values_mut() {
                            transient.signing_in = false;
                        }
                    } else if let Some(transient) = self.onboarding.transients.get_mut(&kind) {
                        transient.signing_in = false;
                    }
                    self.onboarding_detect(store);
                } else if phase.is_empty() && self.onboarding.login_id.is_empty() {
                    // No phase and no session id anywhere:
                    // input/cancel can name nothing, so the
                    // signing-in transient would spin for
                    // the session. Settle like the failure.
                    for transient in self.onboarding.transients.values_mut() {
                        transient.signing_in = false;
                    }
                    self.onboarding.toast(
                        "onboarding-login",
                        "Unable to sign in",
                        "Koko couldn\u{2019}t read the sign-in answer. Try again.",
                    );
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
                match ProjectsBrowseResult::deserialize(result) {
                    Ok(browse) => {
                        // Entry paths fire browse/add
                        // verbatim: padded twins the folder,
                        // a blank path names none.
                        self.onboarding.add_project.path = browse.path.trim().to_string();
                        self.onboarding.add_project.parent = browse
                            .parent
                            .and_then(|parent| crate::canonical_id(&parent))
                            .unwrap_or_default();
                        self.onboarding.add_project.has_more = browse.has_more;
                        let mut seen = std::collections::HashSet::new();
                        self.onboarding.add_project.entries = browse
                            .directories
                            .iter()
                            .take(1000)
                            .filter_map(|entry| {
                                let path = crate::canonical_id(&entry.path)?;
                                seen.insert(path.clone()).then(|| BrowseEntryView {
                                    name: entry.name.trim().to_string(),
                                    path,
                                    // Filled in `add_project_view`.
                                    icon: String::new(),
                                })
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
                    match ProjectsScanReposResult::deserialize(result) {
                        Ok(mut scan) => {
                            // Candidate paths key the picker
                            // selection and ride group-create
                            // verbatim; nested ids compare
                            // against known projects.
                            scan.path = scan.path.trim().to_string();
                            scan.existing_project_id = scan
                                .existing_project_id
                                .and_then(|id| crate::canonical_id(&id));
                            scan.candidates = crate::dedupe_by_id(
                                scan.candidates
                                    .into_iter()
                                    .map(|mut candidate| {
                                        candidate.branch =
                                            candidate.branch.and_then(|b| crate::canonical_id(&b));
                                        candidate.submodule_of = candidate
                                            .submodule_of
                                            .and_then(|m| crate::canonical_id(&m));
                                        candidate.project_id = candidate
                                            .project_id
                                            .and_then(|id| crate::canonical_id(&id));
                                        candidate
                                    })
                                    .collect(),
                                |candidate| &mut candidate.path,
                            );
                            scan.rejected =
                                crate::dedupe_by_id(scan.rejected, |folder| &mut folder.path);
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
                // A blank id names no project: closing the
                // picker would discard the scan and its
                // selection over an add nothing confirms.
                // Settle like the failure fold instead;
                // padded folds canonical.
                self.onboarding.add_project.adding = false;
                if let Some(id) = crate::canonical_id(&json_str(result, "id")) {
                    self.onboarding.add_project.open = false;
                    self.onboarding.add_project.step_scan = false;
                    self.onboarding.add_project.scan = None;
                    self.onboarding.add_project.scan_selected.clear();
                    self.onboarding.add_project.problem.clear();
                    let out = self.link.refresh_projects();
                    self.send_frames(store, &out.send);
                    self.draft_project_id = Some(id);
                    self.draft_chosen = true;
                    self.selected_id = None;
                } else {
                    self.onboarding.add_project.problem =
                        "Koko couldn\u{2019}t add that folder.".to_string();
                }
            }
            _ => {}
        }
        self.announce();
    }

    /// Folds an onboarding surface failure.
    pub fn onboarding_surface_failed(&mut self, tag: &str, message: &str) {
        // As the success fold: a superseded ask's failure
        // settles nothing and paints no problem.
        let Some(base) = self.surface_tag_current(tag) else {
            return;
        };
        let tag = base.as_str();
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
                self.onboarding.add_project.adding = false;
                self.onboarding.add_project.problem =
                    "Koko couldn\u{2019}t add that folder.".to_string();
            }
            "onboarding.login" => {
                // The failed session is dead: input/cancel
                // must not keep naming it.
                self.onboarding.login_id.clear();
                for transient in self.onboarding.transients.values_mut() {
                    transient.signing_in = false;
                }
                self.onboarding
                    .toast("onboarding-login", "Unable to sign in", message);
            }
            // Detection failures folded nowhere: the tiles
            // read as no agents/accounts and a recheck
            // looked ignored, over whatever cache was held.
            "onboarding.providers" => {
                self.onboarding.detected = true;
                self.onboarding.toast(
                    "onboarding-providers",
                    "Couldn\u{2019}t check your agents",
                    message,
                );
            }
            "onboarding.accounts" => {
                self.onboarding.toast(
                    "onboarding-accounts",
                    "Couldn\u{2019}t check your accounts",
                    message,
                );
            }
            // The direct sign-in (terminal-less kinds,
            // Cursor install) folded its failure nowhere:
            // the press looked ignored. Its success
            // re-detects; its failure says so.
            "onboarding.sign_in" => {
                self.onboarding
                    .toast("onboarding-sign-in", "Unable to sign in", message);
            }
            _ => {}
        }
        self.announce();
    }

    pub(crate) fn onboarding_apply_scan(&mut self, result: &Json) {
        // A poll answer without the id keeps the one the tick
        // polls with (apply_import guards job_id the same way).
        if let Some(scan_id) = crate::canonical_id(&json_str(result, "scan_id")) {
            self.onboarding.scan_id = scan_id;
        }
        let state = json_str(result, "state").trim().to_string();
        // An answer naming no provider list keeps the
        // chips already shown; wiping them reads as no
        // agents found mid-scan.
        if let Some(chips) = result
            .get("providers")
            .and_then(Json::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|entry| {
                        // A blank kind names no harness; a
                        // padded one folds to its canonical
                        // tile identity instead of a junk chip.
                        let kind = crate::canonical_id(&json_str(entry, "provider"))?;
                        Some(HarnessChipView {
                            label: koko_core::composer::provider_label(&kind),
                            kind,
                            state: json_str(entry, "state").trim().to_string(),
                            sessions: json_u32(entry, "sessions"),
                            error: json_str(entry, "error"),
                        })
                    })
                    .collect()
            })
        {
            self.onboarding.chips = chips;
        }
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
                // A hand-added folder the scan also reports
                // stays the hand-added row (zero import limit);
                // never a duplicate id with overwritten extras.
                if candidates.iter().any(|kept| kept.id == candidate.id) {
                    continue;
                }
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
            // No state and no scan id anywhere: the tick
            // polls by id, so nothing would ever settle
            // the scanning line. An unknown state word
            // with an id keeps polling as before.
            "" if self.onboarding.scan_id.is_empty() => {
                ScanState::Failed("Koko couldn\u{2019}t read that scan.".to_string())
            }
            _ => ScanState::Scanning,
        };
    }

    pub(crate) fn onboarding_apply_import(&mut self, store: &mut Store, result: &Json) {
        if let Some(job_id) = crate::canonical_id(&json_str(result, "job_id")) {
            self.onboarding.import_job_id = job_id;
        }
        let state = json_str(result, "state").trim().to_string();
        let mode_limit_zero = self.onboarding.projects.mode == ImportMode::DontImport;
        let mut done_projects = 0u32;
        let mut skipped_total = 0u32;
        let mut skipped_groups: Vec<SkippedGroupView> = Vec::new();
        if let Some(projects) = result.get("projects").and_then(Json::as_array) {
            for entry in projects {
                // Roots key candidates/extras/imported
                // projects (scan folds them trimmed); the
                // state word compares verbatim.
                let root = json_str(entry, "root").trim().to_string();
                let entry_state = json_str(entry, "state").trim().to_string();
                if matches!(entry_state.as_str(), "done" | "failed") {
                    done_projects += 1;
                }
                skipped_total = skipped_total.saturating_add(json_u32(entry, "skipped_count"));
                // A blank project id names no imported
                // project; finish must not pick it as the
                // draft target. Padded folds canonical.
                if let Some(project_id) = entry
                    .get("project_id")
                    .and_then(Json::as_str)
                    .and_then(crate::canonical_id)
                {
                    self.onboarding
                        .imported_projects
                        .insert(root.clone(), project_id);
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
                    candidate.imported_count = json_u32(entry, "imported")
                        .saturating_add(json_u32(entry, "already_imported"));
                }
                if let Some(skipped) = entry.get("skipped").and_then(Json::as_array) {
                    for chat in skipped {
                        let provider =
                            crate::canonical_id(&json_str(chat, "provider")).unwrap_or_default();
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
                            session_id: json_str(chat, "session_id").trim().to_string(),
                            title: json_str(chat, "title"),
                            detail: json_str(chat, "detail"),
                        });
                    }
                }
            }
        }
        // An answer naming no project list keeps the
        // progress already shown instead of zeroing it.
        let has_projects = result.get("projects").and_then(Json::as_array).is_some();
        if has_projects {
            self.onboarding.projects.import_done_projects = done_projects;
            self.onboarding.projects.skipped_count = skipped_total;
            self.onboarding.skipped = skipped_groups;
        } else {
            skipped_total = self.onboarding.projects.skipped_count;
        }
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
        } else if state.is_empty()
            && self.onboarding.import_job_id.is_empty()
            && self.onboarding.projects.import_running
        {
            // No state and no job id anywhere: the tick
            // polls by id, so the import would read as
            // running for the session. Settle like the
            // failure fold.
            self.onboarding.projects.import_running = false;
            self.onboarding.toast(
                "onboarding-import",
                "Couldn\u{2019}t import your chats",
                "Koko couldn\u{2019}t read the import answer. Try again.",
            );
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
            self.surface_call_tagged(
                store,
                "onboarding.scan_get",
                "sessions.scan_get",
                json!({ "scan_id": self.onboarding.scan_id }),
            );
        }
        if importing {
            self.surface_call_tagged(
                store,
                "onboarding.import_get",
                "sessions.import_get",
                json!({ "job_id": self.onboarding.import_job_id }),
            );
        }
    }
}
