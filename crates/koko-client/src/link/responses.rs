use super::m8::decode_org;
use super::{
    FailureSeverity, Link, LinkEvent, LinkOutput, Pending, Stage, base64_decode, canonical_id,
    canonical_owned,
};
use koko_protocol::methods::{self, notifications};
use koko_protocol::model::{
    DaemonInfo, EventNotification, EventsReady, EventsSubscribeParams, EventsSubscribeResult,
    PROTOCOL_VERSION,
};
use serde_json::{Value, json};

impl Link {
    /// Handles transcript-call responses (split from `on_response`).
    pub(super) fn on_transcript_response(
        &mut self,
        kind: Pending,
        result: Value,
        out: &mut LinkOutput,
    ) {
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
            Pending::FilePatch {
                thread_id,
                turn_id,
                path,
            } => {
                if let Ok(diff) =
                    serde_json::from_value::<koko_protocol::transcript::ThreadsDiffResult>(result)
                {
                    out.events.push(LinkEvent::FilePatch {
                        thread_id,
                        turn_id,
                        path,
                        diff: Box::new(diff),
                    });
                }
            }
            Pending::ThreadSubscribe {
                thread_id,
                generation,
            } => {
                if let Ok(sub) = serde_json::from_value::<EventsSubscribeResult>(result)
                    && !sub.subscription_id.trim().is_empty()
                {
                    // Canonical id only (see the global
                    // subscribe fold): a padded spelling
                    // stored verbatim would unsubscribe
                    // nothing and never match events.ready.
                    let subscription_id = sub.subscription_id.trim().to_string();
                    if self.thread_sub_intent.as_ref() == Some(&(thread_id.clone(), generation)) {
                        self.thread_sub_intent = None;
                        self.thread_subscription =
                            Some((thread_id.clone(), subscription_id.clone()));
                        out.events.push(LinkEvent::ThreadSubscribed {
                            thread_id,
                            subscription_id,
                            // Seqs start at 0, as on the global
                            // subscribe: a malformed negative
                            // head clamps there instead of
                            // becoming a negative cursor.
                            head_seq: sub.head_seq.max(0),
                            snapshot: sub.snapshot,
                        });
                    } else {
                        // Closed or superseded before the reply
                        // landed: drop it and unsubscribe, or
                        // the daemon keeps a subscription nobody
                        // owns.
                        self.call(
                            out,
                            Pending::FireAndForget,
                            methods::events::UNSUBSCRIBE,
                            json!({ "subscription_id": subscription_id }),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    /// Handles surface-call responses.
    pub(super) fn on_surface_response(kind: Pending, result: Value, out: &mut LinkOutput) {
        if let Pending::Surface { tag } = kind {
            out.events.push(LinkEvent::Surface { tag, result });
        }
    }

    /// Handles request-call responses.
    pub(super) fn on_request_response(kind: Pending, result: Value, out: &mut LinkOutput) {
        use koko_protocol::requests as r;
        match kind {
            Pending::ApprovalRespond { approval_id } | Pending::RequestsAct { approval_id } => {
                out.events.push(LinkEvent::RequestAnswered { approval_id });
            }
            Pending::ThreadAnswer { request_id } => {
                out.events.push(LinkEvent::RequestAnswered {
                    approval_id: request_id,
                });
            }
            Pending::ApprovalsList => {
                if let Ok(list) = serde_json::from_value::<r::ApprovalsListResult>(result) {
                    out.events.push(LinkEvent::ApprovalsListed {
                        approvals: list.approvals,
                    });
                }
            }
            Pending::RequestsProgress => {
                if let Ok(progress) = serde_json::from_value::<r::RequestsProgressResult>(result) {
                    for item in progress.items {
                        out.events.push(LinkEvent::RequestProgress {
                            progress: Box::new(item),
                        });
                    }
                }
            }
            Pending::Revert { thread_id, turn_id } => {
                // An undecodable success payload is not a
                // successful revert: reporting `Reverted`
                // with a default result would tell the shell
                // the workspace was restored when the reply
                // was garbage.
                match serde_json::from_value::<r::ThreadsRevertResult>(result) {
                    Ok(parsed) => out.events.push(LinkEvent::Reverted {
                        thread_id,
                        turn_id,
                        result: Box::new(parsed),
                    }),
                    Err(_) => out.events.push(LinkEvent::RevertFailed {
                        thread_id,
                        turn_id,
                        message: "malformed revert result".to_string(),
                    }),
                }
            }
            _ => {}
        }
    }

    /// Handles composer-call responses (split from `on_response`).
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub(super) fn on_composer_response(
        &mut self,
        kind: Pending,
        result: Value,
        out: &mut LinkOutput,
    ) {
        use koko_protocol::composer as c;
        match kind {
            Pending::CreateThread { .. } => {
                let org = decode_org(&result);
                if let Ok(thread) =
                    serde_json::from_value::<koko_protocol::model::ThreadSummary>(result)
                {
                    out.events.push(LinkEvent::ThreadCreated {
                        thread: Box::new(thread),
                        org: Box::new(org),
                    });
                }
            }
            Pending::SendMessage {
                thread_id,
                message_id,
            }
            | Pending::SteerMessage {
                thread_id,
                message_id,
            } => {
                if let Ok(sent) = serde_json::from_value::<c::ThreadsSendResult>(result) {
                    out.events.push(LinkEvent::SendAccepted {
                        thread_id,
                        // A blank ack id names no message;
                        // keep the stable client id.
                        message_id: if sent.message_id.trim().is_empty() {
                            message_id
                        } else {
                            sent.message_id.trim().to_string()
                        },
                        // Padding is not part of the turn id
                        // either: a padded echo matches no
                        // transcript turn key.
                        turn_id: sent.turn_id.trim().to_string(),
                        queued: sent.queued,
                    });
                }
            }
            Pending::QueueAdd { thread_id, .. }
            | Pending::QueueUpdate { thread_id, .. }
            | Pending::QueueRemove { thread_id, .. } => {
                // The queue events carry the new state; re-list to
                // reconcile ordering after our own mutation.
                let listed = self.queue_list(&thread_id);
                out.send.extend(listed.send);
                out.events.extend(listed.events);
            }
            Pending::QueueList { thread_id } => {
                if let Ok(list) = serde_json::from_value::<c::QueueListResult>(result) {
                    out.events.push(LinkEvent::QueueChanged {
                        thread_id,
                        messages: list.messages,
                    });
                }
            }
            Pending::UpdateThread { .. } | Pending::PermissionsApply { .. } => {
                let org = decode_org(&result);
                if let Ok(thread) =
                    serde_json::from_value::<koko_protocol::model::ThreadSummary>(result)
                {
                    out.events.push(LinkEvent::ThreadUpdated {
                        thread: Box::new(thread),
                        org: Box::new(org),
                    });
                }
            }
            Pending::TargetGet { thread_id } | Pending::TargetSet { thread_id } => {
                if let Ok(state) = serde_json::from_value::<c::ThreadTargetState>(result) {
                    out.events.push(LinkEvent::TargetState {
                        thread_id,
                        state: Box::new(state),
                    });
                }
            }
            Pending::ProvidersList => {
                if let Ok(list) = serde_json::from_value::<c::ProvidersListResult>(result) {
                    out.events.push(LinkEvent::Providers {
                        providers: list.providers,
                    });
                }
            }
            Pending::AccountsCatalog { provider } => {
                if let Ok(status) = serde_json::from_value::<c::ProviderStatus>(result) {
                    out.events.push(LinkEvent::AccountCatalog {
                        provider,
                        status: Box::new(status),
                    });
                }
            }
            Pending::AccountsList => {
                if let Ok(list) = serde_json::from_value::<c::AccountsListResult>(result) {
                    out.events.push(LinkEvent::Accounts {
                        accounts: list.accounts,
                    });
                }
            }
            Pending::FilesSearch { query } => {
                if let Ok(found) = serde_json::from_value::<c::FilesSearchResult>(result) {
                    out.events.push(LinkEvent::FilesFound {
                        query,
                        files: found.files,
                        total: found.total,
                    });
                }
            }
            Pending::SkillsList { key } => {
                if let Ok(list) = serde_json::from_value::<c::SkillsListResult>(result) {
                    out.events.push(LinkEvent::SkillsFound {
                        key,
                        skills: list.skills,
                    });
                }
            }
            Pending::MentionSearch { query } => {
                if let Ok(result) =
                    serde_json::from_value::<koko_protocol::model::ThreadsSearchResult>(result)
                {
                    out.events.push(LinkEvent::MentionThreads {
                        query,
                        hits: result.threads,
                    });
                }
            }
            Pending::GitBranches { project_id } => {
                if let Ok(branches) = serde_json::from_value::<c::GitBranchesResult>(result) {
                    out.events.push(LinkEvent::Branches {
                        project_id,
                        result: Box::new(branches),
                    });
                }
            }
            Pending::WorkspaceSkip { thread_id } => {
                if let Ok(skipped) = serde_json::from_value::<c::ThreadsWorkspaceSkipResult>(result)
                {
                    out.events.push(LinkEvent::WorkspaceSkipped {
                        thread_id,
                        skipped: skipped.skipped,
                    });
                }
            }
            Pending::Compact { thread_id } => {
                if let Ok(sent) = serde_json::from_value::<c::ThreadsSendResult>(result) {
                    out.events.push(LinkEvent::SendAccepted {
                        thread_id,
                        message_id: sent.message_id.trim().to_string(),
                        turn_id: sent.turn_id.trim().to_string(),
                        queued: sent.queued,
                    });
                }
            }
            _ => {}
        }
    }

    pub(super) fn on_info(&mut self, result: Value, out: &mut LinkOutput) {
        let Ok(info) = serde_json::from_value::<DaemonInfo>(result) else {
            self.fail(
                out,
                "The daemon sent an unexpected reply.".to_string(),
                FailureSeverity::Fatal,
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
                FailureSeverity::Fatal,
            );
            return;
        }
        self.stage = Stage::AwaitingLists;
        self.info = Some(info.clone());
        out.events.push(LinkEvent::Info(Box::new(info)));
        self.call(out, Pending::Projects, methods::projects::LIST, json!({}));
        self.call(out, Pending::Threads, methods::threads::LIST, json!({}));
    }

    pub(super) fn list_done(&mut self, out: &mut LinkOutput) {
        self.lists_done = self.lists_done.saturating_add(1);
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

    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )] // one arm per notification, by design
    pub(super) fn on_notification(&mut self, method: &str, params: Value, out: &mut LinkOutput) {
        // Padding is not part of a method name: a padded
        // `events.ready` is still the ready that takes the
        // link live, not an unknown notification to drop.
        match method.trim() {
            notifications::EVENT => {
                if let Ok(ev) = serde_json::from_value::<EventNotification>(params) {
                    // Once a subscription id is known, an
                    // event naming neither the global nor
                    // the thread subscription is foreign
                    // (a stale subscription's frame): folding
                    // it would apply another stream's state
                    // and jump `last_seq` past events this
                    // link never saw, so resubscribe would
                    // silently skip them. Before any id is
                    // known the subscribe response may still
                    // be racing the replay, so accept.
                    let event_id = ev.subscription_id.trim();
                    let known =
                        self.subscription_id.is_some() || self.thread_subscription.is_some();
                    let ours = self
                        .subscription_id
                        .as_ref()
                        .is_some_and(|id| id.trim() == event_id)
                        || self
                            .thread_subscription
                            .as_ref()
                            .is_some_and(|(_, id)| id.trim() == event_id);
                    if !known || ours {
                        if ev.event.seq > self.last_seq {
                            self.last_seq = ev.event.seq;
                        }
                        out.events.push(LinkEvent::Event(Box::new(ev)));
                    }
                }
            }
            notifications::EVENTS_READY => {
                if let Ok(ready) = serde_json::from_value::<EventsReady>(params) {
                    // Padding is not part of the id on either
                    // side of the match.
                    let ready_id = ready.subscription_id.trim();
                    let is_thread_sub = self
                        .thread_subscription
                        .as_ref()
                        .is_some_and(|(_, id)| id.trim() == ready_id);
                    // Only the global subscription we are
                    // awaiting may take the link Live: a stray,
                    // duplicate, or thread-subscription ready
                    // must not skip the info/version handshake
                    // or emit a second Live. The ready may race
                    // ahead of the subscribe response, so an
                    // as-yet-unknown id is accepted in
                    // AwaitingSubscribe; a known id must match.
                    let id_matches = !ready_id.is_empty()
                        && self
                            .subscription_id
                            .as_ref()
                            .is_none_or(|id| id.trim() == ready_id);
                    if !is_thread_sub && self.stage == Stage::AwaitingSubscribe && id_matches {
                        self.stage = Stage::Live;
                        self.subscription_id = Some(ready_id.to_string());
                        // Never rewind the head the list
                        // already established (see subscribe).
                        self.head_seq = self.head_seq.max(ready.head_seq.max(0));
                        self.last_seq = self.last_seq.max(self.head_seq);
                        out.events.push(LinkEvent::Live {
                            subscription_id: ready_id.to_string(),
                            head_seq: self.head_seq,
                        });
                    }
                }
            }
            notifications::EVENTS_LAGGED => out.events.push(LinkEvent::Lagged),
            methods::settings::CHANGED => {
                let settings = params.get("settings").cloned().unwrap_or(params);
                out.events.push(LinkEvent::SettingsChanged { settings });
            }
            methods::terminals::OUTPUT => {
                let terminal_id = params
                    .get("terminal_id")
                    .or_else(|| params.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let text = params
                    .get("text")
                    .or_else(|| params.get("data"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                // A blank terminal id names no terminal;
                // emitting it would collapse every such
                // frame into one phantom buffer. Padding is
                // not part of the id either: emit the
                // canonical spelling the buffer is keyed by.
                if let Some(terminal_id) = canonical_id(&terminal_id) {
                    out.events.push(LinkEvent::TerminalOutput {
                        terminal_id: terminal_id.to_string(),
                        text,
                    });
                }
            }
            methods::usage::LIMITS_CHANGED => {
                out.events.push(LinkEvent::Surface {
                    tag: "usage.limits.changed".to_string(),
                    result: params,
                });
            }
            methods::requests::PROGRESS => {
                if let Ok(mut progress) =
                    serde_json::from_value::<koko_protocol::requests::RequestProgress>(params)
                    && let Some(approval_id) = canonical_id(&progress.approval_id)
                {
                    // Progress for a blank approval names no
                    // card; padded ids match no card either.
                    progress.approval_id = approval_id.to_string();
                    progress.thread_id = progress.thread_id.trim().to_string();
                    canonical_owned(&mut progress.method);
                    out.events.push(LinkEvent::RequestProgress {
                        progress: Box::new(progress),
                    });
                }
            }
            notifications::WORKSPACE_PROGRESS => {
                if let Ok(mut progress) = serde_json::from_value::<
                    koko_protocol::composer::ThreadsWorkspaceProgress,
                >(params)
                    && let Some(thread_id) = canonical_id(&progress.thread_id)
                {
                    // Progress for a blank thread prepares
                    // nothing the shell can show.
                    progress.thread_id = thread_id.to_string();
                    canonical_owned(&mut progress.current);
                    canonical_owned(&mut progress.step);
                    out.events.push(LinkEvent::WorkspaceProgress {
                        progress: Box::new(progress),
                    });
                }
            }
            notifications::TERMINAL_OUTPUT => {
                // `terminal.output` carries base64 bytes; the shell
                // buffer consumes text, so decode here. PTY
                // chunks split multi-byte characters at
                // arbitrary boundaries: an incomplete tail
                // is carried per terminal and completed by
                // the next chunk instead of lossy-decoding
                // both halves to `�`. Genuinely invalid
                // bytes still decode lossily in place.
                if let Ok(n) = serde_json::from_value::<
                    koko_protocol::dock::TerminalOutputNotification,
                >(params)
                    && let Some(terminal_id) = canonical_id(&n.terminal_id)
                {
                    let terminal_id = terminal_id.to_string();
                    let text = match base64_decode(&n.data) {
                        Some(bytes) => {
                            let mut buf =
                                self.terminal_carry.remove(&terminal_id).unwrap_or_default();
                            buf.extend_from_slice(&bytes);
                            let mut text = String::new();
                            let mut rest: &[u8] = &buf;
                            loop {
                                match std::str::from_utf8(rest) {
                                    Ok(valid) => {
                                        text.push_str(valid);
                                        break;
                                    }
                                    Err(error) => {
                                        let valid = error.valid_up_to();
                                        text.push_str(
                                            std::str::from_utf8(&rest[..valid]).unwrap_or_default(),
                                        );
                                        match error.error_len() {
                                            // Incomplete sequence at
                                            // the chunk boundary:
                                            // carry it over.
                                            None => {
                                                self.terminal_carry.insert(
                                                    terminal_id.clone(),
                                                    rest[valid..].to_vec(),
                                                );
                                                break;
                                            }
                                            Some(len) => {
                                                text.push('\u{fffd}');
                                                rest = &rest[valid + len..];
                                            }
                                        }
                                    }
                                }
                            }
                            text
                        }
                        None => String::new(),
                    };
                    out.events
                        .push(LinkEvent::TerminalOutput { terminal_id, text });
                }
            }
            notifications::TERMINAL_EXITED => {
                if let Ok(mut n) = serde_json::from_value::<
                    koko_protocol::dock::TerminalExitedNotification,
                >(params)
                    && let Some(terminal_id) = canonical_id(&n.terminal_id)
                {
                    n.terminal_id = terminal_id.to_string();
                    // No continuation is coming: flush a
                    // carried incomplete tail (lossily)
                    // ahead of the exit instead of dropping
                    // the terminal's last bytes.
                    if let Some(carry) = self.terminal_carry.remove(&n.terminal_id)
                        && !carry.is_empty()
                    {
                        out.events.push(LinkEvent::TerminalOutput {
                            terminal_id: n.terminal_id.clone(),
                            text: String::from_utf8_lossy(&carry).into_owned(),
                        });
                    }
                    out.events.push(LinkEvent::TerminalExited(Box::new(n)));
                }
            }
            notifications::TERMINAL_ACTIVITY => {
                if let Ok(mut n) = serde_json::from_value::<
                    koko_protocol::dock::TerminalActivityNotification,
                >(params)
                    && let Some(terminal_id) = canonical_id(&n.terminal_id)
                {
                    n.terminal_id = terminal_id.to_string();
                    canonical_owned(&mut n.thread_id);
                    out.events.push(LinkEvent::TerminalActivity(Box::new(n)));
                }
            }
            notifications::PREVIEW_OPEN_REQUESTED => {
                if let Ok(mut n) = serde_json::from_value::<
                    koko_protocol::dock::PreviewOpenRequestedNotification,
                >(params)
                    && let Some(target) = canonical_id(&n.target)
                {
                    // A blank target opens a preview of
                    // nothing; padding is not part of the
                    // target, thread, or title either (a
                    // blank title reads as absent, so the
                    // shell's fallback title shows).
                    n.target = target.to_string();
                    n.thread_id = n.thread_id.trim().to_string();
                    canonical_owned(&mut n.title);
                    out.events
                        .push(LinkEvent::PreviewOpenRequested(Box::new(n)));
                }
            }
            koko_protocol::projects::notifications::PROJECTS_CHANGED => {
                if let Ok(note) = serde_json::from_value::<
                    koko_protocol::projects::ProjectsChangedNotification,
                >(params)
                {
                    out.events.push(LinkEvent::ProjectsChanged(note.projects));
                }
            }
            koko_protocol::projects::notifications::SCHEDULES_CHANGED => {
                if let Ok(mut note) = serde_json::from_value::<
                    koko_protocol::projects::SchedulesChangedNotification,
                >(params)
                {
                    // A padded deleted id removes nothing;
                    // a blank one deletes no schedule.
                    canonical_owned(&mut note.deleted_id);
                    out.events.push(LinkEvent::SchedulesChanged(Box::new(note)));
                }
            }
            koko_protocol::projects::notifications::NOTES_CHANGED => {
                if let Ok(mut note) = serde_json::from_value::<
                    koko_protocol::projects::NotesChangedNotification,
                >(params)
                {
                    canonical_owned(&mut note.purged_id);
                    out.events.push(LinkEvent::NotesChanged(Box::new(note)));
                }
            }
            koko_protocol::projects::notifications::TASK_ITEMS_CHANGED => {
                if let Ok(mut note) = serde_json::from_value::<
                    koko_protocol::projects::TaskItemsChangedNotification,
                >(params)
                {
                    canonical_owned(&mut note.deleted_id);
                    out.events.push(LinkEvent::TasksChanged(Box::new(note)));
                }
            }
            _ => {} // Unknown notifications are ignored, never fatal.
        }
    }
}
