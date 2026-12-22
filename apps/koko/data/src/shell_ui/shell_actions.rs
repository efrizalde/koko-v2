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
                    let tag = self.tagged_surface("threads.release");
                    frames.extend(
                        self.link
                            .surface_call(
                                &tag,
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
                    let tag = self.tagged_surface("github.pr.create");
                    frames.extend(
                        self.link
                            .surface_call(
                                &tag,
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
        let tag = self.tagged_surface("spaces.list");
        self.link
            .surface_call(&tag, methods::spaces::LIST, json!({}))
            .send
    }

    /// Opens the space name entry (create or rename).
    pub fn shell_new_space_open(&mut self, project_id: String, rename: Option<(String, String)>) {
        // Opening an entry abandons the previous entry's
        // ask: its answer must not take this entry (moving
        // its project into the old space) or clear it.
        self.invalidate_surface("spaces.create");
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
        // A second commit while the first is in flight
        // would create a twin space whose answer then
        // takes (or clears) whatever entry is current.
        if name.is_empty() || entry.sending {
            return Vec::new();
        }
        entry.sending = true;
        let rename_space_id = entry.rename_space_id.clone();
        let frames = if let Some(space_id) = rename_space_id {
            let tag = self.tagged_surface("spaces.update");
            self.link
                .surface_call(
                    &tag,
                    "spaces.update",
                    json!({ "space_id": space_id, "name": name }),
                )
                .send
        } else {
            let tag = self.tagged_surface("spaces.create");
            self.link
                .surface_call(&tag, methods::spaces::CREATE, json!({ "name": name }))
                .send
        };
        if frames.is_empty() {
            // Offline the create/rename drops unsent and
            // no answer would ever clear `sending`: the
            // entry wedged until a reconnect cycle. Hold
            // the guard only while its own call flies.
            if let Some(entry) = &mut self.shell.new_space {
                entry.sending = false;
            }
        }
        frames
    }

    /// On-connect shell fetches (spaces + machines).
    pub fn shell_on_connected(&mut self) -> Vec<String> {
        let mut frames = self.shell_refresh_spaces();
        let tag = self.tagged_surface("network.status");
        frames.extend(
            self.link
                .surface_call(&tag, methods::network::STATUS, json!({}))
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

    /// Opens the fork/move sheet for a thread.
    pub(crate) fn shell_open_fork(&mut self, mode: &'static str, thread_id: &str) {
        // An empty id names no thread to fork or move.
        if thread_id.is_empty() {
            return;
        }
        // A fresh sheet abandons the previous sheet's note
        // fetch and confirm: neither answer may paint into
        // or close this sheet.
        self.invalidate_surface("fork.note");
        self.invalidate_surface("fork.confirm");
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
        // An empty/padded machine id names no target;
        // picking it would fetch a bogus note and arm
        // confirm to move the thread to that machine.
        if !crate::is_canonical_id(machine_id) {
            return Vec::new();
        }
        let Some(fork) = &mut self.shell.fork else {
            return Vec::new();
        };
        fork.machine_id = Some(machine_id.to_string());
        // Offline the note fetch drops unsent and no
        // answer would ever clear the loading flag;
        // the pick itself is local and still stands.
        fork.note_loading = self.link.is_live();
        let thread_id = fork.thread_id.clone();
        let tag = format!("fork.note#{}", self.next_surface_generation("fork.note"));
        self.link
            .surface_call(
                &tag,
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
        // A second confirm while the first is in flight
        // would fork/move the thread twice on the target
        // machine; the sheet stays live until its answer
        // folds, so the guard lives here, not only in
        // the disabled button. An offline confirm drops
        // unsent and holds no guard.
        if fork.machine_id.is_none() || fork.sending {
            return Vec::new();
        }
        fork.sending = self.link.is_live();
        fork.error.clear();
        let method = if fork.mode == "move" {
            "threads.move_to_machine"
        } else {
            "threads.fork_to_machine"
        };
        let params = json!({
            "thread_id": fork.thread_id,
            "machine_id": fork.machine_id,
            "provider": { "kind": fork.provider_kind, "instance": "default" },
            "note": fork.note,
            "push_origin": fork.push_origin,
            "provision": fork.provision,
        });
        let tag = self.tagged_surface("fork.confirm");
        self.link.surface_call(&tag, method, params).send
    }
}
