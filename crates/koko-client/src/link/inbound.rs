use super::m8::{decode_org_list, on_m8_response};
use super::{FailureSeverity, Link, LinkEvent, LinkOutput, Pending, Stage};
use koko_protocol::envelope::{Inbound, Request, RequestId};
use koko_protocol::model::{EventsSubscribeResult, ProjectsListResult, ThreadsListResult};
use serde::Deserialize;
use serde_json::Value;

impl Link {
    /// One inbound text frame.
    pub fn on_frame(&mut self, text: &str) -> LinkOutput {
        let mut out = LinkOutput::default();
        if self.stage == Stage::Dead {
            return out;
        }
        // The frame cap binds this transport too: the host
        // socket hands frames straight here, so without the
        // check an oversized daemon frame is parsed whole
        // instead of refused like the tokio transport
        // refuses it. The link dies with it (a reconnect
        // builds a fresh one); recoverable, since the
        // credential is not what failed.
        if koko_protocol::error::check_frame_size(text.as_bytes()).is_err() {
            self.stage = Stage::Dead;
            self.fail(
                &mut out,
                "The daemon sent an oversized reply.".to_string(),
                FailureSeverity::Recoverable,
            );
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

    pub(super) fn call(
        &mut self,
        out: &mut LinkOutput,
        kind: Pending,
        method: &str,
        params: Value,
    ) {
        let id = self.next_id;
        // Wrap rather than overflow-panic (debug) after 2^63
        // calls; ids only need to differ from in-flight ones.
        self.next_id = self.next_id.wrapping_add(1);
        let req = Request::new(RequestId::Number(id), method, params);
        // An oversized outbound frame would make the daemon
        // drop the socket and fail every call in flight, so
        // refuse it here like the tokio transport does; the
        // caller gets its per-kind failure instead of a
        // pending that can never answer. A frame that does
        // not serialize settles the same way.
        let frame = serde_json::to_string(&req)
            .ok()
            .filter(|frame| koko_protocol::error::check_frame_size(frame.as_bytes()).is_ok());
        match frame {
            Some(frame) => {
                self.pending.insert(id, kind);
                out.send.push(frame);
            }
            None => self.on_call_error(
                kind,
                koko_protocol::envelope::RpcError {
                    code: -32603,
                    message: "That request is too large to send.".to_string(),
                    data: None,
                },
                out,
            ),
        }
    }

    pub(super) fn fail(
        &mut self,
        out: &mut LinkOutput,
        message: String,
        severity: FailureSeverity,
    ) {
        let fatal = severity == FailureSeverity::Fatal;
        if fatal {
            self.stage = Stage::Dead;
        }
        out.events.push(LinkEvent::Failed { message, fatal });
    }

    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )] // one arm per pending kind, by design
    pub(super) fn on_response(
        &mut self,
        resp: koko_protocol::envelope::Response,
        out: &mut LinkOutput,
    ) {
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
        let Some(result) = resp.result else {
            // Neither result nor error is no verdict at all:
            // dropping it leaves the caller waiting on a
            // pending that no longer exists (a send stuck
            // "sending", a connect stalled before Live).
            // Session-critical kinds fail the connect like
            // an undecodable reply; the rest get their
            // per-kind failure event.
            if matches!(
                kind,
                Pending::Info | Pending::Projects | Pending::Threads | Pending::Subscribe
            ) {
                self.fail(
                    out,
                    "The daemon sent an unexpected reply.".to_string(),
                    FailureSeverity::Fatal,
                );
            } else {
                self.on_call_error(
                    kind,
                    koko_protocol::envelope::RpcError {
                        code: -32603,
                        message: "The daemon sent an unexpected reply.".to_string(),
                        data: None,
                    },
                    out,
                );
            }
            return;
        };
        match kind {
            Pending::Info => self.on_info(result, out),
            Pending::Projects => {
                if let Ok(details) =
                    koko_protocol::projects::ProjectsListDetailResult::deserialize(&result)
                {
                    out.events.push(LinkEvent::ProjectDetails(details.projects));
                }
                // Session-critical: an undecodable list must
                // fail the connect, not stall it forever with
                // `list_done` never reaching the subscribe.
                match serde_json::from_value::<ProjectsListResult>(result) {
                    Ok(list) => {
                        out.events.push(LinkEvent::Projects(list.projects));
                        self.list_done(out);
                    }
                    Err(_) => self.fail(
                        out,
                        "The daemon sent an unexpected reply.".to_string(),
                        FailureSeverity::Fatal,
                    ),
                }
            }
            Pending::ProjectsRefresh => {
                if let Ok(details) =
                    koko_protocol::projects::ProjectsListDetailResult::deserialize(&result)
                {
                    out.events.push(LinkEvent::ProjectDetails(details.projects));
                }
                if let Ok(list) = serde_json::from_value::<ProjectsListResult>(result) {
                    out.events.push(LinkEvent::Projects(list.projects));
                }
            }
            Pending::Threads => {
                let org = decode_org_list(&result);
                match serde_json::from_value::<ThreadsListResult>(result) {
                    Ok(list) => {
                        // Seqs start at 0: a malformed negative
                        // head clamps there instead of becoming
                        // a negative subscribe cursor.
                        self.head_seq = list.head_seq.unwrap_or(0).max(0);
                        self.last_seq = self.head_seq;
                        out.events.push(LinkEvent::Threads {
                            list: Box::new(list),
                            org,
                        });
                        self.list_done(out);
                    }
                    Err(_) => self.fail(
                        out,
                        "The daemon sent an unexpected reply.".to_string(),
                        FailureSeverity::Fatal,
                    ),
                }
            }
            Pending::ThreadsRefresh => {
                let org = decode_org_list(&result);
                if let Ok(list) = serde_json::from_value::<ThreadsListResult>(result) {
                    if let Some(head) = list.head_seq {
                        let head = head.max(0);
                        self.head_seq = self.head_seq.max(head);
                        self.last_seq = self.last_seq.max(head);
                    }
                    out.events.push(LinkEvent::ThreadsRefreshed {
                        list: Box::new(list),
                        org,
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
            Pending::Subscribe => match serde_json::from_value::<EventsSubscribeResult>(result) {
                // A blank subscription id can never be matched
                // or unsubscribed; it is as unusable as an
                // undecodable reply, not a live session.
                Ok(sub) if !sub.subscription_id.trim().is_empty() => {
                    // Padding is not part of the id: store and
                    // report the canonical spelling, or the
                    // events.ready match and any unsubscribe
                    // would carry a different id than the
                    // daemon issued.
                    let subscription_id = sub.subscription_id.trim().to_string();
                    self.subscription_id = Some(subscription_id.clone());
                    // The cursor never rewinds: a subscribe
                    // head behind the list head (raced or
                    // malformed) must not move the reported
                    // head backwards, as on threads refresh.
                    self.head_seq = self.head_seq.max(sub.head_seq.max(0));
                    self.last_seq = self.last_seq.max(self.head_seq);
                    if !sub.replay_ready && self.stage != Stage::Live {
                        self.stage = Stage::Live;
                        out.events.push(LinkEvent::Live {
                            subscription_id,
                            head_seq: self.head_seq,
                        });
                    }
                }
                _ => self.fail(
                    out,
                    "The daemon sent an unexpected reply.".to_string(),
                    FailureSeverity::Fatal,
                ),
            },
            Pending::GetThread { .. }
            | Pending::ToolOutput { .. }
            | Pending::TurnDiff { .. }
            | Pending::FilePatch { .. }
            | Pending::ThreadSubscribe { .. } => {
                self.on_transcript_response(kind, result, out);
            }
            Pending::Surface { .. } => {
                Self::on_surface_response(kind, result, out);
            }
            Pending::ApprovalRespond { .. }
            | Pending::ApprovalsList
            | Pending::ThreadAnswer { .. }
            | Pending::RequestsProgress
            | Pending::RequestsAct { .. }
            | Pending::Revert { .. } => {
                Self::on_request_response(kind, result, out);
            }
            Pending::CreateThread { .. }
            | Pending::SendMessage { .. }
            | Pending::SteerMessage { .. }
            | Pending::QueueAdd { .. }
            | Pending::QueueUpdate { .. }
            | Pending::QueueList { .. }
            | Pending::QueueRemove { .. }
            | Pending::Interrupt { .. }
            | Pending::UpdateThread { .. }
            | Pending::TargetGet { .. }
            | Pending::TargetSet { .. }
            | Pending::PermissionsApply { .. }
            | Pending::ProvidersList
            | Pending::AccountsCatalog { .. }
            | Pending::AccountsList
            | Pending::FilesSearch { .. }
            | Pending::SkillsList { .. }
            | Pending::MentionSearch { .. }
            | Pending::GitBranches { .. }
            | Pending::WorkspaceSkip { .. }
            | Pending::Compact { .. }
            | Pending::SessionClear { .. } => {
                self.on_composer_response(kind, result, out);
            }
            Pending::Call { method } => {
                out.events.push(LinkEvent::CallSucceeded { method, result });
            }
            Pending::Dock(pending) => Self::on_dock_response(pending, result, out),
            Pending::M8 {
                method,
                thread_id,
                seq,
                offset,
            } => {
                if !self.m8_stale(&method, seq) {
                    on_m8_response(&method, thread_id, offset, result, out);
                }
            }
            Pending::Heartbeat | Pending::FireAndForget => {}
        }
    }

    /// Delivers a dock success typed, or as an inline
    /// `DockFailed` when the payload does not decode.
    pub(super) fn on_dock_response(
        pending: crate::dock::DockPending,
        result: Value,
        out: &mut LinkOutput,
    ) {
        match crate::dock::decode_dock_result(pending.method, result) {
            Ok(result) => out.events.push(LinkEvent::Dock {
                method: pending.method,
                context: pending.context,
                result: Box::new(result),
            }),
            Err(err) => out.events.push(LinkEvent::DockFailed {
                method: pending.method,
                context: pending.context,
                message: err.to_string(),
            }),
        }
    }

    /// Routes a call's error. Transcript support fetches fail
    /// silently, like the reference: a failed diff is no card, a
    /// failed hydration keeps the omitted row, a failed older page
    /// becomes the retry row. None of them is a connection failure.
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub(super) fn on_call_error(
        &mut self,
        kind: Pending,
        err: koko_protocol::envelope::RpcError,
        out: &mut LinkOutput,
    ) {
        let problem = err.problem();
        // Problem kinds compare trimmed + lowercased: a
        // padded/cased permission refusal is still fatal,
        // not a recoverable error to retry against.
        let fatal = matches!(err.code, -32001 | -32002)
            || problem
                .as_ref()
                .is_some_and(|p| p.kind.trim().eq_ignore_ascii_case("permission") && !p.retryable);
        let message = problem
            .and_then(|p| p.title.or(p.hint))
            .unwrap_or(err.message);
        match kind {
            Pending::TurnDiff { thread_id, turn_id } => {
                out.events
                    .push(LinkEvent::TurnDiffFailed { thread_id, turn_id });
            }
            Pending::FilePatch {
                thread_id,
                turn_id,
                path,
            } => {
                out.events.push(LinkEvent::FilePatchFailed {
                    thread_id,
                    turn_id,
                    path,
                });
            }
            Pending::ApprovalRespond { approval_id } | Pending::RequestsAct { approval_id } => {
                out.events.push(LinkEvent::RequestFailed {
                    approval_id,
                    message,
                });
            }
            Pending::ThreadAnswer { request_id } => {
                out.events.push(LinkEvent::RequestFailed {
                    approval_id: request_id,
                    message,
                });
            }
            Pending::Revert { thread_id, turn_id } => {
                out.events.push(LinkEvent::RevertFailed {
                    thread_id,
                    turn_id,
                    message,
                });
            }
            // Heartbeat probes fail silently too: the socket
            // dropping is the transport's signal, a probe error
            // must not banner every 20s.
            Pending::ApprovalsList
            | Pending::RequestsProgress
            | Pending::Heartbeat
            | Pending::FireAndForget => {}
            Pending::Surface { tag } => {
                out.events.push(LinkEvent::SurfaceFailed { tag, message });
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
            Pending::CreateThread {
                thread_id,
                message_id,
            }
            | Pending::SendMessage {
                thread_id,
                message_id,
            }
            | Pending::SteerMessage {
                thread_id,
                message_id,
            } => {
                out.events.push(LinkEvent::SendFailed {
                    thread_id,
                    message_id,
                    message,
                });
            }
            Pending::QueueAdd {
                thread_id,
                message_id,
            }
            | Pending::QueueUpdate {
                thread_id,
                message_id,
            }
            | Pending::QueueRemove {
                thread_id,
                message_id,
            } => {
                out.events.push(LinkEvent::QueueCallFailed {
                    thread_id,
                    message_id,
                    message,
                });
            }
            Pending::QueueList { thread_id }
            | Pending::Interrupt { thread_id }
            | Pending::UpdateThread { thread_id }
            | Pending::TargetGet { thread_id }
            | Pending::TargetSet { thread_id }
            | Pending::PermissionsApply { thread_id }
            | Pending::WorkspaceSkip { thread_id }
            | Pending::Compact { thread_id }
            | Pending::SessionClear { thread_id } => {
                out.events.push(LinkEvent::ComposerCallFailed {
                    thread_id: Some(thread_id),
                    message,
                });
            }
            Pending::M8 { method, seq, .. } => {
                if !self.m8_stale(&method, seq) {
                    out.events.push(LinkEvent::M8CallFailed { method, message });
                }
            }
            Pending::GitBranches { .. }
            | Pending::ProvidersList
            | Pending::AccountsCatalog { .. }
            | Pending::AccountsList
            | Pending::FilesSearch { .. }
            | Pending::SkillsList { .. }
            | Pending::MentionSearch { .. } => {
                out.events.push(LinkEvent::ComposerCallFailed {
                    thread_id: None,
                    message,
                });
            }
            Pending::Dock(pending) => {
                out.events.push(LinkEvent::DockFailed {
                    method: pending.method,
                    context: pending.context,
                    message,
                });
            }
            _ => self.fail(
                out,
                message,
                if fatal {
                    FailureSeverity::Fatal
                } else {
                    FailureSeverity::Recoverable
                },
            ),
        }
    }
}
