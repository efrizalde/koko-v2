//! Cross-machine sign-in for the login card (`koko_request_login`).
//!
//! When the CLI signs in on another machine, the sign-in page
//! returns to a loopback port there (`RequestProgress.callback`),
//! which this computer's browser cannot reach. Mirroring the
//! reference client: choosing the browser on this client arms the
//! page open; once progress carries the page URL and callback,
//! this computer's daemon is asked to catch the return and hand
//! it over (`requests.login.handoff`, gated on the daemon
//! advertising `requests.login.handoff.v1`), and the card links
//! to the URL it answers with. Where the catch is not possible
//! (no feature, a busy port, an older daemon) the card falls back
//! to asking for the address the page ended on, sent back with
//! `requests.act` `callback`. The `peer.requests.login.*` methods
//! are daemon-to-daemon (machine-login scope); no client calls
//! them. Exact has no programmatic external-open, so the page is
//! a link the user clicks rather than a window the card opens.

use super::*;

/// Feature the local daemon advertises when it can catch a
/// sign-in redirect for another machine.
pub const LOGIN_HANDOFF_FEATURE: &str = "requests.login.handoff.v1";
/// Surface tag (and method) for the handoff call.
pub const LOGIN_HANDOFF_TAG: &str = "requests.login.handoff";

/// Why the page cannot come back by itself and the user must
/// paste the address it ended on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallbackFallback {
    /// The catch could not be set up (older daemon, no feature,
    /// that machine moved on).
    Unreachable,
    /// The loopback port is taken on this computer.
    Busy,
}

/// Cross-machine login state for one card. Created when the user
/// picks the browser (or asks to open the page again) on this
/// client; a reconnect or another client never re-arms it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LoginHandoffUi {
    /// Card this state belongs to.
    pub approval_id: String,
    /// Machine the CLI signs in on (empty = this computer).
    pub machine_id: String,
    /// That machine's display name.
    pub machine_name: String,
    /// The user chose the browser here and the page has not been
    /// offered yet.
    pub wants_page: bool,
    /// A `requests.login.handoff` call is in flight.
    pub catching: bool,
    /// Page URL the local daemon answered with (empty = none).
    pub url: String,
    /// Paste-the-address fallback, once the catch failed.
    pub fallback: Option<CallbackFallback>,
    /// Pasted callback-address draft.
    pub callback_text: String,
}

/// The machine a login signs in on, when it is not this computer:
/// the input's `machine_id` present and different from every id
/// this daemon calls itself. Absent means the client's own
/// computer; unknown local ids also read as local, matching the
/// reference client.
#[must_use]
pub fn login_remote(input: &serde_json::Value, local_ids: &[String]) -> Option<(String, String)> {
    let machine_id = input.get("machine_id")?.as_str()?.trim();
    if machine_id.is_empty() || local_ids.is_empty() {
        return None;
    }
    if local_ids.iter().any(|id| id == machine_id) {
        return None;
    }
    let name = input
        .get("machine_name")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("the other machine");
    Some((machine_id.to_string(), name.to_string()))
}

/// Loopback port the sign-in page returns to, when progress
/// carries a callback.
#[must_use]
pub fn callback_port(progress: &RequestProgress) -> Option<u64> {
    progress
        .callback
        .as_ref()?
        .get("port")?
        .as_u64()
        .filter(|port| (1..=65_535).contains(port))
}

