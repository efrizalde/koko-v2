//! Completion picks, send/queue/steer delivery, recall.

use super::*;

impl Koko {
    /// Applies a completion pick.
    pub fn composer_pick(&mut self, store: &mut Store, index: usize) -> Vec<String> {
        let mut frames = Vec::new();
        let items = self.completion_items();
        let Some(item) = items.get(index).cloned() else {
            return frames;
        };
        let Some(trigger) = self.composer.trigger.clone() else {
            return frames;
        };
        let key = self.composer_key();
        let text = self.draft().map_or_else(String::new, |d| d.text.clone());
        let caret = self.composer.caret;
        match &item.action {
            CompletionAction::File { path } => {
                self.composer
                    .refs
                    .entry(key.clone())
                    .or_default()
                    .file_paths
                    .insert(path.clone());
                let (new_text, new_caret) =
                    insert_token(&text, &trigger, caret, &format!("@{path}"));
                self.set_draft_text(&key, new_text, new_caret);
            }
            CompletionAction::Thread {
                thread_id,
                title,
                project_id,
                project_name,
            } => {
                let refs = self.composer.refs.entry(key.clone()).or_default();
                let taken: BTreeSet<String> = refs
                    .thread_refs
                    .iter()
                    .filter(|r| r.thread_id != *thread_id)
                    .map(|r| r.token.clone())
                    .collect();
                let token = thread_token(title, Some(project_name), &taken);
                refs.thread_refs.retain(|r| r.thread_id != *thread_id);
                refs.thread_refs.push(ThreadRef {
                    token: token.clone(),
                    thread_id: thread_id.clone(),
                    title: title.clone(),
                    project_id: project_id.clone(),
                });
                let (new_text, new_caret) = insert_token(&text, &trigger, caret, &token);
                self.set_draft_text(&key, new_text, new_caret);
            }
            CompletionAction::Skill { name, .. } => {
                let (new_text, new_caret) =
                    insert_token(&text, &trigger, caret, &format!("${name}"));
                self.set_draft_text(&key, new_text, new_caret);
            }
            CompletionAction::Plugin {
                name,
                path,
                display_name,
            } => {
                let refs = self.composer.refs.entry(key.clone()).or_default();
                let taken: BTreeSet<String> = refs
                    .mention_refs
                    .iter()
                    .filter(|r| r.path != *path)
                    .map(|r| r.token.clone())
                    .collect();
                let label = display_name.as_deref().unwrap_or(name);
                let token = mention_token(label, &taken);
                refs.mention_refs.retain(|r| r.path != *path);
                refs.mention_refs.push(MentionRef {
                    token: token.clone(),
                    name: name.clone(),
                    path: path.clone(),
                    display_name: display_name.clone(),
                });
                let (new_text, new_caret) = insert_token(&text, &trigger, caret, &token);
                self.set_draft_text(&key, new_text, new_caret);
            }
            CompletionAction::Attachment { label } => {
                let (new_text, new_caret) =
                    insert_token(&text, &trigger, caret, &format!("@{label}"));
                self.set_draft_text(&key, new_text, new_caret);
            }
            CompletionAction::NativeCommand { invocation } => {
                let (new_text, new_caret) =
                    insert_token(&text, &trigger, caret, &format!("/{invocation}"));
                self.set_draft_text(&key, new_text, new_caret);
            }
            CompletionAction::RemoveToken { token } => {
                let new_text = remove_token(&text, token);
                let new_caret = utf16_len(&new_text);
                self.set_draft_text(&key, new_text, new_caret);
            }
            CompletionAction::LocalCommand(cmd) => {
                // Delete the trigger text, then run the handler.
                let byte_start = koko_core::composer::utf16_to_byte(&text, trigger.start_utf16);
                let byte_caret = koko_core::composer::utf16_to_byte(&text, caret);
                let mut new_text = text[..byte_start].to_string();
                new_text.push_str(&text[byte_caret..]);
                self.set_draft_text(&key, new_text, trigger.start_utf16);
                frames.extend(self.run_local_command(store, *cmd));
            }
        }
        self.composer.trigger = None;
        self.composer.at_filter = None;
        self.composer.persist_dirty = true;
        frames.extend(self.refresh_completion());
        frames
    }

    pub(crate) fn set_draft_text(&mut self, key: &str, text: String, caret_utf16: usize) {
        self.composer
            .drafts
            .entry(key.to_string())
            .or_default()
            .text = text.clone();
        self.restore_editor(text, caret_utf16);
    }

    /// Runs a local `/` command handler.
    fn run_local_command(&mut self, store: &mut Store, cmd: LocalCommand) -> Vec<String> {
        self.shell_run_local_command(store, cmd)
    }

