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
    /// Create a thread (optionally with a first message).
    pub const CREATE: &str = "threads.create";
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
    /// Send a user message to an idle thread (rejected while running).
    pub const SEND: &str = "threads.send";
    /// Steer the running turn with a follow-up message.
    pub const STEER: &str = "threads.steer";
    /// Update thread fields (title, pin, permission mode).
    pub const UPDATE: &str = "threads.update";
    /// Read the next-message target + effective permission mode.
    pub const TARGET_GET: &str = "threads.target.get";
    /// Set the next-message target (provider/model/effort).
    pub const TARGET_SET: &str = "threads.target.set";
    /// Apply a pending permission-mode change.
    pub const PERMISSIONS_APPLY: &str = "threads.permissions.apply";
    /// Skip the rest of a worktree seeding step.
    pub const WORKSPACE_SKIP: &str = "threads.workspace_skip";
    /// Compact the thread's context (`/compact`).
    pub const COMPACT: &str = "threads.compact";
    /// Start a fresh provider session (`/clear`).
    pub const SESSION_CLEAR: &str = "threads.session.clear";
    /// Revert the working tree to before a turn.
    pub const REVERT: &str = "threads.revert";
    /// Answer async questions.
    pub const ANSWER: &str = "threads.answer";
}

/// Daemon-owned follow-up queue methods.
/// Approval methods.
pub mod approvals {
    /// Answer a pending approval/question.
    pub const RESPOND: &str = "approvals.respond";
    /// List unresolved approvals.
    pub const LIST: &str = "approvals.list";
}

/// Request-card methods.
pub mod requests {
    /// Live card progress (method + notification).
    pub const PROGRESS: &str = "requests.progress";
    /// Drive a card step (login/permission/deadline).
    pub const ACT: &str = "requests.act";
}

/// Queue methods.
pub mod queue {
    /// Enqueue a follow-up message.
    pub const ADD: &str = "queue.add";
    /// Replace a queued message.
    pub const UPDATE: &str = "queue.update";
    /// List queued messages (one thread, or all).
    pub const LIST: &str = "queue.list";
    /// Remove a queued message.
    pub const REMOVE: &str = "queue.remove";
}

/// Provider/account catalog methods.
pub mod providers {
    /// Provider availability + model catalogs.
    pub const LIST: &str = "providers.list";
    /// One account's provider status + catalog.
    pub const ACCOUNTS_CATALOG: &str = "providers.accounts.catalog";
    /// Configured accounts with sign-in state.
    pub const ACCOUNTS_LIST: &str = "providers.accounts.list";
}

/// Project file methods.
pub mod files {
    /// Fuzzy file search for @mentions.
    pub const SEARCH: &str = "files.search";
}

/// Skill methods.
pub mod skills {
    /// Skills a provider can invoke in a project.
    pub const LIST: &str = "skills.list";
}

/// Git methods.
pub mod git {
    /// Branch list for the draft checkout chip.
    pub const BRANCHES: &str = "git.branches";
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
    /// Worktree preparation progress during `threads.create`.
    pub const WORKSPACE_PROGRESS: &str = "threads.workspace_progress";
}
