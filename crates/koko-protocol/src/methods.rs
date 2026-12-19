//! Method and notification names for the kokod RPC surface.
//!
//! Names are the wire contract — they must match the daemon exactly. The
//! full registry (372 methods) is ported surface-by-surface as milestones
//! need it; M1 carries the shell subset.

/// Daemon/session methods.
/// Storage methods.
pub mod storage {
    /// Storage statistics.
    pub const STATS: &str = "storage.stats";
    /// Reclaim storage.
    pub const RECLAIM: &str = "storage.reclaim";
}

/// Daemon update methods.
pub mod daemon_update {
    /// Update status.
    pub const STATUS: &str = "daemon_update.status";
    /// Check for an update.
    pub const CHECK: &str = "daemon_update.check";
    /// Run the update.
    pub const RUN: &str = "daemon_update.run";
}

/// Daemon methods.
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
/// Settings methods.
pub mod settings {
    /// Read the settings document.
    pub const GET: &str = "settings.get";
    /// Write the settings document.
    pub const UPDATE: &str = "settings.update";
    /// Notification: the document changed.
    pub const CHANGED: &str = "settings.changed";
}

/// Coordinator methods.
pub mod coordinator {
    /// The project's Coordinator, if any.
    pub const GET: &str = "coordinator.get";
    /// Open (or create) the project's Coordinator.
    pub const OPEN: &str = "coordinator.open";
    /// Redo the setup interview.
    pub const SETUP: &str = "coordinator.setup";
    /// Rotate onto another harness.
    pub const SWITCH_HARNESS: &str = "coordinator.switch_harness";
    /// Rotate context now.
    pub const REFRESH_CONTEXT: &str = "coordinator.refresh_context";
    /// Replace the latest handoff text.
    pub const EDIT_HANDOFF: &str = "coordinator.edit_handoff";
}

/// Saved-session methods.
pub mod sessions {
    /// List saved provider sessions.
    pub const LIST: &str = "sessions.list";
    /// Import a saved session as a thread.
    pub const RESUME: &str = "sessions.resume";
}

/// Access/pairing methods.
pub mod access {
    /// Mint a pairing code.
    pub const PAIRING_CREATE: &str = "access.pairing.create";
    /// List paired-device tokens.
    pub const TOKENS_LIST: &str = "access.tokens.list";
    /// Revoke one token.
    pub const TOKENS_REVOKE: &str = "access.tokens.revoke";
    /// Revoke all tokens.
    pub const TOKENS_REVOKE_ALL: &str = "access.tokens.revoke_all";
}

/// ACP agent methods.
pub mod acp {
    /// List installed ACP agents.
    pub const AGENTS_LIST: &str = "acp.agents.list";
    /// Add a local ACP agent.
    pub const AGENTS_ADD_LOCAL: &str = "acp.agents.add_local";
    /// Update an ACP agent.
    pub const AGENTS_UPDATE: &str = "acp.agents.update";
    /// Remove an ACP agent.
    pub const AGENTS_REMOVE: &str = "acp.agents.remove";
    /// List registry agents.
    pub const REGISTRY_LIST: &str = "acp.registry.list";
    /// Install a registry agent.
    pub const AGENTS_INSTALL: &str = "acp.agents.install";
}

/// GitHub methods.
pub mod github {
    /// Create a pull request from a thread.
    pub const PR_CREATE: &str = "github.pr.create";
    /// Pull-request detail.
    pub const PR_DETAIL: &str = "github.pr.detail";
    /// Act on a pull request (merge).
    pub const PR_ACTION: &str = "github.pr.action";
    /// List pull requests.
    pub const PR_LIST: &str = "github.pr.list";
}

/// Background-task methods.
pub mod tasks {
    /// List tasks.
    pub const LIST: &str = "tasks.list";
    /// Stop a task.
    pub const STOP: &str = "tasks.stop";
    /// Send a task to the background.
    pub const BACKGROUND: &str = "tasks.background";
}

/// Usage methods.
pub mod usage {
    /// Usage summary.
    pub const SUMMARY: &str = "usage.summary";
    /// Account limits.
    pub const LIMITS: &str = "usage.limits";
    /// Limits-changed notification.
    pub const LIMITS_CHANGED: &str = "usage.limits.changed";
}

