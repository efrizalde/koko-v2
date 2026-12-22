//! Attention items, toasts, bell, archive, and approval toast bodies.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

/// How complete the thread-org list behind a snooze-wake
/// scan is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OrgScan {
    /// The full org list: seen entries it no longer carries
    /// are pruned.
    Full,
    /// A single-thread update: absence proves nothing, so
    /// seen entries are kept.
    Partial,
}

impl Koko {
    /// Finds a thread by id (live list, then the archived snapshot).
    pub(crate) fn shell_thread(&self, thread_id: &str) -> Option<&ThreadSummary> {
        self.threads
            .iter()
            .find(|thread| thread.id == thread_id)
            .or_else(|| {
                self.shell
                    .archived_selected
                    .as_ref()
                    .filter(|thread| thread.id == thread_id)
            })
    }

    /// The top-level root of a (possibly delegated) thread.
    pub(crate) fn shell_root_thread<'a>(&'a self, thread: &'a ThreadSummary) -> &'a ThreadSummary {
        let mut current = thread;
        for _ in 0..16 {
            match &current.parent_thread_id {
                Some(parent) => match self.shell_thread(parent) {
                    Some(next) => current = next,
                    None => break,
                },
                None => break,
            }
        }
        current
    }

    /// Current attention items (core math over live signals).
    #[must_use]
    pub fn shell_attention_items(&self) -> Vec<AttentionItem> {
        attention_items(
            &self.threads,
            &self.activity,
            &self.unread,
            &self.attention_dismissals,
        )
    }

    /// Selects a thread: clears unread, withdraws its sticky
    /// toasts, swaps dock memory, opens the transcript.
    pub fn shell_select_thread(&mut self, thread_id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        // An empty id names no thread; selecting it would
        // wipe the open transcript and draft selection.
        if !crate::is_canonical_id(thread_id) {
            return frames;
        }
        if let Some(previous) = self.selected_id.as_deref()
            && previous != thread_id
        {
            self.shell.prev_selected_id = Some(previous.to_string());
            self.shell.dock.save_thread(previous);
            // Coordinator context tokens answer the previous
            // thread's coordinator; a refresh still in
            // flight must not land them on this one.
            self.shell.coord_context_tokens = None;
            self.shell.coord_refreshing = false;
            self.invalidate_surface("coordinator.refresh");
            // A harness switch / redo-setup still in flight
            // answers the thread since left: its answer must
            // not select the coordinator over this selection
            // or paint its error here.
            self.invalidate_surface("coordinator.switch");
        }
        self.unread.remove(thread_id);
        self.shell.toasts.retain(|toast| {
            !(toast.kind.is_sticky() && toast.thread_id.as_deref() == Some(thread_id))
        });
        if self
            .shell
            .archived_selected
            .as_ref()
            .is_some_and(|thread| thread.id != thread_id)
        {
            self.shell.archived_selected = None;
        }
        self.selected_id = Some(thread_id.to_string());
        self.draft_project_id = None;
        self.draft_chosen = true;
        self.shell.draft = CoordinatorDraft {
            purpose: DraftPurpose::Thread,
            project_id: None,
            project_name: None,
        };
        self.transcript = Some(TranscriptState::new(thread_id));
        self.transcript_dirty = false;
        self.shell.dock.load_thread(thread_id);
        if self.shell.find.thread_id != thread_id {
            self.shell.find = FindUi {
                open: self.shell.find.open,
                thread_id: thread_id.to_string(),
                ..FindUi::default()
            };
        }
        if self.shell.changes.thread_id != thread_id {
            self.shell.changes.reset_for_thread(thread_id);
        }
        if self.shell.dock.open && self.shell.dock.active_panel == ShellPanel::Changes {
            frames.extend(self.shell_changes_refresh());
            frames.extend(self.git_graph_fetch());
        }
        // As Changes: an open tasks/explorer panel answers
        // the selected thread/project, so switching
        // refetches instead of showing the previous
        // thread's tasks or project's files.
        if self.shell.dock.open
            && matches!(
                self.shell.dock.active_panel,
                ShellPanel::Agents | ShellPanel::Activity | ShellPanel::Tasks
            )
            && self.shell.tasks_thread != thread_id
        {
            frames.extend(self.shell_tasks_fetch());
        }
        if self.shell.dock.open && self.shell.dock.active_panel == ShellPanel::Explorer {
            let query = self.shell.explorer_query.clone();
            frames.extend(self.shell_explorer_search(query));
        }
        if self.link.is_live() {
            frames.extend(self.link.open_thread(thread_id).send);
        }
        frames.extend(self.on_surface_changed());
        frames
    }

