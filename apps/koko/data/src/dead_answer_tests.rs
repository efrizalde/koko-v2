//! Dead-answer folds: the sidebar archive button sent a
//! raw call whose success folded nowhere and whose failure
//! escalated to the global connection failure; a confirmed
//! PR merge and a child worktree removal folded untagged
//! (merge silently, removal upserting any summary); the
//! optimistic project-remove / task-stop / terminal-close
//! failures resynced nothing; and the terminal-exit and
//! revert answers were dropped entirely. Likewise the
//! optimistic archive (one global slot, so a second
//! archive superseded the first's failure), the undo
//! (bar/row cleared at ask time), the per-project update
//! (its tag matched no failure arm), and the onboarding
//! direct sign-in. Likewise the terminal surfaces:
//! create/list/input/subscribe failures folded nowhere
//! (a refused input lost the typed line with the cleared
//! box, a refused subscribe left a tab no output would
//! ever reach).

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
    koko.shell_on_surface_failed(&Store::default(), &stale, "boom");
    assert!(koko.shell.changes.status_error.is_empty());
    koko.shell_on_surface_failed(&Store::default(), &other, "not mergeable");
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
    koko.shell_on_surface_failed(&Store::default(), &stale, "boom");
    assert!(koko.shell.changes.status_error.is_empty());
    koko.shell_on_surface_failed(&Store::default(), &current, "worktree is dirty");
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
    let frames = koko.shell_on_surface_failed(&Store::default(), "projects.remove", "boom");
    assert!(
        frames.iter().any(|frame| frame.contains("projects.list")),
        "{frames:?}"
    );
    // Task stop failed: refetch the task list.
    let frames = koko.shell_on_surface_failed(&Store::default(), "tasks.stop", "boom");
    assert!(
        frames.iter().any(|frame| frame.contains("tasks.list")),
        "{frames:?}"
    );
    assert!(koko.shell.tasks_loading);
    // Terminal close failed after the tab was dropped
    // locally: re-list so the live terminal re-registers.
    let frames = koko.shell_on_surface_failed(&Store::default(), "terminals.close", "boom");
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
        subscribed: false,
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

#[test]
fn archive_failure_resyncs_and_other_threads_archive_supersedes_nothing() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.threads = vec![thread("t1", "One"), thread("t2", "Two")];
    koko.selected_id = Some("t1".to_string());
    // Archive t1, then t2 before t1's answer lands: the
    // second archive used to supersede the first (one
    // global slot), so t1's failure folded nowhere and
    // its row stayed gone though the daemon kept it.
    koko.shell_archive_thread(&store, "t1");
    let archive_t1 = format!(
        "threads.archive:t1#{}",
        koko.shell.surface_generations["threads.archive:t1"]
    );
    assert!(koko.shell.archived_selected.is_some());
    koko.shell_archive_thread(&store, "t2");
    let archive_t2 = format!(
        "threads.archive:t2#{}",
        koko.shell.surface_generations["threads.archive:t2"]
    );
    let frames = koko.shell_on_surface_failed(&Store::default(), &archive_t1, "boom");
    assert!(
        frames.iter().any(|frame| frame.contains("threads.list")),
        "{frames:?}"
    );
    assert!(koko.shell.archived_selected.is_none(), "bar for t1 dropped");
    // t2's answer must name t2: a summary for t1 paints
    // no bar over the now-selected t2; t2's own does.
    koko.selected_id = Some("t2".to_string());
    koko.shell_on_surface(
        &store,
        &archive_t2,
        &json!({"id": "t1", "title": "One", "project_id": "p1"}),
    );
    assert!(koko.shell.archived_selected.is_none());
    koko.shell_on_surface(
        &store,
        &archive_t2,
        &json!({"id": "t2", "title": "Two", "project_id": "p1"}),
    );
    assert_eq!(
        koko.shell
            .archived_selected
            .as_ref()
            .map(|thread| thread.id.as_str()),
        Some("t2")
    );
}

