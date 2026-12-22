//! Archived dialog, palette, Coordinator draft, and sessions actions.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

impl Koko {
    /// Opens the archived dialog for a project.
    pub fn shell_archived_open(&mut self, project_id: Option<String>) -> Vec<String> {
        self.shell.archived.open = true;
        self.shell.archived.project_id = project_id;
        self.shell.archived.scope_all = self.shell.archived.project_id.is_none();
        self.shell.archived.query.clear();
        self.shell.archived.cursor = None;
        self.shell_archived_fetch()
    }

    /// Fetches archived rows via `threads.search` (archived,
    /// non-child hits; date filter applied client-side).
    pub fn shell_archived_fetch(&mut self) -> Vec<String> {
        self.shell.archived.loading = true;
        self.shell.archived.error.clear();
        let scope_all = self.shell.archived.scope_all;
        let has_changes = self.shell.archived.has_changes;
        let mut params = json!({
            "all_projects": scope_all,
            "include_archived": true,
            "limit": ARCHIVED_PAGE_SIZE,
        });
        if !scope_all && let Some(project_id) = &self.shell.archived.project_id {
            params["project_id"] = json!(project_id);
        }
        let query = self.shell.archived.query.trim();
        if !query.is_empty() {
            params["query"] = json!(query);
        }
        if has_changes {
            params["has_changes"] = json!(true);
        }
        if let Some(cursor) = &self.shell.archived.cursor {
            params["cursor"] = json!(cursor);
        }
        let tag = format!(
            "archived.search#{}",
            self.next_surface_generation("archived.search")
        );
        self.link.surface_call(&tag, "threads.search", params).send
    }

    /// Opens an archived row without un-archiving it.
    pub fn shell_archived_open_thread(&mut self, thread_id: &str) -> Vec<String> {
        // An empty/unknown id names no archived row:
        // opening it would close the dialog and select a
        // ""/unknown thread over the open transcript.
        if thread_id.is_empty()
            || !self
                .shell
                .archived
                .rows
                .iter()
                .any(|row| row.id == thread_id)
        {
            return Vec::new();
        }
        if let Some(hit) = self
            .shell
            .archived
            .rows
            .iter()
            .find(|row| row.id == thread_id)
            .cloned()
        {
            let snapshot = self.shell_thread(thread_id).cloned().or_else(|| {
                serde_json::from_value(json!({
                    "id": hit.id,
                    "project_id": self.shell.archived.project_id.as_deref().unwrap_or_default(),
                    "title": hit.title,
                    "status": "archived",
                    "updated_at": hit.updated_at,
                }))
                .ok()
            });
            if let Some(mut snapshot) = snapshot {
                snapshot.status = ThreadStatus::Archived;
                self.shell.archived_selected = Some(snapshot);
            }
        }
        self.shell.archived.open = false;
        self.shell_select_thread(thread_id)
    }

    /// Opens the command palette.
    pub fn shell_palette_open(&mut self) -> Vec<String> {
        self.shell.palette.open = true;
        self.shell.palette.query.clear();
        self.shell.palette.selected = 0;
        self.shell.palette.hits.clear();
        // A search still in flight from the last open
        // answers a query this open cleared; its hits must
        // not land in the fresh palette.
        self.shell.palette.searching = false;
        self.invalidate_surface("palette.search");
        self.shell_refresh_spaces()
    }

    /// Palette query edit: local rows rebuild instantly; the
    /// archived-inclusive search follows (parent debounces).
    pub fn shell_palette_edit(&mut self, query: String) -> Vec<String> {
        self.shell.palette.query = query;
        self.shell.palette.selected = 0;
        if self.shell.palette.query.trim().is_empty() {
            self.shell.palette.hits.clear();
            self.shell.palette.searching = false;
            return Vec::new();
        }
        self.shell.palette.searching = true;
        let tag = format!(
            "palette.search#{}",
            self.next_surface_generation("palette.search")
        );
        self.link
            .surface_call(
                &tag,
                "threads.search",
                json!({
                    "all_projects": true,
                    "query": self.shell.palette.query.trim(),
                    "include_archived": true,
                    "limit": PALETTE_SEARCH_LIMIT,
                }),
            )
            .send
    }

