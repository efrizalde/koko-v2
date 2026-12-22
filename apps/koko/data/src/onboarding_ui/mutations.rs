//! Onboarding mutations, import/finish drivers and the
//! add-project picker actions.
//! Split from `onboarding_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

impl Koko {
    pub(crate) fn onboarding_mutation(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        match source {
            "onboardingStart" => {
                if let Some(flow) = self.onboarding.flow.as_mut() {
                    flow.advance();
                }
                self.onboarding_detect(store);
                self.onboarding_start_scan(store);
                self.announce();
            }
            "onboardingConnect" => {
                self.settings_open(store, "machines", "");
            }
            "onboardingBack" => {
                if let Some(flow) = self.onboarding.flow.as_mut() {
                    flow.go_back();
                }
                self.announce();
            }
            "onboardingLater" => self.finish_onboarding(store, OnboardingFinish::Later),
            "onboardingFreeChat" => self.finish_onboarding(store, OnboardingFinish::FreeChat),
            "onboardingDone" => self.finish_onboarding(store, OnboardingFinish::Built),
            "agentsContinue" => {
                let tiles = self
                    .onboarding
                    .tiles(&self.settings_page.doc().disabled_providers);
                if let Some(kind) =
                    default_agent_kind(&tiles, self.onboarding.picked_agent.as_deref())
                {
                    self.settings_edit(store, "default_provider", Json::String(kind));
                    if self.settings_page.store.is_none() {
                        let (title, detail) = DEFAULT_AGENT_SAVE_FAILED;
                        self.onboarding.toast("default-agent", title, detail);
                    }
                }
                if let Some(flow) = self.onboarding.flow.as_mut() {
                    flow.advance();
                }
                self.onboarding_start_scan(store);
                self.announce();
            }
            "agentPick" => {
                // An empty kind names no tile; keep the open
                // popover instead of pointing it at nothing.
                let kind = arg_str(args, 0);
                if crate::is_canonical_id(&kind) {
                    self.onboarding.popover_kind = kind;
                }
                self.announce();
            }
            "agentMakeDefault" => {
                // An empty kind is not a pick: Some("") would
                // shadow the tile-derived default agent.
                let kind = arg_str(args, 0);
                if crate::is_canonical_id(&kind) {
                    self.onboarding.picked_agent = Some(kind);
                }
                self.announce();
            }
            "agentSignInBrowser" => {
                let kind = arg_str(args, 0);
                if !crate::is_canonical_id(&kind) {
                    self.announce();
                    return Ok(Answer::Now(shapes::Reply { ok: true }.to_value()));
                }
                // One login slot (`login_id`): a new start
                // supersedes any sign-in still in flight,
                // whose transient settles instead of
                // spinning beside the live attempt and
                // whose answers drop by generation.
                for transient in self.onboarding.transients.values_mut() {
                    transient.signing_in = false;
                }
                self.onboarding.login_id.clear();
                self.onboarding
                    .transients
                    .entry(kind.clone())
                    .or_default()
                    .signing_in = true;
                self.surface_call_tagged(
                    store,
                    "onboarding.login",
                    "providers.accounts.login.start",
                    json!({ "kind": kind, "mode": "browser" }),
                );
                self.announce();
            }
            "agentSignInTerminal" => {
                // As agentSignInBrowser: an empty kind names
                // no agent; the fallback would send a sign-in
                // call for kind "".
                let kind = arg_str(args, 0);
                if !crate::is_canonical_id(&kind) {
                    self.announce();
                    return Ok(Answer::Now(shapes::Reply { ok: true }.to_value()));
                }
                match sign_in_command(&kind) {
                    Some(command) => {
                        self.onboarding.terminal = Some(TerminalSheet {
                            kind: kind.clone(),
                            mode: "signin".to_string(),
                            command: command.to_string(),
                            title: format!(
                                "Sign in to {}",
                                koko_core::composer::provider_label(&kind)
                            ),
                        });
                    }
                    None => {
                        self.surface_call_tagged(
                            store,
                            "onboarding.sign_in",
                            methods::providers::ACCOUNTS_SIGN_IN,
                            json!({ "kind": kind }),
                        );
                    }
                }
                self.announce();
            }
            "agentWorks" | "agentRecheck" => {
                self.onboarding_detect(store);
                self.announce();
            }
            "agentInstall" | "agentUpdate" => {
                let kind = arg_str(args, 0);
                let update = source == "agentUpdate";
                if kind == "cursor" {
                    self.surface_call_tagged(
                        store,
                        "onboarding.sign_in",
                        methods::providers::ACCOUNTS_SIGN_IN,
                        json!({ "kind": kind }),
                    );
                } else if let Some(command) = install_command(
                    &kind,
                    if update {
                        InstallMode::Update
                    } else {
                        InstallMode::Install
                    },
                ) {
                    self.onboarding
                        .transients
                        .entry(kind.clone())
                        .or_default()
                        .installing = true;
                    self.onboarding.terminal = Some(TerminalSheet {
                        kind: kind.clone(),
                        mode: if update { "update" } else { "install" }.to_string(),
                        command,
                        title: format!(
                            "{} {}",
                            if update { "Update" } else { "Install" },
                            koko_core::composer::provider_label(&kind)
                        ),
                    });
                }
                self.announce();
            }
            "agentEnabled" => {
                // A missing/non-bool switch arg disables
                // nothing; reading it as off would persist a
                // disabled provider the user never touched.
                let kind = arg_str(args, 0);
                let Some(enabled) = arg_bool_opt(args, 1).filter(|_| crate::is_canonical_id(&kind))
                else {
                    self.announce();
                    return Ok(Answer::Now(shapes::Reply { ok: true }.to_value()));
                };
                let params = self.settings_page.store.as_mut().and_then(|s| {
                    s.set_provider_disabled(
                        &kind,
                        if enabled {
                            ProviderAccess::Enabled
                        } else {
                            ProviderAccess::Disabled
                        },
                    )
                });
                self.queue_settings_write(store, params);
                self.announce();
            }
            "onboardingTerminalClose" => {
                let sheet = self.onboarding.terminal.take();
                if let Some(sheet) = sheet
                    && let Some(transient) = self.onboarding.transients.get_mut(&sheet.kind)
                {
                    transient.installing = false;
                    transient.signing_in = false;
                }
                if arg_bool(args, 0) {
                    self.onboarding_detect(store);
                }
                self.announce();
            }
            "onboardingLoginInput" => {
                // An empty code (or no live login) names no
                // input: sending it would burn a sign-in
                // attempt on a code nobody typed.
                let id = self.onboarding.login_id.clone();
                if !id.is_empty()
                    && let Some(code) = arg_str_opt(args, 0)
                        .map(|c| c.trim().to_string())
                        .filter(|c| !c.is_empty())
                {
                    self.surface_call_tagged(
                        store,
                        "onboarding.login",
                        "providers.accounts.login.input",
                        json!({ "id": id, "code": code }),
                    );
                }
                self.announce();
            }
            "onboardingLoginCancel" => {
                // No live login names nothing to cancel.
                let id = self.onboarding.login_id.clone();
                if id.is_empty() {
                    self.announce();
                    return Ok(Answer::Now(shapes::Reply { ok: true }.to_value()));
                }
                self.surface_call_tagged(
                    store,
                    "onboarding.login",
                    "providers.accounts.login.cancel",
                    json!({ "id": id }),
                );
                self.announce();
            }
            "projectsMode" => {
                // Only the segmented row's modes exist; a
                // bogus mode keeps the chosen import scope
                // instead of resetting it to Latest50.
                if let Some(mode) = match arg_str(args, 0).as_str() {
                    "suggested" => Some(ImportMode::Latest50),
                    "all" => Some(ImportMode::AllChats),
                    "none" => Some(ImportMode::DontImport),
                    _ => None,
                } {
                    self.onboarding.projects.mode = mode;
                }
                self.announce();
            }
            "projectToggle" => {
                let id = arg_str(args, 0);
                if let Some(candidate) = self
                    .onboarding
                    .projects
                    .candidates
                    .iter_mut()
                    .find(|candidate| candidate.id == id)
                {
                    candidate.checked = !candidate.checked;
                }
                self.announce();
            }
            "projectsRescan" => {
                self.onboarding.projects.scan = ScanState::Idle;
                self.onboarding_start_scan(store);
                self.announce();
            }
            "projectsChooseFolder" => {
                self.open_add_project(store, AddProjectPurpose::Onboarding, AddProjectMode::Single);
            }
            "projectsPrimary" => match self.onboarding.projects.primary_action() {
                koko_core::onboarding::ProjectsPrimaryAction::StartImport => {
                    self.onboarding_start_import(store);
                }
                koko_core::onboarding::ProjectsPrimaryAction::Advance => {
                    if let Some(flow) = self.onboarding.flow.as_mut() {
                        flow.advance();
                    }
                    self.announce();
                }
            },
            "projectsFreeChat" => self.finish_onboarding(store, OnboardingFinish::FreeChat),
            "skippedOpen" => {
                self.onboarding.skipped_open = true;
                self.announce();
            }
            "skippedClose" => {
                self.onboarding.skipped_open = false;
                self.announce();
            }
            "prefsTheme" => {
                // Only the picker's themes exist; a bogus
                // value keeps the chosen theme instead of
                // resetting it to System and dirtying prefs.
                if !matches!(arg_str(args, 0).as_str(), "system" | "light" | "dark") {
                    self.announce();
                    return Ok(Answer::Now(shapes::Reply { ok: true }.to_value()));
                }
                let theme = theme_from_wire(&arg_str(args, 0));
                self.onboarding.prefs.theme = theme;
                self.settings_page.prefs.theme = theme;
                self.settings_page.dirty.appearance = true;
                self.announce();
            }
            "prefsWindow" => {
                // As prefsTheme: a bogus value must not reset
                // the window choice and re-apply materials.
                if !matches!(arg_str(args, 0).as_str(), "solid" | "sidebar" | "full") {
                    self.announce();
                    return Ok(Answer::Now(shapes::Reply { ok: true }.to_value()));
                }
                let choice = window_from_wire(&arg_str(args, 0));
                self.onboarding.prefs.window = choice;
                let platform = self.settings_page.platform;
                choice.apply(
                    &mut self.settings_page.prefs.dark_material,
                    MaterialVariant::Dark,
                    platform,
                );
                choice.apply(
                    &mut self.settings_page.prefs.light_material,
                    MaterialVariant::Light,
                    platform,
                );
                self.settings_page.dirty.appearance = true;
                self.announce();
            }
            "prefsAdjust" => {
                if let Some(open) = arg_bool_opt(args, 0) {
                    self.onboarding.prefs_adjust_open = open;
                }
                self.announce();
            }
            "prefsSlider" => {
                // Only the material sliders exist, and a
                // missing/non-number value is no reading:
                // reading it as 0 would persist opacity/blur 0, and
                // a name like zoomReset would act through
                // settings_local as a different control.
                let name = arg_str(args, 0);
                let Some(Value::Number(value)) = args.get(1) else {
                    self.announce();
                    return Ok(Answer::Now(shapes::Reply { ok: true }.to_value()));
                };
                let value = *value;
                if !value.is_finite()
                    || !matches!(
                        name.as_str(),
                        "sidebarOpacity" | "contentOpacity" | "surfaceOpacity" | "blur"
                    )
                {
                    self.announce();
                    return Ok(Answer::Now(shapes::Reply { ok: true }.to_value()));
                }
                let dark =
                    self.settings_page
                        .prefs
                        .theme
                        .is_dark(if self.settings_page.system_dark {
                            SystemTheme::Dark
                        } else {
                            SystemTheme::Light
                        });
                let variant = if dark { "dark" } else { "light" };
                let key = format!("{name}:{variant}");
                self.settings_local(&key, "", value, None);
            }
            "prefsPermission" => {
                // Only the picker's modes exist; a bogus value
                // parses as Supervised and would persist that
                // over the chosen mode (and reset the retry
                // attempt count).
                if !matches!(
                    arg_str(args, 0).as_str(),
                    "supervised" | "accept-edits" | "auto" | "full-access"
                ) {
                    self.announce();
                    return Ok(Answer::Now(shapes::Reply { ok: true }.to_value()));
                }
                let mode = parse_permission_mode(&arg_str(args, 0));
                self.onboarding.prefs.permission_mode = mode;
                self.onboarding.permission_attempts = 0;
                self.settings_edit(
                    store,
                    "default_permission_mode",
                    Json::String(mode.as_str().to_string()),
                );
            }
            "addProjectOpen" => {
                self.open_add_project(
                    store,
                    AddProjectPurpose::Shell,
                    if arg_bool(args, 0) {
                        AddProjectMode::Group
                    } else {
                        AddProjectMode::Single
                    },
                );
            }
            "addProjectClose" => {
                self.onboarding.add_project.open = false;
                self.onboarding.add_project.scan_loading = false;
                self.onboarding.add_project.adding = false;
                // Answers still in flight belong to the
                // closed picker; a reopened one asks again.
                self.invalidate_surface("onboarding.browse");
                self.invalidate_surface("onboarding.scan_repos");
                self.invalidate_surface("onboarding.projects.add");
                self.announce();
            }
            "addProjectGroup" => {
                // Mode toggle on the browse step; switching
                // drops any scan so stale members never apply.
                // Re-picking the current mode (or a bogus arg,
                // or the onboarding picker, which has no mode
                // toggle) changes nothing and keeps the scan.
                let state = &mut self.onboarding.add_project;
                if state.purpose == AddProjectPurpose::Shell
                    && let Some(group) = arg_bool_opt(args, 0)
                    && group != state.group
                {
                    state.group = group;
                    state.step_scan = false;
                    state.scan_loading = false;
                    state.adding = false;
                    state.scan = None;
                    state.scan_selected.clear();
                    state.problem.clear();
                    self.invalidate_surface("onboarding.scan_repos");
                    self.invalidate_surface("onboarding.projects.add");
                }
                self.announce();
            }
            "addProjectBack" => {
                let state = &mut self.onboarding.add_project;
                state.step_scan = false;
                state.scan_loading = false;
                state.adding = false;
                state.scan = None;
                state.scan_selected.clear();
                state.problem.clear();
                self.invalidate_surface("onboarding.scan_repos");
                self.invalidate_surface("onboarding.projects.add");
                self.announce();
            }
            "addProjectToggleMember" => {
                let path = arg_str(args, 0);
                let state = &mut self.onboarding.add_project;
                if state.step_scan
                    && let Some(scan) = &state.scan
                    && scan
                        .candidates
                        .iter()
                        .any(|c| c.path == path && c.submodule_of.is_none())
                {
                    if let Some(i) = state.scan_selected.iter().position(|p| p == &path) {
                        state.scan_selected.remove(i);
                    } else {
                        state.scan_selected.push(path);
                    }
                }
                self.announce();
            }
            "addProjectPath" => {
                // A missing/non-string path keeps the typed
                // one; an explicit "" still clears it.
                if let Some(path) = arg_str_opt(args, 0) {
                    self.onboarding.add_project.path = path;
                }
                self.announce();
            }
            "addProjectOpenFolder" => {
                // A missing/non-string folder names none;
                // reading it as "" would browse home and
                // strand the picker on a loading state. An
                // explicit "" is the home row.
                // A whitespace-only folder is not the ""
                // home row either; it browses a junk path.
                // Padding around a real folder trims; only
                // the explicit "" is home, whitespace-only
                // still names no folder.
                if let Some(path) = arg_str_opt(args, 0).and_then(|path| {
                    if path.is_empty() {
                        Some(path)
                    } else {
                        crate::canonical_id(&path)
                    }
                }) {
                    self.browse_folder(store, &path);
                }
            }
            "addProjectParent" => {
                let parent = self.onboarding.add_project.parent.clone();
                if !parent.is_empty() {
                    self.browse_folder(store, &parent);
                }
            }
            "addProjectAdd" => self.add_project_add(store),
            "welcomeAddProject" => {
                self.open_add_project(store, AddProjectPurpose::Shell, AddProjectMode::Single);
            }
            "welcomeReconnect" => {
                self.reconnect_now = true;
                self.announce();
            }
            "onboardingToastDismiss" => {
                let id = arg_str(args, 0);
                self.onboarding.toasts.retain(|toast| toast.id != id);
                self.announce();
            }
            _ => return Ok(Answer::Now(shapes::Reply { ok: true }.to_value())),
        }
        Ok(Answer::Now(shapes::Reply { ok: true }.to_value()))
    }