#[test]
fn unarchive_failure_keeps_bar_and_row_and_says_why() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    koko.shell.archived_selected = Some(thread("t1", "One"));
    koko.shell.archived.rows = vec![shell_ui::ArchivedRow {
        id: "t1".to_string(),
        title: "One".to_string(),
        detail: "Title match".to_string(),
        project_name: String::new(),
        updated_at: String::new(),
    }];
    // The undo press used to clear the bar and the row at
    // ask time; a failure left neither though the thread
    // stayed archived.
    koko.shell_unarchive_thread("t1");
    assert!(koko.shell.archived_selected.is_some());
    assert_eq!(koko.shell.archived.rows.len(), 1);
    let unarchive = format!(
        "threads.unarchive:t1#{}",
        koko.shell.surface_generations["threads.archive:t1"]
    );
    koko.shell_on_surface_failed(&Store::default(), &unarchive, "still running");
    assert!(koko.shell.archived_selected.is_some());
    assert_eq!(koko.shell.archived.rows.len(), 1);
    assert_eq!(koko.shell.archived.error, "still running");
    // A landed undo still clears both and selects.
    koko.shell_unarchive_thread("t1");
    let unarchive = format!(
        "threads.unarchive:t1#{}",
        koko.shell.surface_generations["threads.archive:t1"]
    );
    koko.shell_on_surface(
        &store,
        &unarchive,
        &json!({"id": "t1", "title": "One", "project_id": "p1"}),
    );
    assert!(koko.shell.archived_selected.is_none());
    assert!(koko.shell.archived.rows.is_empty());
    assert!(koko.threads.iter().any(|thread| thread.id == "t1"));
}

#[test]
fn projects_update_failure_resyncs_the_optimistic_edit() {
    let mut koko = live_koko();
    // Rename/space-move/coordinator-reset paint the row
    // optimistically and tag per project; that tag matched
    // no failure arm, so a refused edit stayed painted.
    let stale = koko.tagged_surface("projects.update:p1");
    let current = koko.tagged_surface("projects.update:p1");
    let frames = koko.shell_on_surface_failed(&Store::default(), &stale, "boom");
    assert!(
        frames.is_empty(),
        "stale failure resyncs nothing: {frames:?}"
    );
    let frames = koko.shell_on_surface_failed(&Store::default(), &current, "name taken");
    assert!(
        frames.iter().any(|frame| frame.contains("projects.list")),
        "{frames:?}"
    );
}

#[test]
fn onboarding_sign_in_failure_toasts_and_stale_drops() {
    let mut koko = live_koko();
    // The direct sign-in failure folded nowhere (and the
    // call was untagged, so a superseded attempt's failure
    // would toast over the live one).
    let stale = koko.tagged_surface("onboarding.sign_in");
    let current = koko.tagged_surface("onboarding.sign_in");
    koko.onboarding_surface_failed(&stale, "boom");
    assert!(koko.onboarding.toasts.is_empty());
    koko.onboarding_surface_failed(&current, "no browser");
    assert_eq!(koko.onboarding.toasts.len(), 1);
    assert_eq!(koko.onboarding.toasts[0].title, "Unable to sign in");
}

fn terminal(id: &str) -> shell_ui::TerminalUi {
    shell_ui::TerminalUi {
        id: id.to_string(),
        thread_id: "t1".to_string(),
        title: "Terminal".to_string(),
        lines: Vec::new(),
        partial: String::new(),
        running: true,
        subscribed: false,
        input: String::new(),
    }
}

