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

use koko_protocol::envelope::{Inbound, Request, RequestId};
use koko_protocol::methods::{self, notifications};
use koko_protocol::model::{
    DaemonInfo, EventNotification, EventsReady, EventsSubscribeParams, EventsSubscribeResult,
    PROTOCOL_VERSION, ProjectSummary, ProjectsListResult, ThreadsListResult,
};
use serde_json::{Value, json};

/// What the link wants its driver to know.
#[derive(Debug, Clone)]
pub enum LinkEvent {
    /// `daemon.info` verified; the session is authenticated.
    Info(Box<DaemonInfo>),
    /// Project list loaded (initial load or refresh; replace).
    Projects(Vec<ProjectSummary>),
    /// Initial thread list loaded; its `head_seq` is the subscribe
    /// cursor. Replace semantics.
    Threads {
        /// Full list result (threads, activity, counts).
        list: Box<ThreadsListResult>,
    },
    /// Incremental `threads.list(since_seq)` result: upsert the
    /// returned threads, replace their activity, drop archived ones.
    ThreadsRefreshed {
        /// Incremental list result.
        list: Box<ThreadsListResult>,
    },
    /// `threads.search` hits for the latest query.
    SearchResults(Vec<koko_protocol::model::ThreadSearchHit>),
    /// A `threads.get` snapshot (first page or older page).
    ThreadSnapshot {
        /// Thread the snapshot belongs to.
        thread_id: String,
        /// The snapshot.
        snapshot: Box<koko_protocol::transcript::ThreadsGetResult>,
        /// True for an older-history page (prepend), false for the
        /// first page (seed).
        page: bool,
    },
    /// A hydrated tool result.
    ToolOutput {
        /// Owning thread.
        thread_id: String,
        /// Tool call hydrated.
        tool_call_id: String,
        /// The result.
        result: Box<koko_protocol::transcript::ThreadsToolOutputResult>,
    },
    /// A turn diff for the edited-files card.
    TurnDiff {
        /// Owning thread.
        thread_id: String,
        /// Turn diffed.
        turn_id: String,
        /// The diff.
        diff: Box<koko_protocol::transcript::ThreadsDiffResult>,
    },
    /// A turn-diff fetch failed. Silent by design: the reference
    /// shows no edited-files card and no banner for a failed diff.
    TurnDiffFailed {
        /// Owning thread.
        thread_id: String,
        /// Turn whose diff failed.
        turn_id: String,
    },
    /// A tool-output hydration fetch failed. Silent: the row keeps
    /// its omitted state and may retry on the next expand.
    ToolOutputFailed {
        /// Owning thread.
        thread_id: String,
        /// Tool call whose hydration failed.
        tool_call_id: String,
    },
    /// A `threads.get` failed. `page` marks an older-page fetch
    /// (surface as the earlier-page retry row); a first-page failure
    /// surfaces `message` as the thread's load failure.
    ThreadLoadFailed {
        /// Thread that failed to load.
        thread_id: String,
        /// Whether this was an older-page fetch.
        page: bool,
        /// Human-readable failure (problem title/message).
        message: String,
    },
    /// The per-thread subscription is established. `snapshot` is
    /// present when the daemon answered a large replay gap with a
    /// gap snapshot instead of replaying.
    ThreadSubscribed {
        /// Subscribed thread.
        thread_id: String,
        /// Subscription id.
        subscription_id: String,
        /// Head seq covered.
        head_seq: i64,
        /// Gap snapshot, when returned.
        snapshot: Option<Box<koko_protocol::transcript::ThreadsGetResult>>,
    },
    /// Subscription live (replay finished or not required).
    Live {
        /// Subscription id.
        subscription_id: String,
        /// Head seq covered by replay.
        head_seq: i64,
    },
    /// A daemon event arrived (already seq-checked).
    Event(Box<EventNotification>),
    /// The daemon says this consumer fell behind; resubscribe now.
    Lagged,
    /// A call failed. `fatal` ends the session (auth/version); otherwise
    /// the driver may retry the failed step.
    Failed {
        /// Human-readable failure (problem title/message, never raw
        /// transport text).
        message: String,
        /// Whether retrying on this connection is pointless.
        fatal: bool,
    },
}

