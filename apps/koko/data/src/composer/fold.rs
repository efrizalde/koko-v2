//! Composer link-event folds and tick.

use super::*;

/// Canonicalizes a wire queue for one thread: blank/padded/
/// duplicate message ids fold by identity (first mention
/// wins), a message naming another thread is stale junk for
/// this queue, and a blank thread id fills from the queue's.
fn canonical_queue(messages: Vec<QueuedMessage>, thread_id: &str) -> Vec<QueuedMessage> {
    let kept: Vec<QueuedMessage> = messages
        .into_iter()
        .filter(|m| m.thread_id.trim().is_empty() || same_id(&m.thread_id, thread_id))
        .map(|mut m| {
            m.thread_id = thread_id.to_string();
            m
        })
        .collect();
    dedupe_by_id(kept, |m| &mut m.id)
}

/// Canonical provider commands: blank/padded/duplicate names
/// fold by identity, aliases trim and dedupe.
fn canonical_commands(commands: Vec<ProviderCommand>) -> Vec<ProviderCommand> {
    dedupe_by_id(commands, |c| &mut c.name)
        .into_iter()
        .map(|mut c| {
            let mut seen = std::collections::HashSet::new();
            c.aliases = c
                .aliases
                .iter()
                .filter_map(|a| canonical_id(a))
                .filter(|a| seen.insert(a.clone()))
                .collect();
            c
        })
        .collect()
}

