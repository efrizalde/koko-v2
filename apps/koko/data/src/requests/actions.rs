//! Request-stack handlers: sync, values, open/decline/choose, keys.

use super::*;

impl Koko {
    fn provider_kind(&self) -> String {
        self.selected_thread()
            .map_or_default(|t| t.provider.kind.clone())
    }

    pub(super) fn active_item(&self) -> Option<StackItem> {
        stack_items(self).into_iter().next()
    }

    /// Rebinds card state to the stack head; returns toast
    /// descriptors for requests not toasted yet. Call after every
    /// transcript fold and on thread open.
    pub fn requests_sync(&mut self) -> Vec<RequestToast> {
        let items = stack_items(self);
        self.requests.ensure_active(items.first());
        if self.requests.active_thread.is_empty()
            && let Some(thread_id) = &self.selected_id
        {
            self.requests.active_thread = thread_id.clone();
        }
        if !self.requests.sending_id.is_empty()
            && !items.iter().any(|i| i.id() == self.requests.sending_id)
        {
            self.requests.sending_id.clear();
            self.requests.error.clear();
        }
        let live: HashSet<&str> = items.iter().map(StackItem::id).collect();
        if !self.requests.act_pending_id.is_empty()
            && !live.contains(self.requests.act_pending_id.as_str())
        {
            self.requests.act_pending_id.clear();
            self.requests.act_pending_action.clear();
        }
        self.requests
            .progress
            .retain(|id, _| live.contains(id.as_str()));
        if self
            .requests
            .login
            .as_ref()
            .is_some_and(|state| !live.contains(state.approval_id.as_str()))
        {
            self.requests.login = None;
        }
        let provider = self.provider_kind();
        let mut toasts = Vec::new();
        for item in &items {
            if self.requests.toasted.insert(item.id().to_string()) {
                toasts.push(toast_for(item, &provider));
            }
        }
        toasts
    }

    /// Stack chrome value for the shell resource.
    pub fn requests_stack_value(&mut self) -> Value {
        let _ = self.requests_sync();
        let items = stack_items(self);
        let provider = self.provider_kind();
        stack_view(&self.requests, &items, &provider, self.last_now_ms).to_value()
    }

    /// Secret-catch strip value for the shell resource.
    pub fn secret_catch_value(&self) -> Value {
        if self.requests.manual_secret {
            let has_workspace = self.composer_project().is_some();
            let check = self.requests.secret_check.as_ref();
            return SecretCatchView {
                visible: true,
                phase: "manual".to_string(),
                title: "Add a secret to this workspace".to_string(),
                line: if has_workspace {
                    String::new()
                } else {
                    koko_core::composer::SECRET_NO_WORKSPACE_LINE.to_string()
                },
                name: self.requests.secret_name.clone(),
                file: self.requests.secret_file.clone(),
                check_text: check.map_or_else(String::new, |check| {
                    check.message(&self.requests.secret_file, &self.requests.secret_name)
                }),
                confirm_label: check.map_or_else(
                    || "Store".to_string(),
                    |check| check.confirm_label().to_string(),
                ),
                can_store: has_workspace
                    && !self.requests.secret_storing
                    && !self.requests.manual_value.trim().is_empty()
                    && !self.requests.secret_name.trim().is_empty()
                    && !self.requests.secret_file.trim().is_empty()
                    && !check.is_some_and(|check| check.blocked()),
                has_workspace,
                manual_value: self.requests.manual_value.clone(),
            }
            .to_value();
        }
        let Some(catch) = &self.requests.secret_catch else {
            return SecretCatchView::default().to_value();
        };
        let has_workspace = self.composer_project().is_some();
        let check = self.requests.secret_check.as_ref();
        SecretCatchView {
            visible: true,
            phase: match catch.phase {
                SecretCatchPhase::Detected => "detected".to_string(),
                SecretCatchPhase::Name => "name".to_string(),
            },
            title: koko_core::composer::SECRET_DETECTED_TITLE.to_string(),
            line: catch.secret.detected_line(if has_workspace {
                WorkspacePresence::Present
            } else {
                WorkspacePresence::Absent
            }),
            name: self.requests.secret_name.clone(),
            file: self.requests.secret_file.clone(),
            check_text: check.map_or_else(String::new, |check| {
                check.message(&self.requests.secret_file, &self.requests.secret_name)
            }),
            confirm_label: check.map_or_else(
                || "Store".to_string(),
                |check| check.confirm_label().to_string(),
            ),
            can_store: has_workspace
                && !self.requests.secret_storing
                && !self.requests.secret_name.trim().is_empty()
                && !self.requests.secret_file.trim().is_empty()
                && !check.is_some_and(|check| check.blocked()),
            has_workspace,
            manual_value: String::new(),
        }
        .to_value()
    }