#[test]
fn terminal_create_failure_toasts_resyncs_and_stale_drops() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    // A superseded create's failure stays silent: the
    // newer ask owns the surface.
    let stale = koko.tagged_surface("terminals.create");
    let current = koko.tagged_surface("terminals.create");
    let frames = koko.shell_on_surface_failed(&Store::default(), &stale, "boom");
    assert!(frames.is_empty(), "{frames:?}");
    assert!(koko.shell.toasts.is_empty());
    // The current create's failure toasts and resyncs;
    // no phantom terminal was registered.
    let frames = koko.shell_on_surface_failed(&Store::default(), &current, "no shell");
    assert!(
        frames.iter().any(|frame| frame.contains("terminals.list")),
        "{frames:?}"
    );
    assert!(koko.shell.terminals.is_empty());
    assert_eq!(koko.shell.toasts.len(), 1);
    assert_eq!(koko.shell.toasts[0].title, "Unable to create terminal");
    assert_eq!(koko.shell.toasts[0].body, "no shell");
}

#[test]
fn terminal_create_answer_without_a_terminal_toasts() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    // A success answer naming no terminal opens nothing;
    // it used to fold silently, so the press looked
    // ignored.
    let current = koko.tagged_surface("terminals.create");
    let frames = koko.shell_on_surface(&store, &current, &json!({"id": "  "}));
    assert!(frames.is_empty(), "{frames:?}");
    assert!(koko.shell.terminals.is_empty());
    assert_eq!(koko.shell.toasts.len(), 1);
    assert_eq!(koko.shell.toasts[0].title, "Unable to create terminal");
    // A superseded create's empty answer stays silent:
    // the newer ask owns the surface.
    let stale = koko.tagged_surface("terminals.create");
    let _newer = koko.tagged_surface("terminals.create");
    koko.shell_on_surface(&store, &stale, &json!({"id": "  "}));
    assert_eq!(koko.shell.toasts.len(), 1);
}

#[test]
fn terminal_input_failure_restores_the_line_and_toasts() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    let mut term = terminal("term1");
    term.input = "cargo test".to_string();
    koko.shell.terminals = vec![term];
    let frames = koko.shell_terminal_send();
    assert_eq!(frames.len(), 1);
    assert!(frames[0].contains("terminals.input"), "{frames:?}");
    assert!(
        koko.shell.terminals[0].input.is_empty(),
        "box clears at send"
    );
    assert_eq!(koko.shell.terminal_pending_inputs.len(), 1);
    let tag = koko
        .shell
        .terminal_pending_inputs
        .keys()
        .next()
        .unwrap()
        .clone();
    // The refusal restores the typed line and says why,
    // instead of the command vanishing with the box.
    koko.shell_on_surface_failed(&store, &tag, "terminal is closed");
    assert_eq!(koko.shell.terminals[0].input, "cargo test");
    assert!(koko.shell.terminal_pending_inputs.is_empty());
    assert_eq!(koko.shell.toasts.len(), 1);
    assert_eq!(koko.shell.toasts[0].title, "Terminal input not sent");
    assert_eq!(koko.shell.toasts[0].body, "terminal is closed");
}

#[test]
fn terminal_input_failure_keeps_newer_typing_and_names_unsent() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    let mut term = terminal("term1");
    term.input = "rm -rf build".to_string();
    koko.shell.terminals = vec![term];
    // Two sends: each is its own ask, so the first
    // refusal surfaces even after the second send.
    koko.shell_terminal_send();
    koko.shell.terminals[0].input = "ls".to_string();
    koko.shell_terminal_send();
    assert_eq!(koko.shell.terminal_pending_inputs.len(), 2);
    let mut tags: Vec<String> = koko.shell.terminal_pending_inputs.keys().cloned().collect();
    tags.sort();
    // The second send landing drops only its own stash.
    koko.shell_on_surface(&store, &tags[1], &json!({}));
    assert_eq!(koko.shell.terminal_pending_inputs.len(), 1);
    assert!(koko.shell.toasts.is_empty());
    // Newer typing in the box is not clobbered by the
    // first refusal; the unsent line rides the toast.
    koko.shell.terminals[0].input = "git status".to_string();
    koko.shell_on_surface_failed(&store, &tags[0], "boom");
    assert_eq!(koko.shell.terminals[0].input, "git status");
    assert_eq!(koko.shell.toasts.len(), 1);
    assert_eq!(koko.shell.toasts[0].body, "boom Unsent: rm -rf build");
}

