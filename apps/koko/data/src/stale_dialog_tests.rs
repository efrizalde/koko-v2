//! Stale dialog-mutation answers: the shell's one-shot
//! mutations (coordinator open/switch/setup, sessions
//! resume, space create/rename, fork confirm, PR create,
//! dock commit, thread release, archive/unarchive) folded
//! untagged, so an answer landing after its dialog closed
//! and reopened, its entry was replaced, or a newer ask of
//! the same slot was issued consumed the newer pending
//! slot, closed the new dialog/sheet/entry, cleared the
//! newer busy flag, painted its failure over the new ask,
//! or yanked the selection. Each ask now carries a
//! generation like the reads; closing/reopening abandons
//! the in-flight ask, and the disconnect unwedge
//! invalidates answers that died with the socket.

use super::*;
use crate::shell_ui::CoordPending;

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

/// The tag the latest ask of `base` was issued under
/// (`key` is the shared generation slot when it differs).
fn latest_tag(koko: &Koko, base: &str, key: &str) -> String {
    let generation = koko.shell.surface_generations[key];
    format!("{base}#{generation}")
}

fn pending(project: &str, optimistic: &str, text: &str) -> CoordPending {
    CoordPending {
        project_id: project.to_string(),
        optimistic_id: optimistic.to_string(),
        message_id: "m1".to_string(),
        opening_text: text.to_string(),
    }
}

#[test]
fn stale_coordinator_open_does_not_consume_newer_pending() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t0".to_string());
    // First send's ask, then a second send replaces the
    // pending slot before the first answer lands.
    koko.shell.coord_pending = Some(pending("p1", "t-opt-1", "first"));
    let stale = koko.tagged_surface("coordinator.open");
    koko.shell.coord_pending = Some(pending("p2", "t-opt-2", "second"));
    let current = koko.tagged_surface("coordinator.open");
    // The stale winner neither consumes the newer pending
    // (resending its text) nor selects over it, and its
    // failure clears nothing and paints no error.
    let frames = koko.shell_on_surface(
        &store,
        &stale,
        &json!({"thread": {"id": "t-winner-1", "title": "Coord"}, "created": false}),
    );
    assert!(frames.is_empty(), "{frames:?}");
    koko.shell_on_surface_failed(&Store::default(), &stale, "boom");
    let kept = koko.shell.coord_pending.as_ref().unwrap();
    assert_eq!(kept.project_id, "p2");
    assert_eq!(kept.opening_text, "second");
    assert!(koko.shell.coord_error.is_empty());
    assert_eq!(koko.selected_id.as_deref(), Some("t0"));
    // The current ask still folds: its own thread opens.
    koko.shell_on_surface(
        &store,
        &current,
        &json!({"thread": {"id": "t-opt-2", "title": "Coord"}, "created": true}),
    );
    assert!(koko.shell.coord_pending.is_none());
    assert_eq!(koko.selected_id.as_deref(), Some("t-opt-2"));
}

#[test]
fn stale_coordinator_switch_and_setup_share_one_slot() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t0".to_string());
    // A switch, then a redo-setup supersedes it (and the
    // reverse order is the same slot).
    let stale_switch = koko.tagged_surface("coordinator.switch");
    let setup = koko.tagged_surface("coordinator.setup");
    koko.shell_on_surface(
        &store,
        &stale_switch,
        &json!({"id": "t-switched", "title": "Coord"}),
    );
    koko.shell_on_surface_failed(&Store::default(), &stale_switch, "boom");
    assert!(koko.threads.is_empty());
    assert!(koko.shell.coord_error.is_empty());
    assert_eq!(koko.selected_id.as_deref(), Some("t0"));
    // The setup answer still folds and selects.
    koko.shell_on_surface(&store, &setup, &json!({"id": "t-setup", "title": "Coord"}));
    assert_eq!(koko.selected_id.as_deref(), Some("t-setup"));
    // Navigating away abandons a switch still in flight.
    let abandoned = koko.tagged_surface("coordinator.switch");
    koko.shell_select_thread("t-elsewhere");
    koko.shell_on_surface(
        &store,
        &abandoned,
        &json!({"id": "t-late", "title": "Coord"}),
    );
    koko.shell_on_surface_failed(&Store::default(), &abandoned, "boom");
    assert_eq!(koko.selected_id.as_deref(), Some("t-elsewhere"));
    assert!(koko.shell.coord_error.is_empty());
    assert!(!koko.threads.iter().any(|thread| thread.id == "t-late"));
}