    /// Current palette rows.
    #[must_use]
    pub fn shell_palette_rows(&self) -> Vec<PaletteRow> {
        palette_rows_build(
            &self.threads,
            &self.projects,
            &self.shell.palette.hits,
            &self.shell.spaces,
            &self.shell.palette.query,
            PaletteContext {
                has_selected_thread: self.selected_id.is_some(),
                has_prev_thread: self.shell.prev_selected_id.is_some(),
                has_space: !self.shell.spaces.is_empty(),
            },
        )
    }

    /// Picks a palette row.
    pub fn shell_palette_pick(&mut self, store: &mut Store, row_id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        // A row naming nothing (unknown command, empty
        // thread/project/space id) keeps the palette open
        // instead of closing it over a pick nobody made.
        let command = row_id.strip_prefix("cmd:").unwrap_or(row_id);
        let known = ["thread:", "project:", "space:"].iter().any(|prefix| {
            row_id
                .strip_prefix(prefix)
                .is_some_and(crate::is_canonical_id)
        }) || matches!(
            command,
            "resume-session"
                | "new-thread"
                | "toggle-dock"
                | "split-right"
                | "close-pane"
                | "go-back"
                | "new-space"
                | "rename-space"
                | "rename-project"
                | "add-secret"
                | "mark-unread"
                | "next-attention"
                | "add-project"
                | "settings"
        );
        if !known {
            return frames;
        }
        self.shell.palette.open = false;
        if let Some(thread_id) = row_id
            .strip_prefix("thread:")
            .filter(|id| crate::is_canonical_id(id))
        {
            let thread_id = thread_id.to_string();
            let archived = self
                .shell
                .palette
                .hits
                .iter()
                .find(|hit| hit.thread.id == thread_id)
                .map(|hit| hit.thread.clone())
                .filter(|thread| thread.status == ThreadStatus::Archived);
            if let Some(snapshot) = archived {
                self.shell.archived_selected = Some(snapshot);
            }
            return self.shell_select_thread(&thread_id);
        }
        if let Some(project_id) = row_id
            .strip_prefix("project:")
            .filter(|id| crate::is_canonical_id(id))
        {
            let project_id = project_id.to_string();
            return self.shell_open_draft(Some(project_id), DraftPurpose::Thread);
        }
        if let Some(space_id) = row_id
            .strip_prefix("space:")
            .filter(|id| crate::is_canonical_id(id))
        {
            self.shell.active_space = Some(space_id.to_string());
            self.shell.persist_dirty = true;
            return frames;
        }
        match command {
            "resume-session" => frames.extend(self.shell_sessions_open(self.composer_project())),
            "new-thread" => {
                frames.extend(self.shell_open_draft(self.composer_project(), DraftPurpose::Thread));
            }
            "toggle-dock" => {
                self.shell.dock.open = !self.shell.dock.open;
                if self.shell.dock.open && self.shell.dock.panels.is_empty() {
                    let panel = self.shell.dock.active_panel;
                    frames.extend(self.shell_dock_choose_panel(panel));
                }
            }
            "split-right" => frames.extend(self.shell_split_pane("right")),
            "close-pane" => frames.extend(self.shell_close_pane()),
            "go-back" => {
                if let Some(previous) = self.shell.prev_selected_id.clone() {
                    frames.extend(self.shell_select_thread(&previous));
                }
            }
            "new-space" => self.shell_new_space_open(String::new(), None),
            "rename-space" => {
                let space = self
                    .shell
                    .active_space
                    .as_ref()
                    .and_then(|id| self.shell.spaces.iter().find(|s| &s.id == id))
                    .or_else(|| self.shell.spaces.first());
                if let Some(space) = space {
                    let rename = (space.id.clone(), space.name.clone());
                    self.shell_new_space_open(String::new(), Some(rename));
                }
            }
            "rename-project" => {
                if let Some(thread) = self.selected_thread().cloned() {
                    let name = self
                        .projects
                        .iter()
                        .find(|project| project.id == thread.project_id)
                        .map(|project| project.name.clone())
                        .unwrap_or_default();
                    self.shell.rename = Some(RenameState {
                        kind: "project",
                        id: thread.project_id,
                        text: name,
                    });
                }
            }
            "add-secret" => self.secret_manual_open(),
            "mark-unread" => {
                if let Some(id) = self.selected_id.clone() {
                    self.shell_mark_unread(&id);
                }
            }
            "next-attention" => frames.extend(self.shell_next_attention()),
            "add-project" => frames.extend(self.shell_add_project_open(store)),
            "settings" => self.settings_open(store, "", ""),
            _ => {}
        }
        frames
    }

