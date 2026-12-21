//! The `DataSource` surface: bake queries, answer dispatch, and
//! parse/link framing (split from `lib.rs`).

use crate::*;

impl DataSource for Koko {
    fn app_id(&self) -> &str {
        "day.efri.koko"
    }

    fn grants(&self) -> &str {
        "net.fetch http:\nnet.fetch https:\nnet.websocket ws:\nnet.websocket wss:\nsecret.keep daemon-token\nfs.read app:/data\nfs.write app:/data\nfs.read doc:/"
    }

    fn native(&self) -> Option<Native> {
        Some(self.native.clone())
    }

    fn answer_for(
        &mut self,
        target: Target,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        if source == "link"
            && let Target::Resource(resource) = target
        {
            self.socket_resource = Some(resource);
        }
        self.answer(store, source, args)
    }

    fn parse_for(
        &mut self,
        target: Target,
        store: &mut Store,
        source: &str,
        args: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        if source == "link"
            && let Target::Resource(resource) = target
        {
            self.socket_resource = Some(resource);
        }
        self.parse(store, source, args, outcome)
    }

    fn query(&mut self, source: &str, _args: &[Value]) -> Result<Value, DataError> {
        match source {
            // Bake/first frame: the connecting shell, no I/O.
            "shellState" => Ok(ShellState {
                phase: "connecting".to_string(),
                banner: "hidden".to_string(),
                banner_message: String::new(),
                machine_name: "This computer".to_string(),
                model_label: "GPT-6.1-Sol".to_string(),
                connection: "connecting".to_string(),
                show_spinner: false,
                selected_running: false,
                transcript_tail: String::new(),
                transcript_first_user: String::new(),
                transcript_last_user: String::new(),
                selected_id: String::new(),
                selected_title: String::new(),
                selected_provider: String::new(),
                draft_label: "Free chat".to_string(),
                draft_project: false,
                filter_summary: String::new(),
                agents: String::new(),
            }
            .to_value()),
            "link" => Ok(LinkState {
                connection: "connecting".to_string(),
            }
            .to_value()),
            "sidebarRows" => Ok(Value::list(vec![])),
            "transcriptRows" => Ok(Value::list(vec![])),
            "searchResults" => Ok(Value::list(vec![])),
            "continueItems" => Ok(Value::list(vec![])),
            "composerState" => Ok(self.composer_value()),
            "completionRows" | "attachmentRows" | "queueRows" | "modelRows" | "permissionRows"
            | "branchRows" | "quoteRows" | "contextRows" | "stashRows" | "scheduleRows"
            | "projectRows" | "noteRows" | "taskRows" | "gitGraphRows" | "editorProjectRows"
            | "editorProviderRows" | "editorModelRows" | "rootsRows" | "browseRows"
            | "scanRows" | "memberRows" | "mapRows" | "scheduleRunRows" | "noteSearchRows" => {
                Ok(Value::list(vec![]))
            }
            // M6 settings panel bake: unloaded, mask off, Anime icons.
            "settingsPanel" => Ok(self.settings_panel_value()),
            "railUsageRows" | "usageSummaryRows" | "accountListRows" | "settingsSearchRows"
            | "iconPackRows" => Ok(Value::list(vec![])),
            "m8State" => Ok(self.m8_state_value()),
            "m7Dock" => Ok(self.m7_dock_value()),
            "m7ChangeRows" | "m7StashRows" | "m7FileRows" | "m7EditorTabRows" | "m7HistoryRows"
            | "m7PullRows" | "m7PreviewRows" => Ok(Value::list(vec![])),
            "m7Editor" => Ok(self.m7_editor_value()),
            "exportState" => Ok(self.export_value()),
            _ => Err(DataError::UnknownSource(source.into())),
        }
    }