    /// Opens a draft surface (thread or coordinator purpose).
    pub fn shell_open_draft(
        &mut self,
        project_id: Option<String>,
        purpose: DraftPurpose,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        if let Some(previous) = self.selected_id.as_deref() {
            self.shell.dock.save_thread(previous);
        }
        self.selected_id = None;
        self.draft_chosen = true;
        self.transcript = None;
        self.shell.archived_selected = None;
        let project_name = project_id
            .as_deref()
            .and_then(|id| self.projects.iter().find(|project| project.id == id))
            .map(|project| project.name.clone());
        self.shell.draft = CoordinatorDraft {
            purpose,
            project_id: project_id.clone(),
            project_name,
        };
        self.draft_project_id = project_id;
        if self.link.is_live() {
            frames.extend(self.link.close_thread().send);
        }
        frames.extend(self.on_surface_changed());
        frames
    }

    /// The composer draft key for a coordinator draft, when one
    /// is active (the parent's `composer_key` checks this first).
    #[must_use]
    pub fn shell_coordinator_draft_key(&self) -> Option<String> {
        if self.selected_id.is_none() && self.shell.draft.purpose == DraftPurpose::Coordinator {
            Some(self.shell.draft.draft_key())
        } else {
            None
        }
    }

    /// Pushes a toast, capping the visible stack at three
    /// (oldest non-sticky evicted first). Returns the toast id.
    #[allow(clippy::too_many_arguments, reason = "mirrors wire params")]
    pub fn shell_push_toast(
        &mut self,
        store: &Store,
        kind: ToastKind,
        title: String,
        body: String,
        thread_id: Option<String>,
        action: ToastAction,
        ttl_ms: Option<f64>,
    ) -> u64 {
        self.shell.toast_seq += 1;
        let id = self.shell.toast_seq;
        let os_post = kind.is_agent() && !self.shell.window_focused;
        if os_post && let Some(thread_id) = &thread_id {
            self.shell.os_notice = Some(OsNotice {
                thread_id: thread_id.clone(),
                title: title.clone(),
                body: body.clone(),
            });
        }
        self.shell.toasts.push(Toast {
            id,
            kind,
            title,
            body,
            thread_id,
            action,
            created_ms: crate::host::monotonic_ms(store),
            ttl_ms,
            os_post,
        });
        while self.shell.toasts.len() > MAX_VISIBLE_TOASTS {
            let evict = self
                .shell
                .toasts
                .iter()
                .position(|toast| !toast.kind.is_sticky())
                .unwrap_or(0);
            self.shell.toasts.remove(evict);
        }
        id
    }

    /// Expires toasts by the monotonic clock; true when the
    /// stack changed (the parent announces).
    pub fn shell_tick(&mut self, store: &Store) -> bool {
        let now = crate::host::monotonic_ms(store);
        let before = self.shell.toasts.len();
        self.shell
            .toasts
            .retain(|toast| toast.ttl_ms.is_none_or(|ttl| now - toast.created_ms < ttl));
        self.shell.toasts.len() != before
    }

    /// Whether an agent toast may show for a thread right now.
    pub(crate) fn shell_agent_toast_allowed(&self, root_id: &str) -> bool {
        if !self.shell.notifications_enabled {
            return false;
        }
        !(self.shell.window_focused && self.selected_id.as_deref() == Some(root_id))
    }

    /// Agent-toast title/body context: delegated children
    /// announce on their root thread.
    pub(crate) fn shell_toast_context(&self, thread: &ThreadSummary) -> (String, String, String) {
        let root = self.shell_root_thread(thread);
        let agent = provider_label(&thread.provider.kind);
        if root.id == thread.id {
            (root.id.clone(), thread_title(root), agent)
        } else {
            (
                root.id.clone(),
                format!(
                    "{} \u{b7} {} needs your input",
                    thread_title(root),
                    thread_title(thread)
                ),
                agent,
            )
        }
    }

