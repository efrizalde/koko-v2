//! Rename commit, project moves, hand-off, worktree, confirm, and zoom.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

impl Koko {
    /// Commits the inline rename.
    pub fn shell_rename_commit(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        // An offline commit drops unsent: taking the
        // editor and renaming the row optimistically
        // spent the typed name on a send that never
        // left, and the reconnect list restored the
        // old name over it. The editor stays for a
        // retry; an empty title is a local cancel and
        // still closes.
        if !self.link.is_live()
            && self
                .shell
                .rename
                .as_ref()
                .is_some_and(|rename| !rename.text.trim().is_empty())
        {
            return frames;
        }
        let Some(rename) = self.shell.rename.take() else {
            return frames;
        };
        let title = rename.text.trim().to_string();
        if title.is_empty() {
            return frames;
        }
        match rename.kind {
            "thread" => {
                if let Some(thread) = self.threads.iter_mut().find(|t| t.id == rename.id) {
                    thread.title = title.clone();
                }
                frames.extend(
                    self.link
                        .update_thread(&ThreadsUpdateParams {
                            thread_id: rename.id,
                            title: Some(title),
                            pinned: None,
                            permission_mode: None,
                            keep_out_of_older: None,
                            move_out_of_older: false,
                        })
                        .send,
                );
            }
            _ => {
                if let Some(project) = self.projects.iter_mut().find(|p| p.id == rename.id) {
                    project.name = title.clone();
                }
                frames.extend(self.shell_projects_update(&ProjectsUpdateParams {
                    project_id: rename.id,
                    name: Some(title),
                    space_id: None,
                    coordinator: None,
                }));
            }
        }
        frames
    }

    /// Sends a `projects.update` surface call. Tagged
    /// per project: rename, space move, and coordinator
    /// reset fold the whole project back over the
    /// optimistic row, so an older ask's answer landing
    /// after a newer edit of the same project must drop
    /// instead of restoring the old name/space/overrides
    /// (a different project's ask supersedes nothing).
    pub(crate) fn shell_projects_update(&mut self, params: &ProjectsUpdateParams) -> Vec<String> {
        let value = serde_json::to_value(params).unwrap_or(Json::Null);
        let tag = self.tagged_surface(&format!("projects.update:{}", params.project_id));
        self.link
            .surface_call(&tag, methods::projects::UPDATE, value)
            .send
    }

    /// Moves a project within the sidebar order.
    pub(crate) fn shell_move_project(&mut self, project_id: &str, delta: i64) {
        let mut order = self.shell_project_order();
        let Some(at) = order.iter().position(|id| id == project_id) else {
            return;
        };
        let next = usize_i64(at).saturating_add(delta);
        if next < 0 || usize::try_from(next).unwrap_or(usize::MAX) >= order.len() {
            return;
        }
        order.swap(at, usize::try_from(next).unwrap_or(at));
        self.project_order = order;
        self.shell.persist_dirty = true;
    }

    /// Moves a project to a space (Undo toast when `announce`).
    pub fn shell_move_project_space(
        &mut self,
        store: &Store,
        project_id: &str,
        space_id: Option<String>,
        announce: MoveAnnouncement,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        // An offline move drops unsent: moving the row
        // optimistically and toasting "Moved" (arming
        // its undo) claimed a move the daemon never
        // heard of. Nothing changes until it can send.
        if !self.link.is_live() {
            return frames;
        }
        let previous = self
            .projects
            .iter()
            .find(|project| project.id == project_id)
            .and_then(|project| project.space_id.clone());
        let project_name = self
            .projects
            .iter()
            .find(|project| project.id == project_id)
            .map(|project| project.name.clone())
            .unwrap_or_default();
        let space_name = if announce == MoveAnnouncement::Announce {
            space_id
                .as_deref()
                .and_then(|id| self.shell.spaces.iter().find(|space| space.id == id))
                .map(|space| space.name.clone())
                .unwrap_or_else(|| "the default space".to_string())
        } else {
            String::new()
        };
        if let Some(project) = self.projects.iter_mut().find(|p| p.id == project_id) {
            project.space_id = space_id.clone();
        }
        frames.extend(self.shell_projects_update(&ProjectsUpdateParams {
            project_id: project_id.to_string(),
            name: None,
            space_id,
            coordinator: None,
        }));
        if announce == MoveAnnouncement::Announce {
            self.shell_push_toast(
                store,
                ToastKind::SpaceMove,
                format!("Moved {project_name} to {space_name}"),
                String::new(),
                None,
                ToastAction::UndoSpaceMove {
                    project_id: project_id.to_string(),
                    space_id: previous,
                },
                Some(DEFAULT_TOAST_TTL_MS),
            );
        }
        frames
    }