    /// Starts the import for the checked candidates.
    pub fn onboarding_start_import(&mut self, store: &mut Store) {
        // A repeated start (double click, stale primary
        // action) sent a second import_all and orphaned
        // the first job's id.
        if self.onboarding.projects.import_running {
            return;
        }
        if !self.link.is_live() {
            self.onboarding.projects.scan = ScanState::Failed(IMPORT_NO_CLIENT_ERROR.to_string());
            self.announce();
            return;
        }
        let mode = self.onboarding.projects.mode;
        let roots: Vec<Json> = self
            .onboarding
            .projects
            .candidates
            .iter()
            .filter(|candidate| candidate.checked && !candidate.hidden)
            .map(|candidate| {
                let extra = self
                    .onboarding
                    .candidate_extra
                    .get(&candidate.id)
                    .cloned()
                    .unwrap_or_default();
                let limit = if extra.hand_added {
                    json!(0)
                } else {
                    match mode.import_limit() {
                        Some(limit) => json!(limit),
                        None => Json::Null,
                    }
                };
                json!({
                    "root": candidate.path,
                    "project_id": extra.project_id,
                    "limit": limit,
                })
            })
            .collect();
        let total = roots.len() as u32;
        self.onboarding.projects.import_running = true;
        self.onboarding.projects.import_started = true;
        self.onboarding.projects.import_total_projects = total;
        self.onboarding.projects.import_done_projects = 0;
        self.surface_call_tagged(
            store,
            "onboarding.import",
            "sessions.import_all",
            json!({ "roots": roots, "scan_id": self.onboarding.scan_id }),
        );
        self.announce();
    }