    /// Expired-restore notice value for the shell resource.
    pub fn expired_notice_value(&self) -> Value {
        expired_notice_view(&self.requests_expired_lines()).to_value()
    }

    /// Active card value for the shell resource.
    pub fn requests_card_value(&mut self) -> Value {
        let _ = self.requests_sync();
        let provider = self.provider_kind();
        let cwd = self.thread_cwd();
        if let Some(item) = self.active_item() {
            card_view(
                &self.requests,
                &item,
                &provider,
                &cwd,
                self.last_now_ms,
                self.settings_panel.privacy,
            )
            .to_value()
        } else {
            let empty = StackItem::Async(Box::default());
            let mut view = card_view(
                &self.requests,
                &empty,
                &provider,
                &cwd,
                self.last_now_ms,
                self.settings_panel.privacy,
            );
            view.kind = String::new();
            view.key = String::new();
            view.title = String::new();
            view.options.clear();
            view.to_value()
        }
    }

    /// The selected thread's workspace folder (project root).
    #[must_use]
    pub fn thread_cwd(&self) -> String {
        let Some(thread) = self.selected_thread() else {
            return String::new();
        };
        self.projects
            .iter()
            .find(|project| project.id == thread.project_id)
            .map(|project| project.path.clone())
            .unwrap_or_default()
    }

    /// Extra transcript bottom room the floating request stack and
    /// queue tray need beyond the plain composer spacer, so the
    /// tail scrolls clear of both overlays.
    #[must_use]
    pub fn composer_overlay_extra(&self) -> f64 {
        let items = stack_items(self);
        let provider = self.provider_kind();
        let stack = stack_view(&self.requests, &items, &provider, self.last_now_ms);
        let mut extra = 0.0;
        if stack.visible {
            if stack.held || stack.collapsed {
                extra += 44.0;
            } else if let Some(item) = self.active_item() {
                let cwd = self.thread_cwd();
                let card = card_view(
                    &self.requests,
                    &item,
                    &provider,
                    &cwd,
                    self.last_now_ms,
                    self.settings_panel.privacy,
                );
                extra += card_height_estimate(&card) + 8.0;
                extra += stack.slivers * 10.0;
            }
        }
        let queued = self.composer.queue.items.len() as f64;
        if queued > 0.0 {
            extra += 66.0 + queued * 26.0;
        }
        extra.min(720.0)
    }

    /// Records a composer keystroke for the typing guard.
    pub fn requests_note_typing(&mut self, now_ms: i64) {
        self.requests.typing_last_ms = now_ms;
        self.requests.deadline_paused = true;
    }

    /// Opens a held card (hint click) and uncollapses the stack.
    pub fn requests_open(&mut self) {
        self.requests.typing_opened = true;
        self.requests.collapsed = false;
        self.announce();
    }

    /// Collapses/expands the stack (`request-hide`).
    pub fn requests_toggle_collapsed(&mut self) {
        self.requests.collapsed = !self.requests.collapsed;
        self.announce();
    }

