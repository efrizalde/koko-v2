use super::{Link, LinkOutput, Pending, QueueOp, Stage, canonical_id};
use koko_protocol::methods;

impl Link {
    /// Enqueues a follow-up for delivery when the thread settles.
    pub fn queue_add(&mut self, message: &koko_protocol::composer::QueuedMessage) -> LinkOutput {
        self.queue_call(message, QueueOp::Add)
    }

    /// Replaces a queued follow-up.
    pub fn queue_update(&mut self, message: &koko_protocol::composer::QueuedMessage) -> LinkOutput {
        self.queue_call(message, QueueOp::Update)
    }

    pub(super) fn queue_call(
        &mut self,
        message: &koko_protocol::composer::QueuedMessage,
        op: QueueOp,
    ) -> LinkOutput {
        let add = op == QueueOp::Add;
        let mut out = LinkOutput::default();
        let (Some(thread_id), Some(message_id)) =
            (canonical_id(&message.thread_id), canonical_id(&message.id))
        else {
            return out;
        };
        let mut message = message.clone();
        message.thread_id = thread_id.to_string();
        message.id = message_id.to_string();
        let message = &message;
        if self.stage == Stage::Live
            && let Ok(value) = serde_json::to_value(message)
        {
            let pending = if add {
                Pending::QueueAdd {
                    thread_id: message.thread_id.clone(),
                    message_id: message.id.clone(),
                }
            } else {
                Pending::QueueUpdate {
                    thread_id: message.thread_id.clone(),
                    message_id: message.id.clone(),
                }
            };
            let method = if add {
                methods::queue::ADD
            } else {
                methods::queue::UPDATE
            };
            self.call(&mut out, pending, method, value);
        }
        out
    }

    /// Lists one thread's queued follow-ups.
    pub fn queue_list(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        let Some(thread_id) = canonical_id(thread_id) else {
            return out;
        };
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::QueueListParams {
                thread_id: Some(thread_id.to_string()),
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::QueueList {
                        thread_id: thread_id.to_string(),
                    },
                    methods::queue::LIST,
                    value,
                );
            }
        }
        out
    }

    /// Removes a queued follow-up.
    pub fn queue_remove(&mut self, thread_id: &str, message_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        let (Some(thread_id), Some(message_id)) =
            (canonical_id(thread_id), canonical_id(message_id))
        else {
            return out;
        };
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::QueueRemoveParams {
                thread_id: thread_id.to_string(),
                id: message_id.to_string(),
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::QueueRemove {
                        thread_id: thread_id.to_string(),
                        message_id: message_id.to_string(),
                    },
                    methods::queue::REMOVE,
                    value,
                );
            }
        }
        out
    }
}
