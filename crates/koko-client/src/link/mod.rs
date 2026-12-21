//! The daemon link as a pure state machine: frames in, frames out.
//!
//! Both transports drive this same logic — the tokio transport (dev
//! harness, fake-daemon tests) and Exact's host-run socket (the shell,
//! ADR 0003) — so session behavior cannot drift between them. The link
//! owns request correlation and the M1 session sequence:
//! `daemon.info` (exact protocol-version check) -> `projects.list` +
//! `threads.list` (record `head_seq`) -> `events.subscribe(after_seq)`.
//! After that it is live: notifications fold into [`LinkEvent`]s and
//! `last_seq` tracks the applied head for resubscribe.

use std::collections::HashMap;

use koko_protocol::model::DaemonInfo;

mod admin;
mod event;
mod inbound;
mod m8;
mod messages;
mod queue;
mod requests;
mod responses;

pub use event::*;

/// Whether a provider list load bypasses the daemon cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderRefresh {
    /// Force a fresh provider probe.
    Forced,
    /// Serve the cached provider list.
    Cached,
}

/// Whether a turn diff carries the patch text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchInclusion {
    /// Include the patch text.
    Include,
    /// File list only, no patch text.
    Omit,
}

/// Frames to send plus events to fold, produced by one link step.
#[derive(Debug, Default)]
pub struct LinkOutput {
    /// JSON text frames to write to the socket, in order.
    pub send: Vec<String>,
    /// Events for the driver (core store / data crate) to fold.
    pub events: Vec<LinkEvent>,
}

/// Canonical spelling of an outbound identity (thread,
/// project, message, approval, method, kind): padding is
/// not identity, so a padded id must reach the daemon —
/// and the pending table that matches its answer — in the
/// spelling the daemon issued. A blank identity names
/// nothing to act on, so the call does not go out at all
/// instead of asking the daemon about no thread.
fn canonical_id(id: &str) -> Option<&str> {
    let id = id.trim();
    (!id.is_empty()).then_some(id)
}

/// Canonical optional identity: blank reads as absent (an
/// unscoped list, a free chat), never as an id spelled
/// with spaces.
fn canonical_opt(id: Option<&str>) -> Option<&str> {
    id.and_then(canonical_id)
}

/// Canonical owned optional identity, for params structs
/// cloned before sending.
fn canonical_owned(id: &mut Option<String>) {
    *id = id.as_deref().and_then(canonical_id).map(str::to_string);
}

