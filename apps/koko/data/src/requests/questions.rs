//! Blocking/async question flow handlers.

use super::*;

impl Koko {
    /// Updates the current question's custom answer draft.
    pub fn question_custom(&mut self, text: String) {
        if let Some(state) = &mut self.requests.question {
            let step = state.step;
            if let Some(slot) = state.custom.get_mut(step) {
                *slot = text;
            }
            if let Some(slot) = state.touched.get_mut(step) {
                *slot = true;
            }
            state.custom_open = true;
        }
        self.announce();
    }

    /// Adds an attachment to the current question (max 6).
    /// Blocked on the Contract: question cards have no
    /// file-picker action to supply a `UserInputAttachment`;
    /// state, review rendering, and submit already carry
    /// attachments once one lands.
    pub fn question_attach(&mut self, attachment: koko_protocol::requests::UserInputAttachment) {
        if let Some(state) = &mut self.requests.question {
            let step = state.step;
            if let Some(slot) = state.attachments.get_mut(step)
                && slot.len() < koko_protocol::requests::MAX_ANSWER_ATTACHMENTS
            {
                slot.push(attachment);
            }
        }
        self.announce();
    }

    /// Removes an attachment from the current question.
    /// Same Contract blocker as `question_attach`: no
    /// attachment row/action on the question card yet.
    pub fn question_detach(&mut self, index: usize) {
        if let Some(state) = &mut self.requests.question {
            let step = state.step;
            if let Some(slot) = state.attachments.get_mut(step)
                && index < slot.len()
            {
                slot.remove(index);
            }
        }
        self.announce();
    }

    /// Primary button on a question card (Next/Review/Send).
    pub fn question_next(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Approval(request)) = self.active_item() else {
            return Vec::new();
        };
        let questions = form_questions(&request);
        let Some(state) = &mut self.requests.question else {
            return Vec::new();
        };
        if !state.can_advance(&questions) {
            return Vec::new();
        }
        if state.step >= questions.len() || questions.len() <= 1 {
            return self.question_submit(&request, &questions);
        }
        state.step += 1;
        state.cursor = 0;
        state.custom_open = questions
            .get(state.step)
            .is_some_and(|q| q.options.is_empty() && q.allow_custom && !q.secret);
        self.requests.cursor = 0;
        self.announce();
        Vec::new()
    }

    fn question_submit(
        &mut self,
        request: &ApprovalRequest,
        questions: &[UserInputQuestion],
    ) -> Vec<String> {
        let Some(state) = &self.requests.question else {
            return Vec::new();
        };
        match state.answers(questions) {
            // Approving a plan takes the approval option alone; a
            // note beside it would silently keep Plan. Hold the
            // send and say so, keeping both the pick and the note.
            Ok(answers) if plan_note_blocks_approval(request, &answers) => {
                self.requests.error = "Approving the plan takes the approval option alone. Clear the note to start implementing, or pick another option.".to_string();
                self.announce();
                Vec::new()
            }
            Ok(answers) => self.respond(
                &request.id,
                ApprovalDecision::Submit {
                    response: normalized_submit(&answers),
                },
            ),
            Err(message) => {
                self.requests.error = message.to_string();
                self.announce();
                Vec::new()
            }
        }
    }

    /// Back button on a question card.
    pub fn question_back(&mut self) {
        if let Some(state) = &mut self.requests.question
            && state.step > 0
        {
            state.step -= 1;
            state.cursor = 0;
            self.requests.cursor = 0;
        }
        self.announce();
    }

    /// Jumps to a question step (review-row edit).
    pub fn question_edit_step(&mut self, step: usize) {
        if let Some(state) = &mut self.requests.question {
            // Clamp to the review step: a contract arg past it
            // (huge f64 saturates to usize::MAX) would strand
            // the card where custom/attach writes vanish.
            state.step = step.min(state.custom.len());
            state.cursor = 0;
            self.requests.cursor = 0;
        }
        self.announce();
    }

    /// `Wait for me` on a deadline question (`requests.act hold`).
    pub fn question_hold(&mut self, store: &Store) -> Vec<String> {
        self.requests_act(store, "hold", None)
    }

    /// Pauses/resumes a deadline countdown (hover/focus/typing).
    /// Blocked on the Contract: no hover/focus/blur action on
    /// the request card exists to call this, and typing only
    /// sets `deadline_paused` locally (`requests_note_typing`)
    /// without a daemon `pause`/`resume`. Wire both arms when
    /// the card gains those actions; do not fake it from the
    /// typing guard alone (resume would never fire).
    pub fn requests_deadline_pause(&mut self, store: &Store, state: DeadlineState) -> Vec<String> {
        let paused = state == DeadlineState::Paused;
        if self.requests.deadline_paused == paused {
            return Vec::new();
        }
        self.requests.deadline_paused = paused;
        self.requests_act(store, if paused { "pause" } else { "resume" }, None)
    }

    /// Updates the current async question's custom draft.
    pub fn async_custom(&mut self, text: String) {
        let step = self.requests.async_step;
        if let Some(state) = &mut self.requests.async_state {
            if let Some(slot) = state.custom.get_mut(step) {
                *slot = text;
            }
            if let Some(slot) = state.touched.get_mut(step) {
                *slot = true;
            }
            // Only latch the row open for a live card; a stray
            // edit must not pre-open the next card's custom row.
            self.requests.async_custom_open = true;
        }
        self.announce();
    }

    /// Primary button on the async panel.
    pub fn async_next(&mut self, store: &Store) -> Vec<String> {
        let _ = store;
        let Some(StackItem::Async(request)) = self.active_item() else {
            return Vec::new();
        };
        if self.requests.async_step + 1 < request.questions.len() {
            self.requests.async_step += 1;
            self.requests.cursor = 0;
            self.requests.async_custom_open = false;
            self.announce();
            return Vec::new();
        }
        let Some(state) = &self.requests.async_state else {
            return Vec::new();
        };
        let Some(answers) = state.joined(&request) else {
            return Vec::new();
        };
        let Some(thread_id) = self.selected_id.clone() else {
            return Vec::new();
        };
        // Settle once, as in respond(): no second threads.answer
        // while this async request is already sending.
        if self.requests.sending(&request.id) {
            return Vec::new();
        }
        self.requests.sending_id = request.id.clone();
        if let Some(state) = &mut self.requests.async_state {
            state.sending = true;
        }
        self.link
            .thread_answer(&thread_id, &request.id, &answers)
            .send
    }

    /// Back button on the async panel.
    pub fn async_back(&mut self) {
        if self.requests.async_step > 0 {
            self.requests.async_step -= 1;
            self.requests.cursor = 0;
            self.requests.async_custom_open = false;
        }
        self.announce();
    }
}