    /// `Create coordinator` row / action: selects the existing
    /// coordinator, or opens a coordinator draft.
    pub fn shell_create_coordinator(&mut self, project_id: &str) -> Vec<String> {
        // An empty/padded project id names no project;
        // opening a coordinator draft for it strands the draft.
        if !crate::is_canonical_id(project_id) {
            return Vec::new();
        }
        if let Some(existing) = self
            .threads
            .iter()
            .find(|thread| thread.is_coordinator_of(project_id))
            .map(|thread| thread.id.clone())
        {
            return self.shell_select_thread(&existing);
        }
        self.shell_open_draft(Some(project_id.to_string()), DraftPurpose::Coordinator)
    }

    /// Picks the coordinator draft's project.
    pub fn shell_coordinator_pick_project(&mut self, project_id: &str) -> Vec<String> {
        // An empty/padded project id names no project to pick.
        if !crate::is_canonical_id(project_id) {
            return Vec::new();
        }
        let name = self
            .projects
            .iter()
            .find(|project| project.id == project_id)
            .map(|project| project.name.clone())
            .unwrap_or_default();
        self.shell.draft.pick_project(project_id.to_string(), name);
        self.draft_project_id = Some(project_id.to_string());
        self.on_surface_changed()
    }

    /// Sends from a coordinator draft (parent composer path
    /// calls this instead of the normal send).
    ///
    /// # Errors
    ///
    /// Returns the verbatim refusal copy when the draft cannot
    /// send (no project, image-only, unusable harness).
    pub fn shell_coordinator_send(
        &mut self,
        store: &Store,
        text: &str,
        content: DraftContent,
    ) -> Result<Vec<String>, String> {
        let mut frames = Vec::new();
        self.shell
            .draft
            .validate_send(text, content)
            .map_err(str::to_string)?;
        let project_id = self
            .shell
            .draft
            .project_id
            .clone()
            .ok_or_else(|| "Choose a project for the Coordinator.".to_string())?;
        let target = CoordinatorTarget {
            provider: self.composer.draft_target.provider.clone(),
            model: self.composer.draft_target.model.clone(),
            effort: self.composer.draft_target.effort.clone(),
            permission_mode: Some(self.composer.draft_target.mode),
        };
        let target = validate_target(&target, &self.composer.providers).map_err(str::to_string)?;
        let existing = self
            .threads
            .iter()
            .find(|thread| thread.is_coordinator_of(&project_id))
            .map(|thread| thread.id.clone());
        let thread_id = self.next_id(store);
        let message_id = self.next_id(store);
        let params = build_open_params(
            &project_id,
            &target,
            Some(text),
            Some(&thread_id),
            Some(&message_id),
        );
        match decide_before_send(existing.as_deref(), params) {
            CoordinatorSendDecision::SendNormal { thread_id: winner } => {
                frames.extend(self.shell_select_thread(&winner));
                let message = UserMessage {
                    parts: vec![ContentPart::Text {
                        text: text.to_string(),
                    }],
                };
                frames.extend(self.link.send_message(&winner, &message, &message_id).send);
            }
            CoordinatorSendDecision::Open { params } => {
                self.shell.coord_pending = Some(CoordPending {
                    project_id,
                    optimistic_id: thread_id,
                    message_id,
                    opening_text: text.to_string(),
                });
                let value = serde_json::to_value(&params).unwrap_or(Json::Null);
                // Tagged: a second send replaces the pending
                // slot, and this answer must not consume the
                // newer pending (resending its text to this
                // winner) or select over it.
                let tag = self.tagged_surface("coordinator.open");
                frames.extend(
                    self.link
                        .surface_call(&tag, methods::coordinator::OPEN, value)
                        .send,
                );
            }
            _ => {}
        }
        let key = self.shell.draft.draft_key();
        self.composer.drafts.entry(key).or_default().text.clear();
        self.restore_editor(String::new(), 0);
        self.shell.coord_error.clear();
        Ok(frames)
    }