/// Classifies a handoff failure: a taken port gets its own copy,
/// everything else is the generic unreachable fallback.
#[must_use]
pub fn fallback_for_error(message: &str) -> CallbackFallback {
    // Word-boundary match: "login used by another client"
    // contains "in use" but says nothing about the port.
    let lower = message.to_lowercase();
    let busy = lower.match_indices("in use").any(|(i, _)| {
        let before_ok = lower[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after_ok = lower[i + "in use".len()..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        before_ok && after_ok
    });
    if busy {
        CallbackFallback::Busy
    } else {
        CallbackFallback::Unreachable
    }
}

/// Why the card asks for the address the page ended on.
#[must_use]
pub fn callback_why(port: u64, remote: &str, fallback: CallbackFallback) -> String {
    match fallback {
        CallbackFallback::Busy => format!(
            "Port {port} is in use on this computer, so the page can't hand the sign-in back to {remote}."
        ),
        CallbackFallback::Unreachable => format!(
            "The page ends at localhost:{port} on {remote}, which this computer can't reach."
        ),
    }
}

impl Koko {
    /// Arms the page open for a login card the user just chose
    /// the browser (or a retry, or open-again) on. Any previous
    /// catch/fallback for the card is dropped: a new attempt
    /// re-catches from scratch.
    pub fn login_arm_page(&mut self, request: &ApprovalRequest) {
        let (machine_id, machine_name) =
            login_remote(&request.input, &self.requests.local_machine_ids).unwrap_or_default();
        self.requests.login = Some(LoginHandoffUi {
            approval_id: request.id.clone(),
            machine_id,
            machine_name,
            wants_page: true,
            ..Default::default()
        });
    }

    /// Offers the sign-in page once progress carries it: local
    /// logins (and pages without a loopback return) just link to
    /// the progress URL, while a remote loopback return first
    /// asks this daemon to catch it. Returns frames to send.
    pub fn login_maybe_handoff(&mut self) -> Vec<String> {
        let Some(state) = &self.requests.login else {
            return Vec::new();
        };
        if !state.wants_page || state.catching {
            return Vec::new();
        }
        let Some(progress) = self.requests.progress.get(&state.approval_id) else {
            return Vec::new();
        };
        let ready = progress.url.as_deref().is_some_and(|url| !url.is_empty())
            && progress.method.as_deref() != Some("terminal")
            && matches!(
                progress.phase,
                RequestPhase::Waiting | RequestPhase::PasteCode
            );
        if !ready {
            return Vec::new();
        }
        let remote_callback = !state.machine_id.is_empty() && callback_port(progress).is_some();
        let approval_id = state.approval_id.clone();
        let machine_id = state.machine_id.clone();
        if let Some(state) = &mut self.requests.login {
            state.wants_page = false;
        }
        if !remote_callback {
            self.announce();
            return Vec::new();
        }
        if !self.requests.login_handoff_feature || !self.link.is_live() {
            if let Some(state) = &mut self.requests.login {
                state.fallback = Some(CallbackFallback::Unreachable);
            }
            self.announce();
            return Vec::new();
        }
        if let Some(state) = &mut self.requests.login {
            state.catching = true;
        }
        // Generation-tagged: a newer login's catch
        // supersedes this one, whose late answer must not
        // link its URL (or paint its fallback) on the new
        // card. The method name stays bare.
        let tag = self.tagged_surface(LOGIN_HANDOFF_TAG);
        let frames = self
            .link
            .surface_call(
                &tag,
                LOGIN_HANDOFF_TAG,
                serde_json::json!({
                    "machine_id": machine_id,
                    "approval_id": approval_id,
                }),
            )
            .send;
        if frames.is_empty() {
            // The link dropped between the check and the call;
            // never leave the card waiting on a catch that was
            // not sent.
            if let Some(state) = &mut self.requests.login {
                state.catching = false;
                state.fallback = Some(CallbackFallback::Unreachable);
            }
        }
        self.announce();
        frames
    }

    /// Folds a `requests.login.handoff` result: the card links
    /// to the URL the local daemon answered with.
    pub fn login_on_handoff(&mut self, result: &serde_json::Value) {
        let Some(state) = &mut self.requests.login else {
            return;
        };
        if !state.catching {
            return;
        }
        state.catching = false;
        // A whitespace-only url is no url: untrimmed it
        // read as a ready link and suppressed the
        // paste-the-address fallback.
        state.url = result
            .get("url")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        state.fallback = if state.url.is_empty() {
            Some(CallbackFallback::Unreachable)
        } else {
            None
        };
        self.announce();
    }

    /// Folds a `requests.login.handoff` failure into the
    /// paste-the-address fallback.
    pub fn login_on_handoff_failed(&mut self, message: &str) {
        let Some(state) = &mut self.requests.login else {
            return;
        };
        if !state.catching {
            return;
        }
        state.catching = false;
        state.url.clear();
        state.fallback = Some(fallback_for_error(message));
        self.announce();
    }

    /// Callback-address draft.
    pub fn login_callback_draft(&mut self, text: String) {
        if let Some(state) = &mut self.requests.login {
            state.callback_text = text;
        }
        self.announce();
    }

    /// Sends the pasted callback address to the machine waiting
    /// for the sign-in (`requests.act` `callback`). The draft is
    /// kept when nothing could be sent, so it can be retried.
    pub fn login_submit_callback(&mut self, store: &Store) -> Vec<String> {
        let address = self
            .requests
            .login
            .as_ref()
            .map_or_else(String::new, |state| state.callback_text.trim().to_string());
        if address.is_empty() {
            return Vec::new();
        }
        let frames = self.requests_act(store, "callback", Some(address));
        if !frames.is_empty()
            && let Some(state) = &mut self.requests.login
        {
            state.callback_text.clear();
        }
        frames
    }
}
