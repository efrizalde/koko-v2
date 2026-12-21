//! Surface failures, dock rows, and dock content actions.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

impl Koko {
    /// Toasts a terminal failure: the terminal pane has
    /// no error field of its own in the contract, so the
    /// toast (plus the resync/restore each arm does) is
    /// the honest surface.
    fn shell_terminal_failed_toast(&mut self, store: &Store, title: &str, body: String) {
        self.shell_push_toast(
            store,
            ToastKind::Notice,
            title.to_string(),
            body,
            self.selected_id.clone(),
            ToastAction::None,
            Some(DEFAULT_TOAST_TTL_MS),
        );
    }

    /// Folds a surface-call failure for shell tags.
    pub fn shell_on_surface_failed(
        &mut self,
        store: &Store,
        tag: &str,
        message: &str,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        // A stale failure must not clear the newer ask's
        // loading state or paint its error over it.
        let Some(base) = self.surface_tag_current(tag) else {
            return frames;
        };
        // Per-slot tags fold under their base name, as in
        // the success fold.
        let archive_thread = base.strip_prefix("threads.archive:").map(str::to_string);
        // A subscribe tags its terminal, for the same
        // per-slot reason; an input tags its send
        // sequence and folds under its base name (the
        // stashed line is keyed by the full tag).
        let subscribe_terminal = base
            .strip_prefix("terminals.subscribe:")
            .map(str::to_string);
        let tag = if base.starts_with("terminals.input:") {
            "terminals.input"
        } else if subscribe_terminal.is_some() {
            "terminals.subscribe"
        } else if base.starts_with("delegations.worktree_remove:") {
            "delegations.worktree_remove"
        } else if base.starts_with("github.pr.action:") {
            "github.pr.action"
        } else if base.starts_with("projects.update:") {
            "projects.update"
        } else if archive_thread.is_some() {
            "threads.archive"
        } else if base.starts_with("threads.unarchive:") {
            "threads.unarchive"
        } else {
            base.as_str()
        };
        match tag {
            "archived.search" => {
                self.shell.archived.loading = false;
                self.shell.archived.error = message.to_string();
            }
            "palette.search" => {
                self.shell.palette.searching = false;
            }
            "coordinator.open" => {
                self.shell.coord_pending = None;
                self.shell.coord_error = message.to_string();
            }
            "coordinator.switch" | "coordinator.setup" => {
                self.shell.coord_error = message.to_string();
            }
            "coordinator.refresh" => {
                self.shell.coord_refreshing = false;
                self.shell.coord_error = message.to_string();
            }
            "sessions.resume" => {
                self.shell.sessions.dialog.opening = false;
                self.shell.sessions.error = message.to_string();
            }
            "worktree.inspect" | "worktree.remove" => {
                if let Some(worktree) = &mut self.shell.worktree {
                    worktree.busy = false;
                    worktree.error = message.to_string();
                }
            }
            "spaces.create" | "spaces.update" => {
                if let Some(entry) = &mut self.shell.new_space {
                    entry.sending = false;
                }
            }
            "usage.summary" | "usage.limits" => {
                self.shell.usage.loading = false;
                self.shell.usage.error = message.to_string();
            }
            "tasks.list" => {
                self.shell.tasks_loading = false;
                // The cached tasks stay; without a word
                // the panel reads them as current. A
                // fetch for a thread since left (no newer
                // fetch issued) surfaces nothing, as its
                // success fold paints nothing.
                if !self.shell.tasks_thread.is_empty()
                    && self
                        .selected_id
                        .as_deref()
                        .is_none_or(|selected| !crate::same_id(selected, &self.shell.tasks_thread))
                {
                    return frames;
                }
                self.shell_push_toast(
                    store,
                    ToastKind::Notice,
                    "Unable to load tasks".to_string(),
                    message.to_string(),
                    self.selected_id.clone(),
                    ToastAction::None,
                    Some(DEFAULT_TOAST_TTL_MS),
                );
            }
            // No error field of their own: the cache
            // stays (spaces/machines may be stale, but
            // they are not invented) and the toast is
            // the surface, as for terminals.list. A
            // refused first spaces list also leaves
            // `spaces_loaded` false, so spaces stay
            // hidden rather than reading empty.
            "spaces.list" => {
                self.shell_push_toast(
                    store,
                    ToastKind::Notice,
                    "Unable to load spaces".to_string(),
                    message.to_string(),
                    self.selected_id.clone(),
                    ToastAction::None,
                    Some(DEFAULT_TOAST_TTL_MS),
                );
            }
            "network.status" => {
                self.shell_push_toast(
                    store,
                    ToastKind::Notice,
                    "Unable to load machines".to_string(),
                    message.to_string(),
                    self.selected_id.clone(),
                    ToastAction::None,
                    Some(DEFAULT_TOAST_TTL_MS),
                );
            }
            "explorer.search" => {
                self.shell.explorer_loading = false;
                // The cached files stay; without a word
                // the panel reads them as this query's
                // answer (or an empty project on first
                // load).
                self.shell_push_toast(
                    store,
                    ToastKind::Notice,
                    "Unable to load files".to_string(),
                    message.to_string(),
                    self.selected_id.clone(),
                    ToastAction::None,
                    Some(DEFAULT_TOAST_TTL_MS),
                );
            }
            "dock.gitstatus" => {
                self.shell.changes.status_error = message.to_string();
            }
            "dock.diff" => {
                self.shell.changes.loading = false;
                self.shell.changes.loaded = true;
                if message.contains("no checkpoints") {
                    // A thread with no checkpoints has no diff
                    // yet: the panel's empty state, not an error.
                    self.shell.changes.files.clear();
                    self.shell.changes.diff_error.clear();
                } else {
                    self.shell.changes.diff_error = message.to_string();
                }
            }
            "dock.checkpoints" => {
                if self.shell.changes.scope == ChangesScope::Turn {
                    self.shell.changes.loading = false;
                    self.shell.changes.loaded = true;
                    self.shell.changes.diff_error = message.to_string();
                }
            }
            "dock.gitlog" => {
                // No commit list (older daemon, empty repo):
                // the Commit scope settles on its empty state.
                self.shell.changes.commits.clear();
                self.shell.changes.commit.clear();
                if self.shell.changes.scope == ChangesScope::Commit {
                    self.shell.changes.loading = false;
                    self.shell.changes.loaded = true;
                }
            }
            "dock.patch" => {
                self.shell.changes.patch_state = "failed";
                self.shell.changes.patch_text.clear();
            }
            "dock.commit" => {
                self.shell.changes.commit_busy = false;
                self.shell.changes.status_error = format!("Unable to commit: {message}");
            }
            "github.pr.create" => {
                if self.shell.changes.pr_busy {
                    self.shell.changes.pr_busy = false;
                    self.shell.changes.status_error =
                        format!("Unable to open pull request: {message}");
                }
            }
            "github.pr.action" => {
                self.shell.changes.status_error =
                    format!("Unable to merge pull request: {message}");
            }
            "delegations.worktree_remove" => {
                self.shell.changes.status_error = format!("Unable to remove worktree: {message}");
            }
            // Optimistic mutations whose failure folded
            // nowhere left the local row gone/stopped/closed
            // while the daemon kept it: resync from the
            // daemon instead of trusting the optimistic edit.
            "projects.remove" => {
                frames.extend(self.link.refresh_projects().send);
            }
            // The optimistic rename/space move/coordinator
            // reset folded nowhere on failure (the per-
            // project tag matched no arm): the row kept the
            // edit the daemon refused. Resync the list.
            "projects.update" => {
                frames.extend(self.link.refresh_projects().send);
            }
            // Archiving removed the row (and painted the
            // archived bar) optimistically; a failure left
            // both though the daemon kept the thread live.
            // Drop that thread's bar and resync the list
            // (which also recomputes the archived counts).
            "threads.archive" => {
                if let Some(thread_id) = &archive_thread
                    && self
                        .shell
                        .archived_selected
                        .as_ref()
                        .is_some_and(|thread| crate::same_id(&thread.id, thread_id))
                {
                    self.shell.archived_selected = None;
                }
                frames.extend(self.link.refresh_threads(None).send);
            }
            // The bar/row stayed (they clear on success);
            // say why the undo did not land instead of
            // leaving the press looking ignored.
            "threads.unarchive" => {
                self.shell.archived.error = message.to_string();
            }
            "tasks.stop" => {
                frames.extend(self.shell_tasks_fetch());
            }
            "terminals.close" => {
                self.shell_terminal_failed_toast(
                    store,
                    "Unable to close terminal",
                    message.to_string(),
                );
                frames.extend(self.shell_terminals_list());
            }
            // A refused create registered nothing locally
            // (the terminal only enters the list on the
            // success fold), so there is no phantom to
            // drop; say so and resync, in case the daemon
            // created it before refusing the answer.
            "terminals.create" => {
                self.shell_terminal_failed_toast(
                    store,
                    "Unable to create terminal",
                    message.to_string(),
                );
                frames.extend(self.shell_terminals_list());
            }
            // The cached list stays (it may be stale, but
            // it is not invented); the failure itself
            // surfaces instead of reading as "no terminal
            // yet".
            "terminals.list" => {
                self.shell_terminal_failed_toast(
                    store,
                    "Unable to load terminals",
                    message.to_string(),
                );
            }
            // The input box cleared at send time: restore
            // the refused line when nothing new was typed
            // over it, and name it in the toast when the
            // box now holds newer typing (or the terminal
            // closed meanwhile), so the command is never
            // lost silently.
            "terminals.input" => {
                let pending = self.shell.terminal_pending_inputs.remove(&base);
                let mut body = message.to_string();
                if let Some((terminal_id, line)) = pending {
                    let restored = self
                        .shell
                        .terminals
                        .iter_mut()
                        .find(|terminal| crate::same_id(&terminal.id, &terminal_id))
                        .is_some_and(|terminal| {
                            if terminal.input.is_empty() {
                                terminal.input = line.clone();
                                true
                            } else {
                                false
                            }
                        });
                    if !restored && !line.is_empty() {
                        body = format!("{message} Unsent: {line}");
                    }
                }
                self.shell_terminal_failed_toast(store, "Terminal input not sent", body);
            }
            // The tab is open but no output will arrive:
            // mark the terminal's own buffer (the pane
            // would otherwise read as a dead shell) and
            // toast. A terminal closed since the ask
            // needs neither. The flag clears so the next
            // list re-asks instead of trusting the tab.
            "terminals.subscribe" => {
                if let Some(terminal_id) = &subscribe_terminal
                    && let Some(terminal) = self
                        .shell
                        .terminals
                        .iter_mut()
                        .find(|terminal| crate::same_id(&terminal.id, terminal_id))
                {
                    terminal.subscribed = false;
                    let lead = if terminal.partial.is_empty() {
                        ""
                    } else {
                        "\n"
                    };
                    let notice =
                        format!("{lead}[koko] Unable to subscribe to terminal output: {message}\n");
                    terminal_append(&mut terminal.lines, &mut terminal.partial, &notice);
                    self.shell_terminal_failed_toast(
                        store,
                        "Unable to subscribe to terminal",
                        message.to_string(),
                    );
                }
            }
            "threads.release" => {
                self.shell.pending_release = false;
            }
            "fork.note" => {
                if let Some(fork) = &mut self.shell.fork {
                    fork.note_loading = false;
                }
            }
            "fork.confirm" => {
                if let Some(fork) = &mut self.shell.fork {
                    fork.sending = false;
                    fork.error = message.to_string();
                }
            }
            _ => {
                if let Some(provider) = tag.strip_prefix("sessions.list:") {
                    self.shell
                        .sessions
                        .errors
                        .push(format!("{}: {message}", provider_label(provider)));
                    self.shell.sessions.outstanding =
                        self.shell.sessions.outstanding.saturating_sub(1);
                    if self.shell.sessions.outstanding == 0 {
                        self.shell_sessions_finish();
                    }
                }
            }
        }
        frames
    }

