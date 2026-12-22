//! Dock panels/tabs, changes, terminals, usage, and in-thread find.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

impl Koko {
    /// Chooses a dock panel and fetches its data.
    pub fn shell_dock_choose_panel(&mut self, panel: ShellPanel) -> Vec<String> {
        let mut frames = Vec::new();
        self.shell.dock.choose_panel(panel);
        match panel {
            ShellPanel::Agents | ShellPanel::Activity | ShellPanel::Tasks => {
                frames.extend(self.shell_tasks_fetch());
                if panel == ShellPanel::Activity {
                    // Existing terminals (other clients, earlier
                    // sessions) only enter `shell.terminals`
                    // through this list; creation alone misses
                    // them.
                    frames.extend(self.shell_terminals_list());
                }
            }
            ShellPanel::Explorer => {
                frames.extend(self.shell_explorer_search(String::new()));
            }
            ShellPanel::Notes => {
                // Re-list so the panel never shows a stale
                // cache from before a reconnect/mutation.
                frames.extend(
                    self.link
                        .call_m8(koko_protocol::projects::methods::NOTES_LIST, json!({}))
                        .send,
                );
            }
            ShellPanel::Project => {
                frames.extend(self.shell_refresh_spaces());
            }
            ShellPanel::Changes => {
                frames.extend(self.shell_changes_refresh());
                frames.extend(self.git_graph_fetch());
            }
            _ => {}
        }
        frames
    }

    /// Opens a dock viewer tab.
    pub fn shell_dock_open_tab(
        &mut self,
        kind: TabKind,
        title: String,
        ref_id: String,
    ) -> Vec<String> {
        let thread_id = self.selected_id.clone().unwrap_or_default();
        let key = dock_tab_open(
            &mut self.shell.dock.tabs,
            DockTab::new(kind, title, thread_id, ref_id),
        );
        self.shell.dock.active_tab = key;
        self.shell.dock.open = true;
        Vec::new()
    }

    /// Fetches the selected thread's tasks.
    pub fn shell_tasks_fetch(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        self.shell.tasks_loading = true;
        self.shell.tasks_thread.clone_from(&thread_id);
        let tag = format!("tasks.list#{}", self.next_surface_generation("tasks.list"));
        self.link
            .surface_call(
                &tag,
                methods::tasks::LIST,
                json!({ "thread_id": thread_id }),
            )
            .send
    }

    /// Searches project files for the explorer panel.
    pub fn shell_explorer_search(&mut self, query: String) -> Vec<String> {
        let Some(project_id) = self.composer_project() else {
            return Vec::new();
        };
        self.shell.explorer_query = query;
        self.shell.explorer_loading = true;
        let tag = format!(
            "explorer.search#{}",
            self.next_surface_generation("explorer.search")
        );
        self.link
            .surface_call(
                &tag,
                "files.search",
                json!({ "project_id": project_id, "query": self.shell.explorer_query, "limit": 50 }),
            )
            .send
    }

    /// Refreshes the Changes panel: git status, checkpoints,
    /// recent commits, and the scoped diff.
    pub fn shell_changes_refresh(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        if self.shell.changes.thread_id != thread_id {
            self.shell.changes.reset_for_thread(&thread_id);
        }
        self.shell.changes.loading = true;
        let mut frames = Vec::new();
        let tag = format!(
            "dock.gitstatus#{}",
            self.next_surface_generation("dock.gitstatus")
        );
        frames.extend(
            self.link
                .surface_call(
                    &tag,
                    methods::git::STATUS,
                    json!({ "thread_id": thread_id }),
                )
                .send,
        );
        let tag = format!(
            "dock.checkpoints#{}",
            self.next_surface_generation("dock.checkpoints")
        );
        frames.extend(
            self.link
                .surface_call(
                    &tag,
                    methods::threads::CHECKPOINTS,
                    json!({ "thread_id": thread_id }),
                )
                .send,
        );
        let tag = format!(
            "dock.gitlog#{}",
            self.next_surface_generation("dock.gitlog")
        );
        frames.extend(
            self.link
                .surface_call(
                    &tag,
                    methods::git::LOG,
                    json!({ "thread_id": thread_id, "limit": 30 }),
                )
                .send,
        );
        frames.extend(self.shell_changes_fetch_diff());
        frames
    }

