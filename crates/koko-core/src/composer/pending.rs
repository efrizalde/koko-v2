//! Pending sends, the follow-up queue, delivery routing, and
//! the send-enable gate.

use koko_protocol::composer::QueuedMessage;
use koko_protocol::transcript::{ContentPart, UserMessage};

use super::ACCEPTED_TTL_MS;
use super::commands::can_steer;
use super::secret::SECRET_GATE_REASON;

/// Delivery route for one submit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// `threads.send` on an idle thread.
    Send,
    /// `threads.steer` into the running turn.
    Steer,
    /// `queue.add` for after the turn settles.
    Queue,
}

/// Whether a turn is running on the thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnState {
    /// A turn is running.
    Running,
    /// No turn is running.
    Idle,
}

/// Whether the user asked to steer the running turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SteerRequest {
    /// Steer was requested for this submit.
    Requested,
    /// Plain submit; queue behind a running turn.
    NotRequested,
}

/// Picks the delivery route: idle → send; running → steer when
/// the user asked and the provider can, else queue.
#[must_use]
pub fn delivery_for(turn: TurnState, steer: SteerRequest, provider_kind: &str) -> Delivery {
    if turn == TurnState::Idle {
        Delivery::Send
    } else if steer == SteerRequest::Requested && can_steer(provider_kind) {
        Delivery::Steer
    } else {
        Delivery::Queue
    }
}

/// Lifecycle of one optimistic send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingState {
    /// The RPC is in flight.
    Sending,
    /// The daemon accepted; waiting for the real event.
    Accepted {
        /// When acceptance landed (monotonic ms).
        at_ms: i64,
    },
    /// Waiting for a machine (outbox; single-machine M4 keeps
    /// the rendering state only).
    Waiting {
        /// Machine display name.
        machine: String,
    },
    /// Delivery failed; Retry/Edit are offered.
    Failed {
        /// Failure line (problem text).
        message: String,
    },
}

/// One optimistic send awaiting its real event.
#[derive(Debug, Clone)]
pub struct PendingSend {
    /// Client message id (the daemon echoes it).
    pub message_id: String,
    /// Owning thread (client id for optimistic creates).
    pub thread_id: String,
    /// Parts as sent (Edit restores from these).
    pub parts: Vec<ContentPart>,
    /// Lifecycle state.
    pub state: PendingState,
    /// Route taken.
    pub delivery: Delivery,
    /// Created at (monotonic ms).
    pub created_ms: i64,
}

impl PendingSend {
    /// The failure line shown under the bubble.
    #[must_use]
    pub fn failure_line(&self) -> Option<String> {
        match &self.state {
            PendingState::Failed { message } => Some(format!("{message} Your message is saved.")),
            _ => None,
        }
    }

