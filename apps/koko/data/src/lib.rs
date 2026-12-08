//! The shell's data source: owns the daemon link through Exact's
//! host-run two-way socket (ADR 0003).
//!
//! Flow: the `shellState` resource answers `Later` with a ticket fetch
//! (`POST /session` with the stored bearer token — kokod's existing
//! header-less auth), then `Later` with the socket itself. `parse` is
//! the frame mapper: it feeds every frame to [`koko_client::link::Link`]
//! (the same pure state machine the tokio transport drives), sends the
//! frames the link emits, folds events into shell state, and wakes the
//! list resources through the `daemon` topic. Reconnects mint a fresh
//! ticket after jittered backoff; a `heartbeat` mutation (driven by a
//! Contract `every` timer) probes `daemon.info` every 20s.
//!
//! Credentials: M1 resolves the local endpoint from the daemon data
//! dir files / env (desktop dev path). The paired-device token in the
//! platform secret store lands with the settings milestone; tickets
//! are single-use and never logged.

use exact_runner::{
    Answer, Changed, DataError, DataSource, Outcome, Request, Socket, Store, Value,
};
use koko_client::backoff::Backoff;
use koko_client::connection::ConnectionState;
use koko_client::discovery::{resolve, Endpoint};
use koko_client::link::{Link, LinkEvent};
use koko_core::shell::{banner, phase, Banner, ShellInputs, ShellPhase};
use koko_protocol::model::{ProjectSummary, ThreadSummary};

#[allow(dead_code, clippy::all)]
mod shapes {
    include!(concat!(env!("OUT_DIR"), "/shapes.rs"));
}
use shapes::{ContractValue, LinkState, ProjectRow, Reply, ShellState, ThreadRow};

/// Topic the list resources observe; announced when daemon data changes.
const TOPIC: &str = "daemon";

/// The shell's data source.
pub struct Koko {
    link: Link,
    socket: Option<Socket>,
    changed: Option<Changed>,
    endpoint: Option<Endpoint>,
    connection: ConnectionState,
    projects: Vec<ProjectSummary>,
    threads: Vec<ThreadSummary>,
    lists_loaded: bool,
    ever_connected: bool,
    failure: Option<String>,
    fatal: bool,
    reconnect_now: bool,
    backoff: Backoff,
    attempt_started_ms: f64,
    machine_name: String,
}

impl Default for Koko {
    fn default() -> Self {
        Self {
            link: Link::new(),
            socket: None,
            changed: None,
            endpoint: None,
            connection: ConnectionState::Disconnected,
            projects: Vec::new(),
            threads: Vec::new(),
            lists_loaded: false,
            ever_connected: false,
            failure: None,
            fatal: false,
            reconnect_now: false,
            backoff: Backoff::new(),
            attempt_started_ms: 0.0,
            machine_name: "This computer".to_string(),
        }
    }
}

impl Koko {
    fn shell_inputs(&self, store: &Store) -> ShellInputs {
        ShellInputs {
            lists_loaded: self.lists_loaded,
            project_count: self.projects.len(),
            thread_count: self.threads.len(),
            selected_thread: None,
            // The onboarding surface lands in M5; until then the shell
            // behaves as post-onboarding (Draft), matching the
            // reference steady-state captures.
            onboarding_finished: true,
            ever_connected: self.ever_connected,
            connecting_for_ms: (exact_data::time::monotonic_ms(store) - self.attempt_started_ms)
                .max(0.0) as u64,
        }
    }

    fn shell_value(&self, store: &Store) -> Value {
        let inputs = self.shell_inputs(store);
        let show_spinner = matches!(
            phase(&self.connection, &inputs),
            ShellPhase::Connecting { show_spinner: true }
        );
        let phase = match phase(&self.connection, &inputs) {
            ShellPhase::Connecting { .. } => "connecting",
            ShellPhase::WelcomeEmpty => "welcome",
            ShellPhase::Draft => "draft",
            ShellPhase::ThreadOpen { .. } => "thread",
            ShellPhase::Unavailable => "unavailable",
        };
        let (banner, banner_message) =
            match banner(&self.connection, &inputs, self.failure.as_deref()) {
                Banner::Hidden => ("hidden", String::new()),
                Banner::Reconnecting => ("reconnecting", String::new()),
                Banner::Failed { message } => ("failed", message),
            };
        let connection = match self.connection {
            ConnectionState::Ready => "ready",
            ConnectionState::NeedsPairing => "needs-pairing",
            ConnectionState::Backoff { .. } => "backoff",
            _ => "connecting",
        };
        ShellState {
            phase: phase.to_string(),
            banner: banner.to_string(),
            banner_message,
            machine_name: self.machine_name.clone(),
            // M4 reads the provider/model from the daemon; M1 shows the
            // reference default label.
            model_label: "GPT-6.1-Sol".to_string(),
            connection: connection.to_string(),
            show_spinner,
        }
        .to_value()
    }