    /// Folds one daemon event into toasts + unread. The parent
    /// calls this from its event fold (after `upsert_thread`).
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub fn shell_on_event(&mut self, store: &Store, event: &RawEvent) -> Vec<String> {
        let mut frames = Vec::new();
        // The transcript/composer folds canonicalize the
        // raw event's thread id and kind; this fold matched
        // both verbatim, so a padded spelling dropped the
        // toast/unread, left a resolved approval's sticky
        // toast up, and wedged the handoff dialog sending.
        // A blank id names no thread.
        let Some(thread_id) = event.thread_id.as_deref().and_then(crate::canonical_id) else {
            return frames;
        };
        let kind = event.kind.as_deref().unwrap_or_default().trim();
        if matches!(kind, "turn_completed" | "turn_failed")
            && self.selected_id.as_deref() == Some(thread_id.as_str())
            && self.shell.dock.open
            && self.shell.dock.active_panel == ShellPanel::Changes
        {
            frames.extend(self.shell_changes_refresh());
        }
        let dedupe = format!("{thread_id}:{}:{kind}", event.seq);
        match kind {
            "turn_completed" => {
                let completed =
                    event.body.get("stop_reason").and_then(Json::as_str) == Some("completed");
                if !completed {
                    return frames;
                }
                let Some(thread) = self.shell_thread(&thread_id).cloned() else {
                    return frames;
                };
                if !thread.is_child() && self.selected_id.as_deref() != Some(&thread_id) {
                    self.unread.insert(thread_id.clone());
                    self.shell.persist_dirty = true;
                }
                let (root_id, title, _agent) = self.shell_toast_context(&thread);
                if self.shell_agent_toast_allowed(&root_id) && self.shell.announced.insert(dedupe) {
                    self.shell_push_toast(
                        store,
                        ToastKind::Done,
                        title,
                        "Finished working".to_string(),
                        Some(root_id),
                        ToastAction::OpenThread,
                        Some(TOAST_TTL_MS),
                    );
                }
            }
            "turn_failed" => {
                let Some(thread) = self.shell_thread(&thread_id).cloned() else {
                    return frames;
                };
                let body = event
                    .body
                    .get("problem")
                    .and_then(|problem| problem.get("title"))
                    .and_then(Json::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        let error = event
                            .body
                            .get("error")
                            .and_then(Json::as_str)
                            .unwrap_or("The turn failed.");
                        format!("Failed: {error}")
                    });
                let (root_id, title, _agent) = self.shell_toast_context(&thread);
                if self.shell_agent_toast_allowed(&root_id) && self.shell.announced.insert(dedupe) {
                    self.shell_push_toast(
                        store,
                        ToastKind::Failed,
                        title,
                        body,
                        Some(root_id),
                        ToastAction::OpenThread,
                        Some(TOAST_TTL_MS),
                    );
                }
            }
            "approval_requested" | "user_input_requested" => {
                let Some(thread) = self.shell_thread(&thread_id).cloned() else {
                    return frames;
                };
                let (root_id, title, agent) = self.shell_toast_context(&thread);
                if !self.shell_agent_toast_allowed(&root_id) || !self.shell.announced.insert(dedupe)
                {
                    return frames;
                }
                let (toast_kind, body) = approval_toast_body(&event.body, &agent, &title);
                self.shell_push_toast(
                    store,
                    toast_kind,
                    title,
                    body,
                    Some(root_id),
                    ToastAction::OpenThread,
                    None,
                );
            }
            "approval_resolved" => {
                self.shell.toasts.retain(|toast| {
                    !(toast.kind.is_sticky()
                        && toast.thread_id.as_deref() == Some(thread_id.as_str()))
                });
            }
            "account_wait_ended" => {
                if event.body.get("cancelled").and_then(Json::as_bool) == Some(true) {
                    return frames;
                }
                let Some(thread) = self.shell_thread(&thread_id).cloned() else {
                    return frames;
                };
                let body = event
                    .body
                    .get("text")
                    .and_then(Json::as_str)
                    .unwrap_or_default()
                    .to_string();
                if body.is_empty() {
                    return frames;
                }
                let (root_id, title, _agent) = self.shell_toast_context(&thread);
                if self.shell_agent_toast_allowed(&root_id) && self.shell.announced.insert(dedupe) {
                    self.shell_push_toast(
                        store,
                        ToastKind::Resumed,
                        title,
                        body,
                        Some(root_id),
                        ToastAction::OpenThread,
                        Some(TOAST_TTL_MS),
                    );
                }
            }
            "thread_created"
                if self.shell.pending_handoff_thread.as_deref() == Some(&thread_id) =>
            {
                self.shell.pending_handoff_thread = None;
                // The seeded create landed: close the
                // dialog instead of leaving it open and
                // sending (rows disabled) over the new
                // thread, as fork confirm closes on success.
                self.shell.handoff = None;
                return self.shell_select_thread(&thread_id);
            }
            _ => {}
        }
        if self.shell.announced.len() > 8192 {
            let keep: Vec<String> = self.shell.announced.iter().skip(4096).cloned().collect();
            self.shell.announced = keep.into_iter().collect();
        }
        frames
    }

    /// Folds a settings document change (notifications gate).
    pub fn shell_on_settings_changed(&mut self, settings: &Json) {
        if let Some(enabled) = settings.get("notifications").and_then(Json::as_bool) {
            self.shell.notifications_enabled = enabled;
        }
    }

    /// Bell press: toggles the attention filter.
    pub fn shell_bell_toggle(&mut self) {
        self.filter.attention = !self.filter.attention;
        self.shell.persist_dirty = true;
    }

    /// Dismiss-all: records each item's `last_seq`, clears unread.
    pub fn shell_dismiss_all_attention(&mut self) {
        let items = self.shell_attention_items();
        let (unread, dismissals) = dismiss_attention_signals(&items, &self.attention_dismissals);
        self.unread = unread;
        self.attention_dismissals = dismissals;
        self.shell.persist_dirty = true;
    }

    /// Marks a thread unread (core signal update).
    pub fn shell_mark_unread(&mut self, thread_id: &str) {
        // An empty id names no thread; marking it would
        // persist a junk "" unread entry.
        if !crate::is_canonical_id(thread_id) {
            return;
        }
        let (unread, dismissals) =
            mark_unread_signals(&self.unread, &self.attention_dismissals, thread_id);
        self.unread = unread;
        self.attention_dismissals = dismissals;
        self.shell.persist_dirty = true;
    }

    /// Snooze wakes that still owe a reminder, as (thread id,
    /// title) pairs; recording them seen is part of the call,
    /// so each snooze reminds at most once. The first scan
    /// after the persisted UI state loads only seeds the seen
    /// map (historical wakes on a fresh client stay silent);
    /// later wakes remind once, including one that landed
    /// while the app was closed. The open thread records seen
    /// without a toast: the reader is already looking at it.
    /// [`OrgScan::Full`] prunes seen entries for threads the
    /// full org list no longer carries. Returns empty until
    /// the UI state has loaded, so a wake is never seeded or
    /// shown against an unloaded seen map.
    pub(crate) fn snooze_wake_reminders(&mut self, scan: OrgScan) -> Vec<(String, String)> {
        if !self.ui_loaded {
            return Vec::new();
        }
        if scan == OrgScan::Full {
            self.snooze_woke_seen
                .retain(|id, _| self.m8.org.contains_key(id));
        }
        let seeding = !self.snooze_woke_baseline;
        let mut reminders = Vec::new();
        // Sorted ids: reminder order never depends on map order.
        let mut ids: Vec<&String> = self.m8.org.keys().collect();
        ids.sort();
        for id in ids {
            let org = &self.m8.org[id];
            let seen = self.snooze_woke_seen.get(id).map(String::as_str);
            if !koko_core::projects::snooze_woke_unseen(Some(org), seen) {
                continue;
            }
            let woke = org.snooze_woke_at.clone().unwrap_or_default();
            self.snooze_woke_seen.insert(id.clone(), woke);
            self.shell.persist_dirty = true;
            if seeding || self.selected_id.as_deref() == Some(id.as_str()) {
                continue;
            }
            let title = self
                .shell_thread(id)
                .map(thread_title)
                .unwrap_or_else(|| "Thread".to_string());
            reminders.push((id.clone(), title));
        }
        if seeding {
            self.snooze_woke_baseline = true;
            self.shell.persist_dirty = true;
        }
        reminders
    }

    /// ⌘⇧A: cycles to the next attention thread and selects it.
    pub fn shell_next_attention(&mut self) -> Vec<String> {
        let items = self.shell_attention_items();
        match next_attention_thread_id(&items, self.selected_id.as_deref()) {
            Some(thread_id) => {
                let thread_id = thread_id.to_string();
                self.shell_select_thread(&thread_id)
            }
            None => Vec::new(),
        }
    }

    /// Archives a thread (Undo toast; the open thread stays on
    /// screen read-only behind the archived bar).
    pub fn shell_archive_thread(&mut self, store: &Store, thread_id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(thread) = self.shell_thread(thread_id).cloned() else {
            return frames;
        };
        // An offline archive drops unsent: removing
        // the thread, bumping the archived count, and
        // toasting "Thread archived" (arming its undo)
        // claimed an archive the daemon never heard
        // of. Nothing changes until it can send.
        if !self.link.is_live() {
            return frames;
        }
        // Tagged per thread: archiving a second thread
        // supersedes nothing about the first, whose answer
        // (above all its failure, which resyncs) must still
        // fold; the undo shares this thread's slot.
        let tag = self.tagged_surface(&format!("threads.archive:{thread_id}"));
        frames.extend(
            self.link
                .surface_call(
                    &tag,
                    methods::threads::ARCHIVE,
                    json!({ "thread_id": thread_id }),
                )
                .send,
        );
        if self.selected_id.as_deref() == Some(thread_id) {
            let mut snapshot = thread.clone();
            snapshot.status = ThreadStatus::Archived;
            self.shell.archived_selected = Some(snapshot);
        }
        self.threads.retain(|candidate| candidate.id != thread_id);
        *self
            .archived_counts
            .entry(thread.project_id.clone())
            .or_insert(0) += 1;
        self.unread.remove(thread_id);
        self.shell_push_toast(
            store,
            ToastKind::Archived,
            "Thread archived".to_string(),
            thread_title(&thread),
            Some(thread_id.to_string()),
            ToastAction::UndoArchive {
                thread_id: thread_id.to_string(),
            },
            Some(ARCHIVE_TOAST_TTL_MS),
        );
        frames
    }

    /// Un-archives a thread.
    pub fn shell_unarchive_thread(&mut self, thread_id: &str) -> Vec<String> {
        // An empty id names no thread to un-archive.
        if !crate::is_canonical_id(thread_id) {
            return Vec::new();
        }
        let tag = self.tagged_surface(&format!("threads.unarchive:{thread_id}"));
        // The archived bar/row clear in the success fold,
        // not here: a failed undo keeps both, matching the
        // thread that stayed archived on the daemon.
        self.link
            .surface_call(
                &tag,
                methods::threads::UNARCHIVE,
                json!({ "thread_id": thread_id }),
            )
            .send
    }

    /// Runs a toast's action button.
    pub fn shell_toast_action(&mut self, store: &Store, toast_id: u64) -> Vec<String> {
        let Some(position) = self
            .shell
            .toasts
            .iter()
            .position(|toast| toast.id == toast_id)
        else {
            return Vec::new();
        };
        // An offline undo drops unsent: removing the
        // toast spent the one undo on it. Opening a
        // thread is local and still goes through.
        if !self.link.is_live()
            && matches!(
                self.shell.toasts[position].action,
                ToastAction::UndoArchive { .. } | ToastAction::UndoSpaceMove { .. }
            )
        {
            return Vec::new();
        }
        let toast = self.shell.toasts.remove(position);
        match toast.action {
            ToastAction::None => Vec::new(),
            ToastAction::OpenThread => match toast.thread_id {
                Some(thread_id) => self.shell_select_thread(&thread_id),
                None => Vec::new(),
            },
            ToastAction::UndoArchive { thread_id } => self.shell_unarchive_thread(&thread_id),
            ToastAction::UndoSpaceMove {
                project_id,
                space_id,
            } => self.shell_move_project_space(
                store,
                &project_id,
                space_id,
                MoveAnnouncement::Silent,
            ),
        }
    }
}

