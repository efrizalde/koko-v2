//! Shell view state: what the M1 shell renders for each connection and
//! data condition. Mirrors the reference shell's state model:
//!
//! - Connecting: logo + spinner (spinner appears only after 400ms so fast
//!   connects never flash) + "Connecting to {env}".
//! - Welcome empty: first connection, no projects/threads, onboarding not
//!   finished — "Add a project to begin".
//! - Draft: post-onboarding steady state with no thread selected.
//! - Unavailable: first load failed — "This environment is unavailable."
//! - Connection banner: floating pill over the content card while
//!   reconnecting or after a failed reconnect.

use koko_client::connection::ConnectionState;

/// What the content area shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellPhase {
    /// First connect in flight.
    Connecting {
        /// Whether the 400ms spinner delay has elapsed.
        show_spinner: bool,
    },
    /// Connected, lists loaded, nothing to open, onboarding unfinished.
    WelcomeEmpty,
    /// Connected, no thread selected (steady-state empty).
    Draft,
    /// A thread is open.
    ThreadOpen {
        /// Selected thread id.
        thread_id: String,
    },
    /// First load failed or the environment went away.
    Unavailable,
}

/// The floating connection banner over the content card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Banner {
    /// No banner.
    Hidden,
    /// Reconnect in progress: spinner + "Reconnecting to {env}…".
    Reconnecting,
    /// Reconnect failed: red dot + human failure line + Reconnect button.
    Failed {
        /// Human-readable failure line (never raw transport text).
        message: String,
    },
}

/// Inputs the shell phase derivation needs.
#[derive(Debug, Clone, Default)]
pub struct ShellInputs {
    /// Whether the first projects/threads load completed.
    pub lists_loaded: bool,
    /// Project count from the last load.
    pub project_count: usize,
    /// Thread count from the last load.
    pub thread_count: usize,
    /// Currently selected thread, if any.
    pub selected_thread: Option<String>,
    /// Whether first-run onboarding finished.
    pub onboarding_finished: bool,
    /// Whether the first load ever succeeded.
    pub ever_connected: bool,
    /// Milliseconds since the current connect attempt started.
    pub connecting_for_ms: u64,
}

/// Spinner delay: fast connects must never flash a spinner.
pub const SPINNER_DELAY_MS: u64 = 400;

/// Derives the content phase from connection + shell inputs.
pub fn phase(connection: &ConnectionState, inputs: &ShellInputs) -> ShellPhase {
    // A blank selection names no thread: it must not open
    // a nameless thread phase or suppress welcome-empty.
    let selected = inputs
        .selected_thread
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    match connection {
        ConnectionState::Ready => {
            if let Some(id) = selected {
                ShellPhase::ThreadOpen {
                    thread_id: id.to_string(),
                }
            } else if inputs.lists_loaded
                && inputs.project_count == 0
                && inputs.thread_count == 0
                && !inputs.onboarding_finished
            {
                ShellPhase::WelcomeEmpty
            } else {
                ShellPhase::Draft
            }
        }
        ConnectionState::NeedsPairing => ShellPhase::Unavailable,
        ConnectionState::Disconnected
        | ConnectionState::Connecting
        | ConnectionState::Authenticating
        | ConnectionState::Backoff { .. } => {
            if inputs.ever_connected {
                // We had a session; keep showing the last content phase
                // under the banner rather than blanking the shell.
                match selected {
                    Some(id) => ShellPhase::ThreadOpen {
                        thread_id: id.to_string(),
                    },
                    None => ShellPhase::Draft,
                }
            } else if matches!(connection, ConnectionState::Backoff { .. }) {
                ShellPhase::Unavailable
            } else {
                ShellPhase::Connecting {
                    show_spinner: inputs.connecting_for_ms >= SPINNER_DELAY_MS,
                }
            }
        }
    }
}

