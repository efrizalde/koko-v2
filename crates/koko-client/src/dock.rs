//! Typed dock pendings (M7): the dock half of the link's request
//! correlation, split out of `link.rs` so dock methods land in one
//! module instead of growing the session state machine.
//!
//! [`crate::link::Link::dock_call`] registers a [`DockPending`]; the
//! success response is decoded here into a [`DockResult`] and
//! delivered as `LinkEvent::Dock`, an RPC error or a malformed
//! payload as `LinkEvent::DockFailed` (inline dock error, never the
//! connection banner, never fatal). Methods whose daemon result is
//! `Empty` (terminal input/resize/close/subscribe, preview close,
//! PR action, ...) decode as [`DockResult::Ack`] carrying the raw
//! payload, as does `github.pr.page`, whose timeline/reviews payload
//! stays raw by design (see `koko_protocol::dock`).

use koko_protocol::dock as d;
use koko_protocol::methods::{files, git, github_pr, ports, previews, terminals, thread_files};
use serde_json::Value;

/// One in-flight dock call: the canonical method name plus an
/// opaque caller context echoed back with the result (editor path
/// for `files.write`, folder for `files.list`, ...). The link does
/// not interpret the context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockPending {
    /// Canonical wire method (from [`dock_method`]).
    pub method: &'static str,
    /// Caller context echoed in the resulting event.
    pub context: Option<String>,
}

impl DockPending {
    /// A pending for `method`, or `None` when it is not a dock
    /// method this client decodes (use a typed link call or
    /// `call_raw` for those).
    #[must_use]
    pub fn new(method: &str, context: Option<String>) -> Option<Self> {
        dock_method(method).map(|method| Self { method, context })
    }
}

/// The canonical `&'static str` for a dock method name, or `None`
/// for anything else. `git.branches` and `files.search` are
/// deliberately absent: they already have typed composer pendings
/// on the link, and one method must not have two result routes.
#[must_use]
pub fn dock_method(method: &str) -> Option<&'static str> {
    Some(match method {
        m if m == git::STATUS => git::STATUS,
        m if m == git::LOG => git::LOG,
        m if m == git::COMMIT => git::COMMIT,
        m if m == git::COMMIT_DRAFT => git::COMMIT_DRAFT,
        m if m == git::PUSH => git::PUSH,
        m if m == git::STAGE => git::STAGE,
        m if m == git::UNSTAGE => git::UNSTAGE,
        m if m == git::DISCARD => git::DISCARD,
        m if m == git::STASH_CREATE => git::STASH_CREATE,
        m if m == git::STASH_LIST => git::STASH_LIST,
        m if m == git::STASH_APPLY => git::STASH_APPLY,
        m if m == git::STASH_POP => git::STASH_POP,
        m if m == git::STASH_DROP => git::STASH_DROP,
        m if m == files::LIST => files::LIST,
        m if m == files::READ => files::READ,
        m if m == files::WRITE => files::WRITE,
        m if m == files::SEND => files::SEND,
        m if m == thread_files::READ => thread_files::READ,
        m if m == thread_files::WRITE => thread_files::WRITE,
        m if m == terminals::CREATE => terminals::CREATE,
        m if m == terminals::LIST => terminals::LIST,
        m if m == terminals::INPUT => terminals::INPUT,
        m if m == terminals::RESIZE => terminals::RESIZE,
        m if m == terminals::CLOSE => terminals::CLOSE,
        m if m == terminals::SUBSCRIBE => terminals::SUBSCRIBE,
        m if m == terminals::UNSUBSCRIBE => terminals::UNSUBSCRIBE,
        m if m == terminals::VISIBILITY => terminals::VISIBILITY,
        m if m == terminals::ACTIVITY_SET => terminals::ACTIVITY_SET,
        m if m == terminals::HISTORY_LIST => terminals::HISTORY_LIST,
        m if m == terminals::HISTORY_CLEAR => terminals::HISTORY_CLEAR,
        m if m == previews::OPEN => previews::OPEN,
        m if m == previews::SERVER_OPEN => previews::SERVER_OPEN,
        m if m == previews::CLOSE => previews::CLOSE,
        m if m == previews::PROBE => previews::PROBE,
        m if m == previews::SERVERS_LIST => previews::SERVERS_LIST,
        m if m == ports::FORWARD => ports::FORWARD,
        m if m == ports::LIST => ports::LIST,
        m if m == ports::STOP => ports::STOP,
        m if m == ports::KEEP => ports::KEEP,
        m if m == github_pr::CREATE => github_pr::CREATE,
        m if m == github_pr::CREATE_GROUP => github_pr::CREATE_GROUP,
        m if m == github_pr::LIST => github_pr::LIST,
        m if m == github_pr::DETAIL => github_pr::DETAIL,
        m if m == github_pr::PAGE => github_pr::PAGE,
        m if m == github_pr::ACTION => github_pr::ACTION,
        _ => return None,
    })
}