/// Space methods.
pub mod spaces {
    /// List spaces.
    pub const LIST: &str = "spaces.list";
    /// Create a space.
    pub const CREATE: &str = "spaces.create";
    /// Update a space.
    pub const UPDATE: &str = "spaces.update";
    /// Delete a space.
    pub const DELETE: &str = "spaces.delete";
    /// Reorder spaces.
    pub const REORDER: &str = "spaces.reorder";
}

/// Project methods.
pub mod projects {
    /// List projects.
    pub const LIST: &str = "projects.list";
    /// Add a project folder.
    pub const ADD: &str = "projects.add";
    /// Browse daemon folders.
    pub const BROWSE: &str = "projects.browse";
    /// Update a project.
    pub const UPDATE: &str = "projects.update";
    /// Remove a project.
    pub const REMOVE: &str = "projects.remove";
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
    /// Per-turn git checkpoints for the Changes panel.
    pub const CHECKPOINTS: &str = "threads.checkpoints";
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
    /// Archive a thread.
    pub const ARCHIVE: &str = "threads.archive";
    /// Unarchive a thread.
    pub const UNARCHIVE: &str = "threads.unarchive";
    /// Release the live agent session.
    pub const RELEASE: &str = "threads.release";
    /// Search the whole thread history.
    pub const FIND: &str = "threads.find";
    /// Mint a visual frame ticket.
    pub const VISUALS_FRAME: &str = "threads.visuals.frame";
    /// Read a visual's HTML source.
    pub const VISUALS_READ: &str = "threads.visuals.read";
    /// Mint an MCP-app frame ticket.
    pub const MCP_APPS_FRAME: &str = "threads.mcp_apps.frame";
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
    /// Create an account.
    pub const ACCOUNTS_CREATE: &str = "providers.accounts.create";
    /// Update an account.
    pub const ACCOUNTS_UPDATE: &str = "providers.accounts.update";
    /// Remove an account.
    pub const ACCOUNTS_REMOVE: &str = "providers.accounts.remove";
    /// Sign an account out.
    pub const ACCOUNTS_SIGN_OUT: &str = "providers.accounts.sign_out";
    /// Sign an account in (terminal).
    pub const ACCOUNTS_SIGN_IN: &str = "providers.accounts.sign_in";
    /// Account usage.
    pub const ACCOUNTS_USAGE: &str = "providers.accounts.usage";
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
    /// Output notification (legacy name; see `notifications::TERMINAL_OUTPUT`).
    pub const OUTPUT: &str = "terminals.output";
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    /// Every `pub const NAME: &str = "value";` in this registry.
    fn registry() -> Vec<(String, String)> {
        include_str!("methods.rs")
            .lines()
            .filter_map(|line| {
                let rest = line.trim().strip_prefix("pub const ")?;
                let (name, rest) = rest.split_once(": &str = \"")?;
                let value = rest.strip_suffix("\";")?;
                Some((name.to_string(), value.to_string()))
            })
            .collect()
    }

    #[test]
    fn registry_values_are_well_formed_wire_names() {
        let entries = registry();
        assert!(entries.len() >= 100, "registry shrank: {}", entries.len());
        for (name, value) in &entries {
            assert!(!value.is_empty(), "{name} is empty");
            for segment in value.split('.') {
                assert!(
                    !segment.is_empty()
                        && segment
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                    "{name} = {value:?} is not a dotted snake_case wire name"
                );
            }
        }
    }

    #[test]
    fn registry_values_are_unique_except_pr_aliases() {
        // The `github` and `github_pr` modules deliberately
        // alias the same four PR methods; any other duplicate
        // means two names would call the same daemon method by
        // accident.
        let entries = registry();
        let mut by_value: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (name, value) in &entries {
            by_value
                .entry(value.as_str())
                .or_default()
                .push(name.as_str());
        }
        let duplicates: Vec<&str> = by_value
            .iter()
            .filter(|(_, names)| names.len() > 1)
            .map(|(value, _)| *value)
            .collect();
        assert_eq!(
            duplicates,
            [
                "github.pr.action",
                "github.pr.create",
                "github.pr.detail",
                "github.pr.list"
            ]
        );
    }
}