    /// Surface switch bookkeeping: restore draft, load target,
    /// queue, branches, providers.
    pub fn on_surface_changed(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        self.composer.feedback.clear();
        self.composer.workspace_line.clear();
        self.restore_from_draft();
        if let Some(id) = self.selected_id.clone() {
            frames.extend(self.link.target_get(&id).send);
            frames.extend(self.link.queue_list(&id).send);
            // Target falls back to the thread's own settings until
            // target.get answers.
            if let Some(thread) = self.selected_thread().cloned() {
                self.composer.target = ComposerTarget {
                    provider: thread.provider.clone(),
                    model: thread.model.clone(),
                    effort: thread.effort.clone(),
                    mode: thread.permission_mode,
                    ..ComposerTarget::default()
                };
            }
            self.composer.usage = UsageProjection::default();
            self.composer.provider_commands.clear();
            self.composer.queue = QueueState::default();
        } else {
            // The tray (and usage/commands) belong to the
            // open thread: left set, the previous thread's
            // queue painted over the draft surface and its
            // editing row consumed the draft send below.
            self.composer.queue = QueueState::default();
            self.composer.usage = UsageProjection::default();
            self.composer.provider_commands.clear();
            if let Some(project_id) = self.composer_project() {
                frames.extend(self.link.git_branches(&project_id).send);
            } else {
                self.composer.branches.clear();
                self.composer.branch_current.clear();
            }
        }
        frames.extend(
            self.link
                .providers_list(
                    self.composer_project().as_deref(),
                    koko_client::link::ProviderRefresh::Cached,
                )
                .send,
        );
        frames.extend(self.refresh_completion());
        frames
    }

    /// The send path (draft create / send / steer / queue).
    pub fn composer_send(&mut self, store: &Store, mode: SendMode) -> Vec<String> {
        let mut frames = Vec::new();
        let gate = self.gate();
        if !gate.enabled {
            self.composer.feedback = gate.reason.unwrap_or_default();
            return frames;
        }
        self.composer.feedback.clear();
        let key = self.composer_key();
        let draft = self.draft().cloned().unwrap_or_default();
        if self.shell_coordinator_draft_key().is_some() {
            let content = if draft.text.trim().is_empty() && !draft.attachments.is_empty() {
                DraftContent::ImageOnly
            } else {
                DraftContent::Text
            };
            match self.shell_coordinator_send(store, &draft.text, content) {
                Ok(frames) => return frames,
                Err(reason) => {
                    self.composer.feedback = reason;
                    return frames;
                }
            }
        }
        let refs = self.refs();
        let parts = assemble_parts(&draft, &refs, &self.all_skills());
        let message = UserMessage {
            parts: parts.clone(),
        };
        let now_ms = crate::host::unix_ms(store) as i64;
        // Editing a queued message: replace it in place.
        // A row delivered/removed elsewhere while the draft
        // was open is a ghost: updating it would resurrect
        // it, and clearing the draft into no send loses the
        // text, so the send falls through as a new message.
        if let Some(editing_id) = self.composer.queue.editing.clone() {
            let live_row =
                self.selected_id.clone().filter(|thread_id| {
                    self.composer.queue.items.iter().any(|item| {
                        item.id == editing_id && crate::same_id(&item.thread_id, thread_id)
                    })
                });
            self.composer.queue.editing = None;
            if let Some(thread_id) = live_row {
                let queued = QueuedMessage {
                    id: editing_id,
                    thread_id,
                    message,
                };
                let prior = self
                    .composer
                    .queue
                    .items
                    .iter()
                    .find(|item| item.id == queued.id)
                    .cloned();
                let index = self
                    .composer
                    .queue
                    .items
                    .iter()
                    .position(|item| item.id == queued.id)
                    .unwrap_or(0);
                self.composer.queue.upsert(queued.clone());
                self.record_queue_pending(QueuePendingKind::Update, queued.clone(), prior, index);
                frames.extend(self.link.queue_update(&queued).send);
                self.clear_draft(&key);
                return frames;
            }
        }
        if self.selected_id.is_none() {
            // Draft create.
            let target = self.composer.draft_target.clone();
            let thread_id = self.next_id(store);
            let message_id = self.next_id(store);
            let params = ThreadsCreateParams {
                pin_account: target.account_override,
                project_id: self.composer_project(),
                provider: target.provider.clone(),
                model: target.model.clone(),
                effort: target.effort.clone(),
                permission_mode: Some(target.mode),
                use_worktree: if self.composer_project().is_some() {
                    Some(self.composer.use_worktree)
                } else {
                    None
                },
                base_branch: self.composer.base_branch.clone(),
                title: None,
                message: Some(message),
                thread_id: Some(thread_id.clone()),
                message_id: Some(message_id.clone()),
                members: None,
                base_branches: None,
            };
            self.composer.create_pending = Some(CreatePending {
                thread_id: thread_id.clone(),
                message_id: message_id.clone(),
                parts: parts.clone(),
                key: key.clone(),
            });
            self.pending_sends.add(PendingSend {
                message_id,
                thread_id,
                parts,
                state: PendingState::Sending,
                delivery: Delivery::Send,
                created_ms: now_ms,
            });
            frames.extend(self.link.create_thread(&params).send);
            self.clear_draft(&key);
            return frames;
        }
        let Some(thread_id) = self.selected_id.clone() else {
            return frames;
        };
        let target = self.composer.target.clone();
        let delivery = delivery_for(
            if self.composer_running() {
                TurnState::Running
            } else {
                TurnState::Idle
            },
            if mode == SendMode::Steer {
                SteerRequest::Requested
            } else {
                SteerRequest::NotRequested
            },
            &target.provider.kind,
        );
        let message_id = self.next_id(store);
        match delivery {
            Delivery::Send => {
                self.pending_sends.add(PendingSend {
                    message_id: message_id.clone(),
                    thread_id: thread_id.clone(),
                    parts,
                    state: PendingState::Sending,
                    delivery,
                    created_ms: now_ms,
                });
                frames.extend(
                    self.link
                        .send_message(&thread_id, &message, &message_id)
                        .send,
                );
            }
            Delivery::Steer => {
                self.pending_sends.add(PendingSend {
                    message_id: message_id.clone(),
                    thread_id: thread_id.clone(),
                    parts,
                    state: PendingState::Sending,
                    delivery,
                    created_ms: now_ms,
                });
                let queued = QueuedMessage {
                    id: message_id,
                    thread_id,
                    message,
                };
                frames.extend(self.link.steer_message(&queued).send);
            }
            Delivery::Queue => {
                let queued = QueuedMessage {
                    id: message_id,
                    thread_id,
                    message,
                };
                self.composer.queue.upsert(queued.clone());
                self.record_queue_pending(QueuePendingKind::Add, queued.clone(), None, 0);
                frames.extend(self.link.queue_add(&queued).send);
            }
        }
        self.clear_draft(&key);
        frames
    }

