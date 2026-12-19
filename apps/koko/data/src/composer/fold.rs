//! Composer link-event folds and tick.

use super::*;

impl Koko {
    /// Folds composer link events. Returns frames to send.
    pub fn fold_composer(&mut self, event: &koko_client::link::LinkEvent) -> Vec<String> {
        use koko_client::link::LinkEvent;
        let mut frames = Vec::new();
        match event {
            LinkEvent::ThreadCreated { thread, org } => {
                self.m8.fold_thread_org((**org).clone());
                frames.extend(self.upsert_thread((**thread).clone(), ThreadSource::Snapshot));
                if let Some(create) = self.composer.create_pending.take()
                    && create.thread_id == thread.id
                {
                    self.selected_id = Some(thread.id.clone());
                    self.draft_project_id = None;
                    self.draft_chosen = true;
                    self.transcript = Some(crate::TranscriptState::new(&thread.id));
                    frames.extend(self.link.open_thread(&thread.id).send);
                    frames.extend(self.on_surface_changed());
                }
                self.announce();
            }
            LinkEvent::SendAccepted {
                thread_id,
                message_id,
                queued,
                ..
            } => {
                if *queued {
                    // Steer fell back to the queue: move the pending
                    // bubble into the tray.
                    if let Some(send) = self.pending_sends.get(message_id).cloned() {
                        self.pending_sends.remove(message_id);
                        self.composer.queue.upsert(QueuedMessage {
                            id: message_id.clone(),
                            thread_id: thread_id.clone(),
                            message: UserMessage { parts: send.parts },
                        });
                    }
                } else {
                    self.pending_sends.accept(message_id, self.last_now_ms);
                }
                self.announce();
            }
            LinkEvent::SendFailed {
                thread_id,
                message_id,
                message,
            } => {
                let fallback = if message.trim().is_empty() {
                    "Koko didn't answer. Try again.".to_string()
                } else {
                    message.clone()
                };
                if self
                    .composer
                    .create_pending
                    .as_ref()
                    .is_some_and(|create| create.message_id == *message_id)
                    && let Some(create) = self.composer.create_pending.take()
                {
                    self.pending_sends.remove(message_id);
                    let (draft, refs) = draft_from_parts(&create.parts);
                    let text = draft.text.clone();
                    let caret = utf16_len(&text);
                    let key = self.composer_key();
                    self.composer.drafts.insert(key.clone(), draft);
                    self.composer.refs.insert(key, refs);
                    self.restore_editor(text, caret);
                    self.composer.feedback = format!("{fallback} Your message is saved.");
                    self.composer.persist_dirty = true;
                    self.announce();
                    return frames;
                }
                let _ = thread_id;
                self.pending_sends.fail(message_id, fallback);
                self.announce();
            }
            LinkEvent::QueueChanged {
                thread_id,
                messages,
            } => {
                if self.selected_id.as_deref() == Some(thread_id.as_str()) {
                    self.composer.queue.replace(messages.clone());
                    self.announce();
                }
            }
            LinkEvent::QueueCallFailed { message, .. } => {
                self.composer.feedback = message.clone();
                if let Some(id) = self.selected_id.clone() {
                    frames.extend(self.link.queue_list(&id).send);
                }
                self.announce();
            }
            LinkEvent::ComposerCallFailed { message, .. } => {
                self.composer.feedback = message.clone();
                self.announce();
            }
            LinkEvent::TargetState { thread_id, state } => {
                if self.selected_id.as_deref() == Some(thread_id.as_str()) {
                    self.composer.target = ComposerTarget::from_state(state);
                    frames.extend(self.ensure_active_catalog());
                    self.announce();
                }
            }
            LinkEvent::ThreadUpdated { thread, org } => {
                self.m8.fold_thread_org((**org).clone());
                frames.extend(self.upsert_thread((**thread).clone(), ThreadSource::Snapshot));
                if self.selected_id.as_deref() == Some(thread.id.as_str()) {
                    self.composer.target.mode = thread.permission_mode;
                }
                self.announce();
            }
            LinkEvent::Providers { providers } => {
                self.composer.providers = providers.clone();
                frames.extend(self.ensure_active_catalog());
                self.announce();
            }
            LinkEvent::AccountCatalog { provider, status } => {
                self.composer.catalogs.insert(
                    format!("{}/{}", provider.kind, provider.instance),
                    (**status).clone(),
                );
                self.announce();
            }
            LinkEvent::Accounts { accounts } => {
                self.composer.accounts = accounts.clone();
            }
            LinkEvent::FilesFound { query, files, .. } => {
                if self.composer.files_query == *query {
                    self.composer.files = files.clone();
                    self.composer.files_loading = false;
                    self.announce();
                }
            }
            LinkEvent::SkillsFound { key, skills } => {
                if self.composer.skills_key == *key {
                    self.composer.skills = skills.clone();
                    self.composer.skills_loading = false;
                    self.announce();
                }
            }
            LinkEvent::MentionThreads { query, hits } => {
                if self.composer.mention_query == *query {
                    self.composer.mention_threads =
                        hits.iter().map(|h| self.candidate(&h.thread)).collect();
                    self.composer.mention_loading = false;
                    self.announce();
                }
            }
            LinkEvent::Branches { project_id, result } => {
                if self.composer_project().as_deref() == Some(project_id.as_str()) {
                    self.composer.branches = result.branches.clone();
                    self.composer.branch_current = result.current.clone().unwrap_or_default();
                    self.announce();
                }
            }
            LinkEvent::WorkspaceProgress { progress } => {
                self.composer.workspace_line = if progress.total > 0 {
                    format!(
                        "Preparing workspace… {} of {}",
                        progress.done, progress.total
                    )
                } else {
                    "Preparing workspace…".to_string()
                };
                self.announce();
            }
            LinkEvent::WorkspaceSkipped { .. } => {
                self.composer.workspace_line.clear();
                self.announce();
            }
            LinkEvent::Live { .. } => {
                frames.extend(
                    self.link
                        .providers_list(
                            self.composer_project().as_deref(),
                            koko_client::link::ProviderRefresh::Cached,
                        )
                        .send,
                );
                frames.extend(self.link.accounts_list().send);
                frames.extend(self.on_surface_changed());
            }
            LinkEvent::ThreadSnapshot { snapshot, .. } => {
                if let Some(usage) = &snapshot.provider_usage {
                    self.composer.usage.seed(usage);
                }
                self.composer.provider_commands = snapshot.provider_commands.clone();
            }
            LinkEvent::ThreadSubscribed {
                snapshot: Some(snapshot),
                ..
            } => {
                if let Some(usage) = &snapshot.provider_usage {
                    self.composer.usage.seed(usage);
                }
                self.composer.provider_commands = snapshot.provider_commands.clone();
            }
            _ => {}
        }
        frames
    }

