//! Local commands, spaces, machine row, add-project, and fork actions.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

impl Koko {
    /// Called after a transcript page lands: completes a
    /// pending find jump (loading further pages as needed).
    pub fn shell_on_transcript_page(&mut self) -> Vec<String> {
        if self.shell.find.pending_jump {
            return self.shell_find_jump();
        }
        Vec::new()
    }

    /// Routes a core local-command action to shell handlers.
    pub fn shell_run_local_command(&mut self, store: &mut Store, cmd: LocalCommand) -> Vec<String> {
        let mut frames = Vec::new();
        let thread_id = self.selected_id.clone();
        match cmd.surface_action() {
            LocalCommandAction::OpenSessionsDialog => {
                frames.extend(self.shell_sessions_open(self.composer_project()));
            }
            LocalCommandAction::CompactContext => {
                if let Some(id) = thread_id {
                    frames.extend(self.link.compact(&id).send);
                }
            }
            LocalCommandAction::ClearSession => {
                if let Some(id) = thread_id {
                    frames.extend(self.link.session_clear(&id).send);
                }
            }
            LocalCommandAction::NewDraft => {
                frames.extend(self.shell_open_draft(self.composer_project(), DraftPurpose::Thread));
            }
            LocalCommandAction::ReleaseAgent => {
                if let Some(id) = thread_id {
                    self.shell.pending_release = true;
                    frames.extend(
                        self.link
                            .surface_call(
                                "threads.release",
                                methods::threads::RELEASE,
                                json!({ "thread_id": id }),
                            )
                            .send,
                    );
                }
            }
            LocalCommandAction::StopTurn => {
                if let Some(id) = thread_id {
                    frames.extend(self.link.interrupt(&id).send);
                }
            }
            LocalCommandAction::OpenDock(panel) => {
                frames.extend(self.shell_dock_choose_panel(ShellPanel::from_core(panel)));
            }
            LocalCommandAction::AttachFiles => {
                self.composer.attach_rev += 1;
            }
            LocalCommandAction::CreateTerminal => {
                frames.extend(self.shell_terminal_create());
            }
            LocalCommandAction::CreatePullRequest => {
                if let Some(id) = thread_id {
                    frames.extend(
                        self.link
                            .surface_call(
                                "github.pr.create",
                                methods::github::PR_CREATE,
                                json!({ "thread_id": id }),
                            )
                            .send,
                    );
                }
            }
            LocalCommandAction::ArchiveThread => {
                if let Some(id) = thread_id {
                    frames.extend(self.shell_archive_thread(store, &id));
                }
            }
            LocalCommandAction::OpenSettings => {
                self.settings_open(store, "", "");
            }
            LocalCommandAction::OpenUsage => {
                frames.extend(self.shell_usage_open());
            }
        }
        frames
    }

    /// Refreshes the spaces list.
    pub fn shell_refresh_spaces(&mut self) -> Vec<String> {
        self.link
            .surface_call("spaces.list", methods::spaces::LIST, json!({}))
            .send
    }

    /// Opens the space name entry (create or rename).
    pub fn shell_new_space_open(&mut self, project_id: String, rename: Option<(String, String)>) {
        self.shell.new_space = Some(NewSpaceUi {
            project_id,
            name: rename
                .as_ref()
                .map(|(_, name)| name.clone())
                .unwrap_or_default(),
            sending: false,
            rename_space_id: rename.map(|(id, _)| id),
        });
    }

    /// Commits the new-space entry: creates the space, then
    /// moves the project into it; a rename updates in place.
    pub fn shell_new_space_commit(&mut self) -> Vec<String> {
        let Some(entry) = &mut self.shell.new_space else {
            return Vec::new();
        };
        let name = entry.name.trim().to_string();
        if name.is_empty() {
            return Vec::new();
        }
        entry.sending = true;
        if let Some(space_id) = entry.rename_space_id.clone() {
            return self
                .link
                .surface_call(
                    "spaces.update",
                    "spaces.update",
                    json!({ "space_id": space_id, "name": name }),
                )
                .send;
        }
        self.link
            .surface_call(
                "spaces.create",
                methods::spaces::CREATE,
                json!({ "name": name }),
            )
            .send
    }