    /// Removes a project immediately (folder stays).
    pub(crate) fn shell_remove_project(&mut self, project_id: &str) -> Vec<String> {
        // An offline remove drops unsent: dropping the
        // project, its threads, and the selection
        // locally claimed a removal the daemon never
        // heard of, and the reconnect list restored
        // the project over the cleared selection.
        if !self.link.is_live() {
            return Vec::new();
        }
        let frames = self
            .link
            .surface_call(
                "projects.remove",
                methods::projects::REMOVE,
                json!({ "project_id": project_id }),
            )
            .send;
        let selected_in_project = self
            .selected_thread()
            .is_some_and(|thread| thread.project_id == project_id);
        self.projects.retain(|project| project.id != project_id);
        self.threads
            .retain(|thread| thread.project_id != project_id);
        self.project_order.retain(|id| id != project_id);
        if selected_in_project {
            self.selected_id = None;
            self.transcript = None;
        }
        self.shell.persist_dirty = true;
        frames
    }

    /// Stops a child thread by its route.
    pub(crate) fn shell_stop_child(&mut self, child_id: &str, route: StopRoute) -> Vec<String> {
        // An empty/padded id names no child to stop.
        if !crate::is_canonical_id(child_id) {
            return Vec::new();
        }
        match route {
            StopRoute::TasksStop => {
                self.link
                    .surface_call(
                        "tasks.stop",
                        methods::tasks::STOP,
                        json!({ "thread_id": child_id }),
                    )
                    .send
            }
            StopRoute::ThreadsInterrupt => self.link.interrupt(child_id).send,
        }
    }

    /// Opens a thread in a split pane (and as a dock thread tab).
    pub(crate) fn shell_open_in_split(
        &mut self,
        thread_id: &str,
        direction: &'static str,
    ) -> Vec<String> {
        // An empty/padded id names no thread to split open:
        // the pane/tab would be junk before select refuses.
        if !crate::is_canonical_id(thread_id) {
            return Vec::new();
        }
        let current = self.selected_id.clone();
        self.shell.split_dir = direction;
        self.shell.panes = match current {
            Some(current) if current != thread_id => vec![current, thread_id.to_string()],
            _ => vec![thread_id.to_string()],
        };
        self.shell.active_pane = self.shell.panes.len() - 1;
        let title = self
            .shell_thread(thread_id)
            .map(thread_title)
            .unwrap_or_else(|| "Thread".to_string());
        let key = dock_tab_open(
            &mut self.shell.dock.tabs,
            DockTab::new(
                TabKind::Thread,
                title,
                thread_id.to_string(),
                thread_id.to_string(),
            ),
        );
        self.shell.dock.active_tab = key;
        self.shell_select_thread(thread_id)
    }

    /// Splits the current pane (second pane mirrors the thread
    /// until the reader picks another from the sidebar).
    pub(crate) fn shell_split_pane(&mut self, direction: &'static str) -> Vec<String> {
        let Some(current) = self.selected_id.clone() else {
            return Vec::new();
        };
        self.shell.split_dir = direction;
        if self.shell.panes.is_empty() {
            self.shell.panes = vec![current.clone()];
        }
        self.shell.panes.push(current);
        self.shell.active_pane = self.shell.panes.len() - 1;
        Vec::new()
    }

