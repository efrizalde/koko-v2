//! Folding surface-call results for shell tags.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

impl Koko {
    /// Folds a surface-call result for shell tags.
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub fn shell_on_surface(&mut self, store: &Store, tag: &str, result: &Json) -> Vec<String> {
        let mut frames = Vec::new();
        match tag {
            "threads.archive" => {
                if let Ok(thread) = serde_json::from_value::<ThreadSummary>(result.clone())
                    && self.selected_id.as_deref() == Some(thread.id.as_str())
                {
                    self.shell.archived_selected = Some(thread);
                }
            }
            "threads.unarchive" => {
                if let Ok(thread) = serde_json::from_value::<ThreadSummary>(result.clone()) {
                    let id = thread.id.clone();
                    frames.extend(self.upsert_thread(thread, ThreadSource::Snapshot));
                    if self.selected_id.as_deref() == Some(id.as_str()) {
                        frames.extend(self.shell_select_thread(&id));
                    }
                }
            }
            "threads.release" => {
                if self.shell.pending_release {
                    self.shell.pending_release = false;
                    self.shell_push_toast(
                        store,
                        ToastKind::Released,
                        RELEASE_TOAST.0.to_string(),
                        RELEASE_TOAST.1.to_string(),
                        self.selected_id.clone(),
                        ToastAction::None,
                        Some(DEFAULT_TOAST_TTL_MS),
                    );
                }
            }
            "archived.search" => {
                self.shell.archived.loading = false;
                if let Ok(found) = serde_json::from_value::<koko_protocol::model::ThreadsSearchResult>(
                    result.clone(),
                ) {
                    let now_days =
                        (self.last_now_ms + self.utc_offset_min * 60_000).div_euclid(86_400_000);
                    let appending = self.shell.archived.cursor.is_some();
                    let mut rows: Vec<ArchivedRow> = found
                        .threads
                        .into_iter()
                        .filter(|hit| {
                            hit.thread.status == ThreadStatus::Archived && !hit.thread.is_child()
                        })
                        .map(|hit| ArchivedRow {
                            id: hit.thread.id.clone(),
                            title: thread_title(&hit.thread),
                            detail: hit
                                .snippet
                                .clone()
                                .unwrap_or_else(|| "Title match".to_string()),
                            project_name: project_name_of(&self.projects, &hit.thread.project_id),
                            updated_at: hit.thread.updated_at.clone(),
                        })
                        .collect();
                    rows = archived_date_filter(rows, &self.shell.archived.date_range, now_days);
                    if appending {
                        self.shell.archived.rows.extend(rows);
                    } else {
                        self.shell.archived.rows = rows;
                        self.shell.archived.selected = 0;
                    }
                    self.shell.archived.cursor = result
                        .get("next_cursor")
                        .and_then(Json::as_str)
                        .map(str::to_string);
                    self.shell.archived.has_more = self.shell.archived.cursor.is_some();
                }
            }
            "palette.search" => {
                self.shell.palette.searching = false;
                if let Ok(found) = serde_json::from_value::<koko_protocol::model::ThreadsSearchResult>(
                    result.clone(),
                ) {
                    self.shell.palette.hits = found.threads;
                }
            }
            "coordinator.open" => {
                if let Ok(opened) = serde_json::from_value::<CoordinatorOpenResult>(result.clone())
                {
                    let pending = self.shell.coord_pending.take();
                    let optimistic = pending
                        .as_ref()
                        .map(|pending| pending.optimistic_id.clone())
                        .unwrap_or_default();
                    frames
                        .extend(self.upsert_thread(opened.thread.clone(), ThreadSource::Snapshot));
                    match decide_after_open(&optimistic, &opened) {
                        CoordinatorSendDecision::Opened { thread_id, .. } => {
                            frames.extend(self.shell_select_thread(&thread_id));
                        }
                        CoordinatorSendDecision::ResendToWinner { thread_id } => {
                            frames.extend(self.shell_select_thread(&thread_id));
                            if let Some(pending) = pending {
                                let message = UserMessage {
                                    parts: vec![ContentPart::Text {
                                        text: pending.opening_text,
                                    }],
                                };
                                let message_id = self.next_id(store);
                                frames.extend(
                                    self.link
                                        .send_message(&thread_id, &message, &message_id)
                                        .send,
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
            "coordinator.switch" | "coordinator.setup" => {
                if let Ok(thread) = serde_json::from_value::<ThreadSummary>(result.clone()) {
                    let id = thread.id.clone();
                    frames.extend(self.upsert_thread(thread, ThreadSource::Snapshot));
                    if tag == "coordinator.setup" {
                        frames.extend(self.shell_select_thread(&id));
                    }
                }
            }
            "coordinator.refresh" => {
                self.shell.coord_refreshing = false;
                self.shell.coord_context_tokens = result
                    .get("context_used_tokens")
                    .or_else(|| result.get("tokens"))
                    .or_else(|| result.get("used_tokens"))
                    .and_then(Json::as_u64);
            }
            "sessions.resume" => {
                self.shell.sessions.dialog.opening = false;
                let thread = serde_json::from_value::<ThreadSummary>(result.clone())
                    .ok()
                    .or_else(|| {
                        result.get("thread").and_then(|thread| {
                            serde_json::from_value::<ThreadSummary>(thread.clone()).ok()
                        })
                    });
                if let Some(thread) = thread {
                    let id = thread.id.clone();
                    frames.extend(self.upsert_thread(thread, ThreadSource::Snapshot));
                    self.shell.sessions.open = false;
                    frames.extend(self.shell_select_thread(&id));
                }
            }
            "projects.update" => {
                if let Ok(project) = serde_json::from_value::<ProjectSummary>(result.clone())
                    && let Some(existing) = self.projects.iter_mut().find(|p| p.id == project.id)
                {
                    *existing = project;
                }
            }
            "projects.remove" => {
                frames.extend(self.link.refresh_projects().send);
            }
            "projects.browse" => {
                self.shell.add_project.loading = false;
                if let Ok(browse) = serde_json::from_value::<ProjectsBrowseResult>(result.clone()) {
                    self.shell.add_project.path = browse.path;
                    self.shell.add_project.parent = browse.parent;
                    self.shell.add_project.directories = browse.directories;
                    self.shell.add_project.has_more = browse.has_more;
                }
            }
            "projects.add" => {
                self.shell.add_project.loading = false;
                self.shell.add_project.open = false;
                frames.extend(self.link.refresh_projects().send);
                if let Ok(project) = serde_json::from_value::<ProjectSummary>(result.clone()) {
                    let id = project.id.clone();
                    if !self.projects.iter().any(|p| p.id == id) {
                        self.projects.push(project);
                    }
                    frames.extend(self.shell_open_draft(Some(id), DraftPurpose::Thread));
                }
            }
            "spaces.list" => {
                self.shell.spaces_loaded = true;
                if let Ok(list) = serde_json::from_value::<SpacesListResult>(result.clone()) {
                    let mut spaces = list.spaces;
                    spaces.sort_by_key(|space| space.position);
                    self.shell.spaces = spaces;
                }
            }
            "spaces.create" => {
                let created = serde_json::from_value::<Space>(result.clone()).ok();
                if let Some(entry) = self.shell.new_space.take() {
                    frames.extend(self.shell_refresh_spaces());
                    if let Some(space) = created
                        && !entry.project_id.is_empty()
                    {
                        frames.extend(self.shell_move_project_space(
                            store,
                            &entry.project_id,
                            Some(space.id),
                            MoveAnnouncement::Announce,
                        ));
                    }
                }
            }
            "spaces.update" => {
                self.shell.new_space = None;
                frames.extend(self.shell_refresh_spaces());
            }
            "worktree.inspect" | "worktree.remove" => {
                if let Some(worktree) = &mut self.shell.worktree {
                    worktree.busy = false;
                    worktree.error.clear();
                    worktree.inspection = Some(WorktreeInspection::from_json(result));
                    worktree.force = false;
                    let thread_id = worktree.thread_id.clone();
                    let exists = worktree
                        .inspection
                        .as_ref()
                        .is_some_and(|inspection| inspection.exists);
                    if !exists
                        && let Some(thread) = self.threads.iter_mut().find(|t| t.id == thread_id)
                    {
                        thread.worktree = None;
                    }
                }
            }
            "delegations.worktree_remove" => {
                if let Ok(thread) = serde_json::from_value::<ThreadSummary>(result.clone()) {
                    frames.extend(self.upsert_thread(thread, ThreadSource::Snapshot));
                }
            }
            "terminals.create" => {
                if let Ok(info) = serde_json::from_value::<TerminalInfo>(result.clone()) {
                    let title = if info.command.is_empty() {
                        "Terminal".to_string()
                    } else {
                        info.command.clone()
                    };
                    self.shell.terminals.push(TerminalUi {
                        id: info.id.clone(),
                        thread_id: info.thread_id.clone(),
                        title: title.clone(),
                        lines: Vec::new(),
                        partial: String::new(),
                        running: info.running,
                        input: String::new(),
                    });
                    frames.extend(
                        self.link
                            .surface_call(
                                "terminals.subscribe",
                                methods::terminals::SUBSCRIBE,
                                json!({ "terminal_id": info.id }),
                            )
                            .send,
                    );
                    self.shell.dock.choose_panel(ShellPanel::Activity);
                    let key = dock_tab_open(
                        &mut self.shell.dock.tabs,
                        DockTab::new(
                            TabKind::Terminal,
                            title,
                            info.thread_id.clone(),
                            info.id.clone(),
                        ),
                    );
                    self.shell.dock.active_tab = key;
                }
            }
            "terminals.list" => {
                if let Some(items) = result.get("terminals").and_then(Json::as_array) {
                    for item in items {
                        if let Ok(info) = serde_json::from_value::<TerminalInfo>(item.clone())
                            && !self.shell.terminals.iter().any(|t| t.id == info.id)
                        {
                            self.shell.terminals.push(TerminalUi {
                                id: info.id.clone(),
                                thread_id: info.thread_id.clone(),
                                title: if info.command.is_empty() {
                                    "Terminal".to_string()
                                } else {
                                    info.command.clone()
                                },
                                lines: Vec::new(),
                                partial: String::new(),
                                running: info.running,
                                input: String::new(),
                            });
                        }
                    }
                }
            }
            "tasks.list" => {
                self.shell.tasks_loading = false;
                if let Some(items) = result.get("tasks").and_then(Json::as_array) {
                    self.shell.tasks = items
                        .iter()
                        .filter_map(|item| serde_json::from_value::<TaskSummary>(item.clone()).ok())
                        .collect();
                }
            }
            "tasks.stop" => {
                frames.extend(self.shell_tasks_fetch());
            }
            "usage.summary" => {
                self.shell.usage.loading = false;
                if let Ok(summary) = serde_json::from_value::<UsageSummaryResult>(result.clone()) {
                    self.shell.usage.buckets = summary.buckets;
                }
            }
            "usage.limits" | "usage.limits.changed" => {
                self.shell.usage.limits = result.clone();
            }
            "github.pr.create" => {
                self.shell.changes.pr_busy = false;
                let (title, body) = LocalCommand::PullRequest
                    .completion_toast()
                    .unwrap_or(("Pull request opened", "It is linked in the transcript."));
                self.shell_push_toast(
                    store,
                    ToastKind::PullRequest,
                    title.to_string(),
                    body.to_string(),
                    self.selected_id.clone(),
                    ToastAction::None,
                    Some(DEFAULT_TOAST_TTL_MS),
                );
                if let Some(number) = pr_number_from_json(result) {
                    let key = dock_tab_open(
                        &mut self.shell.dock.tabs,
                        DockTab::new(
                            TabKind::Pr,
                            format!("PR #{number}"),
                            self.selected_id.clone().unwrap_or_default(),
                            number.to_string(),
                        ),
                    );
                    self.shell.dock.active_tab = key;
                    self.shell.dock.open = true;
                }
                if self.shell.dock.open && self.shell.dock.active_panel == ShellPanel::Changes {
                    frames.extend(self.shell_changes_refresh());
                }
            }
            "dock.gitstatus" => {
                if self.selected_id.as_deref() == Some(self.shell.changes.thread_id.as_str()) {
                    match serde_json::from_value::<GitStatus>(result.clone()) {
                        Ok(status) => {
                            self.shell.changes.status = Some(status);
                            self.shell.changes.status_error.clear();
                        }
                        Err(_) => {
                            self.shell.changes.status_error =
                                "Unable to load git status.".to_string();
                        }
                    }
                }
            }
            "dock.checkpoints" => {
                if self.selected_id.as_deref() == Some(self.shell.changes.thread_id.as_str())
                    && let Ok(found) = serde_json::from_value::<CheckpointsResult>(result.clone())
                {
                    self.shell.changes.checkpoints = found.checkpoints;
                    let known = self
                        .shell
                        .changes
                        .checkpoints
                        .iter()
                        .any(|entry| entry.turn_id == self.shell.changes.turn_id);
                    if !known {
                        self.shell.changes.turn_id = self
                            .shell
                            .changes
                            .checkpoints
                            .last()
                            .map(|entry| entry.turn_id.clone())
                            .unwrap_or_default();
                    }
                    if self.shell.changes.scope == ChangesScope::Turn {
                        if self.shell.changes.turn_id.is_empty() {
                            self.shell.changes.loading = false;
                            self.shell.changes.loaded = true;
                        } else {
                            frames.extend(self.shell_changes_fetch_diff());
                        }
                    }
                }
            }
            "dock.gitlog" => {
                if self.selected_id.as_deref() == Some(self.shell.changes.thread_id.as_str())
                    && let Ok(found) = serde_json::from_value::<GitLogResult>(result.clone())
                {
                    self.shell.changes.commits = found.commits;
                    let known = self
                        .shell
                        .changes
                        .commits
                        .iter()
                        .any(|entry| entry.hash == self.shell.changes.commit);
                    if !known {
                        self.shell.changes.commit = self
                            .shell
                            .changes
                            .commits
                            .first()
                            .map(|entry| entry.hash.clone())
                            .unwrap_or_default();
                    }
                    if self.shell.changes.scope == ChangesScope::Commit {
                        if self.shell.changes.commit.is_empty() {
                            self.shell.changes.loading = false;
                            self.shell.changes.loaded = true;
                        } else {
                            frames.extend(self.shell_changes_fetch_diff());
                        }
                    }
                }
            }
            "dock.diff" => {
                if self.selected_id.as_deref() == Some(self.shell.changes.thread_id.as_str()) {
                    self.shell.changes.loading = false;
                    self.shell.changes.loaded = true;
                    match serde_json::from_value::<ThreadsDiffResult>(result.clone()) {
                        Ok(diff) => {
                            self.shell.changes.diff_error.clear();
                            self.shell.changes.diff_from = if diff.from.is_empty() {
                                result
                                    .get("base")
                                    .and_then(Json::as_str)
                                    .unwrap_or_default()
                                    .to_string()
                            } else {
                                diff.from.clone()
                            };
                            self.shell.changes.files = diff.files;
                            let expanded = self.shell.changes.expanded_path.clone();
                            if !expanded.is_empty() {
                                if self
                                    .shell
                                    .changes
                                    .files
                                    .iter()
                                    .any(|file| file.path == expanded)
                                {
                                    frames.extend(self.shell_changes_fetch_patch(&expanded));
                                } else {
                                    self.shell.changes.expanded_path.clear();
                                    self.shell.changes.patch_state = "";
                                }
                            }
                        }
                        Err(_) => {
                            self.shell.changes.diff_error = "Unable to load changes.".to_string();
                        }
                    }
                }
            }
            "dock.patch" => {
                if self.selected_id.as_deref() == Some(self.shell.changes.thread_id.as_str()) {
                    match serde_json::from_value::<ThreadsDiffResult>(result.clone()) {
                        Ok(diff) => {
                            let expanded = self.shell.changes.expanded_path.clone();
                            let binary = diff
                                .files
                                .iter()
                                .any(|file| file.path == expanded && file.binary);
                            self.shell.changes.patch_truncated = diff.patch_truncated;
                            if binary {
                                self.shell.changes.patch_state = "binary";
                                self.shell.changes.patch_text.clear();
                            } else if diff.patch.is_empty() {
                                self.shell.changes.patch_state = "failed";
                                self.shell.changes.patch_text.clear();
                            } else {
                                self.shell.changes.patch_state = "ready";
                                self.shell.changes.patch_text = diff.patch;
                            }
                        }
                        Err(_) => {
                            self.shell.changes.patch_state = "failed";
                            self.shell.changes.patch_text.clear();
                        }
                    }
                }
            }
            "dock.commit" => {
                self.shell.changes.commit_busy = false;
                let message = commit_message_from_json(result);
                self.shell_push_toast(
                    store,
                    ToastKind::Notice,
                    "Committed".to_string(),
                    if message.is_empty() {
                        "Your changes are committed.".to_string()
                    } else {
                        message
                    },
                    self.selected_id.clone(),
                    ToastAction::None,
                    Some(DEFAULT_TOAST_TTL_MS),
                );
                frames.extend(self.shell_changes_refresh());
            }
            "explorer.search" => {
                self.shell.explorer_loading = false;
                self.shell.explorer_files = result
                    .get("files")
                    .and_then(Json::as_array)
                    .map(|files| {
                        files
                            .iter()
                            .filter_map(|file| file.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
            }
            "network.status" => {
                self.shell.machines = machines_from_json(result, &self.machine_name);
            }
            "fork.note" => {
                if let Some(fork) = &mut self.shell.fork {
                    fork.note_loading = false;
                    fork.note = result
                        .get("note")
                        .and_then(Json::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| result.as_str().unwrap_or_default().to_string());
                }
            }
            "fork.confirm" => {
                if let Some(fork) = &mut self.shell.fork {
                    fork.sending = false;
                }
                if let Ok(thread) = serde_json::from_value::<ThreadSummary>(result.clone()) {
                    let id = thread.id.clone();
                    frames.extend(self.upsert_thread(thread, ThreadSource::Snapshot));
                    self.shell.fork = None;
                    frames.extend(self.shell_select_thread(&id));
                }
            }
            _ => {
                if let Some(provider) = tag.strip_prefix("sessions.list:") {
                    let provider = provider.to_string();
                    let sessions = serde_json::from_value::<SessionsListResult>(result.clone())
                        .map(|list| list.sessions)
                        .unwrap_or_default();
                    self.shell.sessions.partial.insert(provider, sessions);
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

    /// Finishes a sessions fetch once every provider answered.
    pub(crate) fn shell_sessions_finish(&mut self) {
        let paths: Vec<String> = self
            .projects
            .iter()
            .map(|project| project.path.clone())
            .collect();
        let query = self.shell.sessions.dialog.query.clone();
        self.shell.sessions.all =
            sessions_finish_fetch(&self.shell.sessions.partial, &paths, &query);
        if self.shell.sessions.all.is_empty() && !self.shell.sessions.errors.is_empty() {
            let problem = self.shell.sessions.errors.join("\n");
            self.shell.sessions.dialog.set_failed(problem);
            return;
        }
        self.shell.sessions.page_to(0);
    }
}
