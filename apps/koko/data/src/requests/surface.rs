//! Surface results, login/proposal/visual flows, expiry and listing folds.

use super::*;

impl Koko {
    /// Folds a `secrets.*` surface result.
    pub fn requests_on_surface(&mut self, tag: &str, result: &serde_json::Value) {
        // A superseded ask drops: an earlier file's target
        // check would veto or bless the file now chosen,
        // and an earlier store's answer would clear the
        // strip now open. Untagged calls (the login
        // handoff) fold as before.
        let Some(base) = self.surface_tag_current(tag) else {
            return;
        };
        match base.as_str() {
            LOGIN_HANDOFF_TAG => self.login_on_handoff(result),
            "secrets.target" => {
                // A malformed verdict names no target state:
                // defaulting `tracked` to false would bless
                // storing into a git-tracked file, and the
                // other defaults would clobber a known check
                // with invented ones. Settle like the failure
                // fold instead: surface the error, keep the
                // check already on file.
                let field = |name: &str| result.get(name).and_then(serde_json::Value::as_bool);
                if let (Some(exists), Some(ignored), Some(tracked), Some(replaces)) = (
                    field("exists"),
                    field("ignored"),
                    field("tracked"),
                    field("replaces"),
                ) {
                    self.requests.secret_check = Some(SecretTargetCheck {
                        exists,
                        ignored,
                        tracked,
                        replaces,
                    });
                } else {
                    self.requests.error = "Couldn't check that file. Try again.".to_string();
                }
            }
            "secrets.store" => {
                self.requests.secret_storing = false;
                if self.requests.manual_secret {
                    self.requests.manual_secret = false;
                    self.requests.manual_value.clear();
                    self.composer.feedback = koko_core::composer::secret_stored_feedback(
                        &self.requests.secret_name,
                        &self.requests.secret_file,
                        if result
                            .get("gitignore_updated")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false)
                        {
                            GitignoreUpdate::Updated
                        } else {
                            GitignoreUpdate::Unchanged
                        },
                    );
                }
                if let Some(catch) = self.requests.secret_catch.take() {
                    let name = self.requests.secret_name.clone();
                    let key = self.composer_key();
                    let replaced = self
                        .composer
                        .drafts
                        .get(&key)
                        .map(|draft| catch.secret.replace_with_stored(&draft.text, &name));
                    if let Some(text) = replaced {
                        if let Some(draft) = self.composer.drafts.get_mut(&key) {
                            draft.text.clone_from(&text);
                        }
                        let caret = koko_core::composer::utf16_len(&text);
                        self.restore_editor(text, caret);
                    }
                    self.composer.feedback = koko_core::composer::secret_stored_feedback(
                        &name,
                        &self.requests.secret_file,
                        if result
                            .get("gitignore_updated")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false)
                        {
                            GitignoreUpdate::Updated
                        } else {
                            GitignoreUpdate::Unchanged
                        },
                    );
                }
                self.requests.secret_check = None;
            }
            _ => {}
        }
        self.announce();
    }

    /// Folds a `secrets.*` surface failure.
    pub fn requests_on_surface_failed(&mut self, tag: &str, message: &str) {
        let Some(base) = self.surface_tag_current(tag) else {
            return;
        };
        if base == LOGIN_HANDOFF_TAG {
            self.login_on_handoff_failed(message);
        } else if base == "secrets.store" || base == "secrets.target" {
            if base == "secrets.store" {
                self.requests.secret_storing = false;
            }
            self.requests.error = message.to_string();
            self.announce();
        }
    }

    /// Dispatches a `requests.act` action on the active card.
    pub fn requests_act(
        &mut self,
        store: &Store,
        action: &str,
        value: Option<String>,
    ) -> Vec<String> {
        let _ = store;
        let Some(item) = self.active_item() else {
            return Vec::new();
        };
        // Settle once per step: a second press of the same
        // row before the daemon answers (double click,
        // keyboard repeat) must not start a second browser
        // sign-in, retry, or cancel behind the first. The
        // guard holds only while its own frame is in
        // flight — settled by the act's answer/failure,
        // the progress it drives, the card leaving, or
        // disconnect — and an offline press drops unsent
        // and holds nothing.
        if self.requests.act_pending(item.id(), action) {
            return Vec::new();
        }
        let params = RequestsActParams {
            approval_id: item.id().to_string(),
            action: action.to_string(),
            value,
        };
        let frames = self.link.requests_act(&params).send;
        if !frames.is_empty() {
            self.requests.act_pending_id = item.id().to_string();
            self.requests.act_pending_action = action.to_string();
        }
        frames
    }

    /// Login code draft.
    pub fn login_code(&mut self, text: String) {
        self.requests.code_text = text;
        self.announce();
    }

    /// Submits the pasted login code.
    pub fn login_submit_code(&mut self, store: &Store) -> Vec<String> {
        let code = self.requests.code_text.trim().to_string();
        if code.is_empty() {
            return Vec::new();
        }
        let frames = self.requests_act(store, "paste", Some(code));
        // As the callback address: the draft is kept
        // when nothing could be sent (no live card, link
        // down), so the pasted code can be retried
        // instead of re-pasted from wherever it came.
        if !frames.is_empty() {
            self.requests.code_text.clear();
        }
        frames
    }

    /// Toggles one coordinator change row.
    pub fn proposal_toggle(&mut self, path: &str) {
        if let Some(card) = &mut self.requests.proposal
            && let Some(change) = card.changes.iter_mut().find(|c| c.path == path)
        {
            change.selected = !change.selected;
        }
        self.announce();
    }

    /// Edits the coordinator brief draft.
    pub fn proposal_brief(&mut self, text: String) {
        if let Some(card) = &mut self.requests.proposal {
            card.brief_text = Some(text);
        }
        self.announce();
    }

    /// Accepts the coordinator proposal.
    pub fn proposal_accept(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Approval(request)) = self.active_item() else {
            return Vec::new();
        };
        let Some(card) = &self.requests.proposal else {
            return Vec::new();
        };
        if !card.accept_enabled() {
            return Vec::new();
        }
        let response = match card.kind {
            ProposalKind::Brief => {
                serde_json::json!({ "text": card.brief_text.as_deref().unwrap_or_default() })
            }
            ProposalKind::Settings | ProposalKind::Notes => {
                serde_json::json!({ "accepted": card.accepted_paths() })
            }
            ProposalKind::Git => serde_json::json!({}),
        };
        self.respond(&request.id, ApprovalDecision::Submit { response })
    }

    /// Declines the coordinator proposal.
    pub fn proposal_decline(&mut self, store: &Store) -> Vec<String> {
        self.requests_decline(store, None)
    }

    /// Submits a pick-card result object.
    pub fn pick_submit(&mut self, store: &Store, result: serde_json::Value) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Approval(request)) = self.active_item() else {
            return Vec::new();
        };
        self.respond(&request.id, ApprovalDecision::Submit { response: result })
    }

    /// Records a visual-answer draft from the page.
    pub fn visual_draft(&mut self, label: String, answer_json: String) {
        self.requests.visual_draft = label;
        self.requests.visual_draft_json = answer_json;
        self.announce();
    }

    /// Sends the drafted visual answer.
    pub fn visual_send(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Approval(request)) = self.active_item() else {
            return Vec::new();
        };
        if self.requests.visual_draft.is_empty() {
            return Vec::new();
        }
        let answer: serde_json::Value = serde_json::from_str(&self.requests.visual_draft_json)
            .unwrap_or_else(|_| serde_json::json!(self.requests.visual_draft));
        self.respond(
            &request.id,
            ApprovalDecision::Submit {
                response: serde_json::json!({
                    "answer": answer,
                    "label": self.requests.visual_draft,
                }),
            },
        )
    }

    /// Skips the visual answer.
    pub fn visual_skip(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Approval(request)) = self.active_item() else {
            return Vec::new();
        };
        self.respond(
            &request.id,
            ApprovalDecision::Deny {
                reason: Some("skipped".to_string()),
            },
        )
    }

    /// Answers the visual with a typed composer reply.
    pub fn visual_reply(&mut self, store: &Store, text: &str) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Approval(request)) = self.active_item() else {
            return Vec::new();
        };
        self.respond(
            &request.id,
            ApprovalDecision::Submit {
                response: serde_json::json!({ "reply": text }),
            },
        )
    }

    /// Queues a record correction/reply once: the button
    /// stays on the transcript record after pressing, so
    /// a second press (double click, or re-pressing
    /// before the tray updates) queued the identical
    /// correction twice. While that exact text still
    /// sits in this thread's queue it queues nothing;
    /// once it is sent or removed, pressing again is a
    /// fresh correction and goes through.
    fn queue_record_text(&mut self, store: &Store, text: String) -> Vec<String> {
        let Some(thread_id) = &self.selected_id else {
            return Vec::new();
        };
        let already = self.composer.queue.items.iter().any(|item| {
            &item.thread_id == thread_id
                && item.message.parts.iter().any(
                    |part| matches!(part, ContentPart::Text { text: queued } if queued == &text),
                )
        });
        if already {
            return Vec::new();
        }
        self.queue_text(store, text)
    }

    /// Deadline-record `Change answer`: queues the correction.
    pub fn record_change_answer(
        &mut self,
        store: &Store,
        question: &str,
        chose: &str,
        rather: &str,
    ) -> Vec<String> {
        self.queue_record_text(
            store,
            format!("I'd rather have “{rather}” for “{question}” instead of “{chose}”."),
        )
    }

    /// Restart-expired record `Reply in chat`: queues the answer.
    pub fn record_reply_in_chat(
        &mut self,
        store: &Store,
        question: &str,
        answer: &str,
    ) -> Vec<String> {
        self.queue_record_text(store, format!("For “{question}”: {answer}"))
    }

    /// Refreshes pending requests from the daemon.
    pub fn requests_refresh(&mut self) -> Vec<String> {
        let thread = self.selected_id.clone();
        let mut frames = self.link.approvals_list(thread.as_deref()).send;
        frames.extend(self.link.requests_progress(thread.as_deref()).send);
        frames
    }

    /// Folds `RequestAnswered`.
    pub fn requests_on_answered(&mut self, approval_id: &str) {
        // A padded id settles the same card; a blank one
        // settles nothing (and must not clear a live draft).
        let Some(approval_id) = crate::canonical_id(approval_id) else {
            return;
        };
        // An answered question's typed draft is settled, not expired.
        self.requests
            .expired
            .retain(|draft| !crate::same_id(&draft.key, &approval_id));
        // Only the settled card's own drafts drop: an answer
        // for some other request (another thread, another
        // client) must not wipe the live card's secret/code
        // draft or unstick its sending state.
        let own_card = self.requests_card_is(&approval_id);
        if crate::same_id(&self.requests.sending_id, &approval_id) {
            self.requests.sending_id.clear();
        }
        // The act step's own answer settles its guard, so
        // the row it drove (or its next phase's row) can
        // be pressed again.
        self.requests.settle_act(&approval_id);
        if !own_card {
            return;
        }
        // A settled secret/askpass value must not linger in view
        // state (the daemon redacts stored/broadcast copies; the
        // client drops its draft on settle, success or decline).
        self.requests.secret_value.clear();
        self.requests.secret_revealed = false;
        self.requests.code_text.clear();
        if let Some(state) = &mut self.requests.login {
            state.callback_text.clear();
        }
        if let Some(state) = &mut self.requests.question {
            state.sending = false;
        }
        if let Some(state) = &mut self.requests.async_state {
            state.sending = false;
        }
        self.announce();
    }

    /// Composer lines expired questions in the open thread would
    /// restore, in expiry order. Empty means no notice to show.
    #[must_use]
    pub fn requests_expired_lines(&self) -> Vec<String> {
        let Some(thread_id) = &self.selected_id else {
            return Vec::new();
        };
        self.requests
            .expired
            .iter()
            .filter(|draft| &draft.thread_id == thread_id)
            .flat_map(|draft| draft.lines.clone())
            .collect()
    }

    /// Restores expired-question answers into the open thread's
    /// composer as editable text and forgets the drafts. Nothing is
    /// sent. False when there is nothing to restore.
    pub fn requests_expired_restore(&mut self) -> bool {
        let lines = self.requests_expired_lines();
        if lines.is_empty() {
            return false;
        }
        let Some(thread_id) = self.selected_id.clone() else {
            return false;
        };
        let merged = merge_restore_text(&self.draft_mut().text, &lines);
        self.draft_mut().text.clone_from(&merged);
        self.composer.persist_dirty = true;
        let caret = utf16_len(&merged);
        self.restore_editor(merged, caret);
        self.requests
            .expired
            .retain(|draft| draft.thread_id != thread_id);
        self.announce();
        true
    }

    /// Forgets the open thread's expired-question drafts.
    pub fn requests_expired_dismiss(&mut self) {
        if let Some(thread_id) = &self.selected_id {
            self.requests
                .expired
                .retain(|draft| &draft.thread_id != thread_id);
        }
        self.announce();
    }

    /// Whether the live card state belongs to `approval_id`:
    /// it is the active card, the one sending, or the login
    /// handoff's card. Anything else is some other request,
    /// whose settle/failure must not touch this card.
    fn requests_card_is(&self, approval_id: &str) -> bool {
        crate::same_id(&self.requests.active_id, approval_id)
            || crate::same_id(&self.requests.sending_id, approval_id)
            || self
                .requests
                .login
                .as_ref()
                .is_some_and(|state| crate::same_id(&state.approval_id, approval_id))
    }

    /// Folds `RequestFailed`: the card stays with failure copy.
    pub fn requests_on_failed(&mut self, approval_id: &str, message: &str) {
        let Some(approval_id) = crate::canonical_id(approval_id) else {
            return;
        };
        // A failure for some other request neither banners
        // the live card nor unsticks its sending state.
        if !self.requests_card_is(&approval_id) {
            return;
        }
        if crate::same_id(&self.requests.sending_id, &approval_id) {
            self.requests.sending_id.clear();
        }
        // A failed act step re-enables its row for a retry.
        self.requests.settle_act(&approval_id);
        if let Some(state) = &mut self.requests.question {
            state.sending = false;
        }
        if let Some(state) = &mut self.requests.async_state {
            state.sending = false;
        }
        self.requests.error = if message.trim().is_empty() {
            SEND_FAILED.to_string()
        } else {
            message.to_string()
        };
        self.announce();
    }

    /// Folds `RequestProgress`. Returns frames when the update
    /// completes an armed cross-machine page open (the handoff
    /// call).
    pub fn requests_on_progress(&mut self, mut progress: RequestProgress) -> Vec<String> {
        // Progress keys by card identity: padded folds onto
        // the card, blank keys nothing a card can match.
        let Some(approval_id) = crate::canonical_id(&progress.approval_id) else {
            return Vec::new();
        };
        progress.approval_id = approval_id.clone();
        progress.thread_id = progress.thread_id.trim().to_string();
        // Progress is the daemon reacting to the act step
        // (browser waiting, retry running, cancel back to
        // asking): its guard settles even if the act's own
        // answer fold was missed.
        self.requests.settle_act(&approval_id);
        self.requests.progress.insert(approval_id, progress);
        let frames = self.login_maybe_handoff();
        self.announce();
        frames
    }

    /// Folds `ApprovalsListed`: reconciles the open thread's
    /// pending approvals with the daemon's unresolved list.
    pub fn requests_on_listed(&mut self, approvals: Vec<ApprovalRequest>) {
        if let Some(state) = &mut self.transcript {
            let thread_id = state.thread_id.clone();
            // Padded ids fold onto their card/thread, blank
            // ids name no card, duplicates list once. A blank
            // thread id stays global, as before.
            let approvals: Vec<ApprovalRequest> = approvals
                .into_iter()
                .filter(|a| {
                    a.thread_id.trim().is_empty() || crate::same_id(&a.thread_id, &thread_id)
                })
                .map(|mut a| {
                    a.thread_id = a.thread_id.trim().to_string();
                    a.turn_id = a.turn_id.trim().to_string();
                    a.tool_call_id = a.tool_call_id.and_then(|id| crate::canonical_id(&id));
                    a
                })
                .collect();
            state.pending_approvals = crate::dedupe_by_id(approvals, |a| &mut a.id);
        }
        let _ = self.requests_sync();
        self.announce();
    }
}