    fn answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        // Arms live in the `answer_*` modules, tried in the
        // original match order; the fallback below is last.
        if let Some(result) = self.answer_shell(store, source, args) {
            return result;
        }
        if let Some(result) = self.answer_m8(store, source, args) {
            return result;
        }
        if let Some(result) = self.answer_m8_editor(store, source, args) {
            return result;
        }
        if let Some(result) = self.answer_surfaces(store, source, args) {
            return result;
        }
        if let Some(result) = self.answer_dock(store, source, args) {
            return result;
        }
        const ONBOARDING: &[&str] = &[
            "onboarding",
            "agentsContinue",
            "agent",
            "projectsMode",
            "projectToggle",
            "projectsRescan",
            "projectsChooseFolder",
            "projectsPrimary",
            "projectsFreeChat",
            "skipped",
            "prefs",
            "addProject",
            "welcome",
        ];
        const SETTINGS: &[&str] = &[
            "settings",
            "account",
            "acp",
            "pairing",
            "token",
            "exposure",
            "storage",
            "daemonUpdate",
            "harness",
            "outbox",
            "integrations",
            "skills",
            "plugins",
            "projectsSelect",
            "computer",
            "antigravity",
            "notificationAccess",
            "appUpdate",
            "cli",
            "machines",
            "machinePause",
            "machineRename",
            "machineRemove",
            "machineDoctor",
            "machineShowCode",
            "machineJoin",
            "machineAddFound",
            "machineMergeFound",
        ];
        if (source == "onboardingTerminalClose" && self.onboarding.terminal.is_some())
            || ONBOARDING.iter().any(|prefix| source.starts_with(prefix))
        {
            self.onboarding_answer(store, source, args)
        } else if let Some(result) = self.shell_answer(store, source, args) {
            result
        } else if SETTINGS.iter().any(|prefix| source.starts_with(prefix)) {
            self.settings_answer(store, source, args)
        } else {
            self.composer_answer(store, source, args)
        }
    }

    fn parse(
        &mut self,
        store: &mut Store,
        source: &str,
        _args: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        if source == "tick" {
            if let Some(answer) = self.settings_parse("settingsPersist", outcome) {
                return Ok(answer);
            }
            return Ok(Answer::Now(Reply { ok: true }.to_value()));
        }
        if matches!(source, "settingsPanel" | "setPrivacyMask" | "pickIconPack") {
            return self.m6_settings_parse(source, outcome);
        }
        if source.starts_with("settings") || source.starts_with("onboarding") {
            match self.settings_parse(source, outcome) {
                Some(Answer::Later(request)) => return Ok(Answer::Later(request)),
                Some(_) if source.starts_with("onboarding") => {
                    return Ok(Answer::Now(self.onboarding_state_view().to_value()));
                }
                Some(answer) => return Ok(answer),
                None => return Ok(Answer::Now(Reply { ok: true }.to_value())),
            }
        }
        match source {
            "sidebarRows" => {
                // The persisted-state read. No storage here (build,
                // storeless drive): nothing kept. A second read
                // issued before the first landed parses after
                // edits made since; reloading would clobber
                // them, so only the first parse loads — merged
                // against whatever changed while it was in
                // flight.
                if !self.ui_loaded {
                    self.ui_loaded = true;
                    if let Ok(result) = crate::host::storage_response(outcome)
                        && let Some(b64) = result.get("base64").and_then(|b| b.as_str())
                        && let Ok(bytes) = base64_decode(b64)
                        && let Ok(text) = String::from_utf8(bytes)
                    {
                        self.load_ui_state_merged(&text);
                    }
                }
                Ok(Answer::Now(self.rows_value()))
            }
            "toggleProject" | "toggleMore" | "toggleOlder" | "moveProject" | "setFilter" => {
                // Persist write landed (or storage is absent; the
                // in-memory state stands either way).
                let _ = crate::host::storage_response(outcome);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "transcriptRows" => {
                // An image fetch landed.
                if let Some(source) = self.image_in_flight.take() {
                    let resolved = match outcome {
                        Outcome::Response(resp) if resp.status == 200 => {
                            if resp.body.len() > 8 * 1024 * 1024 {
                                // Local display cap, not the
                                // daemon's 413 (50 MB): keep the
                                // markers distinct so the copy
                                // stays true for both.
                                "error:toobig".to_string()
                            } else {
                                format!(
                                    "data:{};base64,{}",
                                    image_media_type(&resp.body),
                                    base64_encode(&resp.body)
                                )
                            }
                        }
                        Outcome::Response(resp) => format!("error:{}", resp.status),
                        _ => "error:0".to_string(),
                    };
                    self.cache_image(source, resolved);
                }
                let (value, missing) = self.transcript_value(store);
                if let Some(next) = missing {
                    if let Some(request) = self.image_request(&next) {
                        self.image_in_flight = Some(next);
                        return Ok(Answer::Later(request));
                    }
                    self.cache_image(next, "error:0".to_string());
                    let (value, _) = self.transcript_value(store);
                    return Ok(Answer::Now(value));
                }
                Ok(Answer::Now(value))
            }
            "link" => self.parse_link(store, outcome),
            "settingsPanel" | "setPrivacyMask" | "pickIconPack" => {
                self.m6_settings_parse(source, outcome)
            }
            _ => self.composer_parse(store, source, outcome),
        }
    }
}