    /// Dock content rows for the active panel.
    #[must_use]
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub fn shell_dock_rows(&self) -> Vec<DockRow> {
        let mut rows: Vec<DockRow> = Vec::new();
        if self.shell.dock.panels.is_empty() {
            return rows;
        }
        let Some(selected) = self.selected_id.clone() else {
            return rows;
        };
        match self.shell.dock.active_panel {
            ShellPanel::Agents => {
                for child in self
                    .threads
                    .iter()
                    .filter(|thread| thread.parent_thread_id.as_deref() == Some(&selected))
                {
                    let working = matches!(
                        child.status,
                        ThreadStatus::Running | ThreadStatus::AwaitingApproval
                    );
                    let badge = self
                        .activity
                        .get(&child.id)
                        .and_then(|activity| activity.pending_request.clone())
                        .unwrap_or_else(|| {
                            if working {
                                "Working".to_string()
                            } else {
                                "Done".to_string()
                            }
                        });
                    rows.push(DockRow {
                        id: child.id.clone(),
                        test_id: format!("dock-agent-{}", child.id),
                        title: thread_title(child),
                        detail: provider_label(&child.provider.kind),
                        badge,
                        kind: "agent",
                        depth: 0,
                        action: "open".to_string(),
                        value: String::new(),
                    });
                    if working {
                        rows.push(DockRow {
                            id: format!("stop:{}", child.id),
                            test_id: format!("dock-agent-stop-{}", child.id),
                            title: "Stop".to_string(),
                            detail: String::new(),
                            badge: String::new(),
                            kind: "agent-action",
                            depth: 1,
                            action: "stop".to_string(),
                            value: child.id.clone(),
                        });
                    }
                    if child.worktree.is_some() {
                        rows.push(DockRow {
                            id: format!("worktree:{}", child.id),
                            test_id: format!("dock-agent-worktree-{}", child.id),
                            title: "Remove worktree".to_string(),
                            detail: Self::shell_worktree_branch(child).unwrap_or_default(),
                            badge: String::new(),
                            kind: "agent-action",
                            depth: 1,
                            action: "remove-worktree".to_string(),
                            value: child.id.clone(),
                        });
                    }
                }
            }
            ShellPanel::Activity | ShellPanel::Tasks => {
                if let Some(activity) = self.activity.get(&selected) {
                    rows.push(DockRow {
                        id: "activity-summary".to_string(),
                        test_id: "dock-activity-summary".to_string(),
                        title: format!(
                            "{} agents \u{b7} {} processes \u{b7} {} monitors",
                            activity.active_agents,
                            activity.active_processes,
                            activity.active_monitors
                        ),
                        detail: activity.state.clone().unwrap_or_default(),
                        badge: String::new(),
                        kind: "summary",
                        depth: 0,
                        action: String::new(),
                        value: String::new(),
                    });
                }
                for task in &self.shell.tasks {
                    rows.push(DockRow {
                        id: task.id.clone(),
                        test_id: format!("dock-task-{}", task.id),
                        title: if task.title.is_empty() {
                            task.id.clone()
                        } else {
                            task.title.clone()
                        },
                        detail: task.kind.clone(),
                        badge: task.status.clone(),
                        kind: "task",
                        depth: 0,
                        action: "open".to_string(),
                        value: String::new(),
                    });
                }
            }
            ShellPanel::Changes => {
                let changes = &self.shell.changes;
                match changes.scope {
                    ChangesScope::Turn => {
                        for (index, entry) in changes.checkpoints.iter().enumerate() {
                            rows.push(DockRow {
                                id: entry.turn_id.clone(),
                                test_id: format!("changes-turn-{}", entry.turn_id),
                                title: format!("Turn {}", index + 1),
                                detail: entry.created_at.clone(),
                                badge: String::new(),
                                kind: "turn",
                                depth: 0,
                                action: "pick-turn".to_string(),
                                value: entry.turn_id.clone(),
                            });
                        }
                    }
                    ChangesScope::Commit => {
                        for entry in &changes.commits {
                            rows.push(DockRow {
                                id: entry.hash.clone(),
                                test_id: format!("changes-commit-{}", hash7(&entry.hash)),
                                title: format!("{} {}", hash7(&entry.hash), entry.subject),
                                detail: format!("{} \u{b7} {}", entry.author, entry.date),
                                badge: String::new(),
                                kind: "commit",
                                depth: 0,
                                action: "pick-commit".to_string(),
                                value: entry.hash.clone(),
                            });
                        }
                    }
                    _ => {}
                }
                for file in &changes.files {
                    rows.push(DockRow {
                        id: file.path.clone(),
                        test_id: format!("dock-change-{}", file.path),
                        title: file.path.clone(),
                        detail: format!("+{} \u{2212}{}", file.additions, file.deletions),
                        badge: file.status.clone(),
                        kind: "file",
                        depth: 0,
                        action: "file".to_string(),
                        value: file.path.clone(),
                    });
                }
            }
            ShellPanel::Explorer => {
                for path in &self.shell.explorer_files {
                    rows.push(DockRow {
                        id: path.clone(),
                        test_id: format!("dock-file-{path}"),
                        title: path.clone(),
                        detail: String::new(),
                        badge: String::new(),
                        kind: "file",
                        depth: 0,
                        action: "open".to_string(),
                        value: String::new(),
                    });
                }
            }
            ShellPanel::Artifacts => {
                if let Some(state) = &self.transcript {
                    for block in &state.blocks {
                        let (kind, title) = match block {
                            Block::Visual { visual, .. } => {
                                ("visual", format!("Visual {}", visual.id))
                            }
                            Block::Image { id, .. } => ("image", format!("Image {id}")),
                            _ => continue,
                        };
                        rows.push(DockRow {
                            id: block.id(),
                            test_id: format!("dock-artifact-{}", block.id()),
                            title,
                            detail: kind.to_string(),
                            badge: String::new(),
                            kind: "artifact",
                            depth: 0,
                            action: "open".to_string(),
                            value: kind.to_string(),
                        });
                    }
                }
            }
            ShellPanel::Map => {
                for project in &self.projects {
                    rows.push(DockRow {
                        id: project.id.clone(),
                        test_id: format!("dock-map-project-{}", project.id),
                        title: project.name.clone(),
                        detail: project.path.clone(),
                        badge: String::new(),
                        kind: "project",
                        depth: 0,
                        action: "open".to_string(),
                        value: String::new(),
                    });
                    for thread in self
                        .threads
                        .iter()
                        .filter(|thread| thread.project_id == project.id && !thread.is_child())
                    {
                        rows.push(DockRow {
                            id: thread.id.clone(),
                            test_id: format!("dock-map-thread-{}", thread.id),
                            title: thread_title(thread),
                            detail: provider_label(&thread.provider.kind),
                            badge: String::new(),
                            kind: "thread",
                            depth: 1,
                            action: "open".to_string(),
                            value: String::new(),
                        });
                        for child in self.threads.iter().filter(|candidate| {
                            candidate.parent_thread_id.as_deref() == Some(thread.id.as_str())
                        }) {
                            rows.push(DockRow {
                                id: child.id.clone(),
                                test_id: format!("dock-map-thread-{}", child.id),
                                title: thread_title(child),
                                detail: provider_label(&child.provider.kind),
                                badge: String::new(),
                                kind: "thread",
                                depth: 2,
                                action: "open".to_string(),
                                value: String::new(),
                            });
                        }
                    }
                }
            }
            ShellPanel::Notes => rows.extend(self.shell_dock_note_rows(&selected)),
            ShellPanel::Project => {
                rows.extend(self.shell_project_panel_rows());
            }
        }
        rows
    }