    pub(super) fn clear_draft(&mut self, key: &str) {
        // Before the persisted state loads, the cleared
        // entry stands empty as a tombstone: removing it
        // would let the pending load resurrect the
        // file's copy of a draft just sent/cleared.
        if self.composer.loaded {
            self.composer.drafts.remove(key);
        } else {
            self.composer
                .drafts
                .insert(key.to_string(), ComposerDraft::default());
        }
        self.composer.refs.remove(key);
        self.composer.trigger = None;
        self.composer.recall_index = None;
        self.restore_editor(String::new(), 0);
        self.composer.persist_dirty = true;
    }

    /// Retries a failed pending send (same message id).
    /// A send still sending/accepted/waiting already
    /// carries its message: resending it behind itself
    /// would duplicate the call the first press made.
    pub fn retry_send(&mut self, store: &Store, message_id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(send) = self.pending_sends.get(message_id).cloned() else {
            return frames;
        };
        if !matches!(send.state, PendingState::Failed { .. }) {
            return frames;
        }
        // Offline the retry frame drops unsent and the
        // bubble reads Sending until the reconnect unwedge
        // fails it again; keep it failed and retryable.
        if !self.link.is_live() {
            self.composer.feedback = "Connection lost. Try again.".to_string();
            return frames;
        }
        let message = UserMessage {
            parts: send.parts.clone(),
        };
        let now_ms = crate::host::unix_ms(store) as i64;
        self.pending_sends.add(PendingSend {
            state: PendingState::Sending,
            delivery: Delivery::Send,
            created_ms: now_ms,
            ..send.clone()
        });
        frames.extend(
            self.link
                .send_message(&send.thread_id, &message, message_id)
                .send,
        );
        frames
    }

    /// Restores a failed draft create into the draft it
    /// cleared. The editor stays live while the create is
    /// in flight (only the send gate disables), so text
    /// typed meanwhile — or a surface switched to since —
    /// must survive: the restored message merges ahead of
    /// the newer draft on its own key instead of replacing
    /// whatever draft is open when the failure lands.
    pub(crate) fn restore_failed_create(&mut self, create: CreatePending, feedback: String) {
        let (restored, restored_refs) = draft_from_parts(&create.parts);
        let key = if create.key.is_empty() {
            self.composer_key()
        } else {
            create.key
        };
        self.merge_restored_draft(key, restored, restored_refs);
        self.composer.feedback = feedback;
    }

