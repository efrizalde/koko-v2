//! Dead-answer folds: the sidebar archive button sent a
//! raw call whose success folded nowhere and whose failure
//! escalated to the global connection failure; a confirmed
//! PR merge and a child worktree removal folded untagged
//! (merge silently, removal upserting any summary); the
//! optimistic project-remove / task-stop / terminal-close
//! failures resynced nothing; and the terminal-exit and
//! revert answers were dropped entirely.

use super::*;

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

fn thread(id: &str, title: &str) -> ThreadSummary {
    serde_json::from_value(json!({"id": id, "title": title, "project_id": "p1"})).unwrap()
}

#[test]
fn merge_pr_answer_toasts_once_and_drops_cached_detail() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    // The confirm sends the merge call.
    koko.shell.confirm = Some(shell_ui::Confirm::MergePr {
        project_id: "p1".to_string(),
        number: 7,
    });
    let frames = koko.shell_confirm_accept();
    assert_eq!(frames.len(), 1);
    assert!(frames[0].contains("github.pr.action"), "{frames:?}");
    // A double-confirm supersedes the first ask: its answer
    // toasts nothing and keeps the cached detail; the
    // current answer toasts once and drops only #7's cache.
    let stale = koko.tagged_surface("github.pr.action:7");
    let current = koko.tagged_surface("github.pr.action:7");
    let other = koko.tagged_surface("github.pr.action:8");
    for number in [7, 8] {
        koko.pr_details.insert(
            ("p1".to_string(), number),
            koko_protocol::surfaces::PullRequestDetail {
                number,
                state: "open".to_string(),
                ..Default::default()
            },
        );
        koko.pr_requested.insert(("p1".to_string(), number));
    }
    koko.shell_on_surface(&store, &stale, &json!({}));
    assert!(koko.shell.toasts.is_empty());
    assert!(koko.pr_details.contains_key(&("p1".to_string(), 7)));
    koko.shell_on_surface(&store, &current, &json!({}));
    assert_eq!(koko.shell.toasts.len(), 1);
    assert_eq!(koko.shell.toasts[0].title, "Pull request merged");
    assert!(!koko.pr_details.contains_key(&("p1".to_string(), 7)));
    assert!(!koko.pr_requested.contains(&("p1".to_string(), 7)));
    assert!(koko.pr_details.contains_key(&("p1".to_string(), 8)));
    // A stale failure paints no error; the other PR's
    // failure does.
    koko.shell_on_surface_failed(&stale, "boom");
    assert!(koko.shell.changes.status_error.is_empty());
    koko.shell_on_surface_failed(&other, "not mergeable");
    assert_eq!(
        koko.shell.changes.status_error,
        "Unable to merge pull request: not mergeable"
    );
}

#[test]
fn worktree_remove_answer_must_be_current_and_name_the_child() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.threads = vec![thread("c1", "Child one"), thread("c2", "Child two")];
    let stale = koko.tagged_surface("delegations.worktree_remove:c1");
    let current = koko.tagged_surface("delegations.worktree_remove:c1");
    // Superseded answer: no upsert over the newer state.
    koko.shell_on_surface(
        &store,
        &stale,
        &json!({"id": "c1", "title": "Stale", "project_id": "p1"}),
    );
    assert_eq!(koko.threads[0].title, "Child one");
    // An answer naming a different child paints nothing.
    koko.shell_on_surface(
        &store,
        &current,
        &json!({"id": "c2", "title": "Hijack", "project_id": "p1"}),
    );
    assert_eq!(koko.threads[1].title, "Child two");
    // The current, matching answer still folds.
    koko.shell_on_surface(
        &store,
        &current,
        &json!({"id": "c1", "title": "Child one (no worktree)", "project_id": "p1"}),
    );
    assert!(
        koko.threads
            .iter()
            .any(|t| t.id == "c1" && t.title == "Child one (no worktree)")
    );
    // Failure surfaces instead of vanishing; a stale one
    // paints nothing.
    koko.shell_on_surface_failed(&stale, "boom");
    assert!(koko.shell.changes.status_error.is_empty());
    koko.shell_on_surface_failed(&current, "worktree is dirty");
    assert_eq!(
        koko.shell.changes.status_error,
        "Unable to remove worktree: worktree is dirty"
    );
}