    /// Folds one daemon event's composer side (queue, usage,
    /// commands, pending-send swap).
    pub fn fold_composer_event(&mut self, event: &koko_protocol::model::RawEvent) {
        if event.thread_id.as_deref() != self.selected_id.as_deref() {
            return;
        }
        let decoded = koko_protocol::transcript::decode_event(&event.body);
        use koko_protocol::transcript::TranscriptEvent;
        match decoded {
            TranscriptEvent::TurnStarted { message_id, .. }
            | TranscriptEvent::MessageSteered { message_id, .. } => {
                self.pending_sends.remove(&message_id);
                self.composer.queue.remove(&message_id);
            }
            TranscriptEvent::MessageQueued { message } => {
                self.composer.queue.upsert(message);
                self.announce();
            }
            TranscriptEvent::MessageRemoved { message_id } => {
                self.composer.queue.remove(&message_id);
                self.announce();
            }
            TranscriptEvent::MessageQueueUpdated { message } => {
                self.composer.queue.upsert(message);
                self.announce();
            }
            TranscriptEvent::ProviderCommandsUpdated { commands } => {
                self.composer.provider_commands = commands;
                self.announce();
            }
            TranscriptEvent::ProviderUsageUpdated { usage } => {
                self.composer.usage.merge(&usage);
                self.announce();
            }
            TranscriptEvent::SessionTransitioned { .. } => {
                self.composer.usage.reset();
                self.announce();
            }
            TranscriptEvent::ContextRotated { session_kept } => {
                if !session_kept {
                    self.composer.usage.clear_context();
                }
                self.announce();
            }
            TranscriptEvent::SessionCleared => {
                self.composer.usage.clear_context();
                self.announce();
            }
            _ => {}
        }
    }

    /// Periodic composer housekeeping (persist debounce, pending
    /// expiry). Returns a persist request when due.
    pub fn composer_tick(&mut self, store: &Store) -> Option<Request> {
        let now = crate::host::monotonic_ms(store);
        self.pending_sends
            .expire(crate::host::unix_ms(store) as i64);
        if self.composer.persist_dirty && now - self.composer.last_persist_ms >= 400.0 {
            self.composer.persist_dirty = false;
            self.composer.last_persist_ms = now;
            return Some(crate::host::storage_request(
                "fs.atomicWriteFile",
                json!({ "path": COMPOSER_STATE_PATH, "text": self.composer_state_json() }),
            ));
        }
        None
    }
}
