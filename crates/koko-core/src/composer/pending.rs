//! Pending sends, the follow-up queue, delivery routing, and
//! the send-enable gate.

use koko_protocol::composer::QueuedMessage;
use koko_protocol::transcript::{ContentPart, UserMessage};

use super::ACCEPTED_TTL_MS;
use super::commands::can_steer;
use super::secret::SECRET_GATE_REASON;

/// Id identity: trimmed and non-blank. Blank ids name no
/// send/message, so distinct blank-id entries never collapse
/// into one another and a blank lookup matches nothing.
fn id_eq(a: &str, b: &str) -> bool {
    let a = a.trim();
    !a.is_empty() && a == b.trim()
}

/// Trims an owned string in place (padding is not identity).
fn trim_owned(mut s: String) -> String {
    let start = s.len() - s.trim_start().len();
    let end = s.trim_end().len();
    if end <= start {
        s.clear();
        return s;
    }
    s.drain(..start);
    s.truncate(end - start);
    s
}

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
            PendingState::Failed { message } => {
                let message = message.trim();
                Some(if message.is_empty() {
                    "Your message is saved.".to_string()
                } else {
                    format!("{message} Your message is saved.")
                })
            }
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
        self.sends
            .retain(|s| !id_eq(&s.message_id, &send.message_id));
        self.sends.push(send);
    }

    /// Marks a send accepted.
    pub fn accept(&mut self, message_id: &str, at_ms: i64) {
        if let Some(send) = self
            .sends
            .iter_mut()
            .find(|s| id_eq(&s.message_id, message_id))
        {
            send.state = PendingState::Accepted { at_ms };
        }
    }

    /// Marks a send failed.
    pub fn fail(&mut self, message_id: &str, message: String) {
        if let Some(send) = self
            .sends
            .iter_mut()
            .find(|s| id_eq(&s.message_id, message_id))
        {
            send.state = PendingState::Failed {
                message: trim_owned(message),
            };
        }
    }

    /// Drops a send (its real event arrived, or Edit consumed it).
    pub fn remove(&mut self, message_id: &str) {
        self.sends.retain(|s| !id_eq(&s.message_id, message_id));
    }

    /// Drops accepted sends whose event never arrived (60s TTL).
    pub fn expire(&mut self, now_ms: i64) {
        self.sends.retain(|s| match s.state {
            // Saturating: a clock at either i64 extreme must
            // expire (or keep) by age, never overflow.
            PendingState::Accepted { at_ms } => now_ms.saturating_sub(at_ms) < ACCEPTED_TTL_MS,
            _ => true,
        });
    }

    /// Sends belonging to one thread, in order.
    #[must_use]
    pub fn for_thread<'a>(&'a self, thread_id: &'a str) -> Vec<&'a PendingSend> {
        self.sends
            .iter()
            .filter(|s| id_eq(&s.thread_id, thread_id))
            .collect()
    }

    /// The send with this id, when present.
    #[must_use]
    pub fn get(&self, message_id: &str) -> Option<&PendingSend> {
        self.sends.iter().find(|s| id_eq(&s.message_id, message_id))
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
    /// Replaces from `queue.list`. An edit in progress survives
    /// only while its message is still queued: a list that no
    /// longer carries it (delivered or removed elsewhere) must
    /// not leave the composer editing a ghost.
    pub fn replace(&mut self, messages: Vec<QueuedMessage>) {
        // One row per id: a duplicated id keeps its first
        // position with the latest content. Blank-id rows
        // name no message and never collapse into each other.
        let mut items: Vec<QueuedMessage> = Vec::new();
        for message in messages {
            if let Some(existing) = items.iter_mut().find(|m| id_eq(&m.id, &message.id)) {
                *existing = message;
            } else {
                items.push(message);
            }
        }
        self.items = items;
        if let Some(editing) = &self.editing
            && !self.items.iter().any(|m| id_eq(&m.id, editing))
        {
            self.editing = None;
        }
    }

    /// Folds `message_queued` / `message_queue_updated`.
    pub fn upsert(&mut self, message: QueuedMessage) {
        if let Some(existing) = self.items.iter_mut().find(|m| id_eq(&m.id, &message.id)) {
            *existing = message;
        } else {
            self.items.push(message);
        }
    }

    /// Folds `message_removed`.
    pub fn remove(&mut self, message_id: &str) {
        self.items.retain(|m| !id_eq(&m.id, message_id));
        if self
            .editing
            .as_deref()
            .is_some_and(|editing| id_eq(editing, message_id))
        {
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
    } else if let Some(external) = inputs
        .external_reason
        .filter(|reason| !reason.trim().is_empty())
    {
        Some(external.trim().to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn send(id: &str, thread_id: &str, text: &str) -> PendingSend {
        PendingSend {
            message_id: id.to_string(),
            thread_id: thread_id.to_string(),
            parts: vec![ContentPart::Text {
                text: text.to_string(),
            }],
            state: PendingState::Sending,
            delivery: Delivery::Send,
            created_ms: 0,
        }
    }

    fn queued(id: &str, text: &str) -> QueuedMessage {
        QueuedMessage {
            id: id.to_string(),
            thread_id: "t1".to_string(),
            message: UserMessage {
                parts: vec![ContentPart::Text {
                    text: text.to_string(),
                }],
            },
        }
    }

    #[test]
    fn pending_add_replaces_same_id_retry() {
        let mut pending = PendingSends::default();
        pending.add(send("m1", "t1", "first try"));
        pending.add(send("m2", "t1", "other"));
        pending.add(send("m1", "t1", "retry"));
        assert_eq!(pending.sends.len(), 2);
        assert_eq!(pending.get("m1").unwrap().text(), "retry");
        // The retry moves to the end (creation order of the retry).
        assert_eq!(pending.sends[1].message_id, "m1");
        assert!(pending.get("missing").is_none());
    }

    #[test]
    fn pending_accept_fail_remove_and_thread_filter() {
        let mut pending = PendingSends::default();
        pending.add(send("m1", "t1", "one"));
        pending.add(send("m2", "t2", "two"));
        pending.accept("m1", 1_000);
        assert_eq!(
            pending.get("m1").unwrap().state,
            PendingState::Accepted { at_ms: 1_000 }
        );
        assert_eq!(pending.get("m1").unwrap().failure_line(), None);
        pending.fail("m2", "Daemon unreachable.".to_string());
        assert_eq!(
            pending.get("m2").unwrap().failure_line().as_deref(),
            Some("Daemon unreachable. Your message is saved.")
        );
        // Unknown ids are no-ops, not panics.
        pending.accept("ghost", 0);
        pending.fail("ghost", "x".to_string());
        pending.remove("ghost");
        assert_eq!(pending.for_thread("t1").len(), 1);
        assert_eq!(pending.for_thread("t2").len(), 1);
        assert!(pending.for_thread("t3").is_empty());
        pending.remove("m1");
        assert!(pending.get("m1").is_none());
    }

    #[test]
    fn pending_expire_only_drops_stale_accepted() {
        let mut pending = PendingSends::default();
        pending.add(send("fresh", "t1", "a"));
        pending.add(send("stale", "t1", "b"));
        pending.add(send("sending", "t1", "c"));
        pending.add(send("failed", "t1", "d"));
        pending.accept("fresh", 100_000);
        pending.accept("stale", 0);
        pending.fail("failed", "nope".to_string());
        // Exactly at the TTL the accepted send expires.
        pending.expire(60_000);
        assert!(pending.get("stale").is_none());
        assert!(pending.get("fresh").is_some());
        // Sending/failed sends never expire on this clock.
        pending.expire(i64::MAX / 2);
        assert!(pending.get("fresh").is_none());
        assert!(pending.get("sending").is_some());
        assert!(pending.get("failed").is_some());
    }

    #[test]
    fn pending_expire_at_clock_extremes() {
        let mut pending = PendingSends::default();
        pending.add(send("ancient", "t1", "a"));
        pending.add(send("future", "t1", "b"));
        pending.accept("ancient", i64::MIN);
        pending.accept("future", i64::MAX);
        // Age computation saturates: ancient expires, the
        // future-dated send (clock skew) is kept, no overflow.
        pending.expire(i64::MAX);
        assert!(pending.get("ancient").is_none());
        assert!(pending.get("future").is_some());
        pending.expire(i64::MIN);
        assert!(pending.get("future").is_some());
    }

    #[test]
    fn queue_replace_drops_editing_for_vanished_message() {
        let mut queue = QueueState::default();
        queue.replace(vec![queued("q1", "one"), queued("q2", "two")]);
        queue.editing = Some("q2".to_string());
        // Still queued: the edit survives a list refresh.
        queue.replace(vec![queued("q2", "two"), queued("q3", "three")]);
        assert_eq!(queue.editing.as_deref(), Some("q2"));
        // Delivered/removed elsewhere: no ghost edit remains.
        queue.replace(vec![queued("q3", "three")]);
        assert_eq!(queue.editing, None);
        queue.editing = Some("q3".to_string());
        queue.replace(Vec::new());
        assert_eq!(queue.editing, None);
    }

    #[test]
    fn pending_text_joins_text_parts_only() {
        let mut s = send("m1", "t1", "hello ");
        s.parts.push(ContentPart::Text {
            text: "world".to_string(),
        });
        assert_eq!(s.text(), "hello world");
        let empty = PendingSend {
            parts: Vec::new(),
            ..send("m2", "t1", "")
        };
        assert_eq!(empty.text(), "");
    }

    #[test]
    fn queue_upsert_replaces_in_place_and_remove_clears_editing() {
        let mut queue = QueueState::default();
        queue.replace(vec![queued("q1", "one"), queued("q2", "two")]);
        queue.upsert(queued("q1", "one edited"));
        assert_eq!(queue.items.len(), 2);
        assert_eq!(QueueState::item_text(&queue.items[0]), "one edited");
        queue.upsert(queued("q3", "three"));
        assert_eq!(queue.items.len(), 3);
        queue.editing = Some("q2".to_string());
        queue.remove("q1");
        assert_eq!(queue.editing.as_deref(), Some("q2"));
        queue.remove("q2");
        assert_eq!(queue.editing, None);
        queue.remove("ghost");
        assert_eq!(queue.items.len(), 1);
    }

    #[test]
    fn recall_history_appends_non_failed_pending() {
        let sent = vec![UserMessage {
            parts: vec![ContentPart::Text {
                text: "sent".to_string(),
            }],
        }];
        let mut failed = send("m2", "t1", "failed draft");
        failed.state = PendingState::Failed {
            message: "nope".to_string(),
        };
        let live = send("m1", "t1", "in flight");
        let history = recall_history(&sent, &[&live, &failed]);
        assert_eq!(history.len(), 2);
        let texts: Vec<String> = history
            .iter()
            .map(|m| match &m.parts[0] {
                ContentPart::Text { text } => text.clone(),
                _ => String::new(),
            })
            .collect();
        assert_eq!(texts, ["sent", "in flight"]);
        assert!(recall_history(&[], &[]).is_empty());
    }

    #[test]
    fn send_gate_priority_order() {
        let base = SendGateInputs {
            connected: true,
            ..SendGateInputs::default()
        };
        assert!(send_gate(base).enabled);
        // Secret beats offline; offline beats read-only.
        let secret_offline = SendGateInputs {
            secret_pending: true,
            connected: false,
            ..base
        };
        assert_eq!(
            send_gate(secret_offline).reason.as_deref(),
            Some(SECRET_GATE_REASON)
        );
        let offline_readonly = SendGateInputs {
            connected: false,
            read_only: true,
            ..base
        };
        assert_eq!(
            send_gate(offline_readonly).reason.as_deref(),
            Some("Reconnect to send a message.")
        );
        // External reason beats permission/sending/uploading.
        let external = SendGateInputs {
            external_reason: Some("Waiting for the other machine."),
            permission_unsupported: true,
            sending: true,
            uploading: 2,
            ..base
        };
        assert_eq!(
            send_gate(external).reason.as_deref(),
            Some("Waiting for the other machine.")
        );
        let permission = SendGateInputs {
            permission_unsupported: true,
            sending: true,
            ..base
        };
        assert_eq!(
            send_gate(permission).reason.as_deref(),
            Some("Choose a permission mode supported by this agent.")
        );
        // Empty is last, and allow_empty waives only that reason.
        let empty = SendGateInputs {
            empty: true,
            ..base
        };
        assert!(!send_gate(empty).enabled);
        let empty_allowed = SendGateInputs {
            empty: true,
            allow_empty: true,
            ..base
        };
        assert!(send_gate(empty_allowed).enabled);
        let empty_allowed_stale = SendGateInputs {
            stale: true,
            ..empty_allowed
        };
        assert!(!send_gate(empty_allowed_stale).enabled);
    }
}