#[test]
fn optimistic_mutation_failures_resync_from_the_daemon() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    // Project remove failed after the row was dropped
    // locally: refetch the project list.
    let frames = koko.shell_on_surface_failed("projects.remove", "boom");
    assert!(
        frames.iter().any(|frame| frame.contains("projects.list")),
        "{frames:?}"
    );
    // Task stop failed: refetch the task list.
    let frames = koko.shell_on_surface_failed("tasks.stop", "boom");
    assert!(
        frames.iter().any(|frame| frame.contains("tasks.list")),
        "{frames:?}"
    );
    assert!(koko.shell.tasks_loading);
    // Terminal close failed after the tab was dropped
    // locally: re-list so the live terminal re-registers.
    let frames = koko.shell_on_surface_failed("terminals.close", "boom");
    assert!(
        frames.iter().any(|frame| frame.contains("terminals.list")),
        "{frames:?}"
    );
}

#[test]
fn terminal_exited_marks_the_terminal_not_running() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.shell.terminals = vec![shell_ui::TerminalUi {
        id: "term1".to_string(),
        thread_id: "t1".to_string(),
        title: "Terminal".to_string(),
        lines: Vec::new(),
        partial: String::new(),
        running: true,
        input: String::new(),
    }];
    // An exit naming no known terminal changes nothing.
    koko.fold(
        &mut store,
        vec![LinkEvent::TerminalExited(Box::new(
            koko_protocol::dock::TerminalExitedNotification {
                terminal_id: "ghost".to_string(),
                exit_code: Some(0),
            },
        ))],
    );
    assert!(koko.shell.terminals[0].running);
    // A padded id is the canonical terminal.
    koko.fold(
        &mut store,
        vec![LinkEvent::TerminalExited(Box::new(
            koko_protocol::dock::TerminalExitedNotification {
                terminal_id: " term1 ".to_string(),
                exit_code: Some(1),
            },
        ))],
    );
    assert!(!koko.shell.terminals[0].running);
    assert_eq!(koko.shell.terminals.len(), 1, "scrollback tab stays");
}

#[test]
fn revert_answers_refresh_changes_and_toast_failure() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.selected_id = Some("t1".to_string());
    koko.shell.dock.open = true;
    koko.shell.dock.active_panel = shell_ui::ShellPanel::Changes;
    // Another thread's revert refreshes nothing here.
    let frames = koko.fold(
        &mut store,
        vec![LinkEvent::Reverted {
            thread_id: "t2".to_string(),
            turn_id: "turn1".to_string(),
            result: Box::default(),
        }],
    );
    assert!(frames.is_empty(), "{frames:?}");
    // The open thread's revert re-reads git status.
    let frames = koko.fold(
        &mut store,
        vec![LinkEvent::Reverted {
            thread_id: "t1".to_string(),
            turn_id: "turn1".to_string(),
            result: Box::default(),
        }],
    );
    assert!(
        frames.iter().any(|frame| frame.contains("git.status")),
        "{frames:?}"
    );
    // A failed undo says so instead of looking untouched.
    koko.fold(
        &mut store,
        vec![LinkEvent::RevertFailed {
            thread_id: "t1".to_string(),
            turn_id: "turn1".to_string(),
            message: "checkpoint is gone".to_string(),
        }],
    );
    assert_eq!(koko.shell.toasts.len(), 1);
    assert_eq!(koko.shell.toasts[0].title, "Unable to undo");
    assert_eq!(koko.shell.toasts[0].body, "checkpoint is gone");
}
