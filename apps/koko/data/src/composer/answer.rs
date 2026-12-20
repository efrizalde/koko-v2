//! Data-source entry for composer mutations.

use super::*;

impl Koko {
    /// Data-source entry for composer mutations.
    pub fn composer_answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        let ok = || Ok(Answer::Now(crate::shapes::Reply { ok: true }.to_value()));
        match source {
            "stashToggle" => {
                if self.composer.stash.is_empty() {
                    self.composer.feedback =
                        koko_core::composer::stash_empty_feedback("Ctrl+Shift+S");
                } else {
                    self.composer.stash_open = !self.composer.stash_open;
                }
                ok()
            }
            "stashPrompt" => {
                self.stash_prompt(store);
                ok()
            }
            "stashRestore" => {
                let id = arg_str(args, 0);
                self.stash_restore(store, &id);
                ok()
            }
            "stashDelete" => {
                let id = arg_str(args, 0);
                if self.composer.stash.remove(&id) {
                    self.composer.persist_dirty = true;
                    if self.composer.stash.is_empty() {
                        self.composer.stash_open = false;
                    }
                }
                ok()
            }
            "stashClose" => {
                self.composer.stash_open = false;
                ok()
            }
            "composerEdit" => {
                let text = arg_str(args, 0);
                // A bogus caret cast to usize saturates
                // infinity to usize::MAX, which later caret
                // arithmetic (restore after a failed upload)
                // overflows; bogus means end of the new text.
                let caret = arg_index(args, 1)
                    .map_or_else(|| utf16_len(&text), |caret| caret.min(utf16_len(&text)));
                let key = self.composer_key();
                let previous = self
                    .composer
                    .drafts
                    .get(&key)
                    .map_or_else(String::new, |draft| draft.text.clone());
                self.composer.drafts.entry(key).or_default().text = text.clone();
                self.secret_scan_text(&previous, &text);
                self.requests_note_typing(crate::host::unix_ms(store) as i64);
                self.composer.caret = caret;
                self.composer.recall_index = None;
                self.composer.persist_dirty = true;
                let frames = self.refresh_completion();
                self.send_frames(store, &frames);
                ok()
            }
            "composerCaret" => {
                if let Some(caret) = arg_index(args, 0) {
                    self.composer.caret = caret;
                }
                let frames = self.refresh_completion();
                self.send_frames(store, &frames);
                ok()
            }
            "composerPick" => {
                // A bogus index picks nothing; cast to usize
                // -1/NaN would insert the first completion.
                let frames = match arg_index(args, 0) {
                    Some(index) => self.composer_pick(store, index),
                    None => Vec::new(),
                };
                self.send_frames(store, &frames);
                ok()
            }
            "composerDismiss" => {
                if let Some(trigger) = &self.composer.trigger {
                    self.composer.dismissed_start = Some(trigger.start_utf16);
                }
                self.composer.trigger = None;
                ok()
            }
            "composerFilter" => {
                // Only the four contract filters name one; an
                // unknown value keeps the chosen filter
                // instead of resetting it to All.
                let filter = match arg_str(args, 0).as_str() {
                    "all" => Some(AtFilter::All),
                    "threads" => Some(AtFilter::Threads),
                    "files" => Some(AtFilter::Files),
                    "plugins" => Some(AtFilter::Plugins),
                    _ => None,
                };
                if let Some(filter) = filter {
                    self.composer.at_filter = Some(filter);
                }
                ok()
            }
            "composerSend" => {
                let mode = if matches!(args.first(), Some(Value::Bool(true))) {
                    SendMode::Steer
                } else {
                    SendMode::Normal
                };
                let frames = self.composer_send(store, mode);
                self.send_frames(store, &frames);
                ok()
            }
            "retrySend" => {
                let frames = self.retry_send(store, &arg_str(args, 0));
                self.send_frames(store, &frames);
                ok()
            }
            "editSend" => {
                self.edit_send(&arg_str(args, 0));
                ok()
            }
            "recallPrev" => {
                self.recall(RecallDirection::Older);
                ok()
            }
            "recallNext" => {
                self.recall(RecallDirection::Newer);
                ok()
            }
            "addAttachment" => {
                let joined = arg_str(args, 0);
                let mut frames: Vec<String> = Vec::new();
                for line in joined.lines() {
                    if line.is_empty() {
                        continue;
                    }
                    let mut parts = line.split('\t');
                    let path = parts.next().unwrap_or_default().to_string();
                    let name = parts
                        .next()
                        .filter(|n| !n.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| file_name_of(&path));
                    let size = parts
                        .next()
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or_else(|| arg_u64(args, 2).unwrap_or(0));
                    let media = parts.next().unwrap_or_default().to_string();
                    frames.extend(self.add_attachment(store, &path, &name, size, &media));
                }
                self.send_frames(store, &frames);
                match self.next_upload_request() {
                    Some(request) => Ok(Answer::Later(request)),
                    None => ok(),
                }
            }
            "reattachAttachment" => {
                self.reattach(
                    &arg_str(args, 0),
                    &arg_str(args, 1),
                    &arg_str(args, 2),
                    arg_u64(args, 3).unwrap_or(0),
                    &arg_str(args, 4),
                );
                match self.next_upload_request() {
                    Some(request) => Ok(Answer::Later(request)),
                    None => ok(),
                }
            }
            "pasteLarge" => {
                let frames = self.paste_large(store, &arg_str(args, 0));
                self.send_frames(store, &frames);
                match self.next_upload_request() {
                    Some(request) => Ok(Answer::Later(request)),
                    None => ok(),
                }
            }
            "removeAttachment" => {
                self.remove_attachment(&arg_str(args, 0));
                ok()
            }
            "removeQuote" => {
                // A bogus index removes nothing; cast to usize
                // -1/NaN would remove the first quote.
                let key = self.composer_key();
                if let Some(index) = arg_index(args, 0)
                    && let Some(draft) = self.composer.drafts.get_mut(&key)
                    && index < draft.quotes.len()
                {
                    draft.quotes.remove(index);
                }
                self.composer.persist_dirty = true;
                ok()
            }
            "pickModel" => {
                let frames = self.pick_model(&arg_str(args, 0), &arg_str(args, 1));
                self.send_frames(store, &frames);
                ok()
            }
            "pickAgent" => {
                self.composer.model_agent = arg_str(args, 0);
                self.composer.model_cap = 12;
                let provider = ProviderInstance {
                    kind: self.composer.model_agent.clone(),
                    instance: self
                        .composer
                        .accounts
                        .iter()
                        .find(|a| a.provider.kind == self.composer.model_agent)
                        .map_or_else(|| "default".to_string(), |a| a.provider.instance.clone()),
                };
                let frames = self
                    .link
                    .accounts_catalog(&provider, self.composer_project().as_deref())
                    .send;
                self.send_frames(store, &frames);
                ok()
            }
            "modelSearch" => {
                self.composer.model_search = arg_str(args, 0);
                ok()
            }
            "modelMore" => {
                self.composer.model_cap = self.composer.model_cap.saturating_add(100);
                ok()
            }
            "toggleFavorite" => {
                self.toggle_favorite(&arg_str(args, 0), &arg_str(args, 1));
                ok()
            }
            "pickEffort" => {
                let frames = self.pick_effort(&arg_str(args, 0));
                self.send_frames(store, &frames);
                ok()
            }
            "pickPermission" => {
                let frames = self.pick_permission(PermissionMode::parse(&arg_str(args, 0)));
                self.send_frames(store, &frames);
                ok()
            }
            "pickBranch" => {
                let name = arg_str(args, 0);
                self.composer.base_branch = if name.is_empty() { None } else { Some(name) };
                self.composer.persist_dirty = true;
                ok()
            }
            "pickCheckout" => {
                self.composer.use_worktree = matches!(args.first(), Some(Value::Bool(true)));
                self.composer.persist_dirty = true;
                ok()
            }
            "queueEdit" => {
                self.queue_edit(&arg_str(args, 0));
                ok()
            }
            "queueSteer" => {
                let frames = self.queue_steer(store, &arg_str(args, 0));
                self.send_frames(store, &frames);
                ok()
            }
            "queueRemove" => {
                let frames = self.queue_remove(&arg_str(args, 0));
                self.send_frames(store, &frames);
                ok()
            }
            "queueCancelEdit" => {
                self.composer.queue.editing = None;
                let key = self.composer_key();
                self.clear_draft(&key);
                ok()
            }
            "workspaceSkip" => {
                if let Some(id) = self.selected_id.clone() {
                    let frames = self.link.workspace_skip(&id).send;
                    self.send_frames(store, &frames);
                }
                ok()
            }
            "composerTick" => match self.composer_tick(store) {
                Some(request) => Ok(Answer::Later(request)),
                None => ok(),
            },
            _ => Err(DataError::UnknownSource(source.into())),
        }
    }

    /// Parse entry for composer Later outcomes (uploads, persist).
    pub fn composer_parse(
        &mut self,
        _store: &mut Store,
        source: &str,
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        match source {
            "addAttachment" | "reattachAttachment" | "pasteLarge" => {
                match self.fold_upload(outcome) {
                    Some(request) => Ok(Answer::Later(request)),
                    None => Ok(Answer::Now(crate::shapes::Reply { ok: true }.to_value())),
                }
            }
            "composerTick" => {
                let _ = crate::host::storage_response(outcome);
                Ok(Answer::Now(crate::shapes::Reply { ok: true }.to_value()))
            }
            "composerState" => {
                self.composer.loaded = true;
                if let Ok(result) = crate::host::storage_response(outcome)
                    && let Some(b64) = result.get("base64").and_then(|b| b.as_str())
                    && let Ok(bytes) = crate::base64_decode(b64)
                    && let Ok(text) = String::from_utf8(bytes)
                {
                    self.load_composer_state(&text);
                }
                self.restore_from_draft();
                Ok(Answer::Now(self.composer_value()))
            }
            _ => Err(DataError::UnknownSource(source.into())),
        }
    }
}