    /// Notes dock rows: the selected thread's notes, its
    /// project's (and Coordinator project's) notes, and global
    /// notes, pinned first then most recently updated. Other
    /// projects'/threads' notes, unknown-scope notes, and
    /// soft-deleted notes stay out; the Notes page lists all.
    /// With nothing in scope, an unanswered `notes.list` reads
    /// as one inert loading row and a failed one as an error
    /// row; only a loaded-empty list returns no rows, which is
    /// the contract's "No notes for this thread yet." copy.
    pub(crate) fn shell_dock_note_rows(&self, selected: &str) -> Vec<DockRow> {
        use koko_protocol::projects::NoteScope;
        let thread = self.shell_thread(selected);
        let mut project_ids: Vec<&str> = Vec::new();
        if let Some(thread) = thread {
            if !thread.project_id.is_empty() {
                project_ids.push(&thread.project_id);
            }
            if let Some(coordinator) = thread.coordinator_project_id.as_deref()
                && !coordinator.is_empty()
                && !project_ids.contains(&coordinator)
            {
                project_ids.push(coordinator);
            }
        }
        let mut notes =
            koko_core::projects::notes_in_scope(&self.m8.notes, NoteScope::Global, None);
        for project_id in &project_ids {
            notes.extend(koko_core::projects::notes_in_scope(
                &self.m8.notes,
                NoteScope::Project,
                Some(project_id),
            ));
        }
        notes.extend(
            koko_core::projects::notes_in_scope(&self.m8.notes, NoteScope::Thread, None)
                .into_iter()
                .filter(|note| note.thread_id.as_deref() == Some(selected)),
        );
        koko_core::projects::sort_notes(&mut notes, koko_core::projects::DeletedNotes::Exclude);
        if notes.is_empty() {
            // Status rows, settings-style: inert (no action),
            // so a press dispatches nothing.
            let status = |id: &str, test_id: &str, title: &str, detail: String| DockRow {
                id: id.to_string(),
                test_id: test_id.to_string(),
                title: title.to_string(),
                detail,
                badge: String::new(),
                kind: "status",
                depth: 0,
                action: String::new(),
                value: String::new(),
            };
            if !self.m8.notes_error.is_empty() {
                return vec![status(
                    "notes-error",
                    "dock-notes-error",
                    "Couldn't load notes.",
                    self.m8.notes_error.clone(),
                )];
            }
            if !self.m8.notes_loaded {
                return vec![status(
                    "notes-loading",
                    "dock-notes-loading",
                    "Loading notes\u{2026}",
                    String::new(),
                )];
            }
            return Vec::new();
        }
        notes
            .into_iter()
            .map(|note| {
                let scope = match note.scope {
                    NoteScope::Global => "Global".to_string(),
                    NoteScope::Thread => "This thread".to_string(),
                    NoteScope::Project => {
                        let name = note
                            .project_id
                            .as_deref()
                            .map(|id| project_name_of(&self.projects, id))
                            .unwrap_or_default();
                        let label = if note.project_role
                            == Some(koko_protocol::projects::ProjectNoteRole::Brief)
                        {
                            "Project brief"
                        } else {
                            "Project"
                        };
                        if name.is_empty() {
                            label.to_string()
                        } else {
                            format!("{label} \u{b7} {name}")
                        }
                    }
                    NoteScope::Unknown => String::new(),
                };
                let preview = note.preview.trim();
                let detail = if preview.is_empty() {
                    scope
                } else if scope.is_empty() {
                    preview.to_string()
                } else {
                    format!("{scope} \u{b7} {preview}")
                };
                let checklist = koko_core::projects::checklist_label(note);
                DockRow {
                    id: note.id.clone(),
                    test_id: format!("dock-note-{}", note.id),
                    title: if note.title.trim().is_empty() {
                        "Untitled note".to_string()
                    } else {
                        note.title.clone()
                    },
                    detail,
                    badge: if !checklist.is_empty() {
                        checklist
                    } else if note.pinned {
                        "Pinned".to_string()
                    } else {
                        String::new()
                    },
                    kind: "note",
                    depth: 0,
                    action: "open".to_string(),
                    value: String::new(),
                }
            })
            .collect()
    }