    /// Plain text of the pending message (recall + rendering).
    #[must_use]
    pub fn text(&self) -> String {
        self.parts
            .iter()
            .filter_map(|p| match p {
                ContentPart::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }
}

/// Pending sends for all threads, folded by client message id.
#[derive(Debug, Clone, Default)]
pub struct PendingSends {
    /// Sends in creation order.
    pub sends: Vec<PendingSend>,
}

impl PendingSends {
    /// Adds a send (replacing a same-id retry).
    pub fn add(&mut self, send: PendingSend) {
        self.sends.retain(|s| s.message_id != send.message_id);
        self.sends.push(send);
    }

    /// Marks a send accepted.
    pub fn accept(&mut self, message_id: &str, at_ms: i64) {
        if let Some(send) = self.sends.iter_mut().find(|s| s.message_id == message_id) {
            send.state = PendingState::Accepted { at_ms };
        }
    }

    /// Marks a send failed.
    pub fn fail(&mut self, message_id: &str, message: String) {
        if let Some(send) = self.sends.iter_mut().find(|s| s.message_id == message_id) {
            send.state = PendingState::Failed { message };
        }
    }

    /// Drops a send (its real event arrived, or Edit consumed it).
    pub fn remove(&mut self, message_id: &str) {
        self.sends.retain(|s| s.message_id != message_id);
    }

    /// Drops accepted sends whose event never arrived (60s TTL).
    pub fn expire(&mut self, now_ms: i64) {
        self.sends.retain(|s| match s.state {
            PendingState::Accepted { at_ms } => now_ms - at_ms < ACCEPTED_TTL_MS,
            _ => true,
        });
    }

    /// Sends belonging to one thread, in order.
    #[must_use]
    pub fn for_thread<'a>(&'a self, thread_id: &'a str) -> Vec<&'a PendingSend> {
        self.sends
            .iter()
            .filter(|s| s.thread_id == thread_id)
            .collect()
    }

    /// The send with this id, when present.
    #[must_use]
    pub fn get(&self, message_id: &str) -> Option<&PendingSend> {
        self.sends.iter().find(|s| s.message_id == message_id)
    }
}

/// The follow-up queue for the open thread.
#[derive(Debug, Clone, Default)]
pub struct QueueState {
    /// Queued messages in delivery order.
    pub items: Vec<QueuedMessage>,
    /// Message being edited in the composer, when any.
    pub editing: Option<String>,
}

impl QueueState {
    /// Replaces from `queue.list`.
    pub fn replace(&mut self, messages: Vec<QueuedMessage>) {
        self.items = messages;
    }

    /// Folds `message_queued` / `message_queue_updated`.
    pub fn upsert(&mut self, message: QueuedMessage) {
        if let Some(existing) = self.items.iter_mut().find(|m| m.id == message.id) {
            *existing = message;
        } else {
            self.items.push(message);
        }
    }

    /// Folds `message_removed`.
    pub fn remove(&mut self, message_id: &str) {
        self.items.retain(|m| m.id != message_id);
        if self.editing.as_deref() == Some(message_id) {
            self.editing = None;
        }
    }

    /// Plain text of one queued message (tray rows).
    #[must_use]
    pub fn item_text(message: &QueuedMessage) -> String {
        message
            .message
            .parts
            .iter()
            .filter_map(|p| match p {
                ContentPart::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }
}

/// Why send is disabled, in the reference's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendGate {
    /// Whether submit may proceed.
    pub enabled: bool,
    /// Tooltip reason when disabled.
    pub reason: Option<String>,
}

/// Inputs to the send gate.
#[derive(Debug, Clone, Copy, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct SendGateInputs {
    /// A caught secret awaits the user's choice.
    pub secret_pending: bool,
    /// The link is live.
    pub connected: bool,
    /// The surface is read-only (subagent mirror etc.).
    pub read_only: bool,
    /// A send is already in flight.
    pub sending: bool,
    /// Uploads in flight.
    pub uploading: usize,
    /// A stale attachment is present.
    pub stale: bool,
    /// Draft is empty (text + attachments + quotes).
    pub empty: bool,
    /// Empty sends allowed (attached task).
    pub allow_empty: bool,
    /// Current mode is unsupported by the provider.
    pub permission_unsupported: bool,
    /// External disable reason (waiting-for-machine etc.).
    pub external_reason: Option<&'static str>,
}

/// The send gate, reasons in the reference's priority order.
#[must_use]
pub fn send_gate(inputs: SendGateInputs) -> SendGate {
    let reason = if inputs.secret_pending {
        Some(SECRET_GATE_REASON.to_string())
    } else if !inputs.connected {
        Some("Reconnect to send a message.".to_string())
    } else if inputs.read_only {
        Some("This conversation is read-only.".to_string())
    } else if let Some(external) = inputs.external_reason {
        Some(external.to_string())
    } else if inputs.permission_unsupported {
        Some("Choose a permission mode supported by this agent.".to_string())
    } else if inputs.sending {
        Some("Sending…".to_string())
    } else if inputs.uploading > 0 {
        Some("Wait for attachments to finish uploading.".to_string())
    } else if inputs.stale {
        Some("Re-attach or remove the highlighted file first.".to_string())
    } else if inputs.empty && !inputs.allow_empty {
        Some("Write a message or attach a file.".to_string())
    } else {
        None
    };
    SendGate {
        enabled: reason.is_none(),
        reason,
    }
}

/// Sent prompts for ↑/↓ recall: transcript user messages plus
/// non-failed pending sends, oldest first.
#[must_use]
pub fn recall_history(sent: &[UserMessage], pending: &[&PendingSend]) -> Vec<UserMessage> {
    let mut out: Vec<UserMessage> = sent.to_vec();
    for send in pending {
        if !matches!(send.state, PendingState::Failed { .. }) {
            out.push(UserMessage {
                parts: send.parts.clone(),
            });
        }
    }
    out
}