    /// Merges a restored message ahead of the draft on
    /// `key` instead of replacing it (see
    /// `restore_failed_create`): the same clobber held for
    /// editing a failed send or a queued message over a
    /// newer draft. Repaints the editor only when `key`
    /// is the open surface.
    pub(crate) fn merge_restored_draft(
        &mut self,
        key: String,
        restored: ComposerDraft,
        restored_refs: DraftRefs,
    ) {
        let current = self.composer.drafts.remove(&key).unwrap_or_default();
        let mut refs = self.composer.refs.remove(&key).unwrap_or_default();
        let draft = if current.is_empty() {
            refs = restored_refs;
            restored
        } else {
            let text = match (
                restored.text.trim().is_empty(),
                current.text.trim().is_empty(),
            ) {
                (true, _) => current.text.clone(),
                (_, true) => restored.text.clone(),
                _ => format!("{}\n\n{}", restored.text, current.text),
            };
            // The newer draft's chips keep their labels; a
            // restored attachment whose label it took is
            // relabelled, or remove/reattach by label would
            // address the wrong copy.
            let mut attachments = current.attachments.clone();
            let mut taken: std::collections::BTreeSet<String> = attachments
                .iter()
                .map(|a| a.label.trim().to_string())
                .collect();
            for mut attachment in restored.attachments {
                if taken.contains(attachment.label.trim()) {
                    attachment.label = next_attachment_label(&attachment.media_type, &taken);
                }
                taken.insert(attachment.label.trim().to_string());
                attachments.push(attachment);
            }
            let mut quotes = current.quotes.clone();
            for quote in restored.quotes {
                if !quotes.iter().any(|q| q.id == quote.id) {
                    quotes.push(quote);
                }
            }
            refs.file_paths.extend(restored_refs.file_paths);
            // A restored token the newer draft already uses
            // for another pick keeps the newer meaning; the
            // restored ref would make the token ambiguous
            // and drop both at assembly.
            for thread_ref in restored_refs.thread_refs {
                if !refs.thread_refs.iter().any(|r| r.token == thread_ref.token) {
                    refs.thread_refs.push(thread_ref);
                }
            }
            for mention_ref in restored_refs.mention_refs {
                if !refs
                    .mention_refs
                    .iter()
                    .any(|r| r.token == mention_ref.token)
                {
                    refs.mention_refs.push(mention_ref);
                }
            }
            ComposerDraft {
                text,
                attachments,
                quotes,
            }
        };
        let text = draft.text.clone();
        let caret = utf16_len(&text);
        self.composer.drafts.insert(key.clone(), draft);
        self.composer.refs.insert(key.clone(), refs);
        if key == self.composer_key() {
            self.restore_editor(text, caret);
        }
        self.composer.persist_dirty = true;
    }

    /// Restores a failed send into its own thread's draft
    /// for editing, merging ahead of any newer draft
    /// there instead of replacing whatever surface is
    /// open when the edit is pressed.
    pub fn edit_send(&mut self, message_id: &str) {
        let Some(send) = self.pending_sends.get(message_id).cloned() else {
            return;
        };
        self.pending_sends.remove(message_id);
        // The bubble is resolved into the draft: a
        // failed steer's suppression ends with it, and
        // the still-queued daemon row returns on the
        // next list instead of staying hidden.
        self.clear_queue_steer_pending(&send.thread_id, message_id);
        let (draft, refs) = draft_from_parts(&send.parts);
        let key = canonical_id(&send.thread_id)
            .map(|id| format!("thread:{id}"))
            .unwrap_or_else(|| self.composer_key());
        self.merge_restored_draft(key, draft, refs);
    }

