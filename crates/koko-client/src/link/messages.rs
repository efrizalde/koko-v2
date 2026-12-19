use super::{Link, LinkOutput, Pending, Stage};
use koko_protocol::methods;

impl Link {
    /// Sends a user message to an idle thread. `message_id` is the
    /// client's stable id: a retry after a lost response returns
    /// the original delivery instead of starting a second turn.
    /// While a turn runs the daemon rejects this — use
    /// [`Link::queue_add`] or [`Link::steer_message`].
    pub fn send_message(
        &mut self,
        thread_id: &str,
        message: &koko_protocol::transcript::UserMessage,
        message_id: &str,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::composer::ThreadsSendParams {
                thread_id: thread_id.to_string(),
                message: message.clone(),
                message_id: Some(message_id.to_string()),
            };
            if let Ok(params) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::SendMessage {
                        thread_id: thread_id.to_string(),
                        message_id: message_id.to_string(),
                    },
                    methods::threads::SEND,
                    params,
                );
            }
        }
        out
    }

    /// Creates a thread (with the first message, when given).
    /// Client ids in `params` make the create idempotent.
    pub fn create_thread(
        &mut self,
        params: &koko_protocol::composer::ThreadsCreateParams,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live
            && let Ok(value) = serde_json::to_value(params)
        {
            self.call(
                &mut out,
                Pending::CreateThread {
                    thread_id: params.thread_id.clone().unwrap_or_default(),
                    message_id: params.message_id.clone().unwrap_or_default(),
                },
                methods::threads::CREATE,
                value,
            );
        }
        out
    }

    /// Steers the running turn with a follow-up message.
    pub fn steer_message(
        &mut self,
        message: &koko_protocol::composer::QueuedMessage,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live
            && let Ok(value) = serde_json::to_value(message)
        {
            self.call(
                &mut out,
                Pending::SteerMessage {
                    thread_id: message.thread_id.clone(),
                    message_id: message.id.clone(),
                },
                methods::threads::STEER,
                value,
            );
        }
        out
    }
}