    /// Composer placeholder override while a request waits.
    #[must_use]
    pub fn requests_placeholder(&self) -> Option<&'static str> {
        match self.active_item()? {
            StackItem::Approval(request) => {
                if is_visual_answer(&request) {
                    Some(VISUAL_PLACEHOLDER)
                } else {
                    Some(pending_placeholder(&request))
                }
            }
            StackItem::Async(_) => None,
        }
    }

    /// Whether the send gate must block for a caught secret.
    #[must_use]
    pub fn requests_secret_pending(&self) -> bool {
        self.requests.secret_pending()
    }

    pub(super) fn respond(&mut self, id: &str, decision: ApprovalDecision) -> Vec<String> {
        // Computer-consent answer floor: inside its first 750 ms the
        // card ignores answers (the daemon refuses them too), so a
        // stray click cannot hand over the cursor. Nothing is sent
        // or marked sending; the card simply stays answerable.
        if self.last_now_ms > 0
            && let Some(StackItem::Approval(request)) = self.active_item()
            && request.id == id
            && answer_floor_remaining_ms(
                &request,
                parse_rfc3339_ms(&request.created_at),
                self.last_now_ms,
            ) > 0
        {
            self.requests.error = "You can answer in a moment\u{2026}".to_string();
            self.announce();
            return Vec::new();
        }
        // Settle once: a second answer for a card already sending
        // (double click, keyboard repeat, another surface) must not
        // emit a second approvals.respond. A failure clears
        // sending_id, so retry after failure still works.
        if self.requests.sending(id) {
            return Vec::new();
        }
        self.requests.sending_id = id.to_string();
        self.requests.error.clear();
        if let Some(state) = &mut self.requests.question {
            state.sending = true;
        }
        if let Some(state) = &mut self.requests.async_state {
            state.sending = true;
        }
        let params = ApprovalsRespondParams {
            approval_id: id.to_string(),
            decision,
        };
        self.link.approval_respond(&params).send
    }

    pub(super) fn queue_text(&mut self, store: &Store, text: String) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        let queued = QueuedMessage {
            id: self.next_id(store),
            thread_id,
            message: UserMessage {
                parts: vec![ContentPart::Text { text }],
            },
        };
        self.composer.queue.upsert(queued.clone());
        // Only a frame that actually issues gets a
        // pending record: offline the add drops unsent
        // and no answer would ever settle the overlay.
        if self.link.is_live() {
            self.record_queue_pending(
                crate::composer::QueuePendingKind::Add,
                queued.clone(),
                None,
                0,
            );
        }
        self.link.queue_add(&queued).send
    }

    /// Declines the active request. A note forwards through the
    /// permission response on Claude/daemon cards; elsewhere it
    /// queues as the next message.
    pub fn requests_decline(&mut self, store: &Store, note: Option<String>) -> Vec<String> {
        let Some(item) = self.active_item() else {
            return Vec::new();
        };
        let mut frames = Vec::new();
        let mut sent = false;
        match &item {
            StackItem::Approval(request) => {
                let forwards = approval_card(request, &self.provider_kind(), "").reason_forwards;
                let note = note.filter(|n| !n.trim().is_empty());
                if forwards {
                    frames
                        .extend(self.respond(&request.id, ApprovalDecision::Deny { reason: note }));
                    sent = !frames.is_empty();
                } else {
                    frames
                        .extend(self.respond(&request.id, ApprovalDecision::Deny { reason: None }));
                    sent = !frames.is_empty();
                    // The note queues behind a decline that
                    // actually issued: a second press while
                    // the first is sending (or the answer
                    // floor, or a dropped offline frame)
                    // queues nothing, or the same note
                    // lands twice in the thread.
                    if sent && let Some(text) = note {
                        frames.extend(self.queue_text(store, text));
                    }
                }
            }
            StackItem::Async(_) => {}
        }
        if !sent {
            // Nothing was declined: the note draft and
            // its field stay for the retry instead of
            // clearing over a decline that never sent.
            return frames;
        }
        if let StackItem::Approval(request) = &item {
            self.requests
                .expired
                .retain(|draft| draft.key != request.id);
        }
        self.requests.decline_open = false;
        self.requests.decline_note.clear();
        frames
    }

    /// Opens the decline note field (approval cards).
    pub fn requests_decline_open(&mut self) {
        self.requests.decline_open = true;
        self.announce();
    }

    /// Updates the decline note draft.
    pub fn requests_decline_note(&mut self, text: String) {
        self.requests.decline_note = text;
        self.announce();
    }

    /// Submits the decline note (Enter in `approval-note`).
    pub fn requests_decline_submit(&mut self, store: &Store) -> Vec<String> {
        let note = self.requests.decline_note.clone();
        self.requests_decline(store, Some(note))
    }

    /// Closes the decline note without sending (Escape).
    pub fn requests_decline_cancel(&mut self) {
        self.requests.decline_open = false;
        self.announce();
    }

    /// Toggles the well expansion (⌘E / `approval-expand`).
    pub fn requests_toggle_well(&mut self) {
        self.requests.well_open = !self.requests.well_open;
        self.announce();
    }

    /// Moves the option cursor by `delta` (wraps).
    pub fn requests_move_cursor(&mut self, delta: i64) {
        let Some(item) = self.active_item() else {
            return;
        };
        let count = self.option_count(&item);
        if count == 0 {
            return;
        }
        let next = (self.cursor_of(&item) as i64)
            .saturating_add(delta)
            .rem_euclid(count as i64);
        self.set_cursor(&item, next as usize);
        self.announce();
    }

    fn option_count(&self, item: &StackItem) -> usize {
        let provider = self.provider_kind();
        card_view(
            &self.requests,
            item,
            &provider,
            "",
            self.last_now_ms,
            self.settings_panel.privacy,
        )
        .options
        .len()
    }

    fn cursor_of(&self, item: &StackItem) -> usize {
        match item {
            StackItem::Approval(request)
                if matches!(
                    card_kind(request),
                    CardKind::Question
                        | CardKind::Select
                        | CardKind::TextForm
                        | CardKind::Elicitation
                ) =>
            {
                self.requests
                    .question
                    .as_ref()
                    .map_or(self.requests.cursor, |q| q.cursor)
            }
            _ => self.requests.cursor,
        }
    }

    fn set_cursor(&mut self, item: &StackItem, cursor: usize) {
        self.requests.cursor = cursor;
        if let StackItem::Approval(request) = item
            && matches!(
                card_kind(request),
                CardKind::Question | CardKind::Select | CardKind::TextForm | CardKind::Elicitation
            )
            && let Some(state) = &mut self.requests.question
        {
            state.cursor = cursor;
        }
    }

    /// Chooses option row `index` (click or digit).
    pub fn requests_choose(&mut self, store: &Store, index: usize) -> Vec<String> {
        let Some(item) = self.active_item() else {
            return Vec::new();
        };
        if self.requests.sending(item.id()) {
            return Vec::new();
        }
        // A bogus index past the last row names no row; moving
        // the cursor there would strand it where Enter answers
        // nothing instead of the highlighted row.
        if index < self.option_count(&item) {
            self.set_cursor(&item, index);
        }
        match &item {
            StackItem::Async(request) => self.async_choose(request, index),
            StackItem::Approval(request) => self.approval_choose(store, request, index),
        }
    }

    fn approval_choose(
        &mut self,
        store: &Store,
        request: &ApprovalRequest,
        index: usize,
    ) -> Vec<String> {
        if is_visual_answer(request) {
            return Vec::new();
        }
        if self.requests.proposal.is_some() {
            return Vec::new();
        }
        match card_kind(request) {
            CardKind::Question | CardKind::Select | CardKind::TextForm | CardKind::Elicitation => {
                self.question_choose(request, index)
            }
            CardKind::Confirm => match index {
                0 => self.respond(
                    &request.id,
                    ApprovalDecision::Submit {
                        response: serde_json::json!({ "confirmed": true }),
                    },
                ),
                1 => self.respond(
                    &request.id,
                    ApprovalDecision::Submit {
                        response: serde_json::json!({ "confirmed": false }),
                    },
                ),
                // The card has exactly three rows; a past-end
                // index names none of them, not Decline.
                2 => self.requests_decline(store, None),
                _ => Vec::new(),
            },
            CardKind::Login | CardKind::Permission => {
                let provider = self.provider_kind();
                let item = StackItem::Approval(Box::new(request.clone()));
                let view = card_view(
                    &self.requests,
                    &item,
                    &provider,
                    "",
                    self.last_now_ms,
                    self.settings_panel.privacy,
                );
                let Some(row) = view.options.get(index) else {
                    return Vec::new();
                };
                let action = row.key.clone();
                if action == "open" {
                    // Re-arm the page open (and the cross-machine
                    // catch) without re-driving the daemon step.
                    self.login_arm_page(request);
                    return self.login_maybe_handoff();
                }
                if action == "paste" {
                    return self.login_submit_code(store);
                }
                if action == "cancel" || action == "stop" {
                    // Asking: the row declines the approval.
                    // Once a sign-in is running, Cancel stops
                    // that attempt (`requests.act` cancel) and
                    // the card returns to its rows.
                    let running = card_kind(request) == CardKind::Login
                        && self.requests.progress.get(&request.id).is_some_and(|p| {
                            matches!(
                                p.phase,
                                RequestPhase::Waiting
                                    | RequestPhase::Verifying
                                    | RequestPhase::PasteCode
                                    | RequestPhase::Failed
                            )
                        });
                    if running {
                        // A second cancel press must not
                        // re-drive the stop (or re-clear the
                        // page arm) behind the first.
                        if self.requests.act_pending(&request.id, "cancel") {
                            return Vec::new();
                        }
                        if let Some(state) = &mut self.requests.login {
                            state.wants_page = false;
                        }
                        return self.requests_act(store, "cancel", None);
                    }
                    return self.requests_decline(store, None);
                }
                if action == "done" {
                    return Vec::new();
                }
                if action == "browser" || action == "retry" {
                    // A second press while the first step is
                    // in flight re-arms nothing: re-arming
                    // would drop the live catch/fallback and
                    // callback draft, and the act behind it
                    // would start a twin sign-in.
                    if self.requests.act_pending(&request.id, &action) {
                        return Vec::new();
                    }
                    // This client chose the browser, so this
                    // client offers the page (and catches its
                    // return when it signs in elsewhere).
                    self.login_arm_page(request);
                    let mut frames = self.requests_act(store, &action, None);
                    frames.extend(self.login_maybe_handoff());
                    return frames;
                }
                self.requests_act(store, &action, None)
            }
            CardKind::Secret | CardKind::Askpass | CardKind::Pick => Vec::new(),
            _ => {
                let built = approval_card(request, &self.provider_kind(), &self.thread_cwd());
                let Some(option) = built.options.get(index) else {
                    return Vec::new();
                };
                if option.decline {
                    self.requests.decline_open = true;
                    self.announce();
                    return Vec::new();
                }
                let decision = option.decision.clone();
                self.respond(&request.id, decision)
            }
        }
    }

    fn question_choose(&mut self, request: &ApprovalRequest, index: usize) -> Vec<String> {
        let questions = form_questions(request);
        let Some(state) = &mut self.requests.question else {
            return Vec::new();
        };
        if state.step >= questions.len() {
            state.step = index.min(questions.len().saturating_sub(1));
            state.cursor = 0;
            self.announce();
            return Vec::new();
        }
        let question = &questions[state.step];
        if index >= question.options.len() {
            // The custom row is exactly `options.len()`, and
            // only exists when the question allows a custom
            // (non-secret) answer; past it is a bogus index.
            if index == question.options.len() && question.allow_custom && !question.secret {
                state.custom_open = true;
                state.cursor = question.options.len();
                self.announce();
            }
            return Vec::new();
        }
        let label = question.options[index].label.clone();
        state.cursor = index;
        let step = state.step;
        if let Some(slot) = state.touched.get_mut(step) {
            *slot = true;
        }
        if let Some(picked) = state.picked.get_mut(step) {
            if question.multi_select {
                if let Some(pos) = picked.iter().position(|l| l == &label) {
                    picked.remove(pos);
                } else {
                    picked.push(label);
                }
            } else {
                *picked = vec![label];
            }
        }
        self.announce();
        Vec::new()
    }

    fn async_choose(&mut self, request: &AsyncQuestionRequest, index: usize) -> Vec<String> {
        let step = self.requests.async_step;
        let Some(question) = request.questions.get(step) else {
            return Vec::new();
        };
        if index >= question.options.len() {
            // The custom row is exactly `options.len()`; past
            // it is a bogus index and opens nothing.
            if index == question.options.len() {
                self.requests.async_custom_open = true;
                self.requests.cursor = question.options.len();
                self.announce();
            }
            return Vec::new();
        }
        let label = question.options[index].clone();
        if let Some(state) = &mut self.requests.async_state {
            if let Some(slot) = state.picked.get_mut(step) {
                *slot = Some(label);
            }
            if let Some(slot) = state.touched.get_mut(step) {
                *slot = true;
            }
        }
        self.requests.cursor = index;
        self.announce();
        Vec::new()
    }

    /// Digit key (1–9) on the active card.
    pub fn requests_digit(&mut self, store: &Store, digit: usize) -> Vec<String> {
        if digit == 0 {
            return Vec::new();
        }
        self.requests_choose(store, digit - 1)
    }

    /// Enter on the active card.
    pub fn requests_enter(&mut self, store: &Store) -> Vec<String> {
        let Some(item) = self.active_item() else {
            return Vec::new();
        };
        if self.requests.decline_open {
            return self.requests_decline_submit(store);
        }
        match &item {
            StackItem::Async(_) => self.async_next(store),
            StackItem::Approval(request) => {
                if is_visual_answer(request) {
                    return self.visual_send(store);
                }
                if self.requests.proposal.is_some() {
                    return self.proposal_accept(store);
                }
                match card_kind(request) {
                    CardKind::Question
                    | CardKind::Select
                    | CardKind::TextForm
                    | CardKind::Elicitation => self.question_next(store),
                    CardKind::Login => {
                        if self
                            .requests
                            .progress
                            .get(&request.id)
                            .is_some_and(|p| p.phase == RequestPhase::PasteCode)
                        {
                            self.login_submit_code(store)
                        } else {
                            let cursor = self.requests.cursor;
                            self.requests_choose(store, cursor)
                        }
                    }
                    CardKind::Secret | CardKind::Askpass => self.secret_submit(store),
                    CardKind::Pick => self.pick_submit(store, serde_json::json!({})),
                    _ => {
                        let cursor = self.requests.cursor;
                        self.requests_choose(store, cursor)
                    }
                }
            }
        }
    }

    /// Escape on the active card: close the note, open a held
    /// card, or cancel the turn.
    /// The card's primary button, dispatched by card kind.
    pub fn requests_primary(&mut self, store: &Store) -> Vec<String> {
        match self.active_item() {
            Some(StackItem::Async(_)) => self.async_next(store),
            Some(StackItem::Approval(request)) => match stack_kind(&request) {
                "question" | "form" => self.question_next(store),
                "visual" => self.visual_send(store),
                "coordinator" => self.proposal_accept(store),
                "login" => self.login_submit_code(store),
                "secret" => self.secret_submit(store),
                _ => self.requests_enter(store),
            },
            None => Vec::new(),
        }
    }

    /// The card's secondary button, dispatched by card kind.
    pub fn requests_secondary(&mut self, store: &Store) -> Vec<String> {
        match self.active_item() {
            Some(StackItem::Async(_)) => {
                self.async_back();
                Vec::new()
            }
            Some(StackItem::Approval(request)) => match stack_kind(&request) {
                "visual" => self.visual_skip(store),
                "coordinator" => self.proposal_decline(store),
                "question" | "form" => {
                    let step = self
                        .requests
                        .question
                        .as_ref()
                        .map_or(0, |state| state.step);
                    if step > 0 {
                        self.question_back();
                        Vec::new()
                    } else {
                        self.requests_decline_open();
                        Vec::new()
                    }
                }
                "login" | "permission" | "secret" | "pick" => self.requests_decline(store, None),
                _ => {
                    self.requests_decline_open();
                    Vec::new()
                }
            },
            None => Vec::new(),
        }
    }

    pub fn requests_escape(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        if self.requests.decline_open {
            self.requests_decline_cancel();
            return Vec::new();
        }
        let Some(item) = self.active_item() else {
            return Vec::new();
        };
        if self.requests.held(&item, self.last_now_ms) {
            self.requests_open();
            return Vec::new();
        }
        if let Some(state) = &mut self.requests.question
            && state.custom_open
        {
            state.custom_open = false;
            self.announce();
            return Vec::new();
        }
        match self.selected_id.clone() {
            Some(thread_id) => self.link.interrupt(&thread_id).send,
            None => Vec::new(),
        }
    }

    /// Key dispatch for the card (`up`/`down`/`enter`/`escape`/
    /// `cmd-e`/digits).
    pub fn requests_key(&mut self, store: &Store, key: &str) -> Vec<String> {
        match key {
            "up" => {
                self.requests_move_cursor(-1);
                Vec::new()
            }
            "down" => {
                self.requests_move_cursor(1);
                Vec::new()
            }
            "enter" => self.requests_enter(store),
            "escape" => self.requests_escape(store),
            "cmd-e" => {
                self.requests_toggle_well();
                Vec::new()
            }
            other => match other.parse::<usize>() {
                Ok(digit) if (1..=9).contains(&digit) => self.requests_digit(store, digit),
                _ => Vec::new(),
            },
        }
    }
}
