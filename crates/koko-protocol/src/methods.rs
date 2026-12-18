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
}

/// Daemon-owned follow-up queue methods.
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

/// Project file methods (M7 dock: list/read/write/send).
pub mod files {
    /// Fuzzy file search for @mentions.
    pub const SEARCH: &str = "files.search";
    /// List one directory.
    pub const LIST: &str = "files.list";
    /// Read a text file (version/encoding aware).
    pub const READ: &str = "files.read";
    /// Replace a text file (expected-version guarded).
    pub const WRITE: &str = "files.write";
    /// Send a file/folder to another machine.
    pub const SEND: &str = "files.send";
}

/// Thread-workspace file methods.
pub mod thread_files {
    /// Read a linked file in the thread workspace.
    pub const READ: &str = "threads.files.read";
    /// Write a linked file in the thread workspace.
    pub const WRITE: &str = "threads.files.write";
}

/// Terminal methods (M7 dock).
pub mod terminals {
    /// Create a terminal.
    pub const CREATE: &str = "terminals.create";
    /// List terminals.
    pub const LIST: &str = "terminals.list";
    /// Send input bytes (base64).
    pub const INPUT: &str = "terminals.input";
    /// Resize.
    pub const RESIZE: &str = "terminals.resize";
    /// Close.
    pub const CLOSE: &str = "terminals.close";
    /// Subscribe to output (with scrollback replay).
    pub const SUBSCRIBE: &str = "terminals.subscribe";
    /// Unsubscribe from output.
    pub const UNSUBSCRIBE: &str = "terminals.unsubscribe";
    /// Vote on terminal visibility (polling pause).
    pub const VISIBILITY: &str = "terminals.visibility";
    /// Enable/disable activity reports on this connection.
    pub const ACTIVITY_SET: &str = "terminals.activity.set";
    /// Searchable command history.
    pub const HISTORY_LIST: &str = "terminals.history.list";
    /// Clear command history.
    pub const HISTORY_CLEAR: &str = "terminals.history.clear";
}

/// Preview methods (M7 dock).
pub mod previews {
    /// Open a preview target.
    pub const OPEN: &str = "previews.open";
    /// Open a loopback dev server.
    pub const SERVER_OPEN: &str = "previews.server.open";
    /// Close a preview ticket.
    pub const CLOSE: &str = "previews.close";
    /// Probe a preview URL.
    pub const PROBE: &str = "previews.probe";
    /// List detected dev servers.
    pub const SERVERS_LIST: &str = "previews.servers.list";
}

/// Port-forward methods (preview plumbing).
pub mod ports {
    /// Forward a remote port.
    pub const FORWARD: &str = "ports.forward";
    /// List forwards.
    pub const LIST: &str = "ports.list";
    /// Stop a forward.
    pub const STOP: &str = "ports.stop";
    /// Renew preview forward leases.
    pub const KEEP: &str = "ports.keep";
}

/// GitHub pull-request methods (M7 dock pulls).
pub mod github_pr {
    /// Create a pull request.
    pub const CREATE: &str = "github.pr.create";
    /// Create one PR per group member.
    pub const CREATE_GROUP: &str = "github.pr.create_group";
    /// List pull requests.
    pub const LIST: &str = "github.pr.list";
    /// Pull-request detail.
    pub const DETAIL: &str = "github.pr.detail";
    /// Paged files/comments/reviews/checks/timeline.
    pub const PAGE: &str = "github.pr.page";
    /// Act: comment/approve/merge/enqueue/...
    pub const ACTION: &str = "github.pr.action";
}

/// Skill methods.
pub mod skills {
    /// Skills a provider can invoke in a project.
    pub const LIST: &str = "skills.list";
}

/// Git methods (M7 dock changes).
pub mod git {
    /// Branch list for the draft checkout chip.
    pub const BRANCHES: &str = "git.branches";
    /// Status with per-file staged/unstaged state.
    pub const STATUS: &str = "git.status";
    /// Commit history with graph lanes.
    pub const LOG: &str = "git.log";
    /// Commit (message optional/generated).
    pub const COMMIT: &str = "git.commit";
    /// Generated commit-message draft.
    pub const COMMIT_DRAFT: &str = "git.commit_draft";
    /// Push (force needs explicit confirmation fields).
    pub const PUSH: &str = "git.push";
    /// Stage whole files.
    pub const STAGE: &str = "git.stage";
    /// Unstage whole files.
    pub const UNSTAGE: &str = "git.unstage";
    /// Discard whole files (client confirms first).
    pub const DISCARD: &str = "git.discard";
    /// Create a stash.
    pub const STASH_CREATE: &str = "git.stash_create";
    /// List stashes.
    pub const STASH_LIST: &str = "git.stash_list";
    /// Apply a stash (keeps the entry).
    pub const STASH_APPLY: &str = "git.stash_apply";
    /// Pop a stash (apply + drop when clean).
    pub const STASH_POP: &str = "git.stash_pop";
    /// Drop a stash without applying.
    pub const STASH_DROP: &str = "git.stash_drop";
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
    /// Terminal output bytes (base64).
    pub const TERMINAL_OUTPUT: &str = "terminal.output";
    /// Terminal program exited.
    pub const TERMINAL_EXITED: &str = "terminal.exited";
    /// Terminal finish/fail/output activity (no output text).
    pub const TERMINAL_ACTIVITY: &str = "terminal.activity";
    /// A preview was requested for a thread.
    pub const PREVIEW_OPEN_REQUESTED: &str = "previews.open_requested";
}
