//! Optimistic queue mutations awaiting their daemon
//! answer: overlaying them on authoritative queue
//! lists, settling them as lists/events reflect them,
//! and rolling them back on failure. See
//! [`QueuePendingOp`] for why the record exists; the
//! success answer itself names no operation, so a
//! mutation settles only when a list or queue event
//! shows its effect (or its failure arrives).

use super::*;

fn same_parts(a: &QueuedMessage, b: &QueuedMessage) -> bool {
    serde_json::to_value(&a.message.parts).ok() == serde_json::to_value(&b.message.parts).ok()
}

impl Koko {
    /// Records one optimistic queue mutation. Only call
    /// when the frame actually issues: offline actions
    /// refuse before this, and a mutation nobody sent
    /// must not overlay later lists forever.
    pub(crate) fn record_queue_pending(
        &mut self,
        kind: QueuePendingKind,
        row: QueuedMessage,
        prior: Option<QueuedMessage>,
        index: usize,
    ) {
        self.composer.queue_pending.push(QueuePendingOp {
            kind,
            row,
            prior,
            index,
        });
    }

    /// Drops every pending op for one message on one
    /// thread: a delivery/removal event for a thread
    /// that is not open still settles its ops (left
    /// recorded, an add delivered while away overlaid
    /// the empty list on return as a ghost), but an
    /// event naming another thread must not settle
    /// this thread's op over a reused id.
    pub(crate) fn clear_queue_pending_for(&mut self, thread_id: &str, message_id: &str) {
        self.composer.queue_pending.retain(|op| {
            !(same_id(&op.row.thread_id, thread_id) && same_id(&op.row.id, message_id))
        });
    }

    /// Drops only the steer record for one message
    /// (its failed bubble was resolved into the draft,
    /// so the daemon row may return on the next list).
    pub(crate) fn clear_queue_steer_pending(&mut self, thread_id: &str, message_id: &str) {
        self.composer.queue_pending.retain(|op| {
            !(op.kind == QueuePendingKind::Steer
                && same_id(&op.row.thread_id, thread_id)
                && same_id(&op.row.id, message_id))
        });
    }

    /// A send failure settles every pending op for the
    /// message except a steer: the failed bubble
    /// carries the steered text while the daemon row
    /// is still queued, so the steer record stays as
    /// its suppression — clearing it let the row
    /// return on the next list beside the bubble, to
    /// deliver on its own and duplicate a retry. The
    /// record settles when the bubble does (retry
    /// answer, edit into the draft, delivery event).
    pub(crate) fn fail_queue_pending(&mut self, thread_id: &str, message_id: &str) {
        self.composer.queue_pending.retain(|op| {
            op.kind == QueuePendingKind::Steer
                || !(same_id(&op.row.thread_id, thread_id) && same_id(&op.row.id, message_id))
        });
    }

    /// Whether a steer record suppresses this message's
    /// daemon row (steer in flight, or failed with its
    /// bubble still standing).
    pub(crate) fn queue_steer_suppressed(&self, thread_id: &str, message_id: &str) -> bool {
        self.composer.queue_pending.iter().any(|op| {
            op.kind == QueuePendingKind::Steer
                && same_id(&op.row.thread_id, thread_id)
                && same_id(&op.row.id, message_id)
        })
    }

    /// Folds an authoritative `queue.list` for the open
    /// thread under the pending overlay: ops the list
    /// already reflects settle, the rest re-apply in
    /// issue order so a list issued before a mutation
    /// landed cannot drop an added/edited row or
    /// resurrect a removed/steered one. An op behind an
    /// unsettled op for the same message never settles
    /// first (a remove behind its own add: the list
    /// predating both shows neither, yet the add must
    /// not reappear alone).
    pub(crate) fn fold_queue_list(&mut self, thread_id: &str, messages: Vec<QueuedMessage>) {
        let editing = self.composer.queue.editing.clone();
        self.composer.queue.replace(messages);
        let listed = self.composer.queue.items.clone();
        self.settle_queue_pending_list(thread_id, &listed);
        let pending = self.composer.queue_pending.clone();
        for op in &pending {
            if !same_id(&op.row.thread_id, thread_id) {
                continue;
            }
            match op.kind {
                QueuePendingKind::Add => {
                    if !self
                        .composer
                        .queue
                        .items
                        .iter()
                        .any(|row| same_id(&row.id, &op.row.id))
                    {
                        self.composer.queue.items.push(op.row.clone());
                    }
                }
                QueuePendingKind::Update => {
                    // Only over a listed row: absent means
                    // delivered/removed, and resurrecting
                    // it here would fight that.
                    if self
                        .composer
                        .queue
                        .items
                        .iter()
                        .any(|row| same_id(&row.id, &op.row.id))
                    {
                        self.composer.queue.upsert(op.row.clone());
                    }
                }
                QueuePendingKind::Remove | QueuePendingKind::Steer => {
                    self.composer.queue.remove(&op.row.id);
                }
            }
        }
        // The replace clears an edit whose row the list
        // predates; the overlay just put that row back,
        // so the edit is still live.
        if self.composer.queue.editing.is_none()
            && let Some(editing) = editing
            && self
                .composer
                .queue
                .items
                .iter()
                .any(|row| same_id(&row.id, &editing))
        {
            self.composer.queue.editing = Some(editing);
        }
    }