/// A decoded dock call result. One variant per daemon result type;
/// the method on the event says which call it answers (several
/// git verbs answer with a fresh [`DockResult::GitStatus`]).
#[derive(Debug, Clone, PartialEq)]
pub enum DockResult {
    /// `git.status`/`stage`/`unstage`/`discard`/`stash_create`/
    /// `stash_apply`/`stash_pop`/`stash_drop`.
    GitStatus(Box<d::GitStatus>),
    /// `git.log`.
    GitLog(Box<d::GitLogResult>),
    /// `git.commit`.
    GitCommit(Box<d::GitCommitResult>),
    /// `git.commit_draft`.
    GitCommitDraft(Box<d::GitCommitDraftResult>),
    /// `git.push`.
    GitPush(Box<d::GitPushResult>),
    /// `git.stash_list`.
    GitStashes(Box<d::GitStashListResult>),
    /// `files.list`.
    FilesList(Box<d::FilesListResult>),
    /// `files.read` / `threads.files.read`.
    FilesRead(Box<d::FilesReadResult>),
    /// `files.write` / `threads.files.write` (new version).
    FilesWrite(Box<d::FilesWriteResult>),
    /// `files.send`.
    FilesSend(Box<d::FilesSendResult>),
    /// `terminals.create`.
    TerminalCreated(Box<d::TerminalInfo>),
    /// `terminals.list`.
    Terminals(Box<d::TerminalsListResult>),
    /// `terminals.visibility`.
    TerminalVisibility(Box<d::TerminalsVisibilityResult>),
    /// `terminals.history.list`.
    History(Box<d::TerminalsHistoryListResult>),
    /// `terminals.history.clear`.
    HistoryCleared(Box<d::TerminalsHistoryClearResult>),
    /// `previews.open` / `previews.server.open`.
    PreviewOpened(Box<d::PreviewOpenResult>),
    /// `previews.probe`.
    PreviewProbe(Box<d::PreviewProbeResult>),
    /// `previews.servers.list`.
    PreviewServers(Box<d::PreviewServersListResult>),
    /// `ports.forward`.
    PortForward(Box<d::PortForward>),
    /// `ports.list` / `ports.stop`.
    Ports(Box<d::PortsListResult>),
    /// `ports.keep`.
    PortsKept(Box<d::PortsKeepResult>),
    /// `github.pr.create`.
    PrCreated(Box<d::PullRequest>),
    /// `github.pr.create_group`.
    PrCreateGroup(Box<d::PrCreateGroupResult>),
    /// `github.pr.list`.
    Pulls(Box<d::PrListResult>),
    /// `github.pr.detail`.
    PrDetail(Box<d::PrDetailResult>),
    /// Daemon `Empty` result, or a payload kept raw by design
    /// (`github.pr.page`): success is the signal, payload verbatim.
    Ack(Value),
}

