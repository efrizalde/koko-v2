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

    #[test]
    fn connect_effect_only_on_entering_connecting() {
        let mut s = State::default();
        assert_eq!(s.theme, Theme::System);
        assert!(!s.sidebar_collapsed);
        // First attempt out of Disconnected asks the shell to
        // connect; a duplicate start while already connecting
        // must not spawn a second socket.
        let fx = reduce(
            &mut s,
            Intent::Connection(ConnectionEvent::ConnectStarted),
            0.5,
        );
        assert_eq!(fx, vec![Effect::ConnectDaemon]);
        let fx = reduce(
            &mut s,
            Intent::Connection(ConnectionEvent::ConnectStarted),
            0.5,
        );
        assert_eq!(fx, Vec::<Effect>::new());
        // Progress and loss transitions carry no effect; only
        // re-entering Connecting does.
        for event in [
            ConnectionEvent::SocketOpened,
            ConnectionEvent::AuthSucceeded,
            ConnectionEvent::SocketLost,
        ] {
            let fx = reduce(&mut s, Intent::Connection(event), 1.0);
            assert_eq!(fx, Vec::<Effect>::new());
        }
        assert!(matches!(
            s.connection.state(),
            ConnectionState::Backoff { .. }
        ));
    }

    #[test]
    fn theme_and_sidebar_intents_are_independent() {
        let mut s = State::default();
        // Re-picking the active theme still persists (the
        // shell may have lost the stored value).
        let fx = reduce(&mut s, Intent::SetTheme(Theme::System), 0.5);
        assert_eq!(fx, vec![Effect::PersistTheme(Theme::System)]);
        reduce(&mut s, Intent::ToggleSidebar, 0.5);
        reduce(&mut s, Intent::SetTheme(Theme::Light), 0.5);
        assert!(s.sidebar_collapsed, "theme change keeps layout");
        reduce(&mut s, Intent::ToggleSidebar, 0.5);
        assert!(!s.sidebar_collapsed);
        assert_eq!(s.theme, Theme::Light, "toggle keeps theme");
    }
}