#[test]
fn stale_sessions_resume_after_close_and_reopen_drops() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.selected_id = Some("t0".to_string());
    koko.shell_sessions_open(None);
    koko.shell.sessions.dialog.opening = true;
    let stale = koko.tagged_surface("sessions.resume");
    // Close, then reopen: both abandon the in-flight resume.
    koko.shell_answer(&mut store, "sessionsClose", &[]);
    assert!(!koko.shell.sessions.dialog.opening);
    koko.shell_sessions_open(None);
    koko.shell.sessions.dialog.opening = true;
    let current = koko.tagged_surface("sessions.resume");
    // The old answer neither closes the new dialog nor
    // selects its session; its failure settles nothing.
    koko.shell_on_surface(
        &store,
        &stale,
        &json!({"id": "t-resumed-old", "title": "Old"}),
    );
    koko.shell_on_surface_failed(&Store::default(), &stale, "boom");
    assert!(koko.shell.sessions.open);
    assert!(koko.shell.sessions.dialog.opening);
    assert!(koko.shell.sessions.error.is_empty());
    assert_eq!(koko.selected_id.as_deref(), Some("t0"));
    // The current resume still folds.
    koko.shell_on_surface(
        &store,
        &current,
        &json!({"id": "t-resumed", "title": "Back"}),
    );
    assert!(!koko.shell.sessions.open);
    assert_eq!(koko.selected_id.as_deref(), Some("t-resumed"));
}

#[test]
fn stale_space_answer_does_not_take_replaced_entry() {
    let mut koko = live_koko();
    let store = Store::default();
    // Create for p1, committed; a second commit while in
    // flight issues nothing (no twin space).
    koko.shell_new_space_open("p1".to_string(), None);
    koko.shell.new_space.as_mut().unwrap().name = "Alpha".to_string();
    assert!(!koko.shell_new_space_commit().is_empty());
    let stale_create = latest_tag(&koko, "spaces.create", "spaces.create");
    assert!(koko.shell_new_space_commit().is_empty());
    // The entry is replaced by a rename for another project
    // and committed before the create answer lands.
    koko.shell_new_space_open(
        "p2".to_string(),
        Some(("s9".to_string(), "Beta".to_string())),
    );
    assert!(!koko.shell_new_space_commit().is_empty());
    let rename = latest_tag(&koko, "spaces.update", "spaces.create");
    // The create answer must not take the rename entry
    // (moving p2 into the old space); its failure must not
    // settle the rename's sending flag.
    let frames = koko.shell_on_surface(&store, &stale_create, &json!({"id": "s-old"}));
    assert!(frames.is_empty(), "{frames:?}");
    koko.shell_on_surface_failed(&Store::default(), &stale_create, "boom");
    let entry = koko.shell.new_space.as_ref().unwrap();
    assert_eq!(entry.project_id, "p2");
    assert!(entry.sending);
    // The rename answer still folds and clears the entry.
    koko.shell_on_surface(&store, &rename, &json!({"id": "s9"}));
    assert!(koko.shell.new_space.is_none());
    // Cancel abandons an in-flight create the same way.
    koko.shell_new_space_open("p3".to_string(), None);
    koko.shell.new_space.as_mut().unwrap().name = "Gamma".to_string();
    koko.shell_new_space_commit();
    let canceled = latest_tag(&koko, "spaces.create", "spaces.create");
    let mut store = Store::default();
    koko.shell_answer(&mut store, "newSpaceCancel", &[]);
    let frames = koko.shell_on_surface(&store, &canceled, &json!({"id": "s-late"}));
    assert!(frames.is_empty(), "{frames:?}");
    assert!(koko.shell.new_space.is_none());
}

