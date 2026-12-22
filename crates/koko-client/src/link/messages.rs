use super::{Link, LinkOutput, Pending, Stage, canonical_id, canonical_owned};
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
        // The message id is the retry identity: a padded
        // spelling would start a second turn on retry, and
        // a blank one deduplicates nothing.
        let (Some(thread_id), Some(message_id)) =
            (canonical_id(thread_id), canonical_id(message_id))
        else {
            return out;
        };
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
        // Blank client ids read as absent (the daemon
        // mints its own), never as an id spelled with
        // spaces that a retry could not reproduce; a
        // blank provider kind names no harness to start.
        let Some(kind) = canonical_id(&params.provider.kind) else {
            return out;
        };
        let mut params = params.clone();
        params.provider.kind = kind.to_string();
        params.provider.instance = params.provider.instance.trim().to_string();
        canonical_owned(&mut params.project_id);
        canonical_owned(&mut params.model);
        canonical_owned(&mut params.effort);
        canonical_owned(&mut params.base_branch);
        canonical_owned(&mut params.thread_id);
        canonical_owned(&mut params.message_id);
        if let Some(members) = &mut params.members {
            let mut seen = std::collections::HashSet::new();
            members.retain(|member| {
                canonical_id(member).is_some_and(|member| seen.insert(member.to_string()))
            });
            for member in members.iter_mut() {
                *member = member.trim().to_string();
            }
            if members.is_empty() {
                params.members = None;
            }
        }
        if let Some(branches) = params.base_branches.take() {
            let mut canonical = std::collections::BTreeMap::new();
            for (member, branch) in branches {
                if let (Some(member), Some(branch)) = (canonical_id(&member), canonical_id(&branch))
                {
                    canonical
                        .entry(member.to_string())
                        .or_insert_with(|| branch.to_string());
                }
            }
            params.base_branches = (!canonical.is_empty()).then_some(canonical);
        }
        if self.stage == Stage::Live
            && let Ok(value) = serde_json::to_value(&params)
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
        let (Some(thread_id), Some(message_id)) =
            (canonical_id(&message.thread_id), canonical_id(&message.id))
        else {
            return out;
        };
        let mut message = message.clone();
        message.thread_id = thread_id.to_string();
        message.id = message_id.to_string();
        if self.stage == Stage::Live
            && let Ok(value) = serde_json::to_value(&message)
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