impl Koko {
    fn parse_link(&mut self, store: &mut Store, outcome: Outcome) -> Result<Answer, DataError> {
        match outcome {
            Outcome::Response(resp) => {
                // The ticket exchange.
                if resp.status == 401 || resp.status == 403 {
                    self.fatal = true;
                    self.connection = ConnectionState::NeedsPairing;
                    self.failure = Some(
                        "Access to this computer was revoked or is no longer valid. Pair it again."
                            .to_string(),
                    );
                    return Ok(Answer::Now(self.link_value()));
                }
                if resp.status != 200 {
                    self.failure = Some(format!("Connection setup failed ({}).", resp.status));
                    return self.retry(store);
                }
                let ticket = serde_json::from_slice::<serde_json::Value>(&resp.body)
                    .ok()
                    .and_then(|v| v.get("ticket").and_then(|t| t.as_str()).map(str::to_string))
                    .filter(|ticket| !ticket.is_empty());
                let Some(ticket) = ticket else {
                    self.failure = Some(
                        "This computer sent an unexpected reply. Update Koko on it, then reconnect."
                            .to_string(),
                    );
                    return Ok(Answer::Now(self.link_value()));
                };
                let ws_url = format!(
                    "{}?ticket={}",
                    self.endpoint().map_err(DataError::Unavailable)?.ws_url,
                    url_encode(&ticket)
                );
                self.connection = ConnectionState::Connecting;
                // Host-owned socket idle deadline: an idle timeout
                // cannot cross the Rust module seam.
                Ok(Answer::Later(Request::socket(&ws_url)))
            }
            Outcome::Message(msg) if msg.event == "open" => {
                self.socket_open = true;
                // `error:0` images failed on transport (or no
                // endpoint yet), not on the daemon's answer:
                // a fresh socket is the retry point, else one
                // blip breaks the image for the session.
                self.drop_transient_image_errors();
                self.link = Link::new();
                // The replaced link's pendings die with it;
                // settle their loading state (covers a link
                // re-ask that never delivered a close).
                self.unwedge_in_flight();
                let out = self.link.on_open();
                self.send_frames(store, &out.send);
                Ok(Answer::Now(self.link_value()))
            }
            Outcome::Message(msg) => {
                let out = self.link.on_frame(&msg.data);
                let extra = self.fold(store, out.events);
                self.send_frames(store, &out.send);
                self.send_frames(store, &extra);
                if self.reconnect_now {
                    self.reconnect_now = false;
                    self.close_socket(store, "resubscribe");
                }
                Ok(Answer::Now(self.link_value()))
            }
            Outcome::Closed { .. } | Outcome::Failed { .. } => {
                self.socket_open = false;
                // In-flight calls on the dead socket never
                // answer; settle their loading state now so
                // surfaces don't spin through the backoff.
                self.unwedge_in_flight();
                self.announce();
                if self.fatal {
                    return Ok(Answer::Now(self.link_value()));
                }
                self.retry(store)
            }
            other => Err(DataError::Unavailable(other.summary())),
        }
    }
}
