//! Onboarding gate/detection/scan entry points and the
//! onboarding, welcome and add-project view builders.
//! Split from `onboarding_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

impl Koko {
    /// Re-evaluates the onboarding gate from shell facts.
    pub fn onboarding_refresh_gate(&mut self, store: &mut Store) {
        let project_count = self
            .projects
            .iter()
            .filter(|project| !is_free_chat_project(&project.id))
            .count();
        let inputs = OnboardingGateInputs {
            lists_loaded: self.lists_loaded,
            connected: self.link.is_live(),
            completed: self.settings_page.prefs.onboarding_completed,
            forced: self.onboarding.forced,
            latched_open: self.onboarding.flow.is_some_and(|flow| flow.latched),
            project_count,
            thread_count: self.threads.len(),
            thread_open: self.selected_id.is_some(),
        };
        match onboarding_gate(inputs) {
            OnboardingGate::Show => {
                if self.onboarding.flow.is_none() {
                    let scene = self
                        .onboarding
                        .forced_scene
                        .unwrap_or(OnboardingScene::Hero);
                    self.onboarding.flow = Some(OnboardingFlow::open(scene));
                    self.onboarding.prefs.theme = self.settings_page.prefs.theme;
                    self.onboarding.prefs.permission_mode =
                        self.settings_page.doc().default_permission_mode;
                    self.onboarding_detect(store);
                    self.onboarding_start_scan(store);
                    self.announce();
                }
            }
            OnboardingGate::WriteReturningMarker => {
                self.settings_mark_onboarding_completed();
            }
            OnboardingGate::Hide => {}
        }
    }

    /// Fetches providers + accounts for the tiles.
    pub fn onboarding_detect(&mut self, store: &mut Store) {
        self.surface_call_tagged(
            store,
            "onboarding.providers",
            methods::providers::LIST,
            json!({}),
        );
        self.surface_call_tagged(
            store,
            "onboarding.accounts",
            methods::providers::ACCOUNTS_LIST,
            json!({ "refresh": true }),
        );
    }

    /// Starts the past-work scan (once per flow run).
    pub fn onboarding_start_scan(&mut self, store: &mut Store) {
        if !matches!(self.onboarding.projects.scan, ScanState::Idle) {
            return;
        }
        if !self.link.is_live() {
            self.onboarding.projects.scan = ScanState::Failed(SCAN_NO_CLIENT_ERROR.to_string());
            return;
        }
        self.onboarding.projects.scan = ScanState::Scanning;
        self.surface_call_tagged(
            store,
            "onboarding.scan",
            "sessions.scan_projects",
            json!({}),
        );
    }

