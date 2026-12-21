use super::{Link, LinkOutput, PatchInclusion, Pending, Stage, canonical_id, canonical_opt};
use koko_protocol::methods;
use koko_protocol::model::EventsSubscribeParams;
use serde_json::{Value, json};
use std::collections::HashMap;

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
            thread_sub_intent: None,
            thread_sub_gen: 0,
            terminal_carry: HashMap::new(),
            m8_next_seq: 0,
            latest_search_seq: 0,
            latest_git_log_seq: 0,
            latest_find_seq: 0,
            latest_notes_search_seq: 0,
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

    /// Issues an arbitrary call; success arrives as
    /// [`LinkEvent::CallSucceeded`] with the raw payload, error as
    /// [`LinkEvent::Failed`]. Prefer a typed call where one exists
    /// (dock methods: [`Link::dock_call`]).
    pub fn call_raw(&mut self, method: &str, params: Value) -> LinkOutput {
        let mut out = LinkOutput::default();
        // A padded method names no daemon method, and a
        // blank one is not a call at all.
        let Some(method) = canonical_id(method) else {
            return out;
        };
        self.call(
            &mut out,
            Pending::Call {
                method: method.to_string(),
            },
            method,
            params,
        );
        out
    }

    /// Issues a typed dock call (M7). `method` must be a dock
    /// method ([`crate::dock::dock_method`]); anything else sends
    /// nothing and returns an empty output, so a dock dispatch bug
    /// cannot silently degrade to an untyped call. `context` is
    /// echoed back on the result event (editor path, folder, ...).
    /// Success arrives as [`LinkEvent::Dock`] decoded into
    /// [`crate::dock::DockResult`]; RPC errors and undecodable
    /// payloads arrive as [`LinkEvent::DockFailed`]. Like the
    /// other typed calls, only issued while live.
    pub fn dock_call(
        &mut self,
        method: &str,
        params: Value,
        context: Option<String>,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live
            && let Some(pending) = crate::dock::DockPending::new(method, context)
        {
            let method = pending.method;
            self.call(&mut out, Pending::Dock(pending), method, params);
        }
        out
    }

    /// One generic surface call (`settings.get`, `usage.limits`,
    /// …); the shell decodes `result` by tag. Mirrors PR #5.
    pub fn surface_call(&mut self, tag: &str, method: &str, params: Value) -> LinkOutput {
        let mut out = LinkOutput::default();
        // Tag and method are routing identities: padding
        // would strand the answer under a tag no fold
        // recognizes, and a blank one routes nowhere.
        let (Some(tag), Some(method)) = (canonical_id(tag), canonical_id(method)) else {
            return out;
        };
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::Surface {
                    tag: tag.to_string(),
                },
                method,
                params,
            );
        }
        out
    }

    /// Issues a typed M8 call (projects/schedules/notes/tasks/
    /// search/find/graph). List/search/find/graph answers fold
    /// into their `LinkEvent`s; mutations answer `M8CallDone`
    /// and failures `M8CallFailed` — responses are no longer
    /// dropped like `call_raw`. No-op before live.
    pub fn call_m8(&mut self, method: &str, params: Value) -> LinkOutput {
        let mut out = LinkOutput::default();
        // A padded method would miss every staleness
        // comparison below and reach the daemon spelled
        // wrong; a padded thread id in params is the
        // canonical thread, and a blank one is absent.
        let Some(method) = canonical_id(method) else {
            return out;
        };
        let mut params = params;
        if let Some(thread_id) = params.get("thread_id").and_then(Value::as_str) {
            let canonical = canonical_id(thread_id).map(str::to_string);
            if let Some(object) = params.as_object_mut() {
                match canonical {
                    Some(thread_id) => {
                        object.insert("thread_id".to_string(), Value::String(thread_id));
                    }
                    None => {
                        object.remove("thread_id");
                    }
                }
            }
        }
        if self.stage == Stage::Live {
            let thread_id = params
                .get("thread_id")
                .and_then(Value::as_str)
                .map(str::to_string);
            // Wrapping: staleness checks compare for equality
            // with the latest seq, so a wrapped seq still
            // distinguishes the newest call from older ones.
            self.m8_next_seq = self.m8_next_seq.wrapping_add(1);
            let seq = self.m8_next_seq;
            if method == koko_protocol::projects::methods::THREADS_SEARCH {
                self.latest_search_seq = seq;
            }
            if method == koko_protocol::projects::methods::GIT_LOG {
                self.latest_git_log_seq = seq;
            }
            if method == koko_protocol::projects::methods::THREADS_FIND {
                self.latest_find_seq = seq;
            }
            let offset = params
                .get("offset")
                .and_then(Value::as_u64)
                .and_then(|o| u32::try_from(o).ok());
            if method == koko_protocol::projects::methods::NOTES_SEARCH {
                self.latest_notes_search_seq = seq;
            }
            self.call(
                &mut out,
                Pending::M8 {
                    method: method.to_string(),
                    thread_id,
                    seq,
                    offset,
                },
                method,
                params,
            );
        }
        out
    }

    /// Whether an M8 answer is stale: a slow earlier palette
    /// query, commit-graph search, or find must not overwrite
    /// (or error over) the newer one — including a next-page
    /// fetch issued for a search that has since restarted.
    /// Other M8 calls never stale.
    pub(super) fn m8_stale(&self, method: &str, seq: u64) -> bool {
        (method == koko_protocol::projects::methods::THREADS_SEARCH
            && seq != self.latest_search_seq)
            || (method == koko_protocol::projects::methods::GIT_LOG
                && seq != self.latest_git_log_seq)
            || (method == koko_protocol::projects::methods::THREADS_FIND
                && seq != self.latest_find_seq)
            || (method == koko_protocol::projects::methods::NOTES_SEARCH
                && seq != self.latest_notes_search_seq)
    }

    /// Loads every M8 list surface (project details ride the
    /// projects refresh; schedules/notes/tasks list here).
    pub fn refresh_m8_lists(&mut self) -> LinkOutput {
        use koko_protocol::projects::methods as m8;
        let mut out = self.refresh_projects();
        for method in [m8::SCHEDULES_LIST, m8::NOTES_LIST, m8::TASKS_ITEMS_LIST] {
            let listed = self.call_m8(method, json!({}));
            out.send.extend(listed.send);
            out.events.extend(listed.events);
        }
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
                project_id: None,
                all_projects: true,
                query: Some(query.to_string()),
                include_archived: false,
                cursor: None,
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
        // A blank id opens nothing — and must not tear
        // down the live subscription on its way to
        // fetching no thread.
        let Some(thread_id) = canonical_id(thread_id) else {
            return out;
        };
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
            self.thread_sub_gen = self.thread_sub_gen.wrapping_add(1);
            let generation = self.thread_sub_gen;
            self.thread_sub_intent = Some((thread_id.to_string(), generation));
            self.call(
                &mut out,
                Pending::ThreadSubscribe {
                    thread_id: thread_id.to_string(),
                    generation,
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

    pub(super) fn close_thread_subscription(&mut self, out: &mut LinkOutput) {
        // Cancel any in-flight subscribe intent too: its late
        // reply will unsubscribe itself on arrival.
        self.thread_sub_intent = None;
        if let Some((_, subscription_id)) = self.thread_subscription.take() {
            self.call(
                out,
                Pending::FireAndForget,
                methods::events::UNSUBSCRIBE,
                json!({ "subscription_id": subscription_id }),
            );
        }
    }

    /// Fetches the next older transcript page (whole turns, frozen
    /// at `through_seq`).
    pub fn load_older(&mut self, thread_id: &str, before_seq: i64, through_seq: i64) -> LinkOutput {
        let mut out = LinkOutput::default();
        let Some(thread_id) = canonical_id(thread_id) else {
            return out;
        };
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
        let (Some(thread_id), Some(tool_call_id)) =
            (canonical_id(thread_id), canonical_id(tool_call_id))
        else {
            return out;
        };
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
    pub fn turn_diff(
        &mut self,
        thread_id: &str,
        turn_id: &str,
        patch: PatchInclusion,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        let (Some(thread_id), Some(turn_id)) = (canonical_id(thread_id), canonical_id(turn_id))
        else {
            return out;
        };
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
                    "include_patch": patch == PatchInclusion::Include,
                }),
            );
        }
        out
    }

    /// Fetches one file's patch for the edited-files card.
    pub fn file_patch(&mut self, thread_id: &str, turn_id: &str, path: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        let (Some(thread_id), Some(turn_id), Some(path)) = (
            canonical_id(thread_id),
            canonical_id(turn_id),
            canonical_id(path),
        ) else {
            return out;
        };
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::FilePatch {
                    thread_id: thread_id.to_string(),
                    turn_id: turn_id.to_string(),
                    path: path.to_string(),
                },
                methods::threads::DIFF,
                json!({
                    "thread_id": thread_id,
                    "turn_id": turn_id,
                    "include_patch": true,
                    "path": path,
                }),
            );
        }
        out
    }

    /// Answers a pending approval/question.
    pub fn approval_respond(
        &mut self,
        params: &koko_protocol::requests::ApprovalsRespondParams,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        let Some(approval_id) = canonical_id(&params.approval_id) else {
            return out;
        };
        let mut params = params.clone();
        params.approval_id = approval_id.to_string();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::ApprovalRespond {
                    approval_id: params.approval_id.clone(),
                },
                methods::approvals::RESPOND,
                serde_json::to_value(&params).unwrap_or(Value::Null),
            );
        }
        out
    }

    /// Lists unresolved approvals (optionally for one thread).
    pub fn approvals_list(&mut self, thread_id: Option<&str>) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::ApprovalsList,
                methods::approvals::LIST,
                json!({ "thread_id": canonical_opt(thread_id) }),
            );
        }
        out
    }

    /// Answers async questions.
    pub fn thread_answer(
        &mut self,
        thread_id: &str,
        request_id: &str,
        answers: &[String],
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        let (Some(thread_id), Some(request_id)) =
            (canonical_id(thread_id), canonical_id(request_id))
        else {
            return out;
        };
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::ThreadAnswer {
                    request_id: request_id.to_string(),
                },
                methods::threads::ANSWER,
                json!({
                    "thread_id": thread_id,
                    "request_id": request_id,
                    "answers": answers,
                }),
            );
        }
        out
    }

    /// Fetches live request-card progress.
    pub fn requests_progress(&mut self, thread_id: Option<&str>) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::RequestsProgress,
                methods::requests::PROGRESS,
                json!({ "thread_id": canonical_opt(thread_id) }),
            );
        }
        out
    }

    /// Drives one request-card step.
    pub fn requests_act(
        &mut self,
        params: &koko_protocol::requests::RequestsActParams,
    ) -> LinkOutput {
        let mut out = LinkOutput::default();
        // The action name is an identity too; its value
        // (a pasted code, a callback address) stays exact.
        let (Some(approval_id), Some(action)) = (
            canonical_id(&params.approval_id),
            canonical_id(&params.action),
        ) else {
            return out;
        };
        let mut params = params.clone();
        params.approval_id = approval_id.to_string();
        params.action = action.to_string();
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::RequestsAct {
                    approval_id: params.approval_id.clone(),
                },
                methods::requests::ACT,
                serde_json::to_value(&params).unwrap_or(Value::Null),
            );
        }
        out
    }

    /// Reverts a turn's workspace changes (edited-files Undo).
    pub fn revert(&mut self, thread_id: &str, turn_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        let (Some(thread_id), Some(turn_id)) = (canonical_id(thread_id), canonical_id(turn_id))
        else {
            return out;
        };
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::Revert {
                    thread_id: thread_id.to_string(),
                    turn_id: turn_id.to_string(),
                },
                methods::threads::REVERT,
                json!({ "thread_id": thread_id, "turn_id": turn_id }),
            );
        }
        out
    }

    /// Interrupts the thread's running turn.
    pub fn interrupt(&mut self, thread_id: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        let Some(thread_id) = canonical_id(thread_id) else {
            return out;
        };
        if self.stage == Stage::Live {
            self.call(
                &mut out,
                Pending::Interrupt {
                    thread_id: thread_id.to_string(),
                },
                methods::threads::INTERRUPT,
                json!({ "thread_id": thread_id }),
            );
        }
        out
    }
}