#[test]
fn stale_fork_confirm_and_note_after_close_and_reopen_drop() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.selected_id = Some("t0".to_string());
    koko.shell_open_fork("fork", "t1");
    koko.shell_fork_pick_machine("m1");
    let stale_note = latest_tag(&koko, "fork.note", "fork.note");
    koko.shell_fork_confirm();
    let stale_confirm = latest_tag(&koko, "fork.confirm", "fork.confirm");
    // Close and reopen on another thread.
    koko.shell_answer(&mut store, "forkClose", &[]);
    koko.shell_open_fork("move", "t2");
    koko.shell.fork.as_mut().unwrap().note_loading = true;
    // Neither stale answer paints into or closes the new
    // sheet, selects the old fork, or paints its error.
    koko.shell_on_surface(&store, &stale_note, &json!({"note": "old note"}));
    koko.shell_on_surface(
        &store,
        &stale_confirm,
        &json!({"id": "t-forked-old", "title": "Fork"}),
    );
    koko.shell_on_surface_failed(&Store::default(), &stale_confirm, "boom");
    let fork = koko.shell.fork.as_ref().unwrap();
    assert_eq!(fork.thread_id, "t2");
    assert!(fork.note.is_empty());
    assert!(fork.note_loading);
    assert!(fork.error.is_empty());
    assert_eq!(koko.selected_id.as_deref(), Some("t0"));
    // The new sheet's own confirm still folds.
    koko.shell_fork_pick_machine("m2");
    koko.shell_fork_confirm();
    let current = latest_tag(&koko, "fork.confirm", "fork.confirm");
    koko.shell_on_surface(
        &store,
        &current,
        &json!({"id": "t-moved", "title": "Moved"}),
    );
    assert!(koko.shell.fork.is_none());
    assert_eq!(koko.selected_id.as_deref(), Some("t-moved"));
}

#[test]
fn stale_archive_and_unarchive_share_one_slot() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.threads = vec![
        serde_json::from_value(json!({"id": "t1", "title": "One", "project_id": "p1"})).unwrap(),
    ];
    koko.selected_id = Some("t1".to_string());
    // Archive, then undo before the archive answer lands.
    koko.shell_archive_thread(&store, "t1");
    let stale_archive = latest_tag(&koko, "threads.archive:t1", "threads.archive:t1");
    assert!(koko.shell.archived_selected.is_some());
    koko.shell_unarchive_thread("t1");
    let unarchive = latest_tag(&koko, "threads.unarchive:t1", "threads.archive:t1");
    // The bar clears only when the undo lands, so a
    // failed undo keeps it (the thread stayed archived).
    assert!(koko.shell.archived_selected.is_some());
    // The stale archive answer folds nothing; the bar
    // stays until the undo itself lands.
    koko.shell_on_surface(
        &store,
        &stale_archive,
        &json!({"id": "t1", "title": "One", "project_id": "p1"}),
    );
    assert!(koko.shell.archived_selected.is_some());
    // The undo answer still folds: bar cleared, row back,
    // selected.
    koko.shell_on_surface(
        &store,
        &unarchive,
        &json!({"id": "t1", "title": "One", "project_id": "p1"}),
    );
    assert!(koko.shell.archived_selected.is_none());
    assert!(koko.threads.iter().any(|thread| thread.id == "t1"));
    assert_eq!(koko.selected_id.as_deref(), Some("t1"));
    // Reverse: unarchive asked, then archive supersedes it;
    // the unarchive answer must not resurrect the row or
    // yank the selection back.
    koko.shell_unarchive_thread("t1");
    let stale_unarchive = latest_tag(&koko, "threads.unarchive:t1", "threads.archive:t1");
    koko.shell_archive_thread(&store, "t1");
    koko.selected_id = Some("t9".to_string());
    koko.shell_on_surface(
        &store,
        &stale_unarchive,
        &json!({"id": "t1", "title": "One", "project_id": "p1"}),
    );
    assert!(!koko.threads.iter().any(|thread| thread.id == "t1"));
    assert_eq!(koko.selected_id.as_deref(), Some("t9"));
}

