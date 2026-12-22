//! Act-row and record-button double-press, plus shell
//! busy flags wedged by offline presses. The login
//! card's browser/retry/cancel rows ride `requests.act`,
//! which set no in-flight guard (unlike `respond`'s
//! sending flag): a second press started a twin
//! sign-in/retry/cancel, and the browser re-arm dropped
//! the live catch and callback draft on its way. The
//! transcript record buttons queue a correction and stay
//! on the record, so a second press queued it twice.
//! And the shell commit/PR/new-space/worktree arms set
//! their busy flag before the send, so an offline press
//! dropped unsent and wedged the button until a
//! reconnect cycle cleared it. Guards now hold only
//! while their own call is in flight (settled by its
//! answer, failure, progress, or disconnect), the record
//! queues once while its text sits in the queue, and an
//! offline shell press holds no busy flag.

use super::*;
use crate::shell_ui::{WorktreeInspection, WorktreeUi};
use koko_protocol::requests::{RequestPhase, RequestProgress};

fn live_koko() -> Koko {
    let mut koko = Koko::default();
    koko.link.on_open();
    for frame in [
        json!({"id": 1, "result": {
            "version": "0.1.6", "protocol_version": 1,
            "environment_id": "env-1", "hostname": "box", "os": "linux",
            "arch": "x86_64", "data_dir": "/tmp/k", "scopes": [],
            "started_at": "2026-12-09T00:00:00Z",
            "machine_id": "env-1", "features": []
        }}),
        json!({"id": 2, "result": {"projects": []}}),
        json!({"id": 3, "result": {"threads": [], "head_seq": 5}}),
        json!({"id": 4, "result": {
            "subscription_id": "s1", "head_seq": 5, "replay_ready": true
        }}),
        json!({"method": "events.ready", "params": {
            "subscription_id": "s1", "head_seq": 5
        }}),
    ] {
        koko.link.on_frame(&frame.to_string());
    }
    assert!(koko.link.is_live());
    koko.socket_open = true;
    koko.socket_resource = Some(1);
    koko
}

fn with_login_card(koko: &mut Koko) {
    let mut state = TranscriptState::new("t1");
    state
        .pending_approvals
        .push(koko_protocol::transcript::ApprovalRequest {
            id: "login-1".to_string(),
            thread_id: "t1".to_string(),
            tool_name: "koko_request_login".to_string(),
            input: json!({"cli": "gh", "service": "GitHub"}),
            ..Default::default()
        });
    koko.transcript = Some(state);
    koko.selected_id = Some("t1".to_string());
    koko.requests_sync();
}

fn count(frames: &[String], needle: &str) -> usize {
    frames.iter().filter(|frame| frame.contains(needle)).count()
}

fn staged_count(store: &Store, needle: &str) -> usize {
    store
        .staged_sockets()
        .iter()
        .filter_map(|(_, op)| match op {
            SocketOp::Text(frame) => Some(frame),
            _ => None,
        })
        .filter(|frame| frame.contains(needle))
        .count()
}

#[test]
fn login_browser_row_sends_once_until_it_settles() {
    let mut koko = live_koko();
    with_login_card(&mut koko);
    let store = Store::default();
    // Asking rows: browser, terminal, cancel.
    let first = koko.requests_choose(&store, 0);
    assert_eq!(count(&first, "requests.act"), 1, "{first:?}");
    assert!(first[0].contains("\"browser\""), "{first:?}");
    // A callback draft typed behind the first press must
    // survive a second: re-arming would drop it.
    koko.requests.login.as_mut().unwrap().callback_text = "localhost:4317/cb".to_string();
    assert!(
        koko.requests_choose(&store, 0).is_empty(),
        "second browser press starts no twin sign-in"
    );
    assert_eq!(
        koko.requests.login.as_ref().unwrap().callback_text,
        "localhost:4317/cb"
    );
    // A different row still goes through and takes the
    // guard slot; its own repeat is then blocked.
    let terminal = koko.requests_choose(&store, 1);
    assert_eq!(count(&terminal, "requests.act"), 1, "{terminal:?}");
    assert!(koko.requests_choose(&store, 1).is_empty());
    // The act's answer settles the guard.
    koko.requests_on_answered("login-1");
    assert!(koko.requests.act_pending_id.is_empty());
    assert_eq!(count(&koko.requests_choose(&store, 1), "requests.act"), 1);
}

#[test]
fn login_retry_and_cancel_rows_send_once_until_they_settle() {
    let mut koko = live_koko();
    with_login_card(&mut koko);
    let store = Store::default();
    let failed = |koko: &mut Koko| {
        koko.requests_on_progress(RequestProgress {
            approval_id: "login-1".to_string(),
            thread_id: "t1".to_string(),
            phase: RequestPhase::Failed,
            ..Default::default()
        });
    };
    failed(&mut koko);
    // Failed rows: retry, cancel.
    let first = koko.requests_choose(&store, 0);
    assert_eq!(count(&first, "requests.act"), 1, "{first:?}");
    assert!(first[0].contains("\"retry\""), "{first:?}");
    assert!(
        koko.requests_choose(&store, 0).is_empty(),
        "second retry press starts no twin attempt"
    );
    // Progress is the daemon reacting: it settles the
    // guard, so cancel can drive the stop.
    failed(&mut koko);
    let cancel = koko.requests_choose(&store, 1);
    assert_eq!(count(&cancel, "requests.act"), 1, "{cancel:?}");
    assert!(cancel[0].contains("\"cancel\""), "{cancel:?}");
    assert!(
        koko.requests_choose(&store, 1).is_empty(),
        "second cancel press re-drives no stop"
    );
    // Its failure re-enables the row for a retry.
    koko.requests_on_failed("login-1", "boom");
    assert_eq!(count(&koko.requests_choose(&store, 1), "requests.act"), 1);
}