    /// Closes the active split pane.
    pub(crate) fn shell_close_pane(&mut self) -> Vec<String> {
        if self.shell.panes.len() <= 1 {
            return Vec::new();
        }
        let at = self.shell.active_pane.min(self.shell.panes.len() - 1);
        self.shell.panes.remove(at);
        self.shell.active_pane = at.min(self.shell.panes.len() - 1);
        match self.shell.panes.get(self.shell.active_pane).cloned() {
            Some(thread_id) => self.shell_select_thread(&thread_id),
            None => Vec::new(),
        }
    }

    /// Starts a hand-off: seeds a new thread from the source
    /// transcript and selects it when its event lands.
    pub fn shell_start_handoff(
        &mut self,
        store: &Store,
        thread_id: &str,
        target_kind: &str,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        // A hand-off already in flight owns the pending
        // slot: a second start would create a second
        // thread and overwrite the slot, orphaning the
        // first. It settles on its thread event, its
        // failure, or the disconnect unwedge.
        if self.shell.pending_handoff_thread.is_some() {
            return frames;
        }
        let Some(thread) = self.shell_thread(thread_id).cloned() else {
            return frames;
        };
        let available: Vec<&str> = self
            .composer
            .providers
            .iter()
            .filter(|provider| provider.available)
            .map(|provider| provider.kind.as_str())
            .collect();
        if validate_handoff_target(target_kind, &thread.provider.kind, &available).is_err() {
            if let Some(handoff) = &mut self.shell.handoff {
                handoff.error = "That agent is not available in this environment.".to_string();
            }
            return frames;
        }
        let seed = match &self.transcript {
            Some(state) if state.thread_id == thread_id => handoff_seed_for_thread(state),
            _ => {
                // The source transcript is not loaded; open it and
                // let the reader retry once it lands.
                if let Some(handoff) = &mut self.shell.handoff {
                    handoff.error =
                        "Open the thread first so its conversation can be handed off.".to_string();
                }
                return self.shell_select_thread(thread_id);
            }
        };
        let new_thread_id = self.next_id(store);
        let message_id = self.next_id(store);
        let model = self
            .composer
            .providers
            .iter()
            .find(|provider| provider.kind == target_kind)
            .and_then(|provider| koko_core::composer::default_model(provider))
            .map(|model| model.id.clone());
        let params = ThreadsCreateParams {
            pin_account: false,
            project_id: if is_free_chat_project(&thread.project_id) {
                None
            } else {
                Some(thread.project_id.clone())
            },
            provider: ProviderInstance {
                kind: target_kind.to_string(),
                instance: "default".to_string(),
            },
            model,
            effort: None,
            permission_mode: Some(thread.permission_mode),
            use_worktree: None,
            base_branch: None,
            title: None,
            message: Some(UserMessage {
                parts: vec![ContentPart::Text { text: seed }],
            }),
            thread_id: Some(new_thread_id.clone()),
            message_id: Some(message_id),
            members: None,
            base_branches: None,
        };
        frames.extend(self.link.create_thread(&params).send);
        if frames.is_empty() {
            // Offline the create drops unsent: holding
            // the pending slot would block every later
            // start until reconnect and wedge the dialog
            // sending over a thread that was never asked
            // for. Name it, as the unwedge does.
            if let Some(handoff) = &mut self.shell.handoff {
                handoff.sending = false;
                handoff.error = "Connection lost. Try again.".to_string();
            }
            return frames;
        }
        self.shell.pending_handoff_thread = Some(new_thread_id);
        if let Some(handoff) = &mut self.shell.handoff {
            handoff.sending = true;
            handoff.error.clear();
        }
        frames
    }

    /// Opens the worktree cleanup dialog and inspects.
    pub(crate) fn shell_open_worktree(&mut self, thread_id: &str) -> Vec<String> {
        self.shell.worktree = Some(WorktreeUi {
            thread_id: thread_id.to_string(),
            inspection: None,
            error: String::new(),
            busy: true,
            force: false,
            delete_branch: false,
        });
        let tag = format!(
            "worktree.inspect#{}",
            self.next_surface_generation("worktree")
        );
        self.link
            .surface_call(
                &tag,
                "threads.worktree.inspect",
                json!({ "thread_id": thread_id }),
            )
            .send
    }

