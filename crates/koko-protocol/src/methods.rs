//! Method names for the kokod RPC surface.
//!
//! The full registry is ported surface-by-surface as milestones need it;
//! M1 needs connection/session and read-only listing methods. Names are
//! the wire contract — they must match the daemon exactly.

/// Session / connection methods.
pub mod session {
    /// Authenticate a paired client session.
    pub const AUTHENTICATE: &str = "session.authenticate";
    /// Liveness probe.
    pub const PING: &str = "session.ping";
}

/// Machine (daemon host) methods.
pub mod machines {
    /// List machines known to the session.
    pub const LIST: &str = "machines.list";
}

/// Project methods.
pub mod projects {
    /// List projects on a machine.
    pub const LIST: &str = "projects.list";
}

/// Thread methods.
pub mod threads {
    /// List threads (sidebar, M2).
    pub const LIST: &str = "threads.list";
    /// Subscribe to thread events.
    pub const SUBSCRIBE: &str = "threads.subscribe";
}
