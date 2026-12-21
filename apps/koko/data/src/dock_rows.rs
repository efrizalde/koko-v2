//! M7 dock context, intents, and row values (split from `lib.rs`).

use crate::*;

impl Koko {
    pub(crate) fn dock_context(&self) -> dock::DockContext {
        dock::DockContext {
            thread_id: self.selected_id.clone().unwrap_or_default(),
            project_id: self
                .selected_thread()
                .map(|t| t.project_id.clone())
                .or_else(|| self.draft_project_id.clone())
                .unwrap_or_default(),
            // Main folder; no root picker exists yet.
            root_id: None,
        }
    }

    /// Park the current dock and restore the selected
    /// thread/project dock (fresh when first visited).
    pub(crate) fn dock_switch(&mut self) {
        let key = self.dock_context().key();
        if key == self.dock_key {
            return;
        }
        let parked = std::mem::take(&mut self.dock);
        if !self.dock_key.is_empty() {
            self.dock_cache.insert(self.dock_key.clone(), parked);
        }
        self.dock = self.dock_cache.remove(&key).unwrap_or_default();
        self.dock_key = key;
    }

    /// One intent gateway for UI actions and link folds: reduce,
    /// dispatch effects, announce. Shell-side effects land here:
    /// diff comments append to the composer draft, terminal
    /// finishes raise a toast.
    pub(crate) fn apply_dock_intent(
        &mut self,
        store: &Store,
        intent: koko_core::dock::DockIntent,
    ) -> Vec<String> {
        use koko_core::dock::{DockEffect, TerminalBadge};
        self.dock_switch();
        let effects = koko_core::dock::reduce(&mut self.dock, intent);
        for effect in &effects {
            if let DockEffect::NotifyTerminal { terminal_id, badge } = effect {
                let title = self
                    .dock
                    .terminals
                    .iter()
                    .find(|t| &t.info.id == terminal_id)
                    .map_or_else(|| "Terminal".to_string(), |t| t.info.title.clone());
                let (kind, body) = match badge {
                    TerminalBadge::Finished => (shell_ui::ToastKind::Done, "Command finished"),
                    TerminalBadge::Failed => (shell_ui::ToastKind::Failed, "Command failed"),
                    TerminalBadge::Exited => (shell_ui::ToastKind::Notice, "Terminal exited"),
                };
                self.shell_push_toast(
                    store,
                    kind,
                    title,
                    body.to_string(),
                    self.selected_id.clone(),
                    shell_ui::ToastAction::None,
                    Some(shell_ui::DEFAULT_TOAST_TTL_MS),
                );
            }
        }
        self.announce();
        let ctx = self.dock_context();
        if ctx.thread_id.is_empty() && ctx.project_id.is_empty() {
            // Nothing dispatches without a dock context;
            // an autosave the tick just marked Saving
            // would wedge there, so hand it back Dirty.
            for effect in &effects {
                if let DockEffect::SaveEditor { path } = effect {
                    self.revert_editor_saving(path);
                }
            }
            return Vec::new();
        }
        let mut frames = Vec::new();
        for effect in &effects {
            if let koko_core::dock::DockEffect::SendDiffCommentsToComposer(comments) = effect {
                self.append_diff_comments(comments);
                continue;
            }
            // A mutation already in flight for this dock
            // sends no duplicate behind itself: its row
            // stays live until the answer folds (a second
            // stash pop would pop the next stash). Count
            // only a dispatch that actually sent: a call
            // the link drops unsent never answers, so it
            // must not hold the guard.
            let mutation = dock::mutation_identity(effect);
            if let Some((method, identity)) = &mutation
                && self.dock_mutation_calls.iter().any(|(key, sent, counted)| {
                    *key == ctx.key() && sent == method && counted == identity
                })
            {
                // A suppressed autosave (edited during
                // the in-flight save) goes back to Dirty:
                // the answer leaves a Dirty tab dirty, so
                // the next tick saves the newer buffer
                // against the version that answer brings,
                // instead of this write's stale one.
                if let DockEffect::SaveEditor { path } = effect {
                    self.revert_editor_saving(path);
                }
                continue;
            }
            let out = dock::dispatch_effect(&mut self.link, effect, &self.dock, &ctx);
            if out.send.is_empty() {
                // Unsent (link down, read-only tab): no
                // answer is owed, so the tab must not sit
                // Saving forever; Dirty retries next tick.
                if let DockEffect::SaveEditor { path } = effect {
                    self.revert_editor_saving(path);
                }
            } else {
                if let Some((method, identity)) = mutation {
                    self.dock_mutation_calls.push((ctx.key(), method, identity));
                }
                if matches!(effect, DockEffect::CommitDraft) {
                    self.dock_commit_draft_asked
                        .push((ctx.key(), self.dock.commit_draft.clone()));
                }
            }
            frames.extend(out.send);
        }
        frames
    }