    /// On-connect shell fetches (spaces + machines).
    pub fn shell_on_connected(&mut self) -> Vec<String> {
        let mut frames = self.shell_refresh_spaces();
        frames.extend(
            self.link
                .surface_call("network.status", methods::network::STATUS, json!({}))
                .send,
        );
        frames
    }

    /// Machine row press: filter menu on several machines,
    /// Settings → Machines on one.
    pub fn shell_machine_row_press(&mut self, store: &mut Store) -> Vec<String> {
        match machine_row(&self.shell_machine_input()) {
            MachineRowModel::SettingsShortcut { .. } => {
                self.settings_open(store, "machines", "machines");
                Vec::new()
            }
            MachineRowModel::FilterMenu { .. } => {
                self.shell.menu = Some(OpenMenu::Machine);
                Vec::new()
            }
        }
    }

    /// Opens the add-project browser (onboarding owns the picker).
    pub fn shell_add_project_open(&mut self, store: &mut Store) -> Vec<String> {
        self.open_add_project(
            store,
            crate::onboarding_ui::AddProjectPurpose::Shell,
            crate::onboarding_ui::AddProjectMode::Single,
        );
        Vec::new()
    }

    /// Browses a folder in the add-project dialog.
    pub fn shell_add_project_browse(&mut self, path: Option<String>) -> Vec<String> {
        self.shell.add_project.loading = true;
        let params = match path {
            Some(path) => json!({ "path": path }),
            None => json!({}),
        };
        self.link
            .surface_call("projects.browse", methods::projects::BROWSE, params)
            .send
    }

    /// Adds the browsed folder as a project.
    pub fn shell_add_project_add(&mut self) -> Vec<String> {
        let path = self.shell.add_project.path.clone();
        if path.is_empty() {
            return Vec::new();
        }
        self.shell.add_project.loading = true;
        let params = ProjectsAddParams {
            path,
            name: None,
            space_id: self.shell.active_space.clone(),
        };
        let value = serde_json::to_value(&params).unwrap_or(Json::Null);
        self.link
            .surface_call("projects.add", methods::projects::ADD, value)
            .send
    }

    /// Opens the fork/move sheet for a thread.
    pub(crate) fn shell_open_fork(&mut self, mode: &'static str, thread_id: &str) {
        let kind = self
            .shell_thread(thread_id)
            .map(|thread| thread.provider.kind.clone())
            .unwrap_or_else(|| "claude-code".to_string());
        self.shell.fork = Some(ForkUi {
            mode,
            thread_id: thread_id.to_string(),
            machine_id: None,
            provider_kind: kind,
            note: String::new(),
            note_loading: false,
            push_origin: false,
            provision: false,
            sending: false,
            error: String::new(),
        });
    }

    /// Picks a fork/move target machine (fetches the note).
    pub fn shell_fork_pick_machine(&mut self, machine_id: &str) -> Vec<String> {
        let Some(fork) = &mut self.shell.fork else {
            return Vec::new();
        };
        fork.machine_id = Some(machine_id.to_string());
        fork.note_loading = true;
        let thread_id = fork.thread_id.clone();
        self.link
            .surface_call(
                "fork.note",
                "threads.fork_note",
                json!({ "thread_id": thread_id, "machine_id": machine_id }),
            )
            .send
    }

    /// Confirms the fork/move sheet.
    pub fn shell_fork_confirm(&mut self) -> Vec<String> {
        let Some(fork) = &mut self.shell.fork else {
            return Vec::new();
        };
        let Some(machine_id) = fork.machine_id.clone() else {
            return Vec::new();
        };
        fork.sending = true;
        fork.error.clear();
        let method = if fork.mode == "move" {
            "threads.move_to_machine"
        } else {
            "threads.fork_to_machine"
        };
        let params = json!({
            "thread_id": fork.thread_id,
            "machine_id": machine_id,
            "provider": { "kind": fork.provider_kind, "instance": "default" },
            "note": fork.note,
            "push_origin": fork.push_origin,
            "provision": fork.provision,
        });
        self.link.surface_call("fork.confirm", method, params).send
    }
}