/// Derives the connection banner. A recorded failure shows the Failed
/// pill even on first load (over the Unavailable phase, matching the
/// reference capture); the Reconnecting pill only appears once a
/// session existed.
pub fn banner(connection: &ConnectionState, inputs: &ShellInputs, failure: Option<&str>) -> Banner {
    if let Some(message) = failure {
        return Banner::Failed {
            // Padding around a failure line is not copy.
            message: message.trim().to_string(),
        };
    }
    if !inputs.ever_connected {
        return Banner::Hidden;
    }
    match connection {
        // Pairing owns the shell (Unavailable phase); a
        // "Reconnecting" pill over it would promise a retry
        // that cannot succeed until the user pairs.
        ConnectionState::Ready | ConnectionState::NeedsPairing => Banner::Hidden,
        _ => Banner::Reconnecting,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready_inputs() -> ShellInputs {
        ShellInputs {
            lists_loaded: true,
            project_count: 0,
            thread_count: 0,
            selected_thread: None,
            onboarding_finished: false,
            ever_connected: true,
            connecting_for_ms: 0,
        }
    }

    #[test]
    fn first_connect_empty_is_welcome() {
        assert_eq!(
            phase(&ConnectionState::Ready, &ready_inputs()),
            ShellPhase::WelcomeEmpty
        );
    }

    #[test]
    fn post_onboarding_empty_is_draft() {
        let mut i = ready_inputs();
        i.onboarding_finished = true;
        assert_eq!(phase(&ConnectionState::Ready, &i), ShellPhase::Draft);
    }

    #[test]
    fn spinner_waits_400ms() {
        let mut i = ready_inputs();
        i.ever_connected = false;
        i.connecting_for_ms = 399;
        assert_eq!(
            phase(&ConnectionState::Connecting, &i),
            ShellPhase::Connecting {
                show_spinner: false
            }
        );
        i.connecting_for_ms = 400;
        assert_eq!(
            phase(&ConnectionState::Connecting, &i),
            ShellPhase::Connecting { show_spinner: true }
        );
    }

    #[test]
    fn first_load_backoff_is_unavailable_without_banner() {
        let mut i = ready_inputs();
        i.ever_connected = false;
        let conn = ConnectionState::Backoff { delay_ms: 500 };
        assert_eq!(phase(&conn, &i), ShellPhase::Unavailable);
        assert_eq!(banner(&conn, &i, None), Banner::Hidden);
        // A recorded failure shows the Failed pill over Unavailable
        // (reference disconnected capture).
        assert_eq!(
            banner(&conn, &i, Some("Access was revoked. Pair it again.")),
            Banner::Failed {
                message: "Access was revoked. Pair it again.".to_string()
            }
        );
    }

    #[test]
    fn drop_after_session_keeps_content_and_shows_banner() {
        let mut i = ready_inputs();
        i.selected_thread = Some("t1".to_string());
        let conn = ConnectionState::Backoff { delay_ms: 500 };
        assert_eq!(
            phase(&conn, &i),
            ShellPhase::ThreadOpen {
                thread_id: "t1".to_string()
            }
        );
        assert_eq!(banner(&conn, &i, None), Banner::Reconnecting);
        assert_eq!(
            banner(&conn, &i, Some("The daemon stopped responding.")),
            Banner::Failed {
                message: "The daemon stopped responding.".to_string()
            }
        );
    }

    #[test]
    fn needs_pairing_is_unavailable_even_after_a_session() {
        let mut i = ready_inputs();
        i.selected_thread = Some("t1".to_string());
        assert_eq!(
            phase(&ConnectionState::NeedsPairing, &i),
            ShellPhase::Unavailable
        );
        i.ever_connected = false;
        assert_eq!(
            phase(&ConnectionState::NeedsPairing, &i),
            ShellPhase::Unavailable
        );
    }

    #[test]
    fn ready_selected_thread_and_unloaded_lists_skip_welcome() {
        // A selected thread wins over the welcome-empty conditions.
        let mut i = ready_inputs();
        i.selected_thread = Some("t9".to_string());
        assert_eq!(
            phase(&ConnectionState::Ready, &i),
            ShellPhase::ThreadOpen {
                thread_id: "t9".to_string()
            }
        );
        // Lists not loaded yet: never flash the welcome empty state.
        let mut i = ready_inputs();
        i.lists_loaded = false;
        assert_eq!(phase(&ConnectionState::Ready, &i), ShellPhase::Draft);
        // Any project or thread also skips welcome.
        let mut i = ready_inputs();
        i.thread_count = 1;
        assert_eq!(phase(&ConnectionState::Ready, &i), ShellPhase::Draft);
    }

    #[test]
    fn banner_failure_wins_and_ready_hides() {
        let i = ready_inputs();
        assert_eq!(banner(&ConnectionState::Ready, &i, None), Banner::Hidden);
        assert_eq!(
            banner(&ConnectionState::Ready, &i, Some("Pair it again.")),
            Banner::Failed {
                message: "Pair it again.".to_string()
            }
        );
        // Before any session, in-flight states show no banner.
        let mut fresh = ready_inputs();
        fresh.ever_connected = false;
        assert_eq!(
            banner(&ConnectionState::Connecting, &fresh, None),
            Banner::Hidden
        );
        assert_eq!(
            banner(&ConnectionState::Authenticating, &fresh, None),
            Banner::Hidden
        );
    }

    #[test]
    fn phase_precedence_selected_and_pairing() {
        // A selected thread beats the welcome-empty state.
        let mut i = ready_inputs();
        i.selected_thread = Some("t9".to_string());
        assert_eq!(
            phase(&ConnectionState::Ready, &i),
            ShellPhase::ThreadOpen {
                thread_id: "t9".to_string()
            }
        );
        // Lists not loaded yet: never welcome-empty on a guess.
        let mut i = ready_inputs();
        i.lists_loaded = false;
        assert_eq!(phase(&ConnectionState::Ready, &i), ShellPhase::Draft);
        // Any content at all also leaves welcome-empty.
        let mut i = ready_inputs();
        i.thread_count = 1;
        assert_eq!(phase(&ConnectionState::Ready, &i), ShellPhase::Draft);
        // NeedsPairing is unavailable even mid-session: the
        // pairing flow owns the shell.
        let mut i = ready_inputs();
        i.selected_thread = Some("t9".to_string());
        assert_eq!(
            phase(&ConnectionState::NeedsPairing, &i),
            ShellPhase::Unavailable
        );
    }

    #[test]
    fn reconnect_states_keep_content_only_after_a_session() {
        // Every in-flight state behaves the same: before any
        // session it is Connecting (spinner past the delay),
        // after one it keeps the last content under the
        // Reconnecting banner instead of blanking the shell.
        for conn in [
            ConnectionState::Disconnected,
            ConnectionState::Connecting,
            ConnectionState::Authenticating,
        ] {
            let mut fresh = ready_inputs();
            fresh.ever_connected = false;
            fresh.connecting_for_ms = u64::MAX;
            assert_eq!(
                phase(&conn, &fresh),
                ShellPhase::Connecting { show_spinner: true },
                "{conn:?}"
            );
            assert_eq!(banner(&conn, &fresh, None), Banner::Hidden);

            let mut i = ready_inputs();
            i.selected_thread = Some("t1".to_string());
            assert_eq!(
                phase(&conn, &i),
                ShellPhase::ThreadOpen {
                    thread_id: "t1".to_string()
                },
                "{conn:?}"
            );
            assert_eq!(banner(&conn, &i, None), Banner::Reconnecting);
            // No selection after a session: draft, never welcome,
            // even though the lists are empty and onboarding is
            // unfinished in these inputs.
            i.selected_thread = None;
            assert_eq!(phase(&conn, &i), ShellPhase::Draft, "{conn:?}");
        }
        // Welcome-empty needs both counts at zero: projects
        // alone (no threads yet) is already past welcome.
        let mut i = ready_inputs();
        i.project_count = 1;
        assert_eq!(phase(&ConnectionState::Ready, &i), ShellPhase::Draft);
        // An empty failure line is still a recorded failure:
        // it wins over the reconnecting pill.
        assert_eq!(
            banner(&ConnectionState::Connecting, &ready_inputs(), Some("")),
            Banner::Failed {
                message: String::new()
            }
        );
    }

    #[test]
    fn blank_selected_thread_opens_nothing() {
        // A blank selection is no selection: welcome-empty
        // still shows when ready, draft while reconnecting,
        // never a nameless ThreadOpen.
        for blank in ["", "   "] {
            let mut i = ready_inputs();
            i.selected_thread = Some(blank.to_string());
            assert_eq!(
                phase(&ConnectionState::Ready, &i),
                ShellPhase::WelcomeEmpty,
                "{blank:?}"
            );
            assert_eq!(
                phase(&ConnectionState::Backoff { delay_ms: 500 }, &i),
                ShellPhase::Draft,
                "{blank:?}"
            );
        }
        // Padding is not part of a real selection.
        let mut i = ready_inputs();
        i.selected_thread = Some(" t1 ".to_string());
        assert_eq!(
            phase(&ConnectionState::Ready, &i),
            ShellPhase::ThreadOpen {
                thread_id: "t1".to_string()
            }
        );
    }

    #[test]
    fn needs_pairing_shows_no_reconnecting_banner() {
        // Pairing owns the shell; a Reconnecting pill would
        // promise a retry that cannot succeed until paired.
        // A recorded failure still shows over it.
        let i = ready_inputs();
        assert_eq!(
            banner(&ConnectionState::NeedsPairing, &i, None),
            Banner::Hidden
        );
        assert_eq!(
            banner(&ConnectionState::NeedsPairing, &i, Some("Pair it again.")),
            Banner::Failed {
                message: "Pair it again.".to_string()
            }
        );
    }

    #[test]
    fn banner_failure_message_is_trimmed() {
        // Padding around a recorded failure line is not
        // copy the pill should render.
        assert_eq!(
            banner(
                &ConnectionState::Connecting,
                &ready_inputs(),
                Some("  Pair it again.\n")
            ),
            Banner::Failed {
                message: "Pair it again.".to_string()
            }
        );
    }
}