#[test]
fn stale_pr_commit_and_release_do_not_clear_newer_busy() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    // PR create: the first ask (local command, unguarded)
    // is superseded by the dock ask that set the busy flag.
    let stale_pr = koko.tagged_surface("github.pr.create");
    koko.shell.changes.pr_busy = true;
    let pr = koko.tagged_surface("github.pr.create");
    koko.shell_on_surface_failed(&Store::default(), &stale_pr, "boom");
    assert!(koko.shell.changes.pr_busy);
    assert!(koko.shell.changes.status_error.is_empty());
    koko.shell_on_surface(&store, &stale_pr, &json!({"number": 3}));
    assert!(koko.shell.changes.pr_busy);
    assert!(koko.shell.dock.tabs.is_empty());
    koko.shell_on_surface(&store, &pr, &json!({"number": 7}));
    assert!(!koko.shell.changes.pr_busy);
    assert_eq!(koko.shell.dock.tabs.len(), 1);
    // Dock commit: a superseded answer clears no busy flag
    // and paints no error; the current one toasts once.
    let stale_commit = koko.tagged_surface("dock.commit");
    koko.shell.changes.commit_busy = true;
    let commit = koko.tagged_surface("dock.commit");
    let toasts = koko.shell.toasts.len();
    koko.shell_on_surface_failed(&Store::default(), &stale_commit, "boom");
    koko.shell_on_surface(&store, &stale_commit, &json!({"message": "old"}));
    assert!(koko.shell.changes.commit_busy);
    assert!(koko.shell.changes.status_error.is_empty());
    assert_eq!(koko.shell.toasts.len(), toasts);
    koko.shell_on_surface(&store, &commit, &json!({"message": "new"}));
    assert!(!koko.shell.changes.commit_busy);
    // Release: the first answer must not settle (or toast
    // for) the second release.
    koko.shell.pending_release = true;
    let stale_release = koko.tagged_surface("threads.release");
    let release = koko.tagged_surface("threads.release");
    let toasts = koko.shell.toasts.len();
    koko.shell_on_surface_failed(&Store::default(), &stale_release, "boom");
    koko.shell_on_surface(&store, &stale_release, &json!({}));
    assert!(koko.shell.pending_release);
    assert_eq!(koko.shell.toasts.len(), toasts);
    koko.shell_on_surface(&store, &release, &json!({}));
    assert!(!koko.shell.pending_release);
    assert_eq!(koko.shell.toasts.len(), toasts + 1);
}

#[test]
fn disconnect_invalidates_dialog_mutations_in_flight() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t0".to_string());
    // One of each dialog mutation in flight when the
    // socket drops; the unwedge clears their busy state.
    koko.shell.coord_pending = Some(pending("p1", "t-opt", "hello"));
    let open = koko.tagged_surface("coordinator.open");
    koko.shell.sessions.open = true;
    koko.shell.sessions.dialog.opening = true;
    let resume = koko.tagged_surface("sessions.resume");
    koko.shell_new_space_open("p1".to_string(), None);
    koko.shell.new_space.as_mut().unwrap().name = "Alpha".to_string();
    koko.shell_new_space_commit();
    let create = latest_tag(&koko, "spaces.create", "spaces.create");
    koko.shell_open_fork("fork", "t1");
    koko.shell_fork_pick_machine("m1");
    koko.shell_fork_confirm();
    let confirm = latest_tag(&koko, "fork.confirm", "fork.confirm");
    koko.shell.changes.pr_busy = true;
    let pr = koko.tagged_surface("github.pr.create");
    koko.shell.changes.commit_busy = true;
    let commit = koko.tagged_surface("dock.commit");
    koko.shell.pending_release = true;
    let release = koko.tagged_surface("threads.release");
    koko.threads = vec![
        serde_json::from_value(json!({"id": "t0", "title": "Zero", "project_id": "p1"})).unwrap(),
    ];
    let archive = koko.tagged_surface("threads.archive:t0");
    koko.unwedge_in_flight();
    assert!(koko.shell.coord_pending.is_none());
    assert!(!koko.shell.new_space.as_ref().unwrap().sending);
    // Late folds after reconnect change nothing: no
    // selection yank, no dialog/sheet/entry close, no
    // toast, and the entry is retryable.
    let toasts = koko.shell.toasts.len();
    for (tag, result) in [
        (
            &open,
            json!({"thread": {"id": "t-opt", "title": "C"}, "created": true}),
        ),
        (&resume, json!({"id": "t-resumed", "title": "Back"})),
        (&create, json!({"id": "s-old"})),
        (&confirm, json!({"id": "t-forked", "title": "Fork"})),
        (&pr, json!({"number": 3})),
        (&commit, json!({"message": "old"})),
        (&release, json!({})),
        (&archive, json!({"id": "t0", "title": "Zero"})),
    ] {
        let frames = koko.shell_on_surface(&store, tag, &result);
        assert!(frames.is_empty(), "{tag}: {frames:?}");
    }
    assert_eq!(koko.selected_id.as_deref(), Some("t0"));
    assert!(koko.shell.sessions.open);
    assert!(koko.shell.new_space.is_some());
    assert!(koko.shell.fork.is_some());
    assert!(koko.shell.archived_selected.is_none());
    assert_eq!(koko.shell.toasts.len(), toasts);
    assert!(!koko.shell_new_space_commit().is_empty());
}