    /// Onboarding resource/mutation router (parent calls from `answer`).
    pub fn onboarding_answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        match source {
            "onboardingState" => {
                if !self.settings_page.prefs_loaded {
                    return Ok(Answer::Later(self.settings_prefs_request()));
                }
                self.onboarding_refresh_gate(store);
                Ok(Answer::Now(self.onboarding_state_view().to_value()))
            }
            "onboardingTiles" => Ok(Answer::Now(Value::list(
                self.onboarding_tiles_view()
                    .iter()
                    .map(AgentTileView::to_value)
                    .collect(),
            ))),
            "onboardingProjects" => Ok(Answer::Now(Value::list(
                self.onboarding_projects_view()
                    .iter()
                    .map(ProjectCandidateView::to_value)
                    .collect(),
            ))),
            "onboardingChips" => Ok(Answer::Now(Value::list(
                self.onboarding
                    .chips
                    .iter()
                    .map(HarnessChipView::to_value)
                    .collect(),
            ))),
            "onboardingPrefs" => Ok(Answer::Now(self.onboarding_prefs_view().to_value())),
            "onboardingSkipped" => Ok(Answer::Now(Value::list(
                self.onboarding
                    .skipped
                    .iter()
                    .map(SkippedGroupView::to_value)
                    .collect(),
            ))),
            "welcomeState" => {
                if !self.settings_page.prefs_loaded {
                    return Ok(Answer::Later(self.settings_prefs_request()));
                }
                self.onboarding_refresh_gate(store);
                Ok(Answer::Now(self.welcome_view(store).to_value()))
            }
            "addProjectState" => Ok(Answer::Now(self.add_project_view().to_value())),
            "onboardingToasts" => Ok(Answer::Now(Value::list(
                self.onboarding
                    .toasts
                    .iter()
                    .map(SettingsToast::to_value)
                    .collect(),
            ))),
            _ => self.onboarding_mutation(store, source, args),
        }
    }

    /// The overlay state view.
    #[must_use]
    pub fn onboarding_state_view(&self) -> OnboardingStateView {
        let flow = self.onboarding.flow;
        let scene = flow.map_or(OnboardingScene::Hero, |flow| flow.scene);
        let tiles = self
            .onboarding
            .tiles(&self.settings_page.doc().disabled_providers);
        let default_kind = default_agent_kind(&tiles, self.onboarding.picked_agent.as_deref());
        let (headline, subline) = match scene {
            OnboardingScene::Hero => (HERO_HEADLINE.to_string(), HERO_SUBLINE.to_string()),
            OnboardingScene::Agents => (
                koko_core::onboarding::AGENTS_HEADING.to_string(),
                String::new(),
            ),
            OnboardingScene::Projects => (
                koko_core::onboarding::PROJECTS_HEADING.to_string(),
                self.projects_lede(),
            ),
            OnboardingScene::Prefs => (PREFS_HEADING.to_string(), PREFS_SUBLINE.to_string()),
        };
        let projects = &self.onboarding.projects;
        let (empty_title, empty_body) = self.projects_empty_copy();
        let skipped_total: usize = self.onboarding.skipped.iter().map(|g| g.chats.len()).sum();
        let hidden_count = projects.candidates.iter().filter(|c| c.hidden).count();
        OnboardingStateView {
            visible: self.onboarding.visible(),
            scene: match scene {
                OnboardingScene::Hero => "hero",
                OnboardingScene::Agents => "agents",
                OnboardingScene::Projects => "projects",
                OnboardingScene::Prefs => "prefs",
            }
            .to_string(),
            progress_label: scene.progress_label().unwrap_or_default(),
            progress_index: scene.progress_index().map_or(-1.0, |index| index as f64),
            headline,
            subline,
            cta_label: HERO_CTA.to_string(),
            secondary_label: HERO_SECONDARY.to_string(),
            hint: HERO_HINT.to_string(),
            host: self.machine_name.clone(),
            status_line: agents_status_line(&tiles, &self.machine_name, default_kind.as_deref()),
            can_continue: agents_can_continue(&tiles),
            continue_label: agents_continue_label(&tiles),
            primary_label: projects.primary_label(),
            mode: match projects.mode {
                ImportMode::Latest50 => "latest50",
                ImportMode::AllChats => "all",
                ImportMode::DontImport => "none",
            }
            .to_string(),
            mode_caption: import_caption(projects.mode).to_string(),
            total_label: projects.total_label(),
            import_progress: projects.import_progress_line().unwrap_or_default(),
            empty_title,
            empty_body,
            skipped_line: if skipped_total > 0 {
                format!(
                    "{skipped_total} {} skipped.",
                    if skipped_total == 1 {
                        "chat was"
                    } else {
                        "chats were"
                    }
                )
            } else {
                String::new()
            },
            skipped_open: self.onboarding.skipped_open,
            announcer: self.onboarding.announcer.clone(),
            terminal_open: self.onboarding.terminal.is_some(),
            terminal_title: self
                .onboarding
                .terminal
                .as_ref()
                .map_or_else(String::new, |sheet| sheet.title.clone()),
            terminal_command: self
                .onboarding
                .terminal
                .as_ref()
                .map_or_else(String::new, |sheet| sheet.command.clone()),
            terminal_footer: if self.onboarding.terminal.is_some() {
                "Close and check".to_string()
            } else {
                String::new()
            },
            scan_state: match &projects.scan {
                ScanState::Idle => "idle",
                ScanState::Scanning => "scanning",
                ScanState::Done => "done",
                ScanState::Failed(_) => "failed",
            }
            .to_string(),
            hidden_note: if hidden_count > 0 {
                format!(
                    "{hidden_count} {} whose {} no longer {} hidden.",
                    if hidden_count == 1 {
                        "project"
                    } else {
                        "projects"
                    },
                    if hidden_count == 1 {
                        "folder"
                    } else {
                        "folders"
                    },
                    if hidden_count == 1 {
                        "exists is"
                    } else {
                        "exist are"
                    }
                )
            } else {
                String::new()
            },
        }
    }

    pub(crate) fn projects_lede(&self) -> String {
        match &self.onboarding.projects.scan {
            ScanState::Scanning | ScanState::Idle => {
                "Looking through your agents\u{2019} chat history\u{2026}".to_string()
            }
            ScanState::Done => {
                // u64 sum: corrupt per-candidate counts must
                // not overflow the lede total.
                let chats: u64 = self
                    .onboarding
                    .projects
                    .candidates
                    .iter()
                    .map(|candidate| u64::from(candidate.session_count))
                    .sum();
                let agents = self
                    .onboarding
                    .chips
                    .iter()
                    .filter(|chip| chip.sessions > 0)
                    .count();
                format!(
                    "Found {chats} {} across {agents} {}. Pick the projects to bring in.",
                    if chats == 1 { "chat" } else { "chats" },
                    if agents == 1 { "agent" } else { "agents" }
                )
            }
            ScanState::Failed(_) => String::new(),
        }
    }

    pub(crate) fn projects_empty_copy(&self) -> (String, String) {
        let projects = &self.onboarding.projects;
        match &projects.scan {
            ScanState::Done if projects.visible_candidates().is_empty() => (
                "No past chats found".to_string(),
                format!(
                    "Your agents have no chat history on {} yet. Choose a folder to work in, or start a free chat.",
                    self.machine_name
                ),
            ),
            ScanState::Failed(problem) => (
                "Couldn\u{2019}t read your chat history".to_string(),
                if problem.is_empty() {
                    "Scan again, or choose a folder to work in.".to_string()
                } else {
                    format!("{problem} Or choose a folder to work in.")
                },
            ),
            _ => (String::new(), String::new()),
        }
    }

    /// Tile views with popovers.
    #[must_use]
    pub fn onboarding_tiles_view(&self) -> Vec<AgentTileView> {
        let tiles = self
            .onboarding
            .tiles(&self.settings_page.doc().disabled_providers);
        let default_kind = default_agent_kind(&tiles, self.onboarding.picked_agent.as_deref());
        tiles
            .iter()
            .map(|tile| {
                let is_default = default_kind.as_deref() == Some(tile.kind.as_str());
                let (lead, body, actions) = tile_popover(
                    tile,
                    if is_default {
                        AgentDefault::Default
                    } else {
                        AgentDefault::Other
                    },
                );
                AgentTileView {
                    kind: tile.kind.clone(),
                    label: tile.label.clone(),
                    state: tile_state_word(tile.state).to_string(),
                    state_label: tile.state.label().to_string(),
                    selected: is_default,
                    popover_lead: lead,
                    popover_body: body,
                    actions,
                }
            })
            .collect()
    }

    /// Candidate views (suggested first, then the rest).
    #[must_use]
    pub fn onboarding_projects_view(&self) -> Vec<ProjectCandidateView> {
        let projects = &self.onboarding.projects;
        let mut candidates: Vec<&ProjectCandidate> = projects.visible_candidates();
        candidates.sort_by_key(|candidate| !candidate.suggested);
        candidates
            .iter()
            .map(|candidate| {
                let extra = self
                    .onboarding
                    .candidate_extra
                    .get(&candidate.id)
                    .cloned()
                    .unwrap_or_default();
                let chats = candidate.chats_to_import(projects.mode);
                ProjectCandidateView {
                    id: candidate.id.clone(),
                    name: candidate.name.clone(),
                    path: candidate.path.clone(),
                    providers: extra
                        .providers
                        .iter()
                        .map(|kind| koko_core::composer::provider_label(kind))
                        .collect::<Vec<_>>()
                        .join(", "),
                    session_count: candidate.session_count,
                    imported_count: candidate.imported_count,
                    recent_count: extra.recent_count,
                    last_activity: extra.last_activity,
                    suggested: candidate.suggested,
                    checked: candidate.checked,
                    hidden: candidate.hidden,
                    import_line: import_line(candidate.import_state),
                    chats_label: if projects.mode == ImportMode::DontImport {
                        "Projects only".to_string()
                    } else {
                        format!("{chats} {}", if chats == 1 { "chat" } else { "chats" })
                    },
                }
            })
            .collect()
    }

    /// The preferences scene view.
    #[must_use]
    pub fn onboarding_prefs_view(&self) -> PrefsView {
        let prefs = self.onboarding.prefs;
        let dark = self
            .settings_page
            .prefs
            .theme
            .is_dark(if self.settings_page.system_dark {
                SystemTheme::Dark
            } else {
                SystemTheme::Light
            });
        let material = if dark {
            self.settings_page.prefs.dark_material
        } else {
            self.settings_page.prefs.light_material
        };
        let summary = format!(
            "Sidebar {}% \u{b7} Content {}% \u{b7} Elements {} \u{b7} Blur {}",
            material.sidebar_opacity,
            material.content_opacity,
            material
                .surface_opacity
                .map_or_else(|| "Default".to_string(), |value| format!("{value}%")),
            material
                .blur
                .map_or_else(|| "Auto".to_string(), |value| format!("{value}%"))
        );
        PrefsView {
            theme: theme_wire(prefs.theme).to_string(),
            window: window_wire(prefs.window).to_string(),
            window_offered: self.settings_page.platform
                != koko_core::settings_model::MaterialPlatform::None,
            window_caption: window_caption(prefs.window).to_string(),
            permission_mode: prefs.permission_mode.as_str().to_string(),
            warning: prefs_permission_warning(prefs.permission_mode)
                .unwrap_or_default()
                .to_string(),
            adjust_open: self.onboarding.prefs_adjust_open,
            summary,
            sidebar_opacity: f64::from(material.sidebar_opacity),
            content_opacity: f64::from(material.content_opacity),
            surface_opacity: f64::from(material.surface_opacity.unwrap_or(55)),
            surface_is_default: material.surface_opacity.is_none(),
            blur: f64::from(material.blur.unwrap_or(0)),
            blur_is_auto: material.blur.is_none(),
        }
    }

    /// The Welcome view.
    #[must_use]
    pub fn welcome_view(&self, store: &Store) -> WelcomeView {
        let project_count = self
            .projects
            .iter()
            .filter(|project| !is_free_chat_project(&project.id))
            .count();
        let failed = self.failure.is_some() || self.fatal;
        let done_or_open =
            self.settings_page.prefs.onboarding_completed || self.onboarding.visible();
        let state = welcome_state(WelcomeInputs {
            lists: if self.lists_loaded {
                ListsState::Loaded
            } else if failed {
                ListsState::Failed
            } else {
                ListsState::Loading
            },
            project_count,
            thread_count: self.threads.len(),
            thread: if self.selected_id.is_some() {
                ThreadPresence::Open
            } else {
                ThreadPresence::Closed
            },
            onboarding: if done_or_open {
                WelcomeOnboarding::DoneOrOpen
            } else {
                WelcomeOnboarding::Pending
            },
        });
        let connecting_for = crate::host::monotonic_ms(store) - self.attempt_started_ms;
        match state {
            "connecting" => WelcomeView {
                state: state.to_string(),
                title: format!("Connecting to {}", self.machine_name),
                body: String::new(),
                env_name: self.machine_name.clone(),
                // The zero stamp means no attempt yet; the
                // unix clock must not fire the spinner.
                show_spinner: self.attempt_started_ms > 0.0 && connecting_for >= 400.0,
                show_add_project: false,
            },
            "unavailable" => WelcomeView {
                state: state.to_string(),
                title: "This environment is unavailable. Reconnect or choose another machine."
                    .to_string(),
                body: String::new(),
                env_name: self.machine_name.clone(),
                show_spinner: false,
                show_add_project: false,
            },
            "empty" => WelcomeView {
                state: state.to_string(),
                title: "Add a project to begin".to_string(),
                body: "Koko runs coding agents inside your repositories. Pick a folder and start a thread.".to_string(),
                env_name: self.machine_name.clone(),
                show_spinner: false,
                show_add_project: true,
            },
            _ => WelcomeView {
                state: "none".to_string(),
                ..WelcomeView::default()
            },
        }
    }

    /// The add-project picker view.
    #[must_use]
    pub fn add_project_view(&self) -> AddProjectView {
        let state = &self.onboarding.add_project;
        let known: Vec<String> = self
            .m8
            .projects
            .iter()
            .map(|project| project.path.clone())
            .collect();
        let scan = state.scan.as_ref().filter(|_| state.step_scan);
        AddProjectView {
            open: state.open,
            title: if state.step_scan {
                "Choose group members".to_string()
            } else if state.group {
                "Choose the group folder".to_string()
            } else {
                "Add project".to_string()
            },
            description: if state.step_scan {
                format!(
                    "Repositories under {} become the group members.",
                    state.scan_requested
                )
            } else {
                format!("Choose a folder on {}.", self.machine_name)
            },
            path: state.path.clone(),
            parent: state.parent.clone(),
            loading: state.loading || state.scan_loading,
            problem: state.problem.clone(),
            has_more: state.has_more,
            primary_label: if state.step_scan {
                "Create group project".to_string()
            } else if state.group {
                "Scan this folder".to_string()
            } else {
                "Add this folder".to_string()
            },
            can_add: state.open
                && !state.loading
                && !state.scan_loading
                && if state.step_scan {
                    scan.is_some_and(|scan| {
                        picker_can_create_group(scan, &state.scan_selected, &known)
                    })
                } else {
                    !state.path.is_empty()
                },
            entries: state
                .entries
                .iter()
                .map(|entry| BrowseEntryView {
                    icon: self.row_icon(&entry.name, RowEntry::Folder),
                    ..entry.clone()
                })
                .collect(),
            group: state.group,
            scan_step: state.step_scan,
            scan_note: scan
                .map(|scan| picker_scan_note(scan, &state.scan_selected, &known))
                .unwrap_or_default(),
            scan_rows: scan
                .map(|scan| {
                    picker_scan_rows(
                        scan,
                        &state.scan_selected,
                        self.settings_panel.icons.selected(),
                    )
                })
                .unwrap_or_default(),
            can_group: state.purpose == AddProjectPurpose::Shell,
        }
    }
}