#[test]
fn terminal_subscribe_failure_marks_buffer_and_toasts() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    // Creation registers the terminal and asks to
    // subscribe, tagged per terminal.
    let create = koko.tagged_surface("terminals.create");
    let frames = koko.shell_on_surface(
        &store,
        &create,
        &json!({"id": "term1", "thread_id": "t1", "command": "sh", "running": true}),
    );
    assert_eq!(frames.len(), 1, "{frames:?}");
    assert!(frames[0].contains("terminals.subscribe"), "{frames:?}");
    let subscribe = koko.tagged_surface("terminals.subscribe:term1");
    // A superseded subscribe's failure marks nothing.
    let stale = subscribe;
    let current = koko.tagged_surface("terminals.subscribe:term1");
    koko.shell_on_surface_failed(&store, &stale, "boom");
    assert!(koko.shell.terminals[0].lines.is_empty());
    assert!(koko.shell.toasts.is_empty());
    // The current failure marks the buffer (no output
    // will arrive) and toasts; the terminal itself is
    // not faked dead.
    koko.shell.terminals[0].partial = "prompt$".to_string();
    koko.shell_on_surface_failed(&store, &current, "unknown terminal");
    assert!(koko.shell.terminals[0].running);
    assert!(
        koko.shell.terminals[0]
            .lines
            .iter()
            .any(|line| line.contains("Unable to subscribe to terminal output: unknown terminal")),
        "{:?}",
        koko.shell.terminals[0].lines
    );
    assert_eq!(koko.shell.toasts.len(), 1);
    assert_eq!(
        koko.shell.toasts[0].title,
        "Unable to subscribe to terminal"
    );
    // A subscribe failure for a terminal closed since
    // the ask surfaces nothing.
    let ghost = koko.tagged_surface("terminals.subscribe:ghost");
    koko.shell_on_surface_failed(&store, &ghost, "boom");
    assert_eq!(koko.shell.toasts.len(), 1);
}

#[test]
fn terminal_list_and_close_failures_toast_and_keep_cache() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    koko.shell.terminals = vec![terminal("term1")];
    // A failed list keeps the cached terminals and says
    // so, instead of reading as an empty list.
    let list = koko.tagged_surface("terminals.list");
    let frames = koko.shell_on_surface_failed(&store, &list, "boom");
    assert!(frames.is_empty(), "{frames:?}");
    assert_eq!(koko.shell.terminals.len(), 1);
    assert_eq!(koko.shell.toasts.len(), 1);
    assert_eq!(koko.shell.toasts[0].title, "Unable to load terminals");
    // A failed close toasts and resyncs (the resync
    // alone left the reappearing terminal unexplained).
    let frames = koko.shell_on_surface_failed(&store, "terminals.close", "still running");
    assert!(
        frames.iter().any(|frame| frame.contains("terminals.list")),
        "{frames:?}"
    );
    assert_eq!(koko.shell.toasts.len(), 2);
    assert_eq!(koko.shell.toasts[1].title, "Unable to close terminal");
    assert_eq!(koko.shell.toasts[1].body, "still running");
}