    /// Finishes the flow: marker, cancellations, handoff toasts.
    pub fn finish_onboarding(&mut self, store: &mut Store, kind: OnboardingFinish) {
        if let Some(flow) = self.onboarding.flow.as_mut() {
            flow.finish(kind);
        }
        self.settings_mark_onboarding_completed();
        if matches!(self.onboarding.projects.scan, ScanState::Scanning) {
            let scan_id = self.onboarding.scan_id.clone();
            if !scan_id.is_empty() {
                self.surface_call(
                    store,
                    "onboarding.scan_cancel",
                    "sessions.scan_cancel",
                    json!({ "scan_id": scan_id }),
                );
            }
            // A scan/poll answer still in flight must not
            // resurrect the cancelled scan as scanning.
            self.invalidate_surface("onboarding.scan");
            self.onboarding.projects.scan = ScanState::Done;
        }
        match kind {
            OnboardingFinish::Later => {
                self.onboarding.toast(
                    "onboarding-later",
                    "You can finish setup later",
                    "Set up an agent anytime in Settings \u{203a} Agent providers.",
                );
            }
            OnboardingFinish::Built => {
                let target = self
                    .onboarding
                    .imported_projects
                    .values()
                    .next()
                    .cloned()
                    .or_else(|| {
                        self.projects
                            .iter()
                            .find(|project| !is_free_chat_project(&project.id))
                            .map(|project| project.id.clone())
                    });
                if let Some(project_id) = target {
                    self.draft_project_id = Some(project_id);
                    self.draft_chosen = true;
                    self.selected_id = None;
                }
                if self.onboarding.projects.import_running {
                    let done = self.onboarding.projects.import_done_projects;
                    let total = self.onboarding.projects.import_total_projects;
                    self.onboarding.toast(
                        "onboarding-importing",
                        "Importing your chats",
                        &format!("{done} of {total} projects done. You can start working now."),
                    );
                }
            }
            OnboardingFinish::FreeChat => {}
        }
        self.announce();
    }

