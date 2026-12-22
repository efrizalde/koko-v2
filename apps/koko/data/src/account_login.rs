//! Account sign-in modes and the cross-machine handoff gap.
//!
//! Reference behaviour (`providers.accounts.login.handoff`,
//! feature `accounts.login.handoff.v1`): signing an account in
//! on another machine starts the login on that machine's daemon
//! (`providers.accounts.login.start`, browser mode); progress
//! carries `handoff: { port, path }`, the loopback return the
//! harness waits for there. This computer's own daemon is then
//! asked to catch the redirect (`providers.accounts.login.
//! handoff` with `{ machine_id, login_id }`, kinds claude-code
//! and codex only, both daemons advertising the feature) and
//! answers `{ url, expires_at }` for the browser here;
//! `providers.accounts.login.handoff.cancel` (`{ login_id }`)
//! releases the catch. Any failure falls back to a code:
//! claude-code restarts in paste mode, codex in device-code
//! mode.
//!
//! That call cannot be wired in this client yet: it has a
//! single link, to the connected daemon, and no second client
//! for this computer's daemon, no per-machine account sign-in
//! entry point, and no per-machine feature list to gate on.
//! Calling the handoff on the connected (remote) daemon would
//! ask the wrong machine to catch its own redirect. What is
//! wired instead is the reference's no-handoff remote path:
//! when the connected daemon is not this computer's, sign-in
//! starts in the code mode above rather than browser mode
//! (whose loopback return this browser cannot reach), the
//! progress `handoff` port is folded, and a raw page URL whose
//! return is owed to another machine is never linked. The
//! daemon's feature advertisement is folded too, so the
//! Authorize step can land with a local-daemon link without
//! reworking this state.

/// Feature a daemon advertises when it can catch an account
/// sign-in redirect for another machine.
pub const ACCOUNTS_LOGIN_HANDOFF_FEATURE: &str = "accounts.login.handoff.v1";

/// Harnesses whose CLI waits for a loopback redirect, which
/// another machine's daemon can catch.
#[must_use]
pub fn account_login_handoff_kind(kind: &str) -> bool {
    matches!(kind, "claude-code" | "codex")
}

/// Whether the connected daemon runs on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaemonLocality {
    /// This computer's own daemon; its loopback is reachable.
    Local,
    /// Another machine's daemon; its loopback is not.
    Remote,
}

/// How an account sign-in starts. The client decides, because
/// the daemon cannot tell a tunnelled client from a local one:
/// on a remote daemon the browser cannot return to that
/// machine, so claude-code pastes a code and codex uses a
/// device code; other kinds keep the browser (their pages
/// poll). Locally everything starts in the browser.
#[must_use]
pub fn account_login_mode(kind: &str, locality: DaemonLocality) -> &'static str {
    if locality == DaemonLocality::Local {
        return "browser";
    }
    match kind {
        "claude-code" => "paste",
        "codex" => "device_code",
        _ => "browser",
    }
}

/// Why the add-account dialog withholds the sign-in page link:
/// the page returns to a loopback port on the connected
/// machine, which this computer's browser cannot reach, and
/// this client has no local-daemon link to catch it with.
#[must_use]
pub fn account_login_remote_note(port: u64, machine_name: &str) -> String {
    let machine_name = machine_name.trim();
    let machine = if machine_name.is_empty() || machine_name == "This computer" {
        "the other machine"
    } else {
        machine_name
    };
    format!(
        "The sign-in page ends at localhost:{port} on {machine}, which this computer can't reach. Paste the code instead."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_sign_in_starts_in_the_browser() {
        for kind in ["claude-code", "codex", "cursor", "antigravity"] {
            assert_eq!(
                account_login_mode(kind, DaemonLocality::Local),
                "browser",
                "{kind}"
            );
        }
    }

    #[test]
    fn remote_sign_in_falls_back_to_a_code() {
        assert_eq!(
            account_login_mode("claude-code", DaemonLocality::Remote),
            "paste"
        );
        assert_eq!(
            account_login_mode("codex", DaemonLocality::Remote),
            "device_code"
        );
        assert_eq!(
            account_login_mode("cursor", DaemonLocality::Remote),
            "browser"
        );
    }

    #[test]
    fn handoff_kinds_are_the_loopback_harnesses() {
        assert!(account_login_handoff_kind("claude-code"));
        assert!(account_login_handoff_kind("codex"));
        assert!(!account_login_handoff_kind("cursor"));
        assert!(!account_login_handoff_kind("antigravity"));
    }

    #[test]
    fn remote_note_names_the_machine_and_port() {
        let note = account_login_remote_note(4317, "desk");
        assert!(note.contains("localhost:4317"), "{note}");
        assert!(note.contains("desk"), "{note}");
        assert!(account_login_remote_note(4317, "").contains("the other machine"));
    }

    #[test]
    fn remote_note_blank_or_local_name_reads_as_other_machine() {
        for name in ["", "   ", "This computer", "  This computer  "] {
            let note = account_login_remote_note(9, name);
            assert!(note.contains("on the other machine"), "{name:?}: {note}");
            assert!(note.contains("localhost:9"), "{note}");
        }
        // A real name is trimmed, not padded into the sentence.
        let note = account_login_remote_note(9, "  desk  ");
        assert!(note.contains("on desk,"), "{note}");
    }

    #[test]
    fn handoff_kind_and_mode_are_exact_spellings() {
        for kind in ["Claude-Code", "claude_code", "codex ", " codex", ""] {
            assert!(!account_login_handoff_kind(kind), "{kind:?}");
            assert_eq!(
                account_login_mode(kind, DaemonLocality::Remote),
                "browser",
                "{kind:?}"
            );
        }
    }
}