    /// Confirms the open confirmation dialog.
    pub fn shell_confirm_accept(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        // An offline confirm drops unsent: consuming
        // the dialog (and the optimistic coordinator
        // reset) over it silently did nothing. The
        // dialog stays for a retry or a cancel.
        if !self.link.is_live() {
            return frames;
        }
        match self.shell.confirm.take() {
            Some(Confirm::RemoveChildWorktree { child_id, .. }) => {
                // Tagged per child: the answer upserts the
                // whole thread summary, so a superseded
                // removal's answer must not paint its stale
                // row over the child's newer state (another
                // child's removal supersedes nothing).
                let tag = self.tagged_surface(&format!("delegations.worktree_remove:{child_id}"));
                frames.extend(
                    self.link
                        .surface_call(
                            &tag,
                            "delegations.worktree_remove",
                            json!({ "thread_id": child_id, "force": true }),
                        )
                        .send,
                );
            }
            Some(Confirm::ResetCoordinator { project_id }) => {
                self.shell.coord_overrides.remove(&project_id);
                let tag = self.tagged_surface(&format!("projects.update:{project_id}"));
                frames.extend(
                    self.link
                        .surface_call(
                            &tag,
                            methods::projects::UPDATE,
                            json!({ "project_id": project_id, "coordinator": null }),
                        )
                        .send,
                );
            }
            Some(Confirm::RedoSetup { project_id }) => {
                let running = self
                    .threads
                    .iter()
                    .find(|thread| thread.is_coordinator_of(&project_id))
                    .is_some_and(|thread| {
                        matches!(
                            thread.status,
                            ThreadStatus::Running | ThreadStatus::AwaitingApproval
                        )
                    });
                if running {
                    self.shell.coord_error =
                        "Wait for the Coordinator to finish, then try again.".to_string();
                } else {
                    let tag = self.tagged_surface("coordinator.setup");
                    frames.extend(
                        self.link
                            .surface_call(
                                &tag,
                                methods::coordinator::SETUP,
                                json!({ "project_id": project_id }),
                            )
                            .send,
                    );
                }
            }
            Some(Confirm::MergePr { project_id, number }) => {
                // Tagged per PR number: the fold toasts the
                // merge and drops the cached detail, so a
                // double-confirmed merge toasts once and a
                // different PR's merge supersedes nothing.
                // Untagged, the answer (and its failure)
                // folded nowhere and the merge was silent.
                let tag = self.tagged_surface(&format!("github.pr.action:{number}"));
                frames.extend(
                    self.link
                        .surface_call(
                            &tag,
                            "github.pr.action",
                            json!({
                                "project_id": project_id,
                                "number": number,
                                "action": "merge",
                            }),
                        )
                        .send,
                );
            }
            None => {}
        }
        frames
    }

    /// Steps the interface zoom through the core steps.
    pub fn shell_zoom_step(&mut self, delta: i64) {
        let at = usize_i64(nearest_zoom_index(self.shell.zoom));
        let next = usize::try_from(
            at.saturating_add(delta)
                .clamp(0, usize_i64(ZOOM_STEPS.len()) - 1),
        )
        .unwrap_or(0);
        self.shell_set_zoom(ZOOM_STEPS[next]);
    }

    /// Sets the interface zoom (parent persists + applies).
    pub fn shell_set_zoom(&mut self, zoom: f64) {
        self.shell.zoom = zoom;
        self.shell.zoom_rev += 1;
        self.shell.persist_dirty = true;
        // Keep the settings prefs copy in sync (app.json persistence).
        if (self.settings_page.prefs.ui_zoom - zoom).abs() > f64::EPSILON {
            self.settings_page.prefs.ui_zoom = zoom;
            self.settings_page.dirty.app = true;
        }
    }
}