    /// Opens the add-project picker and browses the home folder.
    pub fn open_add_project(
        &mut self,
        store: &mut Store,
        purpose: AddProjectPurpose,
        mode: AddProjectMode,
    ) {
        self.onboarding.add_project = AddProjectState {
            open: true,
            purpose,
            group: mode == AddProjectMode::Group,
            ..AddProjectState::default()
        };
        // A reopened picker is a new session: the previous
        // one's scan/add answers must not arm members under
        // it, close it, or yank the draft target to the
        // folder added from the session since left. The
        // browse below re-asks and supersedes its own.
        self.invalidate_surface("onboarding.scan_repos");
        self.invalidate_surface("onboarding.projects.add");
        self.browse_folder(store, "");
    }

    pub(crate) fn browse_folder(&mut self, store: &mut Store, path: &str) {
        self.onboarding.add_project.loading = true;
        self.onboarding.add_project.problem.clear();
        let params = ProjectsBrowseParams {
            path: if path.is_empty() {
                None
            } else {
                Some(path.to_string())
            },
        };
        self.surface_call_tagged(
            store,
            "onboarding.browse",
            methods::projects::BROWSE,
            serde_json::to_value(params).unwrap_or_else(|_| json!({})),
        );
        self.announce();
    }

    pub(crate) fn add_project_add(&mut self, store: &mut Store) {
        // Padding typed around the folder is not part of
        // its identity: sending it verbatim adds/scans a
        // junk twin of the folder (roots editor trims too).
        let path = self.onboarding.add_project.path.trim().to_string();
        self.onboarding.add_project.path = path.clone();
        // A whitespace-only path names no folder to add,
        // scan, or file as a candidate.
        if path.trim().is_empty() {
            return;
        }
        // A second add while the first `projects.add`
        // is in flight would send a duplicate whose
        // failure paints over the first add's success;
        // the picker stays live until its answer folds.
        if self.onboarding.add_project.adding {
            return;
        }
        // Group mode, browse step: scan the chosen folder for
        // member candidates instead of adding it as a single
        // project.
        if self.onboarding.add_project.group
            && self.onboarding.add_project.purpose == AddProjectPurpose::Shell
            && !self.onboarding.add_project.step_scan
        {
            let state = &mut self.onboarding.add_project;
            state.step_scan = true;
            state.scan_loading = true;
            state.scan_requested = path.clone();
            state.scan = None;
            state.scan_selected.clear();
            state.problem.clear();
            let params = ProjectsScanReposParams {
                path,
                include: Vec::new(),
                depth: None,
            };
            self.surface_call_tagged(
                store,
                "onboarding.scan_repos",
                koko_protocol::projects::methods::PROJECTS_SCAN_REPOS,
                serde_json::to_value(params).unwrap_or_else(|_| json!({})),
            );
            self.announce();
            return;
        }
        // Group mode, scan step: create the group project from
        // the member selection (`projects.add {kind: group,
        // members}`; core owns the eligibility checks, and a
        // locally known project path blocks like the folders
        // editor, since conversion has no wire call).
        if self.onboarding.add_project.step_scan {
            let known: Vec<String> = self
                .m8
                .projects
                .iter()
                .map(|project| project.path.clone())
                .collect();
            let params = self.onboarding.add_project.scan.as_ref().and_then(|scan| {
                picker_can_create_group(scan, &self.onboarding.add_project.scan_selected, &known)
                    .then(|| {
                        koko_core::projects::group_add_params(
                            scan,
                            &self.onboarding.add_project.scan_selected,
                        )
                    })
                    .flatten()
            });
            if let Some(params) = params {
                self.onboarding.add_project.problem.clear();
                // An offline add drops unsent and holds
                // no guard.
                self.onboarding.add_project.adding = self.link.is_live();
                self.surface_call_tagged(
                    store,
                    "onboarding.projects.add",
                    methods::projects::ADD,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
                self.announce();
            }
            return;
        }
        match self.onboarding.add_project.purpose {
            AddProjectPurpose::Shell => {
                let params = ProjectsAddParams {
                    path,
                    name: None,
                    space_id: None,
                };
                self.onboarding.add_project.adding = self.link.is_live();
                self.surface_call_tagged(
                    store,
                    "onboarding.projects.add",
                    methods::projects::ADD,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
            }
            AddProjectPurpose::Onboarding => {
                // Trailing slashes (and the root itself) must
                // not leave the candidate nameless.
                let trimmed = path.trim_end_matches('/');
                let name = if trimmed.is_empty() {
                    path.clone()
                } else {
                    trimmed.rsplit('/').next().unwrap_or(trimmed).to_string()
                };
                let candidate = ProjectCandidate {
                    id: path.clone(),
                    name,
                    path: path.clone(),
                    session_count: 0,
                    imported_count: 0,
                    suggested: true,
                    checked: true,
                    hidden: false,
                    import_state: ImportRowState::Waiting,
                };
                self.onboarding.candidate_extra.insert(
                    path.clone(),
                    CandidateExtra {
                        hand_added: true,
                        ..CandidateExtra::default()
                    },
                );
                self.onboarding.projects.candidates.retain(|c| c.id != path);
                self.onboarding.projects.candidates.insert(0, candidate);
                self.onboarding.add_project.open = false;
                self.announce();
            }
        }
    }
}