    /// Prompt recall (↑ older / ↓ newer).
    pub fn recall(&mut self, direction: RecallDirection) {
        let older = direction == RecallDirection::Older;
        let sent: Vec<UserMessage> = self
            .transcript
            .as_ref()
            .map(|s| {
                s.blocks
                    .iter()
                    .filter_map(|b| match b {
                        crate::Block::User { message, .. } => Some(message.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let pending: Vec<&PendingSend> = self
            .selected_id
            .as_deref()
            .map(|id| self.pending_sends.for_thread(id))
            .unwrap_or_default();
        let history = recall_history(&sent, &pending);
        if history.is_empty() {
            return;
        }
        let key = self.composer_key();
        match self.composer.recall_index {
            None => {
                if !older {
                    return;
                }
                self.composer.recall_saved =
                    Some((self.draft().cloned().unwrap_or_default(), self.refs()));
                self.composer.recall_index = Some(0);
            }
            Some(index) => {
                // History can shrink under an open recall (a
                // pending send fails or lands); clamp instead of
                // indexing past the end below.
                let index = index.min(history.len() - 1);
                if older {
                    self.composer.recall_index = Some((index + 1).min(history.len() - 1));
                } else if index == 0 {
                    self.composer.recall_index = None;
                    let (saved, refs) = self.composer.recall_saved.take().unwrap_or_default();
                    let text = saved.text.clone();
                    let caret = utf16_len(&text);
                    self.composer.drafts.insert(key.clone(), saved);
                    self.composer.refs.insert(key, refs);
                    self.restore_editor(text, caret);
                    return;
                } else {
                    self.composer.recall_index = Some(index - 1);
                }
            }
        }
        let index = self.composer.recall_index.unwrap_or(0);
        let message = &history[history.len() - 1 - index];
        let (draft, refs) = draft_from_parts(&message.parts);
        let text = draft.text.clone();
        let caret = if older { 0 } else { utf16_len(&text) };
        self.composer.drafts.insert(key.clone(), draft);
        self.composer.refs.insert(key, refs);
        self.restore_editor(text, caret);
    }

    /// Queue tray actions. Editing loads the queued
    /// message ahead of the open draft (never replacing
    /// it); a row naming another thread is a stale tray
    /// and edits nothing, and re-editing the row already
    /// loaded would merge it twice.
    pub fn queue_edit(&mut self, id: &str) {
        if self.composer.queue.editing.as_deref() == Some(id) {
            return;
        }
        let Some(item) = self
            .composer
            .queue
            .items
            .iter()
            .find(|m| m.id == id)
            .cloned()
        else {
            return;
        };
        if !self
            .selected_id
            .as_deref()
            .is_some_and(|selected| same_id(selected, &item.thread_id))
        {
            return;
        }
        let (draft, refs) = draft_from_parts(&item.message.parts);
        let key = self.composer_key();
        self.merge_restored_draft(key, draft, refs);
        self.composer.queue.editing = Some(id.to_string());
    }

    /// Steers a queued message now.
    pub fn queue_steer(&mut self, store: &Store, id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(item) = self
            .composer
            .queue
            .items
            .iter()
            .find(|m| m.id == id)
            .cloned()
        else {
            return frames;
        };
        // Offline the steer frame drops unsent: removing
        // the row locally resurrects it on the reconnect
        // queue list beside the failed bubble the unwedge
        // settles, and retrying that duplicates it.
        if !self.link.is_live() {
            self.composer.feedback = "Connection lost. Try again.".to_string();
            return frames;
        }
        let index = self
            .composer
            .queue
            .items
            .iter()
            .position(|m| m.id == id)
            .unwrap_or(0);
        self.composer.queue.remove(id);
        self.record_queue_pending(QueuePendingKind::Steer, item.clone(), None, index);
        self.pending_sends.add(PendingSend {
            message_id: item.id.clone(),
            thread_id: item.thread_id.clone(),
            parts: item.message.parts.clone(),
            state: PendingState::Sending,
            delivery: Delivery::Steer,
            created_ms: crate::host::unix_ms(store) as i64,
        });
        frames.extend(self.link.steer_message(&item).send);
        frames
    }

    /// Removes a queued message.
    pub fn queue_remove(&mut self, id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        // An id naming no queued row removes nothing; sending
        // it would ask the daemon to drop a message nobody
        // picked (as queue_edit/queue_steer already refuse).
        let Some(item) = self
            .composer
            .queue
            .items
            .iter()
            .find(|m| m.id == id)
            .cloned()
        else {
            return frames;
        };
        // Offline the remove frame drops unsent and the
        // row resurrects on the reconnect queue list;
        // refuse instead of applying locally only.
        if !self.link.is_live() {
            self.composer.feedback = "Connection lost. Try again.".to_string();
            return frames;
        }
        let index = self
            .composer
            .queue
            .items
            .iter()
            .position(|m| m.id == id)
            .unwrap_or(0);
        self.composer.queue.remove(id);
        self.record_queue_pending(QueuePendingKind::Remove, item.clone(), None, index);
        // The frame names the row's own thread: naming the
        // selected one (or none) left the daemon row to
        // resurrect on the next queue list.
        frames.extend(self.link.queue_remove(&item.thread_id, id).send);
        frames
    }
}