    /// Fetches the scoped diff (file list, no patches).
    pub fn shell_changes_fetch_diff(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        let Some(source) = self.shell.changes.source() else {
            // Turn/Commit scope without a pick yet: the
            // checkpoints/log answer triggers the diff. When
            // they already answered empty, settle on the
            // empty state instead of spinning.
            if !self.shell.changes.checkpoints.is_empty()
                || !self.shell.changes.commits.is_empty()
                || self.shell.changes.loaded
            {
                self.shell.changes.loading = false;
                self.shell.changes.loaded = true;
            }
            return Vec::new();
        };
        self.shell.changes.loading = true;
        self.shell.changes.diff_error.clear();
        let tag = format!("dock.diff#{}", self.next_surface_generation("dock.diff"));
        self.link
            .surface_call(
                &tag,
                methods::threads::DIFF,
                changes_diff_params(&thread_id, source, PatchInclusion::Omit, None),
            )
            .send
    }

    /// Fetches one file's patch for the current scope.
    pub fn shell_changes_fetch_patch(&mut self, path: &str) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        let Some(source) = self.shell.changes.source() else {
            self.shell.changes.patch_state = "failed";
            return Vec::new();
        };
        self.shell.changes.patch_state = "loading";
        self.shell.changes.patch_text.clear();
        self.shell.changes.patch_truncated = false;
        let tag = format!("dock.patch#{}", self.next_surface_generation("dock.patch"));
        self.link
            .surface_call(
                &tag,
                methods::threads::DIFF,
                changes_diff_params(&thread_id, source, PatchInclusion::Include, Some(path)),
            )
            .send
    }

    /// Switches the Changes scope and refetches.
    pub fn shell_changes_scope(&mut self, scope_id: &str) -> Vec<String> {
        let Some(scope) = ChangesScope::from_id(scope_id) else {
            return Vec::new();
        };
        self.shell.changes.scope = scope;
        self.shell.changes.expanded_path.clear();
        self.shell.changes.patch_text.clear();
        self.shell.changes.patch_state = "";
        self.shell.changes.patch_truncated = false;
        self.shell_changes_refresh()
    }

    /// Picks a checkpoint turn (Turn scope).
    pub fn shell_changes_pick_turn(&mut self, turn_id: &str) -> Vec<String> {
        // An empty/padded turn id names no checkpoint;
        // picking it would clear the shown diff and fetch
        // a bogus one.
        if !crate::is_canonical_id(turn_id) {
            return Vec::new();
        }
        self.shell.changes.turn_id = turn_id.to_string();
        self.shell.changes.expanded_path.clear();
        self.shell.changes.patch_state = "";
        self.shell_changes_fetch_diff()
    }

    /// Picks a commit (Commit scope).
    pub fn shell_changes_pick_commit(&mut self, commit: &str) -> Vec<String> {
        // As pick_turn: an empty/padded commit names nothing.
        if !crate::is_canonical_id(commit) {
            return Vec::new();
        }
        self.shell.changes.commit = commit.to_string();
        self.shell.changes.expanded_path.clear();
        self.shell.changes.patch_state = "";
        self.shell_changes_fetch_diff()
    }

    /// Expands/collapses one file's inline patch.
    pub fn shell_changes_file(&mut self, path: &str) -> Vec<String> {
        // An empty path names no file; expanding it would
        // collapse the open patch and fetch a bogus one.
        if path.is_empty() {
            return Vec::new();
        }
        if self.shell.changes.expanded_path == path {
            self.shell.changes.expanded_path.clear();
            self.shell.changes.patch_text.clear();
            self.shell.changes.patch_state = "";
            self.shell.changes.patch_truncated = false;
            return Vec::new();
        }
        self.shell.changes.expanded_path = path.to_string();
        let binary = self
            .shell
            .changes
            .files
            .iter()
            .any(|file| file.path == path && file.binary);
        if binary {
            self.shell.changes.patch_state = "binary";
            self.shell.changes.patch_text.clear();
            self.shell.changes.patch_truncated = false;
            return Vec::new();
        }
        self.shell_changes_fetch_patch(path)
    }

    /// Commits and pushes the working tree (`git.commit`).
    pub fn shell_changes_commit(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        let ready = self
            .shell
            .changes
            .status
            .as_ref()
            .is_some_and(|status| status.is_git && status.dirty_files > 0);
        if !ready || self.shell.changes.commit_busy {
            return Vec::new();
        }
        self.shell.changes.commit_busy = true;
        let tag = self.tagged_surface("dock.commit");
        let frames = self
            .link
            .surface_call(
                &tag,
                methods::git::COMMIT,
                json!({ "thread_id": thread_id }),
            )
            .send;
        if frames.is_empty() {
            // Offline the commit drops unsent and no answer
            // would ever clear the busy flag: it wedged the
            // button until a reconnect cycle. Hold the guard
            // only while its own call is in flight.
            self.shell.changes.commit_busy = false;
        }
        frames
    }

    /// Opens the branch PR tab, or creates the PR when none
    /// exists yet (`github.pr.create`).
    pub fn shell_changes_pr(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        if let Some(number) = self
            .shell
            .changes
            .status
            .as_ref()
            .and_then(|status| status.pull_request.as_ref())
            .map(|pr| pr.number)
            .filter(|number| *number > 0)
        {
            return self.shell_dock_open_tab(
                TabKind::Pr,
                format!("PR #{number}"),
                number.to_string(),
            );
        }
        if self.shell.changes.pr_busy {
            return Vec::new();
        }
        self.shell.changes.pr_busy = true;
        let tag = self.tagged_surface("github.pr.create");
        let frames = self
            .link
            .surface_call(
                &tag,
                methods::github::PR_CREATE,
                json!({ "thread_id": thread_id }),
            )
            .send;
        if frames.is_empty() {
            // As commit: an offline-dropped create holds
            // no busy guard.
            self.shell.changes.pr_busy = false;
        }
        frames
    }

    /// Creates a terminal in the selected thread (100×24).
    pub fn shell_terminal_create(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        let params = TerminalsCreateParams {
            thread_id,
            cols: TERMINAL_COLS,
            rows: TERMINAL_ROWS,
        };
        let value = serde_json::to_value(&params).unwrap_or(Json::Null);
        // Generation-tagged: only the latest create may
        // steal the active tab/panel; a superseded create
        // still registers its terminal (it exists on the
        // daemon) without taking focus.
        let tag = self.tagged_surface("terminals.create");
        self.link
            .surface_call(&tag, methods::terminals::CREATE, value)
            .send
    }

    /// Lists the selected thread's terminals.
    pub fn shell_terminals_list(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        let tag = self.tagged_surface("terminals.list");
        self.link
            .surface_call(
                &tag,
                methods::terminals::LIST,
                json!({ "thread_id": thread_id }),
            )
            .send
    }

    /// Sends the active terminal's input line.
    pub fn shell_terminal_send(&mut self) -> Vec<String> {
        let active = self.shell_terminal_active_id();
        let Some(terminal) = self
            .shell
            .terminals
            .iter_mut()
            .find(|terminal| terminal.id == active)
        else {
            return Vec::new();
        };
        let line = std::mem::take(&mut terminal.input);
        let text = format!("{line}\r");
        // Each send is its own ask, tagged by sequence
        // (no generation slot: a later send supersedes
        // nothing, so an earlier refusal still surfaces).
        // The line is stashed until the answer folds: a
        // failure restores it instead of losing the typed
        // command with the cleared input box.
        self.shell.terminal_input_seq = self.shell.terminal_input_seq.wrapping_add(1);
        let tag = format!("terminals.input:{}", self.shell.terminal_input_seq);
        self.shell
            .terminal_pending_inputs
            .insert(tag.clone(), (active.clone(), line));
        let frames = self
            .link
            .surface_call(
                &tag,
                methods::terminals::INPUT,
                json!({ "terminal_id": active.clone(), "text": text }),
            )
            .send;
        if frames.is_empty() {
            // Offline the input drops unsent and no
            // answer would ever settle the stash: the
            // typed line vanished from the box into a
            // pending record nothing clears. Put it
            // back for a retry after reconnect.
            if let Some((_, line)) = self.shell.terminal_pending_inputs.remove(&tag)
                && let Some(terminal) = self
                    .shell
                    .terminals
                    .iter_mut()
                    .find(|terminal| terminal.id == active)
                && terminal.input.is_empty()
            {
                terminal.input = line;
            }
        }
        frames
    }

    /// Closes a terminal.
    pub fn shell_terminal_close(&mut self, terminal_id: &str) -> Vec<String> {
        // An empty/padded id names no terminal; closing it
        // would send a bogus close and drop empty-ref tabs.
        if !crate::is_canonical_id(terminal_id) {
            return Vec::new();
        }
        // An offline close drops unsent: dropping the
        // terminal and its tab claimed a close the
        // daemon never heard of, and its process kept
        // running behind a row the list re-registers.
        if !self.link.is_live() {
            return Vec::new();
        }
        let frames = self
            .link
            .surface_call(
                "terminals.close",
                methods::terminals::CLOSE,
                json!({ "terminal_id": terminal_id }),
            )
            .send;
        // A subscribe still in flight for the closed
        // terminal must not mark or toast a same-id
        // terminal a later list re-registers.
        self.invalidate_surface(&format!("terminals.subscribe:{terminal_id}"));
        self.shell
            .terminals
            .retain(|terminal| terminal.id != terminal_id);
        self.shell
            .dock
            .tabs
            .retain(|tab| !(tab.kind == TabKind::Terminal && tab.ref_id == terminal_id));
        frames
    }

    /// The active terminal id (dock tab, else the first).
    #[must_use]
    pub fn shell_terminal_active_id(&self) -> String {
        if let Some(tab) = self
            .shell
            .dock
            .tabs
            .iter()
            .find(|tab| tab.key == self.shell.dock.active_tab && tab.kind == TabKind::Terminal)
        {
            return tab.ref_id.clone();
        }
        self.shell
            .terminals
            .first()
            .map(|terminal| terminal.id.clone())
            .unwrap_or_default()
    }

    /// Folds `TerminalOutput` events into the line buffer.
    pub fn shell_on_terminal_output(&mut self, terminal_id: &str, text: &str) {
        if let Some(terminal) = self
            .shell
            .terminals
            .iter_mut()
            .find(|terminal| terminal.id == terminal_id)
        {
            terminal_append(&mut terminal.lines, &mut terminal.partial, text);
        }
    }

    /// Opens the usage page and fetches summary + limits.
    pub fn shell_usage_open(&mut self) -> Vec<String> {
        self.shell.rail_page = "usage".to_string();
        self.shell_usage_fetch()
    }

    /// Fetches usage for the current period. Period params are
    /// untyped in v2 protocol; `{days}` is the documented
    /// assumption (empty = all time).
    pub fn shell_usage_fetch(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        self.shell.usage.loading = true;
        self.shell.usage.error.clear();
        let params = match self.shell.usage.period.as_str() {
            "7d" => json!({ "days": 7 }),
            "30d" => json!({ "days": 30 }),
            _ => json!({}),
        };
        let tag = format!(
            "usage.summary#{}",
            self.next_surface_generation("usage.summary")
        );
        frames.extend(
            self.link
                .surface_call(&tag, methods::usage::SUMMARY, params)
                .send,
        );
        let tag = self.tagged_surface("usage.limits");
        frames.extend(
            self.link
                .surface_call(&tag, methods::usage::LIMITS, json!({}))
                .send,
        );
        if frames.is_empty() {
            // Offline both fetches drop unsent and no
            // answer would ever clear the spinner.
            self.shell.usage.loading = false;
        }
        frames
    }

    /// Opens the find bar.
    pub fn shell_find_open(&mut self) -> Vec<String> {
        self.shell.find.open = true;
        self.shell.find.focus_rev += 1;
        self.shell.find.thread_id = self.selected_id.clone().unwrap_or_default();
        if !self.shell.find.state.query.is_empty() {
            // Re-issue as a fresh search: loading blocks the
            // load-more affordance until the first page folds,
            // so a page of the previous search cannot append.
            let query = std::mem::take(&mut self.shell.find.state.query);
            self.shell.find.state.begin_search(&query);
            return self.shell_find_search();
        }
        Vec::new()
    }

    /// Find query edit.
    pub fn shell_find_edit(&mut self, query: &str) -> Vec<String> {
        self.shell.find.state.begin_search(query);
        self.shell.find.jump_key.clear();
        self.shell.find.pending_jump = false;
        if query.is_empty() {
            // No new ask issues, so an answer still in
            // flight would repopulate the cleared find;
            // invalidate it here.
            self.shell.find.stale_answer = true;
            return Vec::new();
        }
        self.shell_find_search()
    }

    /// Issues `threads.find` through the typed M8 link: the
    /// first page answers `ThreadFind`, later pages
    /// `ThreadFindPage`, failures `M8CallFailed` — and a
    /// restarted search stale-drops the previous search's
    /// pages and errors in the link.
    pub(crate) fn shell_find_search(&mut self) -> Vec<String> {
        self.shell_find_page(None)
    }

    /// Issues one `threads.find` page (`None` offset = first
    /// page) for the current query/case settings.
    pub(crate) fn shell_find_page(&mut self, offset: Option<u32>) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            self.shell.find.state.fail("Open a thread to search it.");
            return Vec::new();
        };
        if !self.link.is_live() {
            self.shell.find.state.fail("Not connected yet.");
            return Vec::new();
        }
        self.shell.find.thread_id = thread_id.clone();
        if offset.is_none() {
            self.shell.find.reading = self.find_reading_position();
        }
        let params = koko_protocol::projects::ThreadsFindParams {
            thread_id,
            query: self.shell.find.state.query.clone(),
            case_sensitive: if self.shell.find.state.case_sensitive {
                Some(true)
            } else {
                None
            },
            limit: Some(FIND_LIMIT),
            offset,
            from_at: None,
            to_at: None,
        };
        let value = serde_json::to_value(&params).unwrap_or(Json::Null);
        self.shell.find.stale_answer = false;
        self.link
            .call_m8(koko_protocol::projects::methods::THREADS_FIND, value)
            .send
    }

    /// Load-more affordance: fetches the next `threads.find`
    /// page when the daemon truncated, no page is in flight,
    /// and the bar still searches the selected thread. The
    /// answer appends via `ThreadFindPage`; a failure keeps
    /// the offset, so pressing again retries the same page.
    pub fn shell_find_load_more(&mut self) -> Vec<String> {
        if !self.link.is_live()
            || self.selected_id.as_deref() != Some(self.shell.find.thread_id.as_str())
        {
            return Vec::new();
        }
        match self.shell.find.state.begin_next_page() {
            Some(offset) => self.shell_find_page(Some(offset)),
            None => Vec::new(),
        }
    }

    /// The reading position for a new find search: the row at
    /// the viewport centre, as `(seq, char offset in its
    /// block)`, located from the list's first-visible row
    /// (scroll event) plus estimated row heights. Falls back
    /// to a whole-transcript centre estimate from scroll
    /// metrics when no first-visible key is known. `None` when
    /// neither is available (the first hit then becomes
    /// current).
    pub(crate) fn find_reading_position(&self) -> Option<(i64, u32)> {
        let state = self.transcript.as_ref()?;
        let provider_label = self.selected_thread().map_or_else(String::new, |t| {
            koko_core::sidebar::provider_label(&t.provider.kind).to_string()
        });
        let thread_is_subagent = self
            .selected_thread()
            .is_some_and(|t| t.subagent.is_some() || t.parent_thread_id.is_some());
        let pending = self
            .pending_sends
            .for_thread(&state.thread_id)
            .into_iter()
            .cloned()
            .collect::<Vec<_>>();
        let ctx = RowContext {
            now_ms: self.last_now_ms,
            utc_offset_min: self.utc_offset_min,
            provider_label,
            machine: None,
            pending,
            thread_is_subagent,
            selected_thread_id: state.thread_id.clone(),
        };
        let rows = build_transcript_rows(state, &ctx);
        if rows.is_empty() {
            return None;
        }
        if !self.transcript_first_key.is_empty()
            && self.transcript_client_height > 0.0
            && let Some(first) = rows
                .iter()
                .position(|row| row.key == self.transcript_first_key)
        {
            // The reading position is the row at the viewport
            // centre: walk estimated row heights from the
            // first visible row (exact) to the centre. The
            // composer floats over the port's bottom ~124px
            // (plus any request-card extra), so the visible
            // centre sits above the port centre.
            let visible_height =
                self.transcript_client_height - 124.0 - self.composer_overlay_extra();
            let mut remaining = self.transcript_first_offset + visible_height.max(0.0) / 2.0;
            let mut centre = first;
            for (index, row) in rows.iter().enumerate().skip(first) {
                let height = find_row_height(row);
                if remaining < height {
                    centre = index;
                    break;
                }
                remaining -= height;
                centre = index;
            }
            if let Some(seq) = find_row_seq(&rows[centre], &state.blocks) {
                let offset: u32 = rows[..centre]
                    .iter()
                    .filter(|row| {
                        matches!(row.kind, "prose" | "user" | "thinking")
                            && find_row_seq(row, &state.blocks) == Some(seq)
                    })
                    .map(|row| row.text.chars().count() as u32)
                    .sum();
                let _ = remaining;
                return Some((seq, offset));
            }
        }
        if self.transcript_scroll_height <= 0.0 || self.transcript_client_height <= 0.0 {
            return None;
        }
        let heights: Vec<f64> = rows.iter().map(find_row_height).collect();
        let total: f64 = heights.iter().sum();
        if total <= 0.0 {
            return None;
        }
        let centre = self.transcript_scroll_top + self.transcript_client_height / 2.0;
        let target = total * (centre / self.transcript_scroll_height).clamp(0.0, 1.0);
        let mut last_seq = loaded_seq_range(&state.blocks).map(|(min, _)| min);
        let mut acc = 0.0;
        for (row, height) in rows.iter().zip(heights.iter()) {
            if let Some(seq) = find_row_seq(row, &state.blocks) {
                last_seq = Some(seq);
            }
            acc += height;
            if acc >= target {
                return last_seq.map(|seq| (seq, 0));
            }
        }
        last_seq.map(|seq| (seq, 0))
    }

    /// Steps to the next/previous hit (wrapping).
    pub fn shell_find_step(&mut self, delta: i64) -> Vec<String> {
        if delta >= 0 {
            self.shell.find.state.next_hit();
        } else {
            self.shell.find.state.prev_hit();
        }
        self.shell_find_jump()
    }

    /// Jumps to the current hit, loading older pages when the
    /// hit sits before the loaded window.
    pub fn shell_find_jump(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(hit) = self.shell.find.state.current().cloned() else {
            return frames;
        };
        let loaded_min = self
            .transcript
            .as_ref()
            .and_then(|state| loaded_seq_range(&state.blocks))
            .map(|(min, _)| min);
        if needs_older_page(&hit, loaded_min) {
            self.shell.find.pending_jump = true;
            if let Some(state) = &mut self.transcript {
                if let Some(cursor) = state.next_before_seq {
                    if state.page_in_flight.is_none() {
                        let thread_id = state.thread_id.clone();
                        let through = state.through_seq;
                        state.note_page_started(cursor);
                        frames.extend(self.link.load_older(&thread_id, cursor, through).send);
                    }
                } else {
                    self.shell.find.pending_jump = false;
                }
            }
            return frames;
        }
        self.shell.find.pending_jump = false;
        let provider_label = self.selected_thread().map_or_else(String::new, |t| {
            koko_core::sidebar::provider_label(&t.provider.kind).to_string()
        });
        let thread_is_subagent = self
            .selected_thread()
            .is_some_and(|t| t.subagent.is_some() || t.parent_thread_id.is_some());
        let pending = self
            .transcript
            .as_ref()
            .map(|state| {
                self.pending_sends
                    .for_thread(&state.thread_id)
                    .into_iter()
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if let Some(state) = &mut self.transcript {
            if let Some(block) = state.blocks.iter().find(|block| block.seq() == hit.seq) {
                let turn = block.turn_id().to_string();
                state.disclosures.insert(format!("work:{turn}"), true);
                if hit.part == "output" {
                    state
                        .disclosures
                        .insert(format!("tool:{}", hit.item_id), true);
                }
            }
            // Scroll target must be a real row key: prose rows are
            // `{block}:p{i}s{seg}`, so resolve the row holding the
            // hit offset (same cursor walk as the highlights).
            let ctx = RowContext {
                now_ms: self.last_now_ms,
                utc_offset_min: self.utc_offset_min,
                provider_label,
                machine: None,
                pending,
                thread_is_subagent,
                selected_thread_id: state.thread_id.clone(),
            };
            let rows = build_transcript_rows(state, &ctx);
            self.shell.find.jump_key = find_jump_row_key(&rows, &hit, &state.blocks);
        }
        self.shell.find.jump_rev += 1;
        frames
    }
}
