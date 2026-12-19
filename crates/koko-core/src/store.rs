//! The M1 store: connection + shell-level state.

use koko_client::connection::{Connection, ConnectionEvent, ConnectionState};

/// Everything the shell renders from, at M1 scope.
#[derive(Debug, Default)]
pub struct State {
    /// Daemon connection lifecycle.
    pub connection: Connection,
    /// Active theme.
    pub theme: Theme,
    /// Whether the sidebar is collapsed (shell layout state).
    pub sidebar_collapsed: bool,
}

/// Color theme selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    /// Follow the OS appearance.
    #[default]
    System,
    /// Light theme.
    Light,
    /// Dark theme.
    Dark,
}

/// Inputs to the store: user actions and daemon/client results alike.
#[derive(Debug, Clone)]
pub enum Intent {
    /// A connection lifecycle event arrived.
    Connection(ConnectionEvent),
    /// The user picked a theme.
    SetTheme(Theme),
    /// The user toggled the sidebar.
    ToggleSidebar,
}

/// Side effects the shell must perform on the store's behalf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// (Re)connect to the daemon.
    ConnectDaemon,
    /// Persist the theme choice.
    PersistTheme(Theme),
}

/// Reduces one intent into state, returning effects for the shell to run.
pub fn reduce(state: &mut State, intent: Intent, rand_unit: f64) -> Vec<Effect> {
    match intent {
        Intent::Connection(event) => {
            let before = state.connection.state().clone();
            let after = state.connection.apply(event, rand_unit).clone();
            if before != after && after == ConnectionState::Connecting {
                vec![Effect::ConnectDaemon]
            } else {
                vec![]
            }
        }
        Intent::SetTheme(theme) => {
            state.theme = theme;
            vec![Effect::PersistTheme(theme)]
        }
        Intent::ToggleSidebar => {
            state.sidebar_collapsed = !state.sidebar_collapsed;
            vec![]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_change_requests_persistence() {
        let mut s = State::default();
        let fx = reduce(&mut s, Intent::SetTheme(Theme::Dark), 0.5);
        assert_eq!(s.theme, Theme::Dark);
        assert_eq!(fx, vec![Effect::PersistTheme(Theme::Dark)]);
    }

    #[test]
    fn sidebar_toggles_without_effects() {
        let mut s = State::default();
        assert_eq!(
            reduce(&mut s, Intent::ToggleSidebar, 0.5),
            Vec::<Effect>::new()
        );
        assert!(s.sidebar_collapsed);
    }

    #[test]
    fn backoff_elapsed_requests_reconnect() {
        let mut s = State::default();
        // Only a connecting/live socket can be lost into backoff.
        reduce(
            &mut s,
            Intent::Connection(ConnectionEvent::ConnectStarted),
            1.0,
        );
        reduce(&mut s, Intent::Connection(ConnectionEvent::SocketLost), 1.0);
        let fx = reduce(
            &mut s,
            Intent::Connection(ConnectionEvent::BackoffElapsed),
            0.5,
        );
        assert_eq!(fx, vec![Effect::ConnectDaemon]);
    }
}