    /// Switches the selected coordinator's harness (guarded).
    pub fn shell_coordinator_switch(
        &mut self,
        kind: &str,
        model: Option<String>,
        effort: Option<String>,
        mode: Option<PermissionMode>,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        // An empty harness kind names no harness to switch to.
        if kind.is_empty() {
            return frames;
        }
        let Some(thread) = self.selected_thread().cloned() else {
            return frames;
        };
        let Some(project_id) = thread.coordinator_project_id else {
            return frames;
        };
        let running = matches!(
            thread.status,
            ThreadStatus::Running | ThreadStatus::AwaitingApproval
        );
        let background = self
            .activity
            .get(&thread.id)
            .is_some_and(|activity| activity.active_processes > 0 || activity.active_monitors > 0);
        if let Some(block) = harness_switch_block(
            if running {
                TurnActivity::Running
            } else {
                TurnActivity::Idle
            },
            if self.shell.coord_refreshing {
                ContextRefresh::Rotating
            } else {
                ContextRefresh::Idle
            },
            if background {
                BackgroundTasks::Active
            } else {
                BackgroundTasks::Inactive
            },
        ) {
            self.shell.coord_error = block.message().to_string();
            return frames;
        }
        let params = CoordinatorSwitchParams {
            project_id,
            provider: ProviderInstance {
                kind: kind.to_string(),
                instance: "default".to_string(),
            },
            model,
            effort,
            permission_mode: mode,
        };
        let value = serde_json::to_value(&params).unwrap_or(Json::Null);
        let tag = self.tagged_surface("coordinator.switch");
        frames.extend(
            self.link
                .surface_call(&tag, methods::coordinator::SWITCH_HARNESS, value)
                .send,
        );
        frames
    }

    /// Refreshes the selected coordinator's context.
    pub fn shell_coordinator_refresh(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(thread) = self.selected_thread().cloned() else {
            return frames;
        };
        let Some(project_id) = thread.coordinator_project_id else {
            return frames;
        };
        let running = matches!(
            thread.status,
            ThreadStatus::Running | ThreadStatus::AwaitingApproval
        );
        if !refresh_context_available(
            if running {
                TurnActivity::Running
            } else {
                TurnActivity::Idle
            },
            if self.shell.coord_refreshing {
                ContextRefresh::Rotating
            } else {
                ContextRefresh::Idle
            },
        ) {
            return frames;
        }
        self.shell.coord_refreshing = true;
        let tag = format!(
            "coordinator.refresh#{}",
            self.next_surface_generation("coordinator.refresh")
        );
        frames.extend(
            self.link
                .surface_call(
                    &tag,
                    methods::coordinator::REFRESH_CONTEXT,
                    json!({ "project_id": project_id }),
                )
                .send,
        );
        frames
    }

    /// Applies one coordinator project-pane override write.
    pub fn shell_coordinator_override(
        &mut self,
        project_id: &str,
        field: &str,
        value: &str,
    ) -> Vec<String> {
        // An empty project, unknown field/role, or bogus
        // value names no override: it used to clear the
        // chosen override (unknown reads as None) and still
        // send a real projects.update. Only rotation/role
        // have a clear value ("default", role also "").
        if !crate::is_canonical_id(project_id) {
            return Vec::new();
        }
        let role = field
            .strip_prefix("role:")
            .and_then(|role_id| match role_id {
                "research" => Some(CoordinatorRole::Research),
                "implementation" => Some(CoordinatorRole::Implementation),
                "review" => Some(CoordinatorRole::Review),
                "design" => Some(CoordinatorRole::Design),
                "test" => Some(CoordinatorRole::Test),
                _ => None,
            });
        let valid = match field {
            "autonomy" => matches!(value, "act" | "propose-large" | "propose-all"),
            "workspace" => matches!(value, "worktree" | "checkout"),
            "rotation" => matches!(value, "default" | "off") || value.parse::<u64>().is_ok(),
            "push" => matches!(value, "on" | "off"),
            _ => {
                role.is_some()
                    && (value.is_empty()
                        || value == "default"
                        // A bare kind (no model) is a real
                        // value, but a padded/blank one names
                        // no harness: it used to slip past the
                        // colon check and ride as a junk kind.
                        || match value.split_once(':') {
                            None => {
                                crate::is_canonical_id(value)
                                    && !value.chars().any(char::is_whitespace)
                            }
                            Some((kind, model)) => {
                                crate::is_canonical_id(kind)
                                    && crate::is_canonical_id(model)
                                    && !kind.chars().any(char::is_whitespace)
                                    && !model.chars().any(char::is_whitespace)
                            }
                        })
            }
        };
        if !valid {
            return Vec::new();
        }
        let overrides = self
            .shell
            .coord_overrides
            .entry(project_id.to_string())
            .or_default();
        match field {
            "autonomy" => {
                overrides.lead_autonomy = match value {
                    "act" => Some(CoordinatorAutonomy::Act),
                    "propose-large" => Some(CoordinatorAutonomy::ProposeLarge),
                    _ => Some(CoordinatorAutonomy::ProposeAll),
                };
            }
            "workspace" => {
                overrides.lead_workspace = match value {
                    "worktree" => Some(CoordinatorWorkspace::Worktree),
                    _ => Some(CoordinatorWorkspace::Shared),
                };
            }
            "rotation" => {
                overrides.rotation_budget_tokens = match value {
                    "default" => None,
                    "off" => Some(0),
                    other => other.parse::<u64>().ok(),
                };
            }
            "push" => {
                overrides.lead_push_without_asking = Some(value == "on");
            }
            _ => {
                if let Some(role) = role {
                    let next = if value.is_empty() || value == "default" {
                        None
                    } else {
                        let mut parts = value.splitn(2, ':');
                        let kind = parts.next().unwrap_or_default().to_string();
                        let model = parts.next().map(str::to_string);
                        Some(RoleDefault {
                            provider: Some(ProviderInstance {
                                kind,
                                instance: "default".to_string(),
                            }),
                            model,
                            effort: None,
                        })
                    };
                    *overrides = overrides.with_role(role, next);
                }
            }
        }
        let params = overrides.to_update_params(project_id);
        self.shell_projects_update(&params)
    }