    /// Hands an editor tab the tick marked Saving back
    /// to Dirty when its write did not dispatch (a save
    /// already in flight for it, no dock context, or an
    /// unsent call): Dirty is the state the save's
    /// answer preserves and the tick retries from.
    fn revert_editor_saving(&mut self, path: &str) {
        if let Some(tab) = self
            .dock
            .editor_tabs
            .iter_mut()
            .find(|t| t.path.trim() == path.trim())
            && tab.save == koko_core::dock::SaveState::Saving
        {
            // A read-only buffer can never save; Dirty
            // would retry its dispatch every tick.
            tab.save = if tab.read_only {
                koko_core::dock::SaveState::Clean
            } else {
                koko_core::dock::SaveState::Dirty
            };
        }
    }

    /// Queued diff comments land in the active composer draft,
    /// below whatever is already typed; the editor restores to
    /// the end so the user can keep writing.
    pub(crate) fn append_diff_comments(&mut self, comments: &[koko_core::dock::DiffComment]) {
        if comments.is_empty() {
            return;
        }
        let key = self.composer_key();
        let existing = self
            .composer
            .drafts
            .get(&key)
            .map_or("", |draft| draft.text.as_str());
        let text = koko_core::dock::append_diff_comments_text(existing, comments);
        let caret = koko_core::composer::utf16_len(&text);
        self.set_draft_text(&key, text, caret);
        self.composer.persist_dirty = true;
        self.announce();
    }

    pub(crate) fn export_value(&self) -> Value {
        let title = self
            .selected_thread()
            .map_or_else(String::new, |t| t.title.clone());
        shapes::ExportState {
            markdown: self.transcript.as_ref().map_or_else(String::new, |state| {
                koko_core::transcript::export_markdown(state, &title)
            }),
        }
        .to_value()
    }

    pub(crate) fn m7_dock_value(&self) -> Value {
        shapes::M7DockState {
            branch: self
                .dock
                .git
                .as_ref()
                .and_then(|g| g.branch.clone())
                .unwrap_or_default(),
            operation: self
                .dock
                .git
                .as_ref()
                .and_then(|g| g.operation.clone())
                .unwrap_or_default(),
            writes_allowed: self.dock.git_writes_allowed(),
            loaded: self.dock.git.is_some(),
            commit_draft: self.dock.commit_draft.clone(),
            checked_count: self.dock.checked.len() as f64,
            discard_confirm: self
                .dock
                .discard_confirm
                .as_ref()
                .map(|paths| paths.join(", "))
                .unwrap_or_default(),
            error: self.dock.error.clone().unwrap_or_default(),
            folder: self.dock.folder.clone(),
            history_query: self.dock.history_query.clone(),
            history_failures_only: self.dock.history_failures_only,
            merge_method: if self.dock.merge_method.is_empty() {
                "squash".to_string()
            } else {
                self.dock.merge_method.clone()
            },
            preview_target: self.dock.preview_target.clone().unwrap_or_default(),
            comment_path: self.comment_path.clone(),
            comment_line: f64::from(self.comment_line),
            comment_label: if self.comment_line == 0 {
                self.comment_path.clone()
            } else {
                format!(
                    "{}:{} ({})",
                    self.comment_path, self.comment_line, self.comment_side
                )
            },
            comment_draft: self.comment_draft.clone(),
            diff_comment_count: self.dock.diff_comments.len() as f64,
            git_log_loaded: self.m8.git_log.is_some(),
        }
        .to_value()
    }