    /// Opens a loaded note in the Notes-page editor (the only
    /// note editor surface) and fetches its body. An id naming
    /// no live note opens nothing.
    pub(crate) fn shell_open_note_editor(&mut self, store: &mut Store, id: &str) {
        let Some(note) = self
            .m8
            .notes
            .iter()
            .find(|note| note.id == id && note.deleted_at.is_none())
        else {
            return;
        };
        let (title, revision) = (note.title.clone(), note.revision);
        self.invalidate_m8_editor_asks();
        self.m8_browse = None;
        self.m8_scan = None;
        self.m8_scan_selected.clear();
        self.replace_m8_editor(crate::M8Editor {
            kind: "note".to_string(),
            id: id.to_string(),
            title,
            revision,
            loading: true,
            time: "09:00".to_string(),
            ..crate::M8Editor::default()
        });
        self.shell.rail_page = "notes".to_string();
        let req = crate::projects::notes_get(id);
        self.send_m8(store, req);
    }

    /// Coordinator project-pane rows (Project dock panel).
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub(crate) fn shell_project_panel_rows(&self) -> Vec<DockRow> {
        let mut rows = Vec::new();
        let Some(thread) = self.selected_thread() else {
            return rows;
        };
        let Some(project_id) = thread.coordinator_project_id.clone() else {
            return rows;
        };
        let project_name = project_name_of(&self.projects, &project_id);
        let overrides = self.shell.coord_overrides.get(&project_id);
        let defaults = koko_core::coordinator::CoordinatorDefaults::default();
        let effective = effective_settings(&defaults, overrides);
        let setting =
            |id: &str, test_id: &str, title: &str, detail: &str, value: String| -> DockRow {
                DockRow {
                    id: id.to_string(),
                    test_id: test_id.to_string(),
                    title: title.to_string(),
                    detail: detail.to_string(),
                    badge: String::new(),
                    kind: "setting",
                    depth: 0,
                    action: "set".to_string(),
                    value,
                }
            };
        let brief_id = koko_core::projects::notes_in_scope(
            &self.m8.notes,
            koko_protocol::projects::NoteScope::Project,
            Some(&project_id),
        )
        .into_iter()
        .find(|note| note.project_role == Some(koko_protocol::projects::ProjectNoteRole::Brief))
        .map(|note| note.id.clone());
        rows.push(DockRow {
            id: "brief".to_string(),
            test_id: "dock-project-brief".to_string(),
            title: format!("{project_name} brief"),
            detail: if brief_id.is_some() {
                "Saved in the project notes.".to_string()
            } else if !self.m8.notes_error.is_empty() {
                "Couldn't load notes.".to_string()
            } else if !self.m8.notes_loaded {
                // No brief in the cache proves nothing until
                // the first list answer folds.
                "Loading notes\u{2026}".to_string()
            } else {
                "No brief saved yet.".to_string()
            },
            badge: String::new(),
            kind: "note",
            depth: 0,
            action: if brief_id.is_some() {
                "open".to_string()
            } else {
                String::new()
            },
            value: brief_id.unwrap_or_default(),
        });
        rows.push(setting(
            "autonomy",
            "dock-project-autonomy",
            "Autonomy",
            "How much the Coordinator does without asking.",
            match effective.lead_autonomy {
                CoordinatorAutonomy::Act => "act".to_string(),
                CoordinatorAutonomy::ProposeLarge => "propose-large".to_string(),
                CoordinatorAutonomy::ProposeAll => "propose-all".to_string(),
            },
        ));
        rows.push(setting(
            "workspace",
            "dock-project-workspace",
            "Workspace",
            "Where the Coordinator's agents work.",
            match effective.lead_workspace {
                CoordinatorWorkspace::Worktree => "worktree".to_string(),
                CoordinatorWorkspace::Shared => "checkout".to_string(),
            },
        ));
        rows.push(setting(
            "rotation",
            "dock-project-rotation-budget",
            "Context rotation",
            "Start a fresh context past this many tokens.",
            match overrides.and_then(|overrides| overrides.rotation_budget_tokens) {
                None => "default".to_string(),
                Some(0) => "off".to_string(),
                Some(tokens) => tokens.to_string(),
            },
        ));
        rows.push(setting(
            "push",
            "dock-project-push",
            "Push without asking",
            "Let the Coordinator push finished work.",
            if effective.lead_push_without_asking {
                "on".to_string()
            } else {
                "off".to_string()
            },
        ));
        for role in [
            CoordinatorRole::Research,
            CoordinatorRole::Implementation,
            CoordinatorRole::Review,
            CoordinatorRole::Design,
            CoordinatorRole::Test,
        ] {
            let chip = role_chip(role, &defaults, overrides, &self.composer.providers);
            let (label, value) = match chip {
                koko_core::coordinator::RoleChip::Set { label } => (label, "set".to_string()),
                koko_core::coordinator::RoleChip::Inherited { label } => {
                    (label, "default".to_string())
                }
                koko_core::coordinator::RoleChip::Coordinator { label } => {
                    (label, "default".to_string())
                }
            };
            rows.push(setting(
                &format!("role:{}", role.wire()),
                &format!("dock-project-role-{}", role.wire()),
                role.label(),
                &label,
                value,
            ));
        }
        rows.push(DockRow {
            id: "redo-setup".to_string(),
            test_id: "dock-project-redo".to_string(),
            title: "Redo setup".to_string(),
            detail: "Answer the setup questions again.".to_string(),
            badge: String::new(),
            kind: "action",
            depth: 0,
            action: "redo".to_string(),
            value: String::new(),
        });
        rows.push(DockRow {
            id: "reset".to_string(),
            test_id: "dock-project-reset".to_string(),
            title: "Reset settings".to_string(),
            detail: "Back to the Coordinator defaults.".to_string(),
            badge: String::new(),
            kind: "action",
            depth: 0,
            action: "reset".to_string(),
            value: String::new(),
        });
        rows
    }