    /// Opens the resume-sessions dialog.
    pub fn shell_sessions_open(&mut self, project_id: Option<String>) -> Vec<String> {
        // Reopening abandons a resume still in flight: its
        // answer must not close this dialog or select the
        // session picked in the one since left.
        self.invalidate_surface("sessions.resume");
        self.shell.sessions.open = true;
        self.shell.sessions.scoped = project_id.is_some();
        self.shell.sessions.project = project_id;
        self.shell.sessions.agent = None;
        self.shell.sessions.dialog = SessionsDialog {
            scoped: self.shell.sessions.scoped,
            ..SessionsDialog::default()
        };
        self.shell.sessions.error.clear();
        self.shell_sessions_fetch()
    }

    /// Fetches sessions per provider kind and merges.
    pub fn shell_sessions_fetch(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        let queries = scope_queries(
            &self.shell.sessions.scope(),
            &self.composer.providers,
            &self.shell.sessions.dialog.query,
            None,
        );
        self.shell.sessions.partial.clear();
        self.shell.sessions.errors.clear();
        self.shell.sessions.outstanding = queries.len();
        self.shell.sessions.dialog.load = SessionsLoadState::Loading;
        // One generation for the whole fetch: answers from
        // a superseded fetch must not decrement this one's
        // outstanding count or finish it early.
        let generation = self.next_surface_generation("sessions.list");
        if queries.is_empty() {
            self.shell.sessions.all.clear();
            self.shell.sessions.page_to(0);
            return frames;
        }
        for query in queries {
            let mut params = json!({ "provider": query.provider });
            if let Some(text) = &query.query {
                params["query"] = json!(text);
            }
            if let Some(project_id) = &query.project_id {
                params["project_id"] = json!(project_id);
            }
            frames.extend(
                self.link
                    .surface_call(
                        &format!("sessions.list:{}#{generation}", query.provider),
                        methods::sessions::LIST,
                        params,
                    )
                    .send,
            );
        }
        frames
    }

    /// Resumes (or opens) the selected session.
    pub fn shell_sessions_resume(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(session) = self.shell.sessions.dialog.selected_session().cloned() else {
            return frames;
        };
        match resume_decision(&session, self.shell.sessions.project.as_deref()) {
            koko_core::sessions::ResumeDecision::OpenThread { thread_id } => {
                self.shell.sessions.open = false;
                frames.extend(self.shell_select_thread(&thread_id));
            }
            koko_core::sessions::ResumeDecision::Resume {
                provider,
                session_id,
                project_id,
            } => {
                // A second resume while the first is in
                // flight would resume the session twice;
                // the dialog stays live until its answer
                // folds. An offline resume drops unsent
                // and holds no guard.
                if self.shell.sessions.dialog.opening {
                    return frames;
                }
                self.shell.sessions.dialog.opening = self.link.is_live();
                self.shell.sessions.error.clear();
                let mut params = json!({ "provider": provider, "session_id": session_id });
                if let Some(project_id) = project_id {
                    params["project_id"] = json!(project_id);
                }
                let tag = self.tagged_surface("sessions.resume");
                frames.extend(
                    self.link
                        .surface_call(&tag, methods::sessions::RESUME, params)
                        .send,
                );
            }
        }
        frames
    }
}