/// Why a dock success payload could not be delivered typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockDecodeError {
    /// Method whose result failed to decode.
    pub method: &'static str,
    /// Decoder message (serde), for the inline dock error.
    pub message: String,
}

impl std::fmt::Display for DockDecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unexpected {} reply: {}", self.method, self.message)
    }
}

impl std::error::Error for DockDecodeError {}

fn decode<T: serde::de::DeserializeOwned>(
    method: &'static str,
    result: Value,
) -> Result<T, DockDecodeError> {
    serde_json::from_value(result).map_err(|e| DockDecodeError {
        method,
        message: e.to_string(),
    })
}

/// Decodes one dock success payload by method. Unknown methods are
/// an error here, not a silent drop: `dock_call` only registers
/// pendings for [`dock_method`] names, so reaching this with
/// anything else is a programming error the caller should see.
///
/// # Errors
/// [`DockDecodeError`] when the payload does not match the
/// method's result type, or the method is not a dock method.
pub fn decode_dock_result(
    method: &'static str,
    result: Value,
) -> Result<DockResult, DockDecodeError> {
    Ok(match method {
        git::STATUS
        | git::STAGE
        | git::UNSTAGE
        | git::DISCARD
        | git::STASH_CREATE
        | git::STASH_APPLY
        | git::STASH_POP
        | git::STASH_DROP => DockResult::GitStatus(Box::new(decode(method, result)?)),
        git::LOG => DockResult::GitLog(Box::new(decode(method, result)?)),
        git::COMMIT => DockResult::GitCommit(Box::new(decode(method, result)?)),
        git::COMMIT_DRAFT => DockResult::GitCommitDraft(Box::new(decode(method, result)?)),
        git::PUSH => DockResult::GitPush(Box::new(decode(method, result)?)),
        git::STASH_LIST => DockResult::GitStashes(Box::new(decode(method, result)?)),
        files::LIST => DockResult::FilesList(Box::new(decode(method, result)?)),
        files::READ | thread_files::READ => {
            DockResult::FilesRead(Box::new(decode(method, result)?))
        }
        files::WRITE | thread_files::WRITE => {
            DockResult::FilesWrite(Box::new(decode(method, result)?))
        }
        files::SEND => DockResult::FilesSend(Box::new(decode(method, result)?)),
        terminals::CREATE => DockResult::TerminalCreated(Box::new(decode(method, result)?)),
        terminals::LIST => DockResult::Terminals(Box::new(decode(method, result)?)),
        terminals::VISIBILITY => DockResult::TerminalVisibility(Box::new(decode(method, result)?)),
        terminals::HISTORY_LIST => DockResult::History(Box::new(decode(method, result)?)),
        terminals::HISTORY_CLEAR => DockResult::HistoryCleared(Box::new(decode(method, result)?)),
        previews::OPEN | previews::SERVER_OPEN => {
            DockResult::PreviewOpened(Box::new(decode(method, result)?))
        }
        previews::PROBE => DockResult::PreviewProbe(Box::new(decode(method, result)?)),
        previews::SERVERS_LIST => DockResult::PreviewServers(Box::new(decode(method, result)?)),
        ports::FORWARD => DockResult::PortForward(Box::new(decode(method, result)?)),
        ports::LIST | ports::STOP => DockResult::Ports(Box::new(decode(method, result)?)),
        ports::KEEP => DockResult::PortsKept(Box::new(decode(method, result)?)),
        github_pr::CREATE => DockResult::PrCreated(Box::new(decode(method, result)?)),
        github_pr::CREATE_GROUP => DockResult::PrCreateGroup(Box::new(decode(method, result)?)),
        github_pr::LIST => DockResult::Pulls(Box::new(decode(method, result)?)),
        github_pr::DETAIL => DockResult::PrDetail(Box::new(decode(method, result)?)),
        // Daemon `Empty` results and the raw PR page payload.
        terminals::INPUT
        | terminals::RESIZE
        | terminals::CLOSE
        | terminals::SUBSCRIBE
        | terminals::UNSUBSCRIBE
        | terminals::ACTIVITY_SET
        | previews::CLOSE
        | github_pr::PAGE
        | github_pr::ACTION => DockResult::Ack(result),
        _ => {
            return Err(DockDecodeError {
                method,
                message: "not a dock method".to_string(),
            });
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dock_methods_are_canonical_and_scoped() {
        assert_eq!(dock_method("git.status"), Some(git::STATUS));
        assert_eq!(dock_method("github.pr.action"), Some(github_pr::ACTION));
        // Typed composer pendings keep their own routes.
        assert_eq!(dock_method("git.branches"), None);
        assert_eq!(dock_method("files.search"), None);
        assert_eq!(dock_method("threads.archive"), None);
        assert!(DockPending::new("threads.archive", None).is_none());
        let p = DockPending::new("files.write", Some("a.txt".into())).unwrap();
        assert_eq!(p.method, files::WRITE);
        assert_eq!(p.context.as_deref(), Some("a.txt"));
    }

    #[test]
    fn every_dock_method_decodes_its_result_type() {
        let status = json!({"is_git": true, "branch": "feat/x", "dirty_files": 1});
        for m in [
            git::STATUS,
            git::STAGE,
            git::UNSTAGE,
            git::DISCARD,
            git::STASH_CREATE,
            git::STASH_APPLY,
            git::STASH_POP,
            git::STASH_DROP,
        ] {
            assert!(matches!(
                decode_dock_result(m, status.clone()).unwrap(),
                DockResult::GitStatus(s) if s.branch.as_deref() == Some("feat/x")
            ));
        }
        assert!(matches!(
            decode_dock_result(git::COMMIT, json!({"commit": "abc", "ahead": 1})).unwrap(),
            DockResult::GitCommit(c) if c.commit == "abc"
        ));
        assert!(matches!(
            decode_dock_result(files::WRITE, json!({"version": "v2", "size": 3})).unwrap(),
            DockResult::FilesWrite(w) if w.version == "v2"
        ));
        assert!(matches!(
            decode_dock_result(thread_files::READ, json!({"content": "hi"})).unwrap(),
            DockResult::FilesRead(r) if r.content == "hi"
        ));
        assert!(matches!(
            decode_dock_result(terminals::CREATE, json!({"id": "term-1"})).unwrap(),
            DockResult::TerminalCreated(t) if t.id == "term-1"
        ));
        assert!(matches!(
            decode_dock_result(github_pr::LIST, json!({"pull_requests": [{"number": 7}]})).unwrap(),
            DockResult::Pulls(p) if p.pull_requests[0].number == 7
        ));
        // Empty-result verbs and the raw PR page are acks, payload kept.
        for m in [
            terminals::INPUT,
            previews::CLOSE,
            github_pr::ACTION,
            github_pr::PAGE,
        ] {
            assert_eq!(
                decode_dock_result(m, json!({"ok": true})).unwrap(),
                DockResult::Ack(json!({"ok": true}))
            );
        }
    }

    #[test]
    fn malformed_payload_is_an_error_not_a_drop() {
        let err = decode_dock_result(git::STATUS, json!({"is_git": "nope"})).unwrap_err();
        assert_eq!(err.method, git::STATUS);
        assert!(err.to_string().contains("git.status"));
        assert!(decode_dock_result("threads.archive", json!({})).is_err());
    }

    #[test]
    fn decode_unknown_method_is_an_error_naming_it() {
        let err = decode_dock_result("threads.archive", json!({})).unwrap_err();
        assert_eq!(err.method, "threads.archive");
        assert_eq!(
            err.to_string(),
            "unexpected threads.archive reply: not a dock method"
        );
        // A near-miss spelling is not silently canonicalized.
        assert!(decode_dock_result("git.status ", json!({})).is_err());
        assert!(dock_method("git.status ").is_none());
        assert!(dock_method("GIT.STATUS").is_none());
    }

    #[test]
    fn ack_methods_pass_payload_through_verbatim() {
        // Empty-result and raw-page methods keep the payload
        // as-is, including fields this client does not model.
        let payload = json!({"future": [1, 2], "ok": true});
        for method in [
            terminals::INPUT,
            terminals::CLOSE,
            previews::CLOSE,
            github_pr::PAGE,
            github_pr::ACTION,
        ] {
            match decode_dock_result(method, payload.clone()).unwrap() {
                DockResult::Ack(value) => assert_eq!(value, payload),
                other => panic!("{method} decoded as {other:?}"),
            }
        }
    }

    type DockCase = (&'static str, Value, fn(&DockResult) -> bool);

    fn check_dock_cases(cases: &[DockCase]) {
        for (method, payload, check) in cases {
            assert_eq!(dock_method(method), Some(*method), "{method}");
            let result = decode_dock_result(method, payload.clone())
                .unwrap_or_else(|e| panic!("{method}: {e}"));
            assert!(check(&result), "{method} routed to {result:?}");
        }
    }

    #[test]
    fn remaining_dock_methods_route_to_their_result_types() {
        // Every canonical method must decode through its own
        // arm; a copy-paste slip routing e.g. git.push into
        // GitStatus would silently swallow the real payload.
        check_dock_cases(&[
            (
                git::LOG,
                json!({"has_more": true}),
                |r| matches!(r, DockResult::GitLog(l) if l.has_more),
            ),
            (
                git::COMMIT_DRAFT,
                json!({"message": "draft"}),
                |r| matches!(r, DockResult::GitCommitDraft(d) if d.message == "draft"),
            ),
            (
                git::PUSH,
                json!({"branch": "main", "forced": true}),
                |r| matches!(r, DockResult::GitPush(p) if p.forced),
            ),
            (
                git::STASH_LIST,
                json!({"stashes": [{"index": 1, "message": "wip"}]}),
                |r| matches!(r, DockResult::GitStashes(s) if s.stashes[0].index == 1),
            ),
            (files::LIST, json!({"entries": []}), |r| {
                matches!(r, DockResult::FilesList(_))
            }),
            (
                files::READ,
                json!({"content": "hi", "binary": true}),
                |r| matches!(r, DockResult::FilesRead(f) if f.binary),
            ),
            (
                files::SEND,
                json!({"files": 2, "bytes": 10}),
                |r| matches!(r, DockResult::FilesSend(f) if f.files == 2),
            ),
            (
                terminals::LIST,
                json!({"terminals": [{"id": "t1"}]}),
                |r| matches!(r, DockResult::Terminals(t) if t.terminals[0].id == "t1"),
            ),
            (
                terminals::VISIBILITY,
                json!({"paused": true}),
                |r| matches!(r, DockResult::TerminalVisibility(v) if v.paused),
            ),
            (terminals::HISTORY_LIST, json!({}), |r| {
                matches!(r, DockResult::History(_))
            }),
            (terminals::HISTORY_CLEAR, json!({}), |r| {
                matches!(r, DockResult::HistoryCleared(_))
            }),
        ]);
    }

    #[test]
    fn preview_port_and_pr_methods_route_to_their_result_types() {
        check_dock_cases(&[
            (
                previews::OPEN,
                json!({"ticket": "tk"}),
                |r| matches!(r, DockResult::PreviewOpened(p) if p.ticket.as_deref() == Some("tk")),
            ),
            (
                previews::SERVER_OPEN,
                json!({"path": "/x"}),
                |r| matches!(r, DockResult::PreviewOpened(p) if p.path.as_deref() == Some("/x")),
            ),
            (
                previews::PROBE,
                json!({"reachable": true, "status": 200}),
                |r| matches!(r, DockResult::PreviewProbe(p) if p.status == Some(200)),
            ),
            (previews::SERVERS_LIST, json!({"servers": []}), |r| {
                matches!(r, DockResult::PreviewServers(_))
            }),
            (
                ports::FORWARD,
                json!({"id": "f1", "remote_port": 3000}),
                |r| matches!(r, DockResult::PortForward(f) if f.remote_port == 3000),
            ),
            (ports::LIST, json!({"forwards": []}), |r| {
                matches!(r, DockResult::Ports(_))
            }),
            (ports::STOP, json!({"forwards": []}), |r| {
                matches!(r, DockResult::Ports(_))
            }),
            (
                ports::KEEP,
                json!({"kept": ["f1"]}),
                |r| matches!(r, DockResult::PortsKept(k) if k.kept == ["f1"]),
            ),
            (
                github_pr::CREATE,
                json!({"number": 3}),
                |r| matches!(r, DockResult::PrCreated(p) if p.number == 3),
            ),
            (
                github_pr::CREATE_GROUP,
                json!({"skipped": [1]}),
                |r| matches!(r, DockResult::PrCreateGroup(g) if g.skipped.len() == 1),
            ),
            (
                github_pr::DETAIL,
                json!({"pull_request": {"number": 3}, "body": "text"}),
                |r| matches!(r, DockResult::PrDetail(d) if d.body == "text"),
            ),
        ]);
    }

    #[test]
    fn ack_methods_accept_any_payload_shape_verbatim() {
        // Daemon `Empty` results arrive as null, an empty
        // object, or a future shape; none may fail decoding,
        // because success itself is the signal.
        for method in [
            terminals::INPUT,
            terminals::RESIZE,
            terminals::CLOSE,
            terminals::SUBSCRIBE,
            terminals::UNSUBSCRIBE,
            terminals::ACTIVITY_SET,
            previews::CLOSE,
            github_pr::PAGE,
            github_pr::ACTION,
        ] {
            assert_eq!(dock_method(method), Some(method), "{method}");
            for payload in [Value::Null, json!([]), json!("ok"), json!(0)] {
                assert_eq!(
                    decode_dock_result(method, payload.clone()).unwrap(),
                    DockResult::Ack(payload),
                    "{method}"
                );
            }
        }
    }

    #[test]
    fn typed_dock_method_rejects_null_payload() {
        // A typed result arriving as null is a malformed reply
        // naming the method, never an Ack-shaped success.
        for method in [git::STATUS, files::READ, terminals::CREATE, github_pr::LIST] {
            let err = decode_dock_result(method, Value::Null).unwrap_err();
            assert_eq!(err.method, method);
        }
    }

    #[test]
    fn dock_pending_preserves_empty_context() {
        // An empty-string context is still the caller's
        // context (an editor path that happens to be blank
        // must echo back blank, not vanish into None).
        let pending = DockPending::new("files.list", Some(String::new())).unwrap();
        assert_eq!(pending.context.as_deref(), Some(""));
        assert_eq!(pending.method, files::LIST);
        // Notification names are not dock calls.
        assert!(DockPending::new("terminal.output", None).is_none());
        assert!(DockPending::new("previews.open_requested", None).is_none());
    }

    #[test]
    fn typed_dock_payload_wrong_shape_names_the_method() {
        // A malformed typed payload is an inline dock error
        // naming the method, never an Ack or a panic.
        for (method, payload) in [
            (git::LOG, json!({"commits": [{"lane": -1}]})),
            (files::SEND, json!({"files": "two"})),
            (ports::FORWARD, json!({"remote_port": 70_000})),
            (github_pr::DETAIL, json!({"pull_request": {"number": "3"}})),
        ] {
            let err = decode_dock_result(method, payload).unwrap_err();
            assert_eq!(err.method, method);
            assert!(err.to_string().contains(method), "{err}");
        }
    }
}