/// Minimal standard-base64 decoder for `terminal.output` payloads.
/// No new dependency for one notification; rejects bad padding.
fn base64_decode(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some(u32::from(b - b'A')),
            b'a'..=b'z' => Some(u32::from(b - b'a' + 26)),
            b'0'..=b'9' => Some(u32::from(b - b'0' + 52)),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let (chunks, _) = bytes.as_chunks::<4>();
    let mut out = Vec::with_capacity(chunks.len() * 3);
    for chunk in chunks {
        // Padding only in the final slots, and the slots
        // before it must carry data: "====" or "=Y==" is
        // not one zero byte, it is malformed.
        let pad = match chunk {
            [a, b, b'=', b'='] if *a != b'=' && *b != b'=' => 2,
            [a, b, c, b'='] if *a != b'=' && *b != b'=' && *c != b'=' => 1,
            _ if chunk.contains(&b'=') => return None,
            _ => 0,
        };
        let mut acc: u32 = 0;
        for (i, &b) in chunk.iter().enumerate() {
            if b != b'=' {
                acc |= val(b)? << (18 - 6 * i);
            }
        }
        out.push(u8::try_from((acc >> 16) & 0xff).ok()?);
        if pad < 2 {
            out.push(u8::try_from((acc >> 8) & 0xff).ok()?);
        }
        if pad < 1 {
            out.push(u8::try_from(acc & 0xff).ok()?);
        }
    }
    Some(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Pending {
    Info,
    Projects,
    ProjectsRefresh,
    Threads,
    ThreadsRefresh,
    Search,
    Subscribe,
    Heartbeat,
    /// Generic `call_raw`; success delivers `CallSucceeded`.
    Call {
        method: String,
    },
    /// Fire-and-forget (unsubscribe): both outcomes dropped.
    FireAndForget,
    /// Typed dock call; see [`crate::dock`].
    Dock(crate::dock::DockPending),
    Surface {
        tag: String,
    },
    GetThread {
        thread_id: String,
        page: bool,
    },
    ToolOutput {
        thread_id: String,
        tool_call_id: String,
    },
    TurnDiff {
        thread_id: String,
        turn_id: String,
    },
    FilePatch {
        thread_id: String,
        turn_id: String,
        path: String,
    },
    ApprovalRespond {
        approval_id: String,
    },
    ApprovalsList,
    ThreadAnswer {
        request_id: String,
    },
    RequestsProgress,
    RequestsAct {
        approval_id: String,
    },
    Revert {
        thread_id: String,
        turn_id: String,
    },
    ThreadSubscribe {
        thread_id: String,
        /// Open generation: a reply from a superseded open
        /// (closed or switched before it landed) is stale.
        generation: u64,
    },
    CreateThread {
        thread_id: String,
        message_id: String,
    },
    SendMessage {
        thread_id: String,
        message_id: String,
    },
    SteerMessage {
        thread_id: String,
        message_id: String,
    },
    QueueAdd {
        thread_id: String,
        message_id: String,
    },
    QueueUpdate {
        thread_id: String,
        message_id: String,
    },
    QueueList {
        thread_id: String,
    },
    QueueRemove {
        thread_id: String,
        message_id: String,
    },
    Interrupt {
        thread_id: String,
    },
    UpdateThread {
        thread_id: String,
    },
    TargetGet {
        thread_id: String,
    },
    TargetSet {
        thread_id: String,
    },
    PermissionsApply {
        thread_id: String,
    },
    ProvidersList,
    AccountsCatalog {
        provider: koko_protocol::model::ProviderInstance,
    },
    AccountsList,
    FilesSearch {
        query: String,
    },
    SkillsList {
        key: String,
    },
    MentionSearch {
        query: String,
    },
    GitBranches {
        project_id: String,
    },
    WorkspaceSkip {
        thread_id: String,
    },
    Compact {
        thread_id: String,
    },
    SessionClear {
        thread_id: String,
    },
    M8 {
        method: String,
        thread_id: Option<String>,
        seq: u64,
        /// Paging offset from the params (`git.log` /
        /// `threads.find`), echoed on the page event so the
        /// shell can append instead of replace.
        offset: Option<u32>,
    },
}

/// Whether a queue call enqueues a new follow-up or replaces one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QueueOp {
    Add,
    Update,
}

/// Whether a link failure kills the connection or is recoverable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FailureSeverity {
    Fatal,
    Recoverable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    AwaitingInfo,
    AwaitingLists,
    AwaitingSubscribe,
    Live,
    Dead,
}

/// One daemon connection's protocol state.
#[derive(Debug)]
pub struct Link {
    next_id: i64,
    pending: HashMap<i64, Pending>,
    stage: Stage,
    lists_done: u8,
    head_seq: i64,
    last_seq: i64,
    subscription_id: Option<String>,
    thread_subscription: Option<(String, String)>, // (thread_id, subscription_id)
    /// In-flight per-thread subscribe intent (`thread_id`, generation);
    /// cleared on close/switch so a late reply unsubscribes
    /// itself instead of resurrecting a deselected thread.
    thread_sub_intent: Option<(String, u64)>,
    thread_sub_gen: u64,
    /// Incomplete UTF-8 tail per terminal: PTY chunks split
    /// multi-byte characters arbitrarily, so the tail waits
    /// for its continuation instead of lossy-decoding to `�`.
    terminal_carry: HashMap<String, Vec<u8>>,
    m8_next_seq: u64,
    latest_search_seq: u64,
    latest_git_log_seq: u64,
    latest_find_seq: u64,
    latest_notes_search_seq: u64,
    /// Daemon info once verified.
    pub info: Option<DaemonInfo>,
}

impl Default for Link {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