impl Koko {
    /// Folds composer link events. Returns frames to send.
    pub fn fold_composer(&mut self, event: &koko_client::link::LinkEvent) -> Vec<String> {
        use koko_client::link::LinkEvent;
        let mut frames = Vec::new();
        match event {
            LinkEvent::ThreadCreated { thread, org } => {
                self.m8.fold_thread_org(canonical_org((**org).clone()));
                frames.extend(self.upsert_thread((**thread).clone(), ThreadSource::Snapshot));
                // Only the pending create's own thread consumes
                // it: another thread landing first (a schedule
                // run, a second client) must not eat the create
                // and leave the real thread unselected. A padded
                // spelling is still that thread.
                if let Some(id) = canonical_id(&thread.id)
                    && self
                        .composer
                        .create_pending
                        .as_ref()
                        .is_some_and(|create| same_id(&create.thread_id, &id))
                {
                    self.composer.create_pending = None;
                    self.selected_id = Some(id.clone());
                    self.draft_project_id = None;
                    self.draft_chosen = true;
                    self.transcript = Some(crate::TranscriptState::new(&id));
                    frames.extend(self.link.open_thread(&id).send);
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
                // A padded message id is the pending bubble's
                // identity; a blank one names no send.
                if let Some(message_id) = canonical_id(message_id) {
                    // The send answer settles a steer of a
                    // queued row: its overlay must not
                    // suppress the row a queued fallback
                    // just put back in the tray. Queue ops
                    // are keyed by thread too: the pending
                    // bubble names its thread (an answer
                    // naming another still settles it), and
                    // with no bubble the answer's thread is
                    // the scope — a reused id on another
                    // thread settles nothing there.
                    let scope = self
                        .pending_sends
                        .get(&message_id)
                        .map(|send| send.thread_id.clone())
                        .or_else(|| canonical_id(thread_id));
                    if let Some(scope) = scope {
                        self.clear_queue_pending_for(&scope, &message_id);
                    }
                    if *queued {
                        // Steer fell back to the queue: move the
                        // pending bubble into the tray. The
                        // pending send names its thread: an
                        // answer naming no (or another) thread
                        // keyed the tray row where no surface
                        // shows it, and the message vanished.
                        if let Some(send) = self.pending_sends.get(&message_id).cloned() {
                            self.pending_sends.remove(&message_id);
                            let thread_id = if same_id(thread_id, &send.thread_id) {
                                thread_id.trim().to_string()
                            } else {
                                send.thread_id.trim().to_string()
                            };
                            let row = QueuedMessage {
                                id: message_id,
                                thread_id,
                                message: UserMessage { parts: send.parts },
                            };
                            if self
                                .selected_id
                                .as_deref()
                                .is_some_and(|id| same_id(id, &row.thread_id))
                            {
                                self.composer.queue.upsert(row);
                            } else {
                                // The tray belongs to the open
                                // thread: upserting a fallback
                                // that landed while away put
                                // this thread's row in another
                                // thread's tray. Record it as
                                // a pending add instead, so it
                                // overlays the list on return
                                // until a list/event settles it.
                                self.record_queue_pending(QueuePendingKind::Add, row, None, 0);
                            }
                        }
                    } else {
                        self.pending_sends.accept(&message_id, self.last_now_ms);
                    }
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
                let message_id = canonical_id(message_id).unwrap_or_default();
                if self
                    .composer
                    .create_pending
                    .as_ref()
                    .is_some_and(|create| same_id(&create.message_id, &message_id))
                    && let Some(create) = self.composer.create_pending.take()
                {
                    self.pending_sends.remove(&message_id);
                    self.restore_failed_create(
                        create,
                        format!("{fallback} Your message is saved."),
                    );
                    self.announce();
                    return frames;
                }
                // A hand-off create failing settles its
                // dialog the same way: left sending, the
                // rows stay disabled for the session and the
                // pending thread id waits for a
                // thread_created that will never come.
                if self
                    .shell
                    .pending_handoff_thread
                    .as_deref()
                    .is_some_and(|pending| same_id(pending, thread_id))
                {
                    self.shell.pending_handoff_thread = None;
                    if let Some(handoff) = &mut self.shell.handoff {
                        handoff.sending = false;
                        handoff.error = fallback;
                    }
                    self.announce();
                    return frames;
                }
                if !message_id.is_empty() {
                    // A failed steer keeps its overlay as
                    // suppression: the failed bubble
                    // carries the text while the daemon
                    // row is still queued, and clearing
                    // the record returned that row on the
                    // next list beside the bubble.
                    let scope = self
                        .pending_sends
                        .get(&message_id)
                        .map(|send| send.thread_id.clone())
                        .or_else(|| canonical_id(thread_id));
                    if let Some(scope) = scope {
                        self.fail_queue_pending(&scope, &message_id);
                    }
                    self.pending_sends.fail(&message_id, fallback);
                }
                self.announce();
            }
            LinkEvent::QueueChanged {
                thread_id,
                messages,
            } => {
                // A list answer landing after a switch
                // away still settles the ops it reflects
                // for its own thread (the tray is the
                // open thread's and stays untouched);
                // dropping it left a delivered add to
                // ghost on return.
                if let Some(thread_id) = canonical_id(thread_id) {
                    let messages = canonical_queue(messages.clone(), &thread_id);
                    if self
                        .selected_id
                        .as_deref()
                        .is_some_and(|id| same_id(id, &thread_id))
                    {
                        self.fold_queue_list(&thread_id, messages);
                        self.announce();
                    } else {
                        self.settle_queue_pending_list(&thread_id, &messages);
                    }
                }
            }
            LinkEvent::QueueCallFailed {
                thread_id,
                message_id,
                message,
            } => {
                // Roll the optimistic change back wherever
                // the person is now: left recorded, it
                // would overlay the next list for its
                // thread and resurrect/suppress a row the
                // daemon never changed. The banner and
                // refetch still belong to the open thread
                // only.
                if let (Some(thread_id), Some(message_id)) =
                    (canonical_id(thread_id), canonical_id(message_id))
                {
                    self.rollback_queue_pending(&thread_id, &message_id);
                }
                if self
                    .selected_id
                    .as_deref()
                    .is_some_and(|id| same_id(id, thread_id))
                {
                    self.composer.feedback = message.clone();
                    if let Some(id) = self.selected_id.clone() {
                        frames.extend(self.link.queue_list(&id).send);
                    }
                    self.announce();
                }
            }
            LinkEvent::ComposerCallFailed { thread_id, message } => {
                // Thread-scoped failures drop when stale;
                // unscoped ones (pickers) still surface.
                let stale = thread_id.as_deref().is_some_and(|thread_id| {
                    !self
                        .selected_id
                        .as_deref()
                        .is_some_and(|id| same_id(id, thread_id))
                });
                if thread_id.is_none() {
                    // Unscoped failures are the picker fetches
                    // (files/skills/mentions/catalog/providers):
                    // the event does not name which one, so
                    // unwedge them all. Leaving the recorded
                    // query/key/requested set would suppress
                    // every retry of the same query and spin
                    // the loading row for the whole session; a
                    // still-in-flight sibling result drops as
                    // stale and refetches on the next refresh.
                    self.composer.files_query = None;
                    self.composer.files_loading = false;
                    self.composer.mention_query = None;
                    self.composer.mention_loading = false;
                    self.composer.skills_key = None;
                    self.composer.skills_loading = false;
                    self.composer.catalog_requested.clear();
                    self.shell.agents_checking = false;
                }
                if !stale {
                    self.composer.feedback = message.clone();
                    self.announce();
                }
            }
            LinkEvent::TargetState { thread_id, state } => {
                if self
                    .selected_id
                    .as_deref()
                    .is_some_and(|id| same_id(id, thread_id))
                {
                    self.composer.target = ComposerTarget::from_state(state);
                    frames.extend(self.ensure_active_catalog());
                    self.announce();
                }
            }
            LinkEvent::ThreadUpdated { thread, org } => {
                self.m8.fold_thread_org(canonical_org((**org).clone()));
                frames.extend(self.upsert_thread((**thread).clone(), ThreadSource::Snapshot));
                if self
                    .selected_id
                    .as_deref()
                    .is_some_and(|id| same_id(id, &thread.id))
                {
                    self.composer.target.mode = thread.permission_mode;
                }
                self.announce();
            }
            LinkEvent::Providers { providers } => {
                // The reload-agents check settled; nothing
                // else cleared this, so it spun for the
                // whole session after one reload.
                self.shell.agents_checking = false;
                // Blank/padded/duplicate kinds list junk picker
                // rows no pick can match; models fold the same.
                self.composer.providers = dedupe_by_id(providers.clone(), |p| &mut p.kind)
                    .into_iter()
                    .map(|mut p| {
                        p.models = dedupe_by_id(p.models, |m| &mut m.id);
                        p.instances = dedupe_by_id(p.instances, |i| i);
                        p
                    })
                    .collect();
                frames.extend(self.ensure_active_catalog());
                self.announce();
            }
            LinkEvent::AccountCatalog { provider, status } => {
                // The ask settled either way: leaving the
                // key requested over an answer naming no
                // account suppressed every retry and the
                // model chip never resolved this session.
                if let Some(kind) = canonical_id(&provider.kind) {
                    self.composer
                        .catalog_requested
                        .remove(&format!("{kind}/{}", provider.instance.trim()));
                }
                // A blank kind/instance names no account; keying
                // it would shadow nothing and match no lookup.
                if let (Some(kind), Some(instance)) = (
                    canonical_id(&provider.kind),
                    canonical_id(&provider.instance),
                ) {
                    let mut status = (**status).clone();
                    status.kind = kind.clone();
                    status.models = dedupe_by_id(status.models, |m| &mut m.id);
                    self.composer
                        .catalogs
                        .insert(format!("{kind}/{instance}"), status);
                    self.announce();
                }
            }
            LinkEvent::Accounts { accounts } => {
                let mut seen = std::collections::HashSet::new();
                self.composer.accounts = accounts
                    .iter()
                    .filter_map(|account| {
                        let kind = canonical_id(&account.provider.kind)?;
                        let instance = canonical_id(&account.provider.instance)?;
                        seen.insert((kind.clone(), instance.clone())).then(|| {
                            let mut account = account.clone();
                            account.provider.kind = kind;
                            account.provider.instance = instance;
                            account
                        })
                    })
                    .collect();
            }
            LinkEvent::FilesFound { query, files, .. } => {
                if self.composer.files_query.as_deref() == Some(query.as_str()) {
                    // Blank paths are junk rows; a repeated path
                    // is one completion, not two. Spellings keep
                    // their spaces (a path may carry them).
                    let mut seen = std::collections::HashSet::new();
                    self.composer.files = files
                        .iter()
                        .filter(|f| !f.trim().is_empty() && seen.insert((*f).clone()))
                        .cloned()
                        .collect();
                    self.composer.files_loading = false;
                    self.announce();
                }
            }
            LinkEvent::SkillsFound { key, skills } => {
                if self.composer.skills_key.as_deref() == Some(key.as_str()) {
                    // A blank name invokes nothing; duplicates by
                    // path (else name) list one skill once.
                    let mut seen = std::collections::HashSet::new();
                    self.composer.skills = skills
                        .iter()
                        .filter_map(|skill| {
                            let name = canonical_id(&skill.name)?;
                            let identity = if skill.path.trim().is_empty() {
                                name.clone()
                            } else {
                                skill.path.clone()
                            };
                            seen.insert(identity).then(|| {
                                let mut skill = skill.clone();
                                skill.name = name;
                                skill
                            })
                        })
                        .collect();
                    self.composer.skills_loading = false;
                    self.announce();
                }
            }
            LinkEvent::MentionThreads { query, hits } => {
                if self.composer.mention_query.as_deref() == Some(query.as_str()) {
                    let hits = dedupe_by_id(hits.clone(), |hit| &mut hit.thread.id);
                    self.composer.mention_threads = hits
                        .iter()
                        .filter_map(|hit| {
                            let thread = crate::canonical_thread(hit.thread.clone())?;
                            Some(self.candidate(&thread))
                        })
                        .collect();
                    self.composer.mention_loading = false;
                    self.announce();
                }
            }
            LinkEvent::Branches { project_id, result } => {
                if self
                    .composer_project()
                    .as_deref()
                    .is_some_and(|id| same_id(id, project_id))
                {
                    self.composer.branches = dedupe_by_id(result.branches.clone(), |b| &mut b.name)
                        .into_iter()
                        .map(|mut b| {
                            b.upstream = b.upstream.and_then(|u| canonical_id(&u));
                            b
                        })
                        .collect();
                    self.composer.branch_current = result
                        .current
                        .as_deref()
                        .and_then(canonical_id)
                        .unwrap_or_default();
                    self.announce();
                }
            }
            LinkEvent::WorkspaceProgress { progress } => {
                // Progress paints only for the create still
                // pending: with none (already settled, or
                // never asked) or naming no/other thread,
                // it hijacked the composer line with a
                // workspace nobody is preparing, and no
                // later fold cleared it. Done past total
                // is a count the line must not claim.
                let current = self
                    .composer
                    .create_pending
                    .as_ref()
                    .is_some_and(|create| same_id(&create.thread_id, &progress.thread_id));
                if current {
                    self.composer.workspace_line = if progress.total > 0 {
                        format!(
                            "Preparing workspace… {} of {}",
                            progress.done.min(progress.total),
                            progress.total
                        )
                    } else {
                        "Preparing workspace…".to_string()
                    };
                    self.announce();
                }
            }
            LinkEvent::WorkspaceSkipped { thread_id, .. } => {
                // Another create's skip must not clear
                // the pending create's progress line.
                if self
                    .composer
                    .create_pending
                    .as_ref()
                    .is_none_or(|create| same_id(&create.thread_id, thread_id))
                {
                    self.composer.workspace_line.clear();
                }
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
            LinkEvent::ThreadSnapshot {
                thread_id,
                snapshot,
                ..
            } => {
                // A stale snapshot (the person switched threads
                // mid-fetch) must not seed this thread's usage
                // or slash commands.
                if self
                    .selected_id
                    .as_deref()
                    .is_some_and(|id| same_id(id, thread_id))
                {
                    if let Some(usage) = &snapshot.provider_usage {
                        self.composer.usage.seed(usage);
                    }
                    self.composer.provider_commands =
                        canonical_commands(snapshot.provider_commands.clone());
                }
            }
            LinkEvent::ThreadSubscribed {
                thread_id,
                snapshot: Some(snapshot),
                ..
            } if self
                .selected_id
                .as_deref()
                .is_some_and(|id| same_id(id, thread_id)) =>
            {
                if let Some(usage) = &snapshot.provider_usage {
                    self.composer.usage.seed(usage);
                }
                self.composer.provider_commands =
                    canonical_commands(snapshot.provider_commands.clone());
            }
            _ => {}
        }
        frames
    }

    /// Folds one daemon event's composer side (queue, usage,
    /// commands, pending-send swap).
    pub fn fold_composer_event(&mut self, event: &koko_protocol::model::RawEvent) {
        // A padded spelling is the open thread; a missing or
        // blank one names no thread (it used to match a missing
        // selection and fold into whatever was open).
        let Some(thread_id) = event.thread_id.as_deref().and_then(canonical_id) else {
            return;
        };
        // Queue settling runs for any thread: an add
        // delivered (or removed, or queued) while its
        // thread is not open must settle its pending
        // op there, or the op overlays the empty list
        // on return as a ghost. Only the tray, usage,
        // and commands belong to the open thread.
        let open = self
            .selected_id
            .as_deref()
            .is_some_and(|id| same_id(id, &thread_id));
        let decoded = koko_protocol::transcript::decode_event(&event.body);
        use koko_protocol::transcript::TranscriptEvent;
        match decoded {
            TranscriptEvent::TurnStarted { message_id, .. }
            | TranscriptEvent::MessageSteered { message_id, .. } => {
                if let Some(message_id) = canonical_id(&message_id) {
                    // The bubble is keyed by its own
                    // thread: another thread's delivery
                    // naming a reused id settles nothing
                    // here.
                    if self
                        .pending_sends
                        .get(&message_id)
                        .is_some_and(|send| same_id(&send.thread_id, &thread_id))
                    {
                        self.pending_sends.remove(&message_id);
                    }
                    if open {
                        self.composer.queue.remove(&message_id);
                    }
                    // Delivered: any pending op for it
                    // settles here. An add delivered
                    // before any list or queue event was
                    // seen otherwise stayed recorded and
                    // overlaid the next (empty) list as
                    // a ghost row.
                    self.clear_queue_pending_for(&thread_id, &message_id);
                }
            }
            TranscriptEvent::MessageQueued { message }
            | TranscriptEvent::MessageQueueUpdated { message } => {
                // One canonical message for this thread; a
                // blank id or another thread's message is junk.
                if let Some(mut message) = canonical_queue(vec![message], &thread_id)
                    .into_iter()
                    .next()
                {
                    message.thread_id = thread_id.clone();
                    self.settle_queue_pending_event(&message);
                    if open {
                        // A steered row stays suppressed while
                        // its bubble stands (sending, or
                        // failed): upserting the daemon row
                        // here returned it beside the bubble
                        // the list overlay keeps hidden.
                        if !self.queue_steer_suppressed(&thread_id, &message.id) {
                            self.composer.queue.upsert(message);
                        }
                        self.announce();
                    }
                }
            }
            TranscriptEvent::MessageRemoved { message_id } => {
                if let Some(message_id) = canonical_id(&message_id) {
                    if open {
                        self.composer.queue.remove(&message_id);
                        self.announce();
                    }
                    // Gone daemon-side: a pending add for
                    // it must not overlay the next list
                    // back as a ghost.
                    self.clear_queue_pending_for(&thread_id, &message_id);
                }
            }
            TranscriptEvent::ProviderCommandsUpdated { commands } if open => {
                self.composer.provider_commands = canonical_commands(commands);
                self.announce();
            }
            TranscriptEvent::ProviderUsageUpdated { usage } if open => {
                self.composer.usage.merge(&usage);
                self.announce();
            }
            TranscriptEvent::SessionTransitioned { .. } if open => {
                self.composer.usage.reset();
                self.announce();
            }
            TranscriptEvent::ContextRotated { session_kept } if open => {
                if !session_kept {
                    self.composer.usage.clear_context();
                }
                self.announce();
            }
            TranscriptEvent::SessionCleared if open => {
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
        // Never write before the persisted state loads:
        // the tick runs from boot, and writing the
        // not-yet-loaded state replaces the file (drafts,
        // stash) the pending read is about to return.
        if self.composer.loaded
            && self.composer.persist_dirty
            && now - self.composer.last_persist_ms >= 400.0
        {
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