#[test]
fn offline_login_act_holds_no_guard() {
    let mut koko = Koko::default();
    with_login_card(&mut koko);
    let store = Store::default();
    assert!(koko.requests_choose(&store, 0).is_empty());
    assert!(
        koko.requests.act_pending_id.is_empty(),
        "a dropped browser press must not wedge the row"
    );
}

#[test]
fn record_buttons_queue_once_while_queued() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    let store = Store::default();
    let first = koko.record_change_answer(&store, "Layout?", "List", "Grid");
    assert_eq!(count(&first, "queue.add"), 1, "{first:?}");
    assert!(
        koko.record_change_answer(&store, "Layout?", "List", "Grid")
            .is_empty(),
        "second press queues no twin correction"
    );
    assert_eq!(koko.composer.queue.items.len(), 1);
    // The reply button dedupes the same way; a different
    // answer is a different correction and queues.
    assert_eq!(
        count(
            &koko.record_reply_in_chat(&store, "Layout?", "Grid"),
            "queue.add"
        ),
        1
    );
    assert!(
        koko.record_reply_in_chat(&store, "Layout?", "Grid")
            .is_empty()
    );
    assert_eq!(
        count(
            &koko.record_reply_in_chat(&store, "Layout?", "Cards"),
            "queue.add"
        ),
        1
    );
    assert_eq!(koko.composer.queue.items.len(), 3);
    // Once the correction leaves the queue (sent or
    // removed), pressing again queues it afresh.
    koko.composer.queue.items.remove(0);
    assert_eq!(
        count(
            &koko.record_change_answer(&store, "Layout?", "List", "Grid"),
            "queue.add"
        ),
        1
    );
}

fn shell_ready(koko: &mut Koko) {
    koko.selected_id = Some("t1".to_string());
    koko.shell.changes.status = Some(koko_protocol::surfaces::GitStatus {
        is_git: true,
        dirty_files: 2,
        ..Default::default()
    });
    koko.shell.worktree = Some(WorktreeUi {
        thread_id: "t1".to_string(),
        inspection: Some(WorktreeInspection {
            exists: true,
            clean: true,
            merged: true,
            ..Default::default()
        }),
        error: String::new(),
        busy: false,
        force: false,
        delete_branch: false,
    });
}

#[test]
fn offline_shell_presses_hold_no_busy_guard() {
    let mut koko = Koko::default();
    shell_ready(&mut koko);
    assert!(koko.shell_changes_commit().is_empty());
    assert!(
        !koko.shell.changes.commit_busy,
        "a dropped commit must not wedge the button"
    );
    assert!(koko.shell_changes_pr().is_empty());
    assert!(!koko.shell.changes.pr_busy);
    // New-space create and rename alike.
    koko.shell_new_space_open("p1".to_string(), None);
    koko.shell.new_space.as_mut().unwrap().name = "Alpha".to_string();
    assert!(koko.shell_new_space_commit().is_empty());
    assert!(!koko.shell.new_space.as_ref().unwrap().sending);
    koko.shell_new_space_open(
        "p1".to_string(),
        Some(("s1".to_string(), "Beta".to_string())),
    );
    assert!(koko.shell_new_space_commit().is_empty());
    assert!(!koko.shell.new_space.as_ref().unwrap().sending);
    // Worktree remove.
    let mut store = Store::default();
    koko.shell_answer(&mut store, "worktreeRemove", &[])
        .unwrap()
        .unwrap();
    assert!(
        !koko.shell.worktree.as_ref().unwrap().busy,
        "a dropped remove must not wedge the dialog"
    );
    assert_eq!(staged_count(&store, "threads.worktree.remove"), 0);
}

#[test]
fn live_shell_presses_hold_their_busy_guard() {
    let mut koko = live_koko();
    shell_ready(&mut koko);
    let commit = koko.shell_changes_commit();
    assert_eq!(count(&commit, "git.commit"), 1, "{commit:?}");
    assert!(koko.shell.changes.commit_busy);
    assert!(koko.shell_changes_commit().is_empty());
    let pr = koko.shell_changes_pr();
    assert_eq!(count(&pr, "github.pr.create"), 1, "{pr:?}");
    assert!(koko.shell.changes.pr_busy);
    assert!(koko.shell_changes_pr().is_empty());
    koko.shell_new_space_open("p1".to_string(), None);
    koko.shell.new_space.as_mut().unwrap().name = "Alpha".to_string();
    assert_eq!(count(&koko.shell_new_space_commit(), "spaces.create"), 1);
    assert!(koko.shell.new_space.as_ref().unwrap().sending);
    assert!(koko.shell_new_space_commit().is_empty());
    let mut store = Store::default();
    for _ in 0..2 {
        koko.shell_answer(&mut store, "worktreeRemove", &[])
            .unwrap()
            .unwrap();
    }
    assert!(koko.shell.worktree.as_ref().unwrap().busy);
    assert_eq!(
        staged_count(&store, "threads.worktree.remove"),
        1,
        "second remove press sends no second remove"
    );
}