    fn link_value(&self) -> Value {
        let connection = match self.connection {
            ConnectionState::Ready => "ready",
            ConnectionState::NeedsPairing => "needs-pairing",
            ConnectionState::Backoff { .. } => "backoff",
            _ => "connecting",
        };
        LinkState {
            connection: connection.to_string(),
        }
        .to_value()
    }

    fn endpoint(&mut self) -> Result<&Endpoint, String> {
        if self.endpoint.is_none() {
            let dir = std::env::var_os("KOKO_DATA_DIR").map(std::path::PathBuf::from);
            match resolve(dir.as_deref()) {
                Ok(ep) => self.endpoint = Some(ep),
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(self.endpoint.as_ref().expect("resolved above"))
    }

    fn ticket_request(&mut self, store: &Store, delay_ms: u64) -> Result<Request, DataError> {
        let ep = self.endpoint().map_err(DataError::Unavailable)?.clone();
        let http_base = ep
            .ws_url
            .replacen("ws://", "http://", 1)
            .replacen("wss://", "https://", 1);
        let session_url = format!("{}/session", http_base.trim_end_matches("/ws"));
        self.attempt_started_ms = exact_data::time::monotonic_ms(store);
        self.connection = ConnectionState::Connecting;
        let req = Request::post_json(&session_url, "{}")
            .header("authorization", &format!("Bearer {}", ep.token))
            .timeout(10_000);
        if delay_ms > 0 {
            let due = (self.attempt_started_ms as u64).saturating_add(delay_ms);
            Ok(req.due(due))
        } else {
            Ok(req)
        }
    }

    fn retry(&mut self, store: &Store) -> Result<Answer, DataError> {
        let delay = if self.reconnect_now {
            self.reconnect_now = false;
            self.backoff.reset();
            0
        } else {
            // Deterministic jitter source: the runner clock's fractional
            // part. Backoff shape (500ms -> 15s) matches the reference.
            let frac = exact_data::time::monotonic_ms(store).fract().abs();
            self.backoff.next_delay(frac).as_millis() as u64
        };
        self.connection = ConnectionState::Backoff { delay_ms: delay };
        match self.ticket_request(store, delay) {
            Ok(req) => Ok(Answer::Later(req)),
            Err(_) => {
                self.endpoint = None;
                self.failure = Some("Koko's daemon isn't running on this computer.".to_string());
                Ok(Answer::Now(self.link_value()))
            }
        }
    }

    fn send_frames(&mut self, store: &mut Store, frames: &[String]) {
        if let Some(socket) = self.socket {
            for frame in frames {
                let _ = socket.send_text(store, frame);
            }
        }
    }

    fn announce(&self) {
        if let Some(changed) = &self.changed {
            changed.topic(TOPIC);
        }
    }

    fn fold(&mut self, events: Vec<LinkEvent>) {
        for event in events {
            match event {
                LinkEvent::Info(info) => {
                    self.connection = ConnectionState::Authenticating;
                    if !info.hostname.is_empty() {
                        // Loopback keeps the reference "This computer"
                        // label; remote machines show their hostname.
                        let local = self.endpoint.as_ref().is_some_and(|ep| {
                            ep.ws_url.contains("127.0.0.1") || ep.ws_url.contains("localhost")
                        });
                        if !local {
                            self.machine_name = info.hostname.clone();
                        }
                    }
                }
                LinkEvent::Projects(projects) => {
                    self.projects = projects;
                    self.announce();
                }
                LinkEvent::Threads { threads, .. } => {
                    self.threads = threads;
                    self.lists_loaded = true;
                    self.announce();
                }
                LinkEvent::Live { .. } => {
                    self.connection = ConnectionState::Ready;
                    self.ever_connected = true;
                    self.failure = None;
                    self.backoff.reset();
                }
                LinkEvent::Event(_) => {
                    // M1 shell has no transcript yet; thread-list
                    // invalidation on events lands with M2.
                }
                LinkEvent::Lagged => {
                    // Resubscribe by restarting the link on the same
                    // socket is not possible (subscribe is one-shot per
                    // link); reconnect for a fresh subscription.
                    self.reconnect_now = true;
                }
                LinkEvent::Failed { message, fatal } => {
                    self.failure = Some(message);
                    if fatal {
                        self.fatal = true;
                        self.connection = ConnectionState::NeedsPairing;
                    }
                }
            }
        }
    }
}

impl DataSource for Koko {
    fn app_id(&self) -> &str {
        "day.efri.koko"
    }

    fn grants(&self) -> &str {
        "net.fetch http:\nnet.fetch https:\nnet.websocket ws:\nnet.websocket wss:\nsecret.keep daemon-token"
    }

    fn changes(&mut self, changed: Changed) {
        self.changed = Some(changed);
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
            }
            .to_value()),
            "link" => Ok(LinkState {
                connection: "connecting".to_string(),
            }
            .to_value()),
            "projects" => Ok(Value::list(vec![])),
            "threads" => Ok(Value::list(vec![])),
            _ => Err(DataError::UnknownSource(source.into())),
        }
    }

    fn answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        match source {
            "link" => {
                // Owns the ticket fetch + socket stream. Never
                // observes the topic, and a re-ask always restarts
                // the flow: answering Now while the stream is in
                // flight would make the runner forget it. Re-asks
                // come only from boot and the reconnect mutation.
                if self.fatal {
                    return Ok(Answer::Now(self.link_value()));
                }
                self.socket = None;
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
            "projects" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(Value::list(
                    self.projects
                        .iter()
                        .map(|p| {
                            ProjectRow {
                                id: p.id.clone(),
                                name: p.name.clone(),
                            }
                            .to_value()
                        })
                        .collect(),
                )))
            }
            "threads" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(Value::list(
                    self.threads
                        .iter()
                        .map(|t| {
                            ThreadRow {
                                id: t.id.clone(),
                                title: t.title.clone(),
                                state: t.status.clone(),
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
                if let Some(socket) = self.socket.take() {
                    // Closing ends the stream; parse(Closed) retries
                    // immediately because reconnect_now is set.
                    let _ = socket.close(store, 1000, "reconnect");
                } else {
                    // No live stream: the mutation refreshes the
                    // link resource, whose answer restarts the flow
                    // (and re-resolves the endpoint).
                    self.endpoint = None;
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "heartbeat" => {
                if self.socket.is_some() && self.link.is_live() {
                    let out = self.link.heartbeat();
                    self.send_frames(store, &out.send);
                }
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "sendDraft" => {
                // M4 creates the thread and sends; M1 has no composer
                // behavior yet, so report not-sent honestly.
                let _ = args;
                Ok(Answer::Now(Reply { ok: false }.to_value()))
            }
            _ => Err(DataError::UnknownSource(source.into())),
        }
    }

    fn parse(
        &mut self,
        store: &mut Store,
        source: &str,
        _args: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        if source != "link" {
            return Err(DataError::UnknownSource(source.into()));
        }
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
                    .and_then(|v| v.get("ticket").and_then(|t| t.as_str()).map(str::to_string));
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
                    ticket
                );
                self.connection = ConnectionState::Connecting;
                Ok(Answer::Later(Request::socket(&ws_url).idle_timeout(45_000)))
            }
            Outcome::Message(msg) if msg.event == "open" => {
                self.socket = store.socket();
                self.link = Link::new();
                let out = self.link.on_open();
                self.send_frames(store, &out.send);
                Ok(Answer::Now(self.link_value()))
            }
            Outcome::Message(msg) => {
                let out = self.link.on_frame(&msg.data);
                self.fold(out.events);
                self.send_frames(store, &out.send);
                if self.reconnect_now {
                    self.reconnect_now = false;
                    if let Some(socket) = self.socket.take() {
                        let _ = socket.close(store, 1000, "resubscribe");
                    }
                }
                Ok(Answer::Now(self.link_value()))
            }
            Outcome::Closed { .. } | Outcome::Failed { .. } => {
                self.socket = None;
                if self.fatal {
                    return Ok(Answer::Now(self.link_value()));
                }
                self.retry(store)
            }
            other => Err(DataError::Unavailable(other.summary())),
        }
    }
}
