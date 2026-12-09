//! Method and notification names for the kokod RPC surface.
//!
//! Names are the wire contract — they must match the daemon exactly. The
//! full registry (372 methods) is ported surface-by-surface as milestones
//! need it; M1 carries the shell subset.

/// Daemon/session methods.
pub mod daemon {
    /// Post-connect probe: version, identity, scopes, features. Scope-free.
    pub const INFO: &str = "daemon.info";
}

/// Network/machine methods.
pub mod network {
    /// Machine list + self status.
    pub const STATUS: &str = "network.status";
}

/// Machine methods.
pub mod machines {
    /// Detail for this machine.
    pub const INFO: &str = "machines.info";
}

/// Project methods.
pub mod projects {
    /// List projects.
    pub const LIST: &str = "projects.list";
}

/// Thread methods.
pub mod threads {
    /// List threads with activity + `head_seq`.
    pub const LIST: &str = "threads.list";
    /// Thread snapshot with transcript projection.
    pub const GET: &str = "threads.get";
    /// Full-text thread search.
    pub const SEARCH: &str = "threads.search";
    /// Hydrate one omitted tool result.
    pub const TOOL_OUTPUT: &str = "threads.tool_output";
    /// Diff of one turn (edited-files card).
    pub const DIFF: &str = "threads.diff";
    /// Interrupt the running turn.
    pub const INTERRUPT: &str = "threads.interrupt";
    /// Send a user message (starts or steers a turn).
    pub const SEND: &str = "threads.send";
    /// Revert the working tree to before a turn.
    pub const REVERT: &str = "threads.revert";
}

/// Event subscription methods.
pub mod events {
    /// Subscribe (replay + live).
    pub const SUBSCRIBE: &str = "events.subscribe";
    /// Unsubscribe.
    pub const UNSUBSCRIBE: &str = "events.unsubscribe";
}

/// Server-initiated notification names.
pub mod notifications {
    /// One daemon event: `{subscription_id, event}`.
    pub const EVENT: &str = "event";
    /// Replay finished: `{subscription_id, head_seq}`.
    pub const EVENTS_READY: &str = "events.ready";
    /// Consumer fell behind; resubscribe from last applied seq.
    pub const EVENTS_LAGGED: &str = "events.lagged";
}
