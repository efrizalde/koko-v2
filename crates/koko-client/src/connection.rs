//! Connection state machine for one daemon link.
//!
//! Transport (WebSocket) is plugged in behind [`Transport`]; the state
//! machine owns connect/authenticate/reconnect transitions so they can be
//! tested without a socket.

use crate::backoff::Backoff;

/// Lifecycle of one daemon connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    /// Not connected; no attempt in flight.
    Disconnected,
    /// Socket connecting / handshake in progress.
    Connecting,
    /// Socket open, session authentication in progress.
    Authenticating,
    /// Authenticated; requests and events flow.
    Ready,
    /// Waiting out a reconnect backoff.
    Backoff {
        /// Delay before the next attempt.
        delay_ms: u64,
    },
    /// Pairing required before this client can authenticate.
    NeedsPairing,
}

/// Events that drive the connection state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionEvent {
    /// A connect attempt started.
    ConnectStarted,
    /// The socket opened.
    SocketOpened,
    /// Authentication succeeded.
    AuthSucceeded,
    /// Authentication was rejected for lack of pairing.
    AuthNeedsPairing,
    /// The socket closed or errored.
    SocketLost,
    /// The backoff timer elapsed.
    BackoffElapsed,
}

/// The state machine: pure transitions, side effects stay with the caller.
#[derive(Debug)]
pub struct Connection {
    state: ConnectionState,
    backoff: Backoff,
}

impl Default for Connection {
    fn default() -> Self {
        Self::new()
    }
}

impl Connection {
    /// A disconnected connection.
    pub fn new() -> Self {
        Self {
            state: ConnectionState::Disconnected,
            backoff: Backoff::new(),
        }
    }

    /// Current state.
    pub fn state(&self) -> &ConnectionState {
        &self.state
    }