#[test]
fn terminal_list_subscribes_new_and_unsubscribed_once() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    // A known terminal already subscribed (created here)
    // is not re-asked; a known unsubscribed one is.
    let mut subscribed = terminal("term1");
    subscribed.subscribed = true;
    koko.shell.terminals = vec![subscribed, terminal("term2")];
    let list = koko.tagged_surface("terminals.list");
    let frames = koko.shell_on_surface(
        &store,
        &list,
        &json!({"terminals": [
            {"id": "term1", "thread_id": "t1", "command": "sh", "running": true},
            {"id": " term2 ", "thread_id": "t1", "command": "sh", "running": true},
            {"id": "term2", "thread_id": "t1", "command": "sh", "running": true},
            {"id": " term3 ", "thread_id": " t1 ", "command": " top ", "running": false},
            {"id": " ", "thread_id": "t1", "command": "sh", "running": true},
            {"id": "term3", "thread_id": "t1", "command": "top", "running": false}
        ]}),
    );
    // term2 (unsubscribed) and term3 (new, exited but
    // listed) subscribe once each, under canonical ids;
    // term1, the repeats, and the blank id ask nothing.
    assert_eq!(frames.len(), 2, "{frames:?}");
    assert!(
        frames
            .iter()
            .all(|frame| frame.contains("terminals.subscribe")),
        "{frames:?}"
    );
    assert!(
        frames
            .iter()
            .any(|frame| frame.contains("\"terminal_id\":\"term2\"")),
        "{frames:?}"
    );
    assert!(
        frames
            .iter()
            .any(|frame| frame.contains("\"terminal_id\":\"term3\"")),
        "{frames:?}"
    );
    assert_eq!(koko.shell.terminals.len(), 3);
    assert!(koko.shell.terminals.iter().all(|t| t.subscribed));
    assert!(!koko.shell.terminals[2].running);
    assert_eq!(koko.shell.terminals[2].title, "top");
    // A second list re-asks nobody.
    let list = koko.tagged_surface("terminals.list");
    let frames = koko.shell_on_surface(
        &store,
        &list,
        &json!({"terminals": [
            {"id": "term1", "thread_id": "t1", "command": "sh", "running": true},
            {"id": "term2", "thread_id": "t1", "command": "sh", "running": true},
            {"id": "term3", "thread_id": "t1", "command": "top", "running": false}
        ]}),
    );
    assert!(frames.is_empty(), "{frames:?}");
}

#[test]
fn terminal_list_retries_after_subscribe_refusal() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    let list = koko.tagged_surface("terminals.list");
    let frames = koko.shell_on_surface(
        &store,
        &list,
        &json!({"terminals": [
            {"id": "term1", "thread_id": "t1", "command": "sh", "running": true}
        ]}),
    );
    assert_eq!(frames.len(), 1, "{frames:?}");
    assert!(koko.shell.terminals[0].subscribed);
    // The refusal surfaces and clears the flag: the tab
    // is not trusted as subscribed.
    let subscribe = koko.tagged_surface("terminals.subscribe:term1");
    koko.shell_on_surface_failed(&store, &subscribe, "unknown terminal");
    assert!(!koko.shell.terminals[0].subscribed);
    assert!(koko.shell.terminals[0].running);
    assert_eq!(koko.shell.toasts.len(), 1);
    // The next list re-asks; its success confirms.
    let list = koko.tagged_surface("terminals.list");
    let frames = koko.shell_on_surface(
        &store,
        &list,
        &json!({"terminals": [
            {"id": "term1", "thread_id": "t1", "command": "sh", "running": true}
        ]}),
    );
    assert_eq!(frames.len(), 1, "{frames:?}");
    assert!(frames[0].contains("terminals.subscribe"), "{frames:?}");
    assert!(koko.shell.terminals[0].subscribed);
    let subscribe = koko.tagged_surface("terminals.subscribe:term1");
    koko.shell.terminals[0].subscribed = false;
    koko.shell_on_surface(&store, &subscribe, &json!({}));
    assert!(koko.shell.terminals[0].subscribed);
}