    pub(crate) fn m7_file_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .entries
                .iter()
                .map(|e| {
                    shapes::M7FileRow {
                        icon: self.row_icon(
                            &e.name,
                            if matches!(e.kind, koko_protocol::dock::FileEntryKind::Directory) {
                                RowEntry::Folder
                            } else {
                                RowEntry::File
                            },
                        ),
                        key: e.path.clone(),
                        name: e.name.clone(),
                        path: e.path.clone(),
                        is_dir: matches!(e.kind, koko_protocol::dock::FileEntryKind::Directory),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    pub(crate) fn m7_editor_value(&self) -> Value {
        let tab = self.dock.editor_tabs.get(self.dock.active_editor);
        shapes::M7EditorState {
            path: tab.map(|t| t.path.clone()).unwrap_or_default(),
            content: tab.map(|t| t.content.clone()).unwrap_or_default(),
            read_only: tab.is_some_and(|t| t.read_only),
            save_state: match tab.map(|t| t.save) {
                Some(koko_core::dock::SaveState::Dirty) => "dirty",
                Some(koko_core::dock::SaveState::Saving) => "saving",
                Some(koko_core::dock::SaveState::Conflict) => "conflict",
                Some(koko_core::dock::SaveState::Failed) => "failed",
                _ => "clean",
            }
            .to_string(),
        }
        .to_value()
    }

    pub(crate) fn m7_editor_tab_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .editor_tabs
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    shapes::M7EditorTabRow {
                        icon: self.row_icon(&t.path, RowEntry::File),
                        key: t.path.clone(),
                        path: t.path.clone(),
                        active: i == self.dock.active_editor,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    pub(crate) fn m7_history_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .history_rows()
                .into_iter()
                .map(|e| {
                    shapes::M7HistoryRow {
                        key: format!("history-{}", e.id),
                        command: e.display_command.clone(),
                        cwd: e.cwd.clone(),
                        exit_code: e.exit_code.map_or(-1.0, f64::from),
                        secret_like: e.secret_like,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    pub(crate) fn m7_pull_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .pull_rows()
                .into_iter()
                .map(|pr| {
                    shapes::M7PullRow {
                        key: format!("pr-{}", pr.number),
                        number: pr.number as f64,
                        title: pr.title.clone(),
                        url: pr.url.clone(),
                        is_draft: pr.is_draft,
                        head: pr.head.clone(),
                        base: pr.base.clone(),
                        queue_label: koko_core::dock::DockState::queue_label(pr)
                            .unwrap_or_default(),
                        checks_label: pr.checks_summary.as_ref().map_or_else(String::new, |c| {
                            format!(
                                "{}/{} checks{}",
                                c.passed,
                                c.total,
                                if c.failed > 0 {
                                    format!(", {} failed", c.failed)
                                } else {
                                    String::new()
                                }
                            )
                        }),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    pub(crate) fn m7_preview_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .preview_servers
                .iter()
                .map(|srv| {
                    shapes::M7PreviewRow {
                        key: srv.url.clone(),
                        url: srv.url.clone(),
                        port: f64::from(srv.port),
                        title: srv.title.clone().unwrap_or_default(),
                        framework: srv.framework.clone().unwrap_or_default(),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    pub(crate) fn m7_change_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .change_rows()
                .into_iter()
                .map(|f| {
                    shapes::M7ChangeRow {
                        icon: self.row_icon(&f.path, RowEntry::File),
                        key: f.path.clone(),
                        path: f.path.clone(),
                        old_path: f.old_path.clone().unwrap_or_default(),
                        staged: f.staged,
                        unstaged: f.unstaged,
                        untracked: f.untracked,
                        conflicted: f.conflicted,
                        checked: self.dock.checked.contains(&f.path),
                        can_stage: f.can_stage(),
                        can_unstage: f.can_unstage(),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    pub(crate) fn m7_stash_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .stashes
                .iter()
                .map(|stash| {
                    shapes::M7StashRow {
                        key: format!("stash-{}", stash.index),
                        index: f64::from(stash.index),
                        message: stash.message.clone(),
                        created_at: stash.created_at as f64,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    pub(crate) fn m7_diff_comment_rows_value(&self) -> Value {
        Value::list(
            self.dock
                .diff_comments
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    shapes::M7DiffCommentRow {
                        key: format!("diff-comment-{i}"),
                        index: i as f64,
                        label: if c.line == 0 {
                            c.path.clone()
                        } else {
                            format!("{}:{} ({})", c.path, c.line, c.side)
                        },
                        body: c.body.clone(),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    pub(crate) fn patch_line_rows_value(&self) -> Value {
        Value::list(
            koko_core::dock::parse_patch_lines(&self.shell.changes.patch_text)
                .into_iter()
                .enumerate()
                .map(|(i, l)| {
                    shapes::PatchLineRow {
                        key: format!("patch-{i}"),
                        line: f64::from(l.line),
                        side: l.side,
                        kind: l.kind,
                        text: l.text,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    pub(crate) fn m7_git_log_rows_value(&self) -> Value {
        let Some((_, result)) = &self.m8.git_log else {
            return Value::list(Vec::new());
        };
        Value::list(
            koko_core::projects::graph_rows(&result.commits)
                .into_iter()
                .zip(&result.commits)
                .map(|(row, entry)| {
                    shapes::M7GitLogRow {
                        key: entry.hash.clone(),
                        hash: row.short_hash,
                        subject: row.subject,
                        author: row.author,
                        date: entry.date.clone(),
                        refs: row.refs.join(", "),
                        is_head: row.is_head,
                        is_merge: row.is_merge,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Issues `git.log` for the selected thread (changes panel
    /// open / history refresh). No thread or not live: no
    /// call. Params are recorded via `begin_git_log` like the
    /// graph fetch, so the folded page seeds paging with the
    /// dock's own unsearched query: load-more then pages that
    /// same query, and the graph footer stays closed while a
    /// graph search text differs from it. Recording also
    /// supersedes any graph page in flight (latest `git.log`
    /// seq wins in the link; a page that still folds drops on
    /// the unexpected offset), so no separate unstick is
    /// needed.
    pub(crate) fn request_git_log(&mut self, store: &mut Store) {
        let Some(thread_id) = self.selected_id.clone() else {
            return;
        };
        if !self.link.is_live() {
            return;
        }
        let params = projects::dock_git_log_params(&thread_id);
        if let Some(effect) = self.m8.begin_git_log(params) {
            let out = self.link.call_m8(effect.method, effect.params);
            self.send_frames(store, &out.send);
        }
    }

    /// Folds one link event into dock state (M7): typed dock
    /// results/failures/notifications become reducer intents;
    /// reducer effects and mutation follow-ups dispatch back
    /// through the link's typed dock pendings.
    pub(crate) fn fold_dock(&mut self, store: &Store, event: &LinkEvent) -> Vec<String> {
        // A dock answer/failure settles the oldest counted
        // mutation for its dock and method (answers settle
        // in issue order), releasing its double-press
        // guard. A read's answer names no counted entry
        // and settles nothing.
        let answered = match event {
            LinkEvent::Dock {
                method, context, ..
            }
            | LinkEvent::DockFailed {
                method, context, ..
            } => Some((*method, dock::split_context(context.as_deref()).0)),
            _ => None,
        };
        if let Some((method, key)) = &answered
            && let Some(pos) = self
                .dock_mutation_calls
                .iter()
                .position(|(counted_key, sent, _)| counted_key == key && sent == method)
        {
            self.dock_mutation_calls.remove(pos);
        }
        let mut frames = Vec::new();
        // A daemon preview request opens the shell dock preview tab,
        // not just core dock state.
        // A preview asked for another thread (or naming
        // no target) must not hijack the open dock: the
        // shell tab opened regardless, and the core intent
        // below folded into the current dock the same way.
        let preview_here = match event {
            LinkEvent::PreviewOpenRequested(note) => {
                !note.target.trim().is_empty()
                    && self
                        .selected_id
                        .as_deref()
                        .is_some_and(|id| same_id(id, &note.thread_id))
            }
            _ => true,
        };
        if preview_here && let LinkEvent::PreviewOpenRequested(note) = event {
            let title = note
                .title
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .unwrap_or("Preview")
                .to_string();
            frames.extend(self.shell_dock_open_tab(
                shell_ui::TabKind::Preview,
                title,
                note.target.trim().to_string(),
            ));
        }
        self.dock_switch();
        if preview_here && let Some((key, intent)) = dock::dock_intent(event) {
            use koko_core::dock::{DockIntent, SaveState};
            let here = key.is_empty() || key == self.dock_key;
            // A generated commit draft answers the draft
            // showing when it was asked: if the draft was
            // edited meanwhile, the answer is stale and
            // must not overwrite the newer text. Any
            // other commit-draft answer/failure settles
            // its ask the same way.
            let mut drop_intent = false;
            if let DockIntent::EditCommitDraft(_) = &intent {
                if let Some(pos) = self
                    .dock_commit_draft_asked
                    .iter()
                    .position(|(asked_key, _)| *asked_key == key)
                {
                    let (_, asked_draft) = self.dock_commit_draft_asked.remove(pos);
                    let current = if here {
                        self.dock.commit_draft.clone()
                    } else {
                        self.dock_cache
                            .get(&key)
                            .map(|state| state.commit_draft.clone())
                            .unwrap_or_default()
                    };
                    drop_intent = current != asked_draft;
                }
            } else if answered
                .is_some_and(|(method, _)| method == koko_protocol::methods::git::COMMIT_DRAFT)
                && let Some(pos) = self
                    .dock_commit_draft_asked
                    .iter()
                    .position(|(asked_key, _)| *asked_key == key)
            {
                self.dock_commit_draft_asked.remove(pos);
            }
            // A save that failed while newer edits sit
            // Dirty in the tab: the failure settles the
            // write it names, not those edits, so the tab
            // goes back to Dirty and autosave retries the
            // newer buffer (its expected version is
            // still current — the failed write created
            // none). No edit meanwhile reads Saving and
            // stays Failed.
            let failed_dirty = match &intent {
                DockIntent::EditorSaveFailed { path, .. } => {
                    let dirty = |state: &koko_core::dock::DockState| {
                        state
                            .editor_tabs
                            .iter()
                            .any(|t| t.path.trim() == path.trim() && t.save == SaveState::Dirty)
                    };
                    (if here {
                        dirty(&self.dock)
                    } else {
                        self.dock_cache.get(&key).is_some_and(dirty)
                    })
                    .then(|| path.clone())
                }
                _ => None,
            };
            if !drop_intent {
                // Late result for a dock the person left: park it in
                // that dock instead of folding into the selected one.
                // Empty key = notification, folds into current dock.
                if here {
                    frames.extend(self.apply_dock_intent(store, intent));
                } else {
                    let state = self.dock_cache.entry(key.clone()).or_default();
                    let _ = koko_core::dock::reduce(state, intent);
                }
            }
            if let Some(path) = failed_dirty {
                let state = if here {
                    &mut self.dock
                } else {
                    self.dock_cache.entry(key).or_default()
                };
                if let Some(tab) = state
                    .editor_tabs
                    .iter_mut()
                    .find(|t| t.path.trim() == path.trim())
                {
                    tab.save = SaveState::Dirty;
                }
            }
        }
        if let Some((key, effect)) = dock::follow_up_effect(event)
            && key == self.dock_key
        {
            let ctx = self.dock_context();
            frames.extend(dock::dispatch_effect(&mut self.link, &effect, &self.dock, &ctx).send);
            self.announce();
        }
        frames
    }
}