    /// Applies an event and returns the new state.
    pub fn apply(&mut self, event: ConnectionEvent, rand_unit: f64) -> &ConnectionState {
        self.state = match (&self.state, event) {
            // A duplicate start must not demote a live or
            // in-flight connection: only a disconnected,
            // backing-off, or pairing-blocked link starts.
            (
                ConnectionState::Disconnected
                | ConnectionState::Backoff { .. }
                | ConnectionState::NeedsPairing,
                ConnectionEvent::ConnectStarted,
            ) => ConnectionState::Connecting,
            (ConnectionState::Connecting, ConnectionEvent::SocketOpened) => {
                ConnectionState::Authenticating
            }
            (ConnectionState::Authenticating, ConnectionEvent::AuthSucceeded) => {
                self.backoff.reset();
                ConnectionState::Ready
            }
            (ConnectionState::Authenticating, ConnectionEvent::AuthNeedsPairing) => {
                ConnectionState::NeedsPairing
            }
            // Only a live or connecting socket can be lost. A
            // stray close while disconnected, already backing
            // off, or terminally awaiting pairing must not
            // start (or escalate) a reconnect loop.
            (
                ConnectionState::Connecting
                | ConnectionState::Authenticating
                | ConnectionState::Ready,
                ConnectionEvent::SocketLost,
            ) => {
                let delay = self.backoff.next_delay(rand_unit);
                ConnectionState::Backoff {
                    delay_ms: u64::try_from(delay.as_millis()).unwrap_or(u64::MAX),
                }
            }
            (ConnectionState::Backoff { .. }, ConnectionEvent::BackoffElapsed) => {
                ConnectionState::Connecting
            }
            (state, _) => state.clone(),
        };
        &self.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path_reaches_ready_and_resets_backoff() {
        let mut c = Connection::new();
        c.apply(ConnectionEvent::ConnectStarted, 0.5);
        c.apply(ConnectionEvent::SocketOpened, 0.5);
        assert_eq!(
            *c.apply(ConnectionEvent::AuthSucceeded, 0.5),
            ConnectionState::Ready
        );
    }

    #[test]
    fn socket_loss_backs_off_then_reconnects() {
        let mut c = Connection::new();
        c.apply(ConnectionEvent::ConnectStarted, 0.5);
        let s = c.apply(ConnectionEvent::SocketLost, 1.0).clone();
        assert_eq!(s, ConnectionState::Backoff { delay_ms: 500 });
        assert_eq!(
            *c.apply(ConnectionEvent::BackoffElapsed, 0.5),
            ConnectionState::Connecting
        );
    }

    #[test]
    fn stray_events_do_not_move_the_machine() {
        let mut c = Connection::new();
        for event in [
            ConnectionEvent::SocketOpened,
            ConnectionEvent::AuthSucceeded,
            ConnectionEvent::AuthNeedsPairing,
            ConnectionEvent::BackoffElapsed,
        ] {
            assert_eq!(*c.apply(event, 1.0), ConnectionState::Disconnected);
        }
        c.apply(ConnectionEvent::ConnectStarted, 1.0);
        // Auth verdicts before the socket opens are ignored.
        assert_eq!(
            *c.apply(ConnectionEvent::AuthSucceeded, 1.0),
            ConnectionState::Connecting
        );
        assert_eq!(
            *c.apply(ConnectionEvent::BackoffElapsed, 1.0),
            ConnectionState::Connecting
        );
    }

    #[test]
    fn successive_losses_escalate_and_auth_resets() {
        let mut c = Connection::new();
        c.apply(ConnectionEvent::ConnectStarted, 1.0);
        assert_eq!(
            *c.apply(ConnectionEvent::SocketLost, 1.0),
            ConnectionState::Backoff { delay_ms: 500 }
        );
        c.apply(ConnectionEvent::BackoffElapsed, 1.0);
        assert_eq!(
            *c.apply(ConnectionEvent::SocketLost, 1.0),
            ConnectionState::Backoff { delay_ms: 1_000 }
        );
        // A fresh attempt can start straight out of backoff, and
        // a successful auth restarts the backoff sequence.
        c.apply(ConnectionEvent::ConnectStarted, 1.0);
        c.apply(ConnectionEvent::SocketOpened, 1.0);
        c.apply(ConnectionEvent::AuthSucceeded, 1.0);
        assert_eq!(
            *c.apply(ConnectionEvent::SocketLost, 1.0),
            ConnectionState::Backoff { delay_ms: 500 }
        );
    }

    #[test]
    fn pairing_rejection_is_terminal_until_paired() {
        let mut c = Connection::new();
        c.apply(ConnectionEvent::ConnectStarted, 0.5);
        c.apply(ConnectionEvent::SocketOpened, 0.5);
        assert_eq!(
            *c.apply(ConnectionEvent::AuthNeedsPairing, 0.5),
            ConnectionState::NeedsPairing
        );
        // Stray auth success does not pair the client; only a
        // fresh connect attempt (after pairing) moves it on.
        assert_eq!(
            *c.apply(ConnectionEvent::AuthSucceeded, 0.5),
            ConnectionState::NeedsPairing
        );
        assert_eq!(
            *c.apply(ConnectionEvent::ConnectStarted, 0.5),
            ConnectionState::Connecting
        );
    }

    #[test]
    fn socket_lost_is_sticky_without_a_live_socket() {
        // A stray close while disconnected must not start a
        // reconnect backoff nobody asked for.
        let mut c = Connection::new();
        assert_eq!(
            *c.apply(ConnectionEvent::SocketLost, 1.0),
            ConnectionState::Disconnected
        );
        // Pairing rejection is terminal: the daemon closing the
        // socket after rejecting must not turn it into a
        // reconnect loop.
        c.apply(ConnectionEvent::ConnectStarted, 1.0);
        c.apply(ConnectionEvent::SocketOpened, 1.0);
        c.apply(ConnectionEvent::AuthNeedsPairing, 1.0);
        assert_eq!(
            *c.apply(ConnectionEvent::SocketLost, 1.0),
            ConnectionState::NeedsPairing
        );
        // A duplicate close during backoff keeps the same delay
        // instead of escalating for one loss.
        c.apply(ConnectionEvent::ConnectStarted, 1.0);
        assert_eq!(
            *c.apply(ConnectionEvent::SocketLost, 1.0),
            ConnectionState::Backoff { delay_ms: 500 }
        );
        assert_eq!(
            *c.apply(ConnectionEvent::SocketLost, 1.0),
            ConnectionState::Backoff { delay_ms: 500 }
        );
    }

    #[test]
    fn out_of_phase_events_never_demote_a_live_connection() {
        let mut c = Connection::new();
        c.apply(ConnectionEvent::ConnectStarted, 0.5);
        // A pairing verdict before the socket opens is stale:
        // only Authenticating can be rejected for pairing.
        assert_eq!(
            *c.apply(ConnectionEvent::AuthNeedsPairing, 0.5),
            ConnectionState::Connecting
        );
        c.apply(ConnectionEvent::SocketOpened, 0.5);
        // A duplicate open while authenticating changes nothing.
        assert_eq!(
            *c.apply(ConnectionEvent::SocketOpened, 0.5),
            ConnectionState::Authenticating
        );
        c.apply(ConnectionEvent::AuthSucceeded, 0.5);
        // Once Ready, replayed handshake/backoff events from a
        // previous socket must not demote the live session.
        for event in [
            ConnectionEvent::SocketOpened,
            ConnectionEvent::AuthSucceeded,
            ConnectionEvent::AuthNeedsPairing,
            ConnectionEvent::BackoffElapsed,
        ] {
            assert_eq!(*c.apply(event, 0.5), ConnectionState::Ready);
        }
        // Default is a fresh disconnected machine.
        assert_eq!(
            *Connection::default().state(),
            ConnectionState::Disconnected
        );
    }

    #[test]
    fn broken_jitter_never_zeroes_or_panics_the_backoff() {
        // A NaN jitter source falls back to the full ceiling
        // instead of reconnecting immediately (or panicking).
        let mut c = Connection::new();
        c.apply(ConnectionEvent::ConnectStarted, f64::NAN);
        assert_eq!(
            *c.apply(ConnectionEvent::SocketLost, f64::NAN),
            ConnectionState::Backoff { delay_ms: 500 }
        );
        // Out-of-range units clamp to the ceiling/floor.
        c.apply(ConnectionEvent::BackoffElapsed, 1.0);
        assert_eq!(
            *c.apply(ConnectionEvent::SocketLost, 99.0),
            ConnectionState::Backoff { delay_ms: 1_000 }
        );
        c.apply(ConnectionEvent::BackoffElapsed, 1.0);
        assert_eq!(
            *c.apply(ConnectionEvent::SocketLost, -1.0),
            ConnectionState::Backoff { delay_ms: 0 }
        );
    }

    #[test]
    fn duplicate_connect_start_never_demotes_a_live_link() {
        // A replayed/duplicate start while connecting,
        // authenticating, or ready changes nothing; only a
        // disconnected, backing-off, or pairing-blocked
        // link actually starts.
        let mut c = Connection::new();
        c.apply(ConnectionEvent::ConnectStarted, 0.5);
        assert_eq!(
            *c.apply(ConnectionEvent::ConnectStarted, 0.5),
            ConnectionState::Connecting
        );
        c.apply(ConnectionEvent::SocketOpened, 0.5);
        assert_eq!(
            *c.apply(ConnectionEvent::ConnectStarted, 0.5),
            ConnectionState::Authenticating
        );
        c.apply(ConnectionEvent::AuthSucceeded, 0.5);
        assert_eq!(
            *c.apply(ConnectionEvent::ConnectStarted, 0.5),
            ConnectionState::Ready
        );
        // After a real loss, a start out of backoff works.
        c.apply(ConnectionEvent::SocketLost, 1.0);
        assert_eq!(
            *c.apply(ConnectionEvent::ConnectStarted, 0.5),
            ConnectionState::Connecting
        );
    }
}