/// Frames to send plus events to fold, produced by one link step.
#[derive(Debug, Default)]
pub struct LinkOutput {
    /// JSON text frames to write to the socket, in order.
    pub send: Vec<String>,
    /// Events for the driver (core store / data crate) to fold.
    pub events: Vec<LinkEvent>,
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
    Call,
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
    ThreadSubscribe {
        thread_id: String,
    },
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
    /// Daemon info once verified.
    pub info: Option<DaemonInfo>,
}

impl Default for Link {
    fn default() -> Self {
        Self::new()
    }
}

impl Link {
    /// A fresh link; call [`Link::on_open`] when the socket opens.
    pub fn new() -> Self {
        Self {
            next_id: 1,
            pending: HashMap::new(),
            stage: Stage::AwaitingInfo,
            lists_done: 0,
            head_seq: 0,
            last_seq: 0,
            subscription_id: None,
            thread_subscription: None,
            info: None,
        }
    }

    /// Socket opened: probe `daemon.info` (scope-free; auth already
    /// happened at the upgrade).
    pub fn on_open(&mut self) -> LinkOutput {
        let mut out = LinkOutput::default();
        self.call(&mut out, Pending::Info, methods::daemon::INFO, json!({}));
        out
    }

    /// Heartbeat probe (drivers call this every 20s while live).
    pub fn heartbeat(&mut self) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::Heartbeat,
                methods::daemon::INFO,
                json!({}),
            );
        }
        out
    }

    /// Issues an arbitrary call; the response arrives as
    /// [`LinkEvent::Failed`] on error and is otherwise dropped (no
    /// generic callers yet; typed calls land with their milestones).
    pub fn call_raw(&mut self, method: &str, params: Value) -> LinkOutput {
        let mut out = LinkOutput::default();
        self.call(&mut out, Pending::Call, method, params);
        out
    }

    /// Re-reads the project list (replace semantics).
    pub fn refresh_projects(&mut self) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::ProjectsRefresh,
                methods::projects::LIST,
                json!({}),
            );
        }
        out
    }

    /// Incrementally re-reads threads changed after `since_seq`
    /// (the last list head). The result upserts; see
    /// [`LinkEvent::ThreadsRefreshed`].
    pub fn refresh_threads(&mut self, since_seq: Option<i64>) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::model::ThreadsListParams {
                since_seq,
                settled_limit: None,
            };
            if let Ok(params) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::ThreadsRefresh,
                    methods::threads::LIST,
                    params,
                );
            }
        }
        out
    }

    /// Full-text thread search across all projects.
    pub fn search_threads(&mut self, query: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::model::ThreadsSearchParams {
                all_projects: true,
                query: Some(query.to_string()),
                limit: 50,
            };
            if let Ok(params) = serde_json::to_value(params) {
                self.call(&mut out, Pending::Search, methods::threads::SEARCH, params);
            }
        }
        out
    }

    /// Opens a thread: fetches the first transcript page and starts
    /// a per-thread subscription (large gaps answer with a gap
    /// snapshot). Any previous thread subscription is replaced.
    pub fn open_thread(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage != Stage::Live {
            return out;
        }
        self.close_thread_subscription(&mut out);
        let params = koko_protocol::transcript::ThreadsGetParams {
            thread_id: thread_id.to_string(),
            include_tool_output: Some(false),
            defer_tool_stream: true,
            page_budget: Some(koko_protocol::transcript::TranscriptPageBudget {
                turns: 10,
                max_rows: 500,
                max_bytes: 1024 * 1024,
            }),
            ..Default::default()
        };
        if let Ok(value) = serde_json::to_value(&params) {
            self.call(
                &mut out,
                Pending::GetThread {
                    thread_id: thread_id.to_string(),
                    page: false,
                },
                methods::threads::GET,
                value,
            );
        }
        let sub = EventsSubscribeParams {
            thread_id: Some(thread_id.to_string()),
            after_seq: Some(self.last_seq),
            include_tool_output: Some(false),
            gap_snapshot: Some(params),
        };
        if let Ok(value) = serde_json::to_value(sub) {
            self.call(
                &mut out,
                Pending::ThreadSubscribe {
                    thread_id: thread_id.to_string(),
                },
                methods::events::SUBSCRIBE,
                value,
            );
        }
        out
    }

    /// Closes the per-thread subscription (thread deselected).
    pub fn close_thread(&mut self) -> LinkOutput {
        let mut out = LinkOutput::default();
        self.close_thread_subscription(&mut out);
        out
    }

    fn close_thread_subscription(&mut self, out: &mut LinkOutput) {
        if let Some((_, subscription_id)) = self.thread_subscription.take() {
            self.call(
                out,
                Pending::Call,
                methods::events::UNSUBSCRIBE,
                json!({ "subscription_id": subscription_id }),
            );
        }
    }

    /// Fetches the next older transcript page (whole turns, frozen
    /// at `through_seq`).
    pub fn load_older(&mut self, thread_id: &str, before_seq: i64, through_seq: i64) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::transcript::ThreadsGetParams {
                thread_id: thread_id.to_string(),
                transcript_limit: Some(120),
                before_seq: Some(before_seq),
                through_seq: Some(through_seq),
                include_tool_output: Some(false),
                defer_tool_stream: true,
                whole_turns: true,
                transcript_only: true,
                ..Default::default()
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::GetThread {
                        thread_id: thread_id.to_string(),
                        page: true,
                    },
                    methods::threads::GET,
                    value,
                );
            }
        }
        out
    }

    /// Hydrates one omitted tool result.
    pub fn tool_output(
        &mut self,
        thread_id: &str,
        tool_call_id: &str,
        start_seq: Option<i64>,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            let params = koko_protocol::transcript::ThreadsToolOutputParams {
                thread_id: thread_id.to_string(),
                tool_call_id: tool_call_id.to_string(),
                start_seq,
                through_seq: None,
                include_tool_stream: Some(true),
            };
            if let Ok(value) = serde_json::to_value(params) {
                self.call(
                    &mut out,
                    Pending::ToolOutput {
                        thread_id: thread_id.to_string(),
                        tool_call_id: tool_call_id.to_string(),
                    },
                    methods::threads::TOOL_OUTPUT,
                    value,
                );
            }
        }
        out
    }

    /// Fetches one turn's diff for the edited-files card.
    pub fn turn_diff(&mut self, thread_id: &str, turn_id: &str, include_patch: bool) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::TurnDiff {
                    thread_id: thread_id.to_string(),
                    turn_id: turn_id.to_string(),
                },
                methods::threads::DIFF,
                json!({
                    "thread_id": thread_id,
                    "turn_id": turn_id,
                    "include_patch": include_patch,
                }),
            );
        }
        out
    }

    /// Interrupts the thread's running turn.
    pub fn interrupt(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::Call,
                methods::threads::INTERRUPT,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }

    /// Sends a user message (starts or steers a turn). `parts` is
    /// the `UserMessage` parts array.
    pub fn send_message(&mut self, thread_id: &str, parts: &Value) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::Call,
                methods::threads::SEND,
                json!({ "thread_id": thread_id, "message": { "parts": parts } }),
            );
        }
        out
    }

    /// One inbound text frame.
    pub fn on_frame(&mut self, text: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Dead {
            return out;
        }
        let Ok(inbound) = serde_json::from_str::<Inbound>(text) else {
            return out; // Unparseable frame: ignore, never fatal.
        };
        match inbound {
            Inbound::Response(resp) => self.on_response(resp, &mut out),
            Inbound::Notification(n) => self.on_notification(&n.method, n.params, &mut out),
        }
        out
    }

    /// Whether the session sequence completed.
    pub fn is_live(&self) -> bool {
        self.stage == Stage::Live
    }

    /// Last applied event seq (the resubscribe cursor).
    pub fn last_seq(&self) -> i64 {
        self.last_seq
    }

    fn call(&mut self, out: &mut LinkOutput, kind: Pending, method: &str, params: Value) {
        let id = self.next_id;
        self.next_id += 1;
        self.pending.insert(id, kind);
        let req = Request::new(RequestId::Number(id), method, params);
        if let Ok(frame) = serde_json::to_string(&req) {
            out.send.push(frame);
        }
    }

    fn fail(&mut self, out: &mut LinkOutput, message: String, fatal: bool) {
        if fatal {
            self.stage = Stage::Dead;
        }
        out.events.push(LinkEvent::Failed { message, fatal });
    }

    fn on_response(&mut self, resp: koko_protocol::envelope::Response, out: &mut LinkOutput) {
        let RequestId::Number(id) = resp.id else {
            return;
        };
        let Some(kind) = self.pending.remove(&id) else {
            return;
        };
        if let Some(err) = resp.error {
            self.on_call_error(kind, err, out);
            return;
        }
        let Some(result) = resp.result else { return };
        match kind {
            Pending::Info => self.on_info(result, out),
            Pending::Projects => {
                if let Ok(list) = serde_json::from_value::<ProjectsListResult>(result) {
                    out.events.push(LinkEvent::Projects(list.projects));
                    self.list_done(out);
                }
            }
            Pending::ProjectsRefresh => {
                if let Ok(list) = serde_json::from_value::<ProjectsListResult>(result) {
                    out.events.push(LinkEvent::Projects(list.projects));
                }
            }
            Pending::Threads => {
                if let Ok(list) = serde_json::from_value::<ThreadsListResult>(result) {
                    self.head_seq = list.head_seq.unwrap_or(0);
                    self.last_seq = self.head_seq;
                    out.events.push(LinkEvent::Threads {
                        list: Box::new(list),
                    });
                    self.list_done(out);
                }
            }
            Pending::ThreadsRefresh => {
                if let Ok(list) = serde_json::from_value::<ThreadsListResult>(result) {
                    if let Some(head) = list.head_seq {
                        self.head_seq = head;
                        self.last_seq = self.last_seq.max(head);
                    }
                    out.events.push(LinkEvent::ThreadsRefreshed {
                        list: Box::new(list),
                    });
                }
            }
            Pending::Search => {
                if let Ok(result) =
                    serde_json::from_value::<koko_protocol::model::ThreadsSearchResult>(result)
                {
                    out.events.push(LinkEvent::SearchResults(result.threads));
                }
            }
            Pending::Subscribe => {
                if let Ok(sub) = serde_json::from_value::<EventsSubscribeResult>(result) {
                    self.subscription_id = Some(sub.subscription_id.clone());
                    self.head_seq = sub.head_seq;
                    if !sub.replay_ready {
                        self.stage = Stage::Live;
                        out.events.push(LinkEvent::Live {
                            subscription_id: sub.subscription_id,
                            head_seq: sub.head_seq,
                        });
                    }
                }
            }
            Pending::GetThread { .. }
            | Pending::ToolOutput { .. }
            | Pending::TurnDiff { .. }
            | Pending::ThreadSubscribe { .. } => {
                self.on_transcript_response(kind, result, out);
            }
            Pending::Heartbeat | Pending::Call => {}
        }
    }

    /// Routes a call's error. Transcript support fetches fail
    /// silently, like the reference: a failed diff is no card, a
    /// failed hydration keeps the omitted row, a failed older page
    /// becomes the retry row. None of them is a connection failure.
    fn on_call_error(
        &mut self,
        kind: Pending,
        err: koko_protocol::envelope::RpcError,
        out: &mut LinkOutput,
    ) {
        let problem = err.problem();
        let fatal = matches!(err.code, -32001 | -32002)
            || problem
                .as_ref()
                .is_some_and(|p| p.kind == "permission" && !p.retryable);
        let message = problem
            .and_then(|p| p.title.or(p.hint))
            .unwrap_or(err.message);
        match kind {
            Pending::TurnDiff { thread_id, turn_id } => {
                out.events
                    .push(LinkEvent::TurnDiffFailed { thread_id, turn_id });
            }
            Pending::ToolOutput {
                thread_id,
                tool_call_id,
            } => {
                out.events.push(LinkEvent::ToolOutputFailed {
                    thread_id,
                    tool_call_id,
                });
            }
            Pending::GetThread { thread_id, page } => {
                out.events.push(LinkEvent::ThreadLoadFailed {
                    thread_id,
                    page,
                    message,
                });
            }
            _ => self.fail(out, message, fatal),
        }
    }

    /// Handles transcript-call responses (split from `on_response`).
    fn on_transcript_response(&mut self, kind: Pending, result: Value, out: &mut LinkOutput) {
        match kind {
            Pending::GetThread { thread_id, page } => {
                if let Ok(snapshot) =
                    serde_json::from_value::<koko_protocol::transcript::ThreadsGetResult>(result)
                {
                    out.events.push(LinkEvent::ThreadSnapshot {
                        thread_id,
                        snapshot: Box::new(snapshot),
                        page,
                    });
                }
            }
            Pending::ToolOutput {
                thread_id,
                tool_call_id,
            } => {
                if let Ok(result) = serde_json::from_value::<
                    koko_protocol::transcript::ThreadsToolOutputResult,
                >(result)
                {
                    out.events.push(LinkEvent::ToolOutput {
                        thread_id,
                        tool_call_id,
                        result: Box::new(result),
                    });
                }
            }
            Pending::TurnDiff { thread_id, turn_id } => {
                if let Ok(diff) =
                    serde_json::from_value::<koko_protocol::transcript::ThreadsDiffResult>(result)
                {
                    out.events.push(LinkEvent::TurnDiff {
                        thread_id,
                        turn_id,
                        diff: Box::new(diff),
                    });
                }
            }
            Pending::ThreadSubscribe { thread_id } => {
                if let Ok(sub) = serde_json::from_value::<EventsSubscribeResult>(result) {
                    self.thread_subscription =
                        Some((thread_id.clone(), sub.subscription_id.clone()));
                    out.events.push(LinkEvent::ThreadSubscribed {
                        thread_id,
                        subscription_id: sub.subscription_id,
                        head_seq: sub.head_seq,
                        snapshot: sub.snapshot,
                    });
                }
            }
            _ => {}
        }
    }

    fn on_info(&mut self, result: Value, out: &mut LinkOutput) {
        let Ok(info) = serde_json::from_value::<DaemonInfo>(result) else {
            self.fail(
                out,
                "The daemon sent an unexpected reply.".to_string(),
                true,
            );
            return;
        };
        if info.protocol_version != PROTOCOL_VERSION {
            self.fail(
                out,
                format!(
                    "This daemon speaks protocol {}, this app speaks {}. Update one of them.",
                    info.protocol_version, PROTOCOL_VERSION
                ),
                true,
            );
            return;
        }
        self.stage = Stage::AwaitingLists;
        self.info = Some(info.clone());
        out.events.push(LinkEvent::Info(Box::new(info)));
        self.call(out, Pending::Projects, methods::projects::LIST, json!({}));
        self.call(out, Pending::Threads, methods::threads::LIST, json!({}));
    }

    fn list_done(&mut self, out: &mut LinkOutput) {
        self.lists_done += 1;
        if self.lists_done >= 2 && self.stage == Stage::AwaitingLists {
            self.stage = Stage::AwaitingSubscribe;
            let params = EventsSubscribeParams {
                thread_id: None,
                after_seq: Some(self.head_seq),
                include_tool_output: None,
                gap_snapshot: None,
            };
            if let Ok(params) = serde_json::to_value(params) {
                self.call(out, Pending::Subscribe, methods::events::SUBSCRIBE, params);
            }
        }
    }

    fn on_notification(&mut self, method: &str, params: Value, out: &mut LinkOutput) {
        match method {
            notifications::EVENT => {
                if let Ok(ev) = serde_json::from_value::<EventNotification>(params) {
                    if ev.event.seq > self.last_seq {
                        self.last_seq = ev.event.seq;
                    }
                    out.events.push(LinkEvent::Event(Box::new(ev)));
                }
            }
            notifications::EVENTS_READY => {
                if let Ok(ready) = serde_json::from_value::<EventsReady>(params) {
                    let is_thread_sub = self
                        .thread_subscription
                        .as_ref()
                        .is_some_and(|(_, id)| *id == ready.subscription_id);
                    if !is_thread_sub {
                        self.stage = Stage::Live;
                        out.events.push(LinkEvent::Live {
                            subscription_id: ready.subscription_id,
                            head_seq: ready.head_seq,
                        });
                    }
                }
            }
            notifications::EVENTS_LAGGED => out.events.push(LinkEvent::Lagged),
            _ => {} // Unknown notifications are ignored, never fatal.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info_frame(id: i64) -> String {
        json!({
            "jsonrpc": "2.0", "id": id,
            "result": {
                "version": "0.1.6", "protocol_version": 1,
                "environment_id": "env-1", "hostname": "box", "os": "linux",
                "arch": "x86_64", "data_dir": "/tmp/k", "scopes": ["orchestration:read"],
                "started_at": "2026-12-09T00:00:00Z"
            }
        })
        .to_string()
    }

    #[test]
    fn session_sequence_reaches_live() {
        let mut link = Link::new();
        let out = link.on_open();
        assert_eq!(out.send.len(), 1);
        assert!(out.send[0].contains("daemon.info"));

        let out = link.on_frame(&info_frame(1));
        assert!(matches!(out.events[0], LinkEvent::Info(_)));
        assert_eq!(out.send.len(), 2); // projects + threads

        let out = link.on_frame(
            &json!({"id": 2, "result": {"projects": [{"id": "p1", "name": "Koko"}]}}).to_string(),
        );
        assert!(matches!(out.events[0], LinkEvent::Projects(_)));
        assert_eq!(out.send.len(), 0);

        let out =
            link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 41}}).to_string());
        assert!(matches!(
            &out.events[0],
            LinkEvent::Threads { list } if list.head_seq == Some(41)
        ));
        assert_eq!(out.send.len(), 1);
        assert!(out.send[0].contains("events.subscribe"));
        assert!(out.send[0].contains("\"after_seq\":41"));

        let out = link.on_frame(
            &json!({"id": 4, "result": {"subscription_id": "s1", "head_seq": 41, "replay_ready": true}})
                .to_string(),
        );
        assert_eq!(out.events.len(), 0); // waits for events.ready

        let out = link.on_frame(
            &json!({"method": "events.ready", "params": {"subscription_id": "s1", "head_seq": 41}})
                .to_string(),
        );
        assert!(matches!(out.events[0], LinkEvent::Live { .. }));
        assert!(link.is_live());
    }

    #[test]
    fn protocol_mismatch_is_fatal() {
        let mut link = Link::new();
        link.on_open();
        let mut frame: Value = serde_json::from_str(&info_frame(1)).unwrap();
        frame["result"]["protocol_version"] = json!(2);
        let out = link.on_frame(&frame.to_string());
        assert!(matches!(
            out.events[0],
            LinkEvent::Failed { fatal: true, .. }
        ));
    }

    #[test]
    fn events_advance_last_seq_and_unknowns_are_ignored() {
        let mut link = Link::new();
        link.on_open();
        link.on_frame(&info_frame(1));
        link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
        link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 5}}).to_string());
        let out = link.on_frame(
            &json!({"method": "event", "params": {"subscription_id": "s1", "event": {"seq": 9, "kind": "thread.updated"}}})
                .to_string(),
        );
        assert!(matches!(out.events[0], LinkEvent::Event(_)));
        assert_eq!(link.last_seq(), 9);
        let out = link.on_frame(&json!({"method": "future.thing", "params": {}}).to_string());
        assert_eq!(out.events.len(), 0);
        let out = link.on_frame("not json");
        assert_eq!(out.events.len(), 0);
    }
}