    /// Dispatches a dock content-row action.
    pub fn shell_dock_content_action(
        &mut self,
        store: &mut Store,
        row_id: &str,
        action: &str,
        value: &str,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        // An empty row/value names nothing to open, stop, or
        // remove; an artifact kind other than image/visual
        // names no tab kind (it used to open a Visual tab).
        match (self.shell.dock.active_panel, action) {
            (ShellPanel::Agents, "open") if !row_id.is_empty() => {
                frames.extend(self.shell_select_thread(row_id));
            }
            (ShellPanel::Agents, "stop") if crate::is_canonical_id(value) => {
                let route = self
                    .shell_thread(value)
                    .map(|child| {
                        if child.delegation.is_some() {
                            StopRoute::ThreadsInterrupt
                        } else {
                            StopRoute::TasksStop
                        }
                    })
                    .unwrap_or(StopRoute::ThreadsInterrupt);
                frames.extend(self.shell_stop_child(value, route));
            }
            (ShellPanel::Agents, "remove-worktree") if crate::is_canonical_id(value) => {
                let title = self
                    .shell_thread(value)
                    .map(thread_title)
                    .unwrap_or_else(|| "This agent".to_string());
                self.shell.confirm = Some(Confirm::RemoveChildWorktree {
                    child_id: value.to_string(),
                    title,
                });
            }
            (ShellPanel::Changes, "review") if !row_id.is_empty() => {
                frames.extend(self.shell_dock_open_tab(
                    TabKind::Diff,
                    row_id.to_string(),
                    row_id.to_string(),
                ));
            }
            (ShellPanel::Changes, "pick-turn") => {
                frames.extend(self.shell_changes_pick_turn(value));
            }
            (ShellPanel::Changes, "pick-commit") => {
                frames.extend(self.shell_changes_pick_commit(value));
            }
            (ShellPanel::Changes, "file") => {
                frames.extend(self.shell_changes_file(value));
            }
            (ShellPanel::Explorer, "open") if !row_id.is_empty() => {
                frames.extend(self.shell_dock_open_tab(
                    TabKind::File,
                    row_id.to_string(),
                    row_id.to_string(),
                ));
            }
            (ShellPanel::Artifacts, "open")
                if !row_id.is_empty() && matches!(value, "image" | "visual") =>
            {
                let kind = if value == "image" {
                    TabKind::Image
                } else {
                    TabKind::Visual
                };
                frames.extend(self.shell_dock_open_tab(
                    kind,
                    row_id.to_string(),
                    row_id.to_string(),
                ));
            }
            (ShellPanel::Map, "open") if !row_id.is_empty() => {
                if self.projects.iter().any(|project| project.id == row_id) {
                    frames.extend(
                        self.shell_open_draft(Some(row_id.to_string()), DraftPurpose::Thread),
                    );
                } else {
                    frames.extend(self.shell_select_thread(row_id));
                }
            }
            (ShellPanel::Activity | ShellPanel::Tasks, "open")
                if crate::is_canonical_id(row_id) =>
            {
                frames.extend(self.shell_dock_open_tab(
                    TabKind::Task,
                    row_id.to_string(),
                    row_id.to_string(),
                ));
            }
            (ShellPanel::Notes, "open") if !row_id.is_empty() => {
                self.shell_open_note_editor(store, row_id);
            }
            (ShellPanel::Project, "open") if !value.is_empty() => {
                self.shell_open_note_editor(store, value);
            }
            (ShellPanel::Project, "set") => {
                if let Some(project_id) = self
                    .selected_thread()
                    .and_then(|thread| thread.coordinator_project_id.clone())
                {
                    frames.extend(self.shell_coordinator_override(&project_id, row_id, value));
                }
            }
            (ShellPanel::Project, "redo") => {
                if let Some(project_id) = self
                    .selected_thread()
                    .and_then(|thread| thread.coordinator_project_id.clone())
                {
                    self.shell.confirm = Some(Confirm::RedoSetup { project_id });
                }
            }
            (ShellPanel::Project, "reset") => {
                if let Some(project_id) = self
                    .selected_thread()
                    .and_then(|thread| thread.coordinator_project_id.clone())
                {
                    self.shell.confirm = Some(Confirm::ResetCoordinator { project_id });
                }
            }
            _ => {}
        }
        frames
    }
}
