//! Shell/transcript/tick answer arms.

use crate::*;

impl Koko {
    /// Answers the sources this module owns; `None` falls through
    /// to the next answer module (split from `lib.rs` `answer`).
    pub(crate) fn answer_shell(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Option<Result<Answer, DataError>> {
        let result = match source {
            "link" => {
                // Owns the ticket fetch + socket stream. Never
                // observes the topic, and a re-ask always restarts
                // the flow: answering Now while the stream is in
                // flight would make the runner forget it. Re-asks
                // come only from boot and the reconnect mutation.
                if self.fatal {
                    return Some(Ok(Answer::Now(self.link_value())));
                }
                self.socket_open = false;
                // A restart forgets the old stream, so its
                // in-flight calls die unanswered; settle
                // their loading state.
                self.unwedge_in_flight();
                match self.ticket_request(store, 0) {
                    Ok(req) => Ok(Answer::Later(req)),
                    Err(_) => {
                        // No daemon to talk to: the shell renders
                        // Unavailable (never fail the resource —
                        // bake and boot need a value). Reconnect
                        // refreshes this resource to retry.
                        self.endpoint = None;
                        self.connection = ConnectionState::Backoff { delay_ms: 0 };
                        self.failure =
                            Some("Koko's daemon isn't running on this computer.".to_string());
                        self.announce();
                        Ok(Answer::Now(self.link_value()))
                    }
                }
            }
            "shellState" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_value(store)))
            }
            "sidebarRows" => {
                store.observe_topic(TOPIC);
                if !self.ui_loaded {
                    // First ask loads persisted sidebar state; the
                    // parse returns the rows with it applied. Storage
                    // absent (build, storeless drive) reads as
                    // nothing kept.
                    return Some(Ok(Answer::Later(crate::host::storage_request(
                        "fs.readFile",
                        json!({ "path": SIDEBAR_STATE_PATH }),
                    ))));
                }
                Ok(Answer::Now(self.rows_value()))
            }
            "transcriptRows" => {
                store.observe_topic(TOPIC);
                let (value, missing) = self.transcript_value(store);
                // Fetch one missing image at a time; parse stores it
                // and re-answers, fetching the next.
                if let Some(source) = missing
                    && self.image_in_flight.is_none()
                {
                    if let Some(request) = self.image_request(&source) {
                        self.image_in_flight = Some(source);
                        return Some(Ok(Answer::Later(request)));
                    }
                    self.cache_image(source, "error:0".to_string());
                }
                Ok(Answer::Now(value))
            }
            "continueItems" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.continue_value(store)))
            }
            "searchResults" => {
                store.observe_topic(TOPIC);
                let now_ms = crate::host::unix_ms(store) as i64;
                Ok(Answer::Now(Value::list(
                    self.search_results
                        .iter()
                        .enumerate()
                        .map(|(index, hit)| {
                            let t = &hit.thread;
                            // The palette's relative formatter is
                            // lowercase ("now"), unlike Continue's.
                            let label = koko_core::sidebar::relative_label(&t.updated_at, now_ms);
                            let time_label = if label == "Now" {
                                "now".to_string()
                            } else {
                                label
                            };
                            shapes::SearchHit {
                                id: t.id.clone(),
                                title: if t.title.is_empty() {
                                    "Untitled".to_string()
                                } else {
                                    t.title.clone()
                                },
                                project_name: self
                                    .projects
                                    .iter()
                                    .find(|p| p.id == t.project_id)
                                    .map_or_else(String::new, |p| p.name.clone()),
                                provider_kind: t.provider.kind.clone(),
                                time_label,
                                snippet: hit.snippet.clone().unwrap_or_default(),
                                tags: self
                                    .m8
                                    .org
                                    .get(&t.id)
                                    .map(|o| o.tags.join(", "))
                                    .unwrap_or_default(),
                                archived: t.status == koko_protocol::model::ThreadStatus::Archived,
                                selected: index == 0,
                            }
                            .to_value()
                        })
                        .collect(),
                )))
            }
            "reconnect" => {
                self.reconnect_now = true;
                self.fatal = false;
                self.failure = None;
                if self.socket_open {
                    // Closing ends the stream; parse(Closed) retries
                    // immediately because reconnect_now is set.
                    self.close_socket(store, "reconnect");
                } else {
                    // No live stream: the mutation refreshes the
                    // link resource, whose answer restarts the flow
                    // (and re-resolves the endpoint).
                    self.endpoint = None;
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "heartbeat" => {
                if self.socket_open && self.link.is_live() {
                    let out = self.link.heartbeat();
                    self.send_frames(store, &out.send);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "sendDraft" => {
                let frames = self.composer_send(store, SendMode::Normal);
                self.send_frames(store, &frames);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "selectThread" => {
                // As selectThreadShell: an empty/missing id
                // names no thread and selects nothing.
                let Some(id) = arg_str_opt(args, 0).filter(|id| is_canonical_id(id)) else {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                };
                let mut frames = self.shell_select_thread(&id);
                self.dock_switch();
                frames.extend(self.requests_refresh());
                self.send_frames(store, &frames);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "newDraft" => {
                // A missing/non-string project is not the
                // explicit "" free-chat form: reading it as
                // "" would drop the open thread selection.
                let Some(project) = arg_str_opt(args, 0)
                    .filter(|project| project.is_empty() || is_canonical_id(project))
                else {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                };
                let frames = self.shell_open_draft(
                    if project.is_empty() {
                        None
                    } else {
                        Some(project)
                    },
                    koko_core::coordinator::DraftPurpose::Thread,
                );
                self.send_frames(store, &frames);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "toggleDisclosure" => {
                // args: disclosure key, current expanded state.
                let key = arg_str(args, 0);
                if key.trim().is_empty() {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                }
                // A missing/non-bool state names no toggle:
                // reading it as collapsed would expand a row
                // nobody chose to expand (and fetch its patch).
                let Some(Value::Bool(expanded)) = args.get(1) else {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                };
                let expanded = *expanded;
                let mut fetch_patch: Option<(String, String)> = None;
                let mut fetch_tool: Option<(String, String)> = None;
                if let Some(state) = &mut self.transcript {
                    state.disclosures.insert(key.clone(), !expanded);
                    // Expanding a file patch fetches the turn patch once.
                    if !expanded
                        && let Some(rest) = key.strip_prefix("patch:")
                        && let Some((turn_id, path)) = rest.split_once(':')
                        && is_canonical_id(turn_id)
                        && !path.is_empty()
                    {
                        let patch_key = format!("{turn_id}:{path}");
                        if let std::collections::hash_map::Entry::Vacant(entry) =
                            state.patches.entry(patch_key)
                        {
                            entry.insert(koko_core::transcript::PatchState::Loading);
                            fetch_patch = Some((state.thread_id.clone(), turn_id.to_string()));
                        }
                    }
                    // Expanding a tool row hydrates an omitted result.
                    if !expanded && let Some(tool_id) = key.strip_prefix("tool:") {
                        let needs = state.blocks.iter().any(|b| match b {
                            Block::Tool {
                                call,
                                output_omitted,
                                stream_omitted,
                                ..
                            } => call.id == tool_id && (*output_omitted || *stream_omitted),
                            _ => false,
                        });
                        if needs && state.hydrating.insert(tool_id.to_string()) {
                            fetch_tool = Some((state.thread_id.clone(), tool_id.to_string()));
                        }
                    }
                }
                if let Some((thread_id, turn_id)) = fetch_patch {
                    let out = self
                        .link
                        .turn_diff(&thread_id, &turn_id, PatchInclusion::Include);
                    self.send_frames(store, &out.send);
                }
                if let Some((thread_id, tool_id)) = fetch_tool {
                    let out = self.link.tool_output(&thread_id, &tool_id, None);
                    self.send_frames(store, &out.send);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "loadOlder" => {
                if let Some(state) = &mut self.transcript
                    && let Some(before) = state.next_before_seq
                    && state.page_in_flight.is_none()
                {
                    state.note_page_started(before);
                    let thread_id = state.thread_id.clone();
                    let through = state.through_seq;
                    let out = self.link.load_older(&thread_id, before, through);
                    self.send_frames(store, &out.send);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "retryTurn" => {
                // Resend the failed turn's prompt as a new send.
                let message = self.transcript.as_ref().and_then(|state| {
                    state.blocks.iter().rev().find_map(|b| match b {
                        Block::User { message, .. } => {
                            Some(koko_protocol::transcript::UserMessage {
                                parts: message
                                    .parts
                                    .iter()
                                    .filter(|p| {
                                        !matches!(
                                            p,
                                            koko_protocol::transcript::ContentPart::Unknown
                                        )
                                    })
                                    .cloned()
                                    .collect(),
                            })
                        }
                        _ => None,
                    })
                });
                if let (Some(message), Some(thread_id)) = (message, self.selected_id.clone())
                    && self.link.is_live()
                {
                    let message_id = self.next_id(store);
                    self.pending_sends.add(koko_core::composer::PendingSend {
                        thread_id: thread_id.clone(),
                        message_id: message_id.clone(),
                        parts: message.parts.clone(),
                        delivery: koko_core::composer::Delivery::Send,
                        state: koko_core::composer::PendingState::Sending,
                        created_ms: crate::host::unix_ms(store) as i64,
                    });
                    let out = self.link.send_message(&thread_id, &message, &message_id);
                    self.send_frames(store, &out.send);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "stopTurn" => {
                if let Some(thread_id) = self.selected_id.clone()
                    && self.link.is_live()
                {
                    let out = self.link.interrupt(&thread_id);
                    self.send_frames(store, &out.send);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "transcriptAction" => {
                // args: action id, action params, row key.
                let action = arg_str(args, 0);
                let params = arg_str(args, 1);
                let key = arg_str(args, 2);
                let mut frames: Vec<String> = Vec::new();
                match action.as_str() {
                    "retry-earlier" => {
                        if let Some(state) = &mut self.transcript
                            && let Some(before) = state.next_before_seq
                            && state.page_in_flight.is_none()
                        {
                            state.note_page_started(before);
                            let thread_id = state.thread_id.clone();
                            let through = state.through_seq;
                            let out = self.link.load_older(&thread_id, before, through);
                            frames.extend(out.send);
                        }
                    }
                    "files-show-all" => {
                        if let Some(turn_id) =
                            key.strip_prefix("files:").filter(|t| is_canonical_id(t))
                        {
                            let all_key = format!("files-all:{turn_id}");
                            if let Some(state) = &mut self.transcript {
                                let current = state.disclosure(
                                    &all_key,
                                    koko_core::transcript::DisclosureDefault::Closed,
                                );
                                state.disclosures.insert(all_key, !current);
                            }
                        }
                    }
                    "undo" => {
                        if let (Some(thread_id), Some(turn_id)) = (
                            self.selected_id.clone(),
                            key.strip_prefix("files:")
                                .filter(|turn| is_canonical_id(turn))
                                .map(str::to_string),
                        ) {
                            frames.extend(self.link.revert(&thread_id, &turn_id).send);
                        }
                    }
                    "review" => {
                        // As undo: a key naming no turn opens
                        // no empty Diff tab.
                        if let Some(turn_id) =
                            key.strip_prefix("files:").filter(|t| is_canonical_id(t))
                        {
                            frames.extend(self.shell_dock_open_tab(
                                shell_ui::TabKind::Diff,
                                "Changes".to_string(),
                                turn_id.to_string(),
                            ));
                        }
                    }
                    "pr-detail" => {
                        // A bogus number names no PR; opening a
                        // "#" tab for it would fetch nothing
                        // under a title nobody chose.
                        if params
                            .parse::<u64>()
                            .is_ok_and(|n| n > 0 && params == n.to_string())
                        {
                            frames.extend(self.shell_dock_open_tab(
                                shell_ui::TabKind::Pr,
                                format!("#{params}"),
                                params,
                            ));
                            frames.extend(self.request_pr_details());
                        }
                    }
                    "merge" => {
                        if let (Some(thread), Ok(number)) =
                            (self.selected_thread(), params.parse::<u64>())
                            && number > 0
                        {
                            self.shell.confirm = Some(shell_ui::Confirm::MergePr {
                                project_id: thread.project_id.clone(),
                                number,
                            });
                        }
                    }
                    "open-browser" => {
                        if let Some(thread_id) = self.selected_id.clone()
                            && is_canonical_id(&params)
                        {
                            // Generation-tagged per visual: a
                            // re-open supersedes the earlier
                            // frame ask, whose late (possibly
                            // spent-ticket) URL drops.
                            let tag = self.tagged_surface(&format!("visual.frame:{params}"));
                            frames.extend(
                                self.link
                                    .surface_call(
                                        &tag,
                                        koko_protocol::methods::threads::VISUALS_FRAME,
                                        json!({ "thread_id": thread_id, "visual_id": params }),
                                    )
                                    .send,
                            );
                        }
                    }
                    "save-note" => {
                        frames.extend(self.shell_dock_choose_panel(shell_ui::ShellPanel::Notes));
                    }
                    "install_tool" | "update_agent" => {
                        self.settings_open(store, "agents", "acp-agents");
                    }
                    "sign_in" | "use_another_account" => {
                        self.settings_open(store, "accounts", "");
                    }
                    "open_settings" => self.settings_open(store, "general", ""),
                    "open_machines" => self.settings_open(store, "machines", ""),
                    "update" | "report-problem" => self.settings_open(store, "about", ""),
                    "retry" => {
                        let message = self.transcript.as_ref().and_then(|state| {
                            state.blocks.iter().rev().find_map(|b| match b {
                                Block::User { message, .. } => {
                                    Some(koko_protocol::transcript::UserMessage {
                                        parts: message
                                            .parts
                                            .iter()
                                            .filter(|p| {
                                                !matches!(
                                                    p,
                                                    koko_protocol::transcript::ContentPart::Unknown
                                                )
                                            })
                                            .cloned()
                                            .collect(),
                                    })
                                }
                                _ => None,
                            })
                        });
                        if let (Some(message), Some(thread_id)) =
                            (message, self.selected_id.clone())
                            && self.link.is_live()
                        {
                            let message_id = self.next_id(store);
                            self.pending_sends.add(koko_core::composer::PendingSend {
                                thread_id: thread_id.clone(),
                                message_id: message_id.clone(),
                                parts: message.parts.clone(),
                                delivery: koko_core::composer::Delivery::Send,
                                state: koko_core::composer::PendingState::Sending,
                                created_ms: crate::host::unix_ms(store) as i64,
                            });
                            frames.extend(
                                self.link
                                    .send_message(&thread_id, &message, &message_id)
                                    .send,
                            );
                        }
                    }
                    _ => {}
                }
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "tick" => {
                self.last_now_ms = crate::host::unix_ms(store) as i64;
                // Editor autosave debounce (M7): only ticks while a
                // buffer is dirty, so idle stays event-driven.
                if self
                    .dock
                    .editor_tabs
                    .iter()
                    .any(|t| t.save == koko_core::dock::SaveState::Dirty)
                {
                    let frames =
                        self.apply_dock_intent(store, koko_core::dock::DockIntent::EditorTick);
                    self.send_frames(store, &frames);
                }
                if self.shell_tick(store) {
                    self.announce();
                }
                self.onboarding_tick(store);
                // OS notices have no platform poster yet; the
                // in-app toast is the fallback.
                let _ = self.shell_take_os_notice();
                if let Some(request) = self.settings_tick(store) {
                    return Some(Ok(Answer::Later(request)));
                }
                if self.shell.persist_dirty {
                    self.shell.persist_dirty = false;
                    return Some(Ok(self.persist_ui()));
                }
                // Flush paced transcript announces; elapsed labels
                // re-derive on the announce. The tick carries the
                // framework clock's UTC offset so row times render in
                // local time; an offset change re-renders the rows.
                // Clamp to the real UTC-offset range: a bogus
                // huge value casts to i64::MAX and the label
                // math multiplies it by 60_000 (overflow).
                // A missing/non-number/NaN offset keeps the
                // live one instead of snapping labels to UTC.
                let offset = match args.first() {
                    Some(Value::Number(n)) if n.is_finite() => (*n as i64).clamp(-840, 840),
                    _ => self.utc_offset_min,
                };
                // Scroll metrics are finite and non-negative; a
                // bogus NaN/negative reading would poison the
                // find landing math until the next tick.
                for (slot, index) in [
                    (&mut self.transcript_scroll_top, 1),
                    (&mut self.transcript_client_height, 2),
                    (&mut self.transcript_scroll_height, 3),
                    (&mut self.transcript_first_offset, 5),
                ] {
                    // A missing/non-number metric is no
                    // reading: reading it as 0 and would
                    // snap the recorded position to the top.
                    if let Some(Value::Number(value)) = args.get(index)
                        && value.is_finite()
                        && *value >= 0.0
                    {
                        *slot = *value;
                    }
                }
                if let Some(key) = arg_str_opt(args, 4) {
                    self.transcript_first_key = key;
                }
                if offset != self.utc_offset_min {
                    self.utc_offset_min = offset;
                    self.transcript_dirty = true;
                }
                let now = crate::host::monotonic_ms(store);
                if self.transcript_dirty && now - self.last_transcript_announce_ms >= 66.0 {
                    self.transcript_dirty = false;
                    self.last_transcript_announce_ms = now;
                    self.last_elapsed_announce_ms = now;
                    self.announce();
                } else if self.selected_thread().is_some_and(|t| {
                    matches!(
                        t.status,
                        koko_protocol::model::ThreadStatus::Running
                            | koko_protocol::model::ThreadStatus::AwaitingApproval
                    )
                }) && now - self.last_elapsed_announce_ms >= 1000.0
                {
                    // A running turn's elapsed/silence labels advance
                    // once a second even when no events arrive. The
                    // tick mutation itself refreshes nothing: a
                    // per-tick row re-ask re-anchors the list to its
                    // end and fights the reader's scroll.
                    self.last_elapsed_announce_ms = now;
                    self.announce();
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            _ => return None,
        };
        Some(result)
    }
}