/// Approval/question toast kind + body from an event body. Pure.
#[must_use]
pub fn approval_toast_body(body: &Json, agent: &str, _title: &str) -> (ToastKind, String) {
    let approval = body.get("approval").unwrap_or(body);
    let tool_name = approval
        .get("tool_name")
        .and_then(Json::as_str)
        .unwrap_or_default();
    let questions = approval
        .get("questions")
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    let question_text = questions
        .first()
        .and_then(|question| question.get("question"))
        .and_then(Json::as_str)
        .unwrap_or_default();
    let is_question = !questions.is_empty()
        || matches!(tool_name, "AskUserQuestion" | "koko_ask_user")
        || body.get("questions").is_some();
    if is_question {
        let body = if questions.len() > 1 || question_text.is_empty() {
            format!("{agent} is waiting for your answers")
        } else {
            format!("{agent} is waiting for your answer: {question_text}")
        };
        return (ToastKind::Question, body);
    }
    let summary = approval
        .get("summary")
        .and_then(Json::as_str)
        .unwrap_or_default();
    let body = match tool_name {
        "koko_request_pick" => {
            let label = approval
                .get("input")
                .and_then(|input| input.get("title"))
                .and_then(Json::as_str)
                .unwrap_or(summary);
            format!("{agent} is waiting for your choice in \u{201c}{label}\u{201d}")
        }
        "koko_request_login" => {
            let service = approval
                .get("input")
                .and_then(|input| input.get("service"))
                .and_then(Json::as_str)
                .unwrap_or("the service");
            format!("{agent} is waiting for you to sign in to {service}")
        }
        "koko_request_secret" => {
            let label = approval
                .get("input")
                .and_then(|input| input.get("label"))
                .and_then(Json::as_str)
                .unwrap_or("a secret");
            format!("{agent} is waiting for {label}")
        }
        _ if !summary.is_empty() => format!("Needs approval: {summary}"),
        _ => format!("{agent} is waiting for your approval"),
    };
    (ToastKind::Approval, body)
}