#[test]
fn terminal_list_settles_running_without_resurrecting() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    let mut exited = terminal("term2");
    exited.running = false;
    exited.subscribed = true;
    let mut live = terminal("term1");
    live.subscribed = true;
    koko.shell.terminals = vec![live, exited];
    let list = koko.tagged_surface("terminals.list");
    let frames = koko.shell_on_surface(
        &store,
        &list,
        &json!({"terminals": [
            {"id": "term1", "thread_id": " ", "command": " ", "running": false},
            {"id": "term2", "thread_id": "t9", "command": "vim", "running": true}
        ]}),
    );
    assert!(frames.is_empty(), "{frames:?}");
    // Stopped elsewhere settles; blank fields clobber
    // nothing. An exited terminal is never resurrected
    // by a list that predates its exit.
    assert!(!koko.shell.terminals[0].running);
    assert_eq!(koko.shell.terminals[0].thread_id, "t1");
    assert_eq!(koko.shell.terminals[0].title, "Terminal");
    assert!(!koko.shell.terminals[1].running);
    assert_eq!(koko.shell.terminals[1].thread_id, "t9");
    assert_eq!(koko.shell.terminals[1].title, "vim");
}

#[test]
fn terminal_list_without_a_list_toasts_and_keeps_cache() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    koko.shell.terminals = vec![terminal("term1")];
    for result in [json!({}), json!({"terminals": "term1"}), json!([])] {
        let list = koko.tagged_surface("terminals.list");
        let frames = koko.shell_on_surface(&store, &list, &result);
        assert!(frames.is_empty(), "{frames:?}");
    }
    assert_eq!(koko.shell.terminals.len(), 1);
    assert!(!koko.shell.terminals[0].subscribed);
    assert_eq!(koko.shell.toasts.len(), 3);
    assert!(
        koko.shell
            .toasts
            .iter()
            .all(|toast| toast.title == "Unable to load terminals")
    );
}

#[test]
fn terminal_subscriptions_reask_after_disconnect() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    let list = koko.tagged_surface("terminals.list");
    koko.shell_on_surface(
        &store,
        &list,
        &json!({"terminals": [
            {"id": "term1", "thread_id": "t1", "command": "sh", "running": true}
        ]}),
    );
    assert!(koko.shell.terminals[0].subscribed);
    let subscribe = koko.tagged_surface("terminals.subscribe:term1");
    // The socket drops: the subscription died with it,
    // and its late failure names the old socket only.
    koko.unwedge_in_flight();
    assert!(!koko.shell.terminals[0].subscribed);
    koko.shell_on_surface_failed(&store, &subscribe, "boom");
    assert!(koko.shell.toasts.is_empty());
    assert!(koko.shell.terminals[0].lines.is_empty());
    // The next list after reconnect re-subscribes.
    let list = koko.tagged_surface("terminals.list");
    let frames = koko.shell_on_surface(
        &store,
        &list,
        &json!({"terminals": [
            {"id": "term1", "thread_id": "t1", "command": "sh", "running": true}
        ]}),
    );
    assert_eq!(frames.len(), 1, "{frames:?}");
    assert!(frames[0].contains("terminals.subscribe"), "{frames:?}");
    assert!(koko.shell.terminals[0].subscribed);
}

#[test]
fn terminal_close_stales_its_in_flight_subscribe() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    let list = koko.tagged_surface("terminals.list");
    koko.shell_on_surface(
        &store,
        &list,
        &json!({"terminals": [
            {"id": "term1", "thread_id": "t1", "command": "sh", "running": true}
        ]}),
    );
    let subscribe = koko.tagged_surface("terminals.subscribe:term1");
    koko.shell_terminal_close("term1");
    assert!(koko.shell.terminals.is_empty());
    // A later list re-registers the same id and asks
    // afresh; the closed incarnation's late refusal
    // must not mark or toast the new one.
    let list = koko.tagged_surface("terminals.list");
    let frames = koko.shell_on_surface(
        &store,
        &list,
        &json!({"terminals": [
            {"id": "term1", "thread_id": "t1", "command": "sh", "running": true}
        ]}),
    );
    assert_eq!(frames.len(), 1, "{frames:?}");
    koko.shell_on_surface_failed(&store, &subscribe, "boom");
    assert!(koko.shell.terminals[0].subscribed);
    assert!(koko.shell.terminals[0].lines.is_empty());
    assert!(koko.shell.toasts.is_empty());
}