    /// Settles the ops one authoritative list already
    /// reflects, without touching the tray: a list
    /// answer landing after the person switched away
    /// still proves its thread's mutations landed, and
    /// dropping it left an add to overlay the empty
    /// list on return once the row had delivered.
    /// Unreflected ops stay recorded (a list predating
    /// a mutation proves nothing about it), and an op
    /// behind an unsettled op for the same message
    /// never settles first.
    pub(crate) fn settle_queue_pending_list(&mut self, thread_id: &str, listed: &[QueuedMessage]) {
        let mut blocked: Vec<String> = Vec::new();
        self.composer.queue_pending.retain(|op| {
            if !same_id(&op.row.thread_id, thread_id) {
                return true;
            }
            let in_list = listed.iter().find(|row| same_id(&row.id, &op.row.id));
            let reflected = match op.kind {
                // Present at all: the daemon has the row;
                // its content is the truth from here.
                QueuePendingKind::Add => in_list.is_some(),
                // Edited content listed, or the row is
                // gone entirely (delivered/removed
                // elsewhere — the edit's failure, if any,
                // still rolls the text into the draft).
                QueuePendingKind::Update => in_list.is_none_or(|row| same_parts(row, &op.row)),
                QueuePendingKind::Remove | QueuePendingKind::Steer => in_list.is_none(),
            };
            if reflected && !blocked.iter().any(|id| same_id(id, &op.row.id)) {
                return false;
            }
            blocked.push(op.row.id.clone());
            true
        });
    }

    /// A `message_queued`/`message_queue_updated` event
    /// shows the daemon's row: the oldest pending
    /// add/update for it settles when the content
    /// matches what was sent. The row's own thread
    /// must match too, so another thread's event
    /// cannot settle this thread's op over a reused id.
    pub(crate) fn settle_queue_pending_event(&mut self, row: &QueuedMessage) {
        if let Some(pos) = self.composer.queue_pending.iter().position(|op| {
            same_id(&op.row.thread_id, &row.thread_id)
                && same_id(&op.row.id, &row.id)
                && matches!(op.kind, QueuePendingKind::Add | QueuePendingKind::Update)
                && same_parts(&op.row, row)
        }) {
            self.composer.queue_pending.remove(pos);
        }
    }

    /// Rolls back a failed queue mutation
    /// (`QueueCallFailed` names no operation, so every
    /// op queued behind the failed one for the same
    /// message on the same thread is doomed with it
    /// and settles here too; a reused id on another
    /// thread is a different message). The tray only changes when it shows the
    /// op's thread; the text always lands back in that
    /// thread's draft, merged ahead of anything typed
    /// since, instead of vanishing with the cleared
    /// composer. Returns whether an op was recorded.
    pub(crate) fn rollback_queue_pending(&mut self, thread_id: &str, message_id: &str) -> bool {
        let Some(first_pos) = self.composer.queue_pending.iter().position(|op| {
            same_id(&op.row.thread_id, thread_id) && same_id(&op.row.id, message_id)
        }) else {
            return false;
        };
        let mut ops: Vec<QueuePendingOp> = Vec::new();
        let mut rest: Vec<QueuePendingOp> = Vec::new();
        for (index, op) in std::mem::take(&mut self.composer.queue_pending)
            .into_iter()
            .enumerate()
        {
            if index >= first_pos
                && same_id(&op.row.thread_id, thread_id)
                && same_id(&op.row.id, message_id)
            {
                ops.push(op);
            } else {
                rest.push(op);
            }
        }
        self.composer.queue_pending = rest;
        let first = ops[0].clone();
        let last = ops[ops.len() - 1].clone();
        let tray_shows = self
            .selected_id
            .as_deref()
            .is_some_and(|id| same_id(id, &first.row.thread_id));
        let restore_draft = |koko: &mut Koko, row: &QueuedMessage| {
            let (draft, refs) = draft_from_parts(&row.message.parts);
            if let Some(id) = canonical_id(&row.thread_id) {
                koko.merge_restored_draft(format!("thread:{id}"), draft, refs);
            }
        };
        match first.kind {
            QueuePendingKind::Add => {
                if tray_shows {
                    self.composer.queue.remove(&first.row.id);
                }
                // Removed again before the answer: the
                // person already discarded the text.
                if last.kind != QueuePendingKind::Remove {
                    restore_draft(self, &last.row);
                }
            }
            QueuePendingKind::Update => {
                if last.kind == QueuePendingKind::Remove {
                    // The update failed but the remove may
                    // still land: keep suppressing the row
                    // (now the prior content daemon-side)
                    // under a fresh remove record, whose
                    // own failure restores it.
                    if tray_shows {
                        self.composer.queue.remove(&first.row.id);
                    }
                    if let Some(prior) = first.prior.clone() {
                        self.record_queue_pending(
                            QueuePendingKind::Remove,
                            prior,
                            None,
                            first.index,
                        );
                    }
                } else {
                    if tray_shows && let Some(prior) = first.prior.clone() {
                        self.composer.queue.upsert(prior);
                    }
                    restore_draft(self, &last.row);
                }
            }
            QueuePendingKind::Remove => {
                if tray_shows
                    && !self
                        .composer
                        .queue
                        .items
                        .iter()
                        .any(|row| same_id(&row.id, &first.row.id))
                {
                    let index = first.index.min(self.composer.queue.items.len());
                    self.composer.queue.items.insert(index, first.row.clone());
                }
            }
            // A steer answers through the send path, not
            // a queue failure; nothing to roll back here.
            QueuePendingKind::Steer => {}
        }
        true
    }
}
