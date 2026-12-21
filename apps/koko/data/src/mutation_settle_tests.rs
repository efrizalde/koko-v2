//! Mutation settle tests: a `M8CallDone` names only its
//! method, so the tidy-start and members-retry/update
//! settles used to act on whatever surface was open when
//! the answer landed instead of the one that issued the
//! call. A tidy started for one project cleared the next
//! project's offer and claimed the tidy for it; a members
//! retry for a panel since switched re-asked the new
//! panel's status, superseding its own in-flight ask so
//! its answer dropped as stale. The offer also stayed
//! live while a start was in flight, so a second press
//! (or a snooze) sent a second mutation. The same held
//! for a snooze in flight, a members retry, a scan
//! confirm, and an editor save; and a done cleared the
//! error line even when the error was raised after the
//! call was issued (or the done named no counted call).
//! The same double-press hole held for the M8 row
//! run/delete buttons, the dock git/PR mutations (a
//! second stash pop pops the next stash), and the turn
//! retry surfaces, whose rows stay live until the
//! answer folds.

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

fn staged_texts(store: &Store) -> Vec<String> {
    store
        .staged_sockets()
        .iter()
        .filter_map(|(_, op)| match op {
            SocketOp::Text(frame) => Some(frame.clone()),
            _ => None,
        })
        .collect()
}

fn m8(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    let _ = koko.answer_m8(store, source, args).unwrap();
}

fn editor(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    let _ = koko.answer_m8_editor(store, source, args).unwrap();
}

fn done(koko: &mut Koko, store: &mut Store, method: &str) -> Vec<String> {
    koko.fold(
        store,
        vec![LinkEvent::M8CallDone {
            method: method.to_string(),
        }],
    )
}

fn failed(koko: &mut Koko, store: &mut Store, method: &str) {
    koko.fold(
        store,
        vec![LinkEvent::M8CallFailed {
            method: method.to_string(),
            message: "boom".to_string(),
        }],
    );
}

fn fold_offer(koko: &mut Koko) {
    fold_offer_value(koko, true);
}

fn fold_offer_value(koko: &mut Koko, offer: bool) {
    let offer: koko_protocol::projects::TidyOffer =
        serde_json::from_value(json!({"stale": ["a"], "offer": offer})).unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::NotesTidyOffer(Box::new(offer))));
}

fn frame_count(store: &Store, needle: &str) -> usize {
    staged_texts(store)
        .iter()
        .filter(|f| f.contains(needle))
        .count()
}

fn fold_members(koko: &mut Koko, name: &str) {
    let status: koko_protocol::projects::ProjectsMembersStatusResult =
        serde_json::from_value(json!({
            "members": [{"path": name, "name": name, "status": "ok"}],
            "pending": [{"path": "web", "name": "web"}]
        }))
        .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::MembersStatus(Box::new(status))));
}

/// Checks `project` and folds its live offer.
fn tidy_offer_for(koko: &mut Koko, store: &mut Store, project: &str) {
    m8(koko, store, "tidyCheck", &[Value::str(project)]);
    fold_offer(koko);
    assert!(koko.m8_tidy_offer.as_ref().is_some_and(|o| o.offer));
}

#[test]
fn tidy_start_done_after_switch_keeps_new_offer() {
    let mut koko = live_koko();
    let mut store = Store::default();
    tidy_offer_for(&mut koko, &mut store, "p1");
    m8(&mut koko, &mut store, "tidyStart", &[]);
    // Switch the check to p2 before p1's start answers:
    // the done is p1's, so p2's offer and note stay.
    tidy_offer_for(&mut koko, &mut store, "p2");
    done(&mut koko, &mut store, "notes.tidy_start");
    assert_eq!(koko.m8_tidy_project, "p2");
    assert!(
        koko.m8_tidy_offer.as_ref().is_some_and(|o| o.offer),
        "p1's start must not clear p2's offer"
    );
    assert!(koko.m8_tidy_note.is_empty(), "no tidy claimed for p2");
    // p2's own start settles its own surface.
    m8(&mut koko, &mut store, "tidyStart", &[]);
    done(&mut koko, &mut store, "notes.tidy_start");
    assert!(koko.m8_tidy_offer.is_none());
    assert!(koko.m8_tidy_note.contains("p2"), "{}", koko.m8_tidy_note);
}

#[test]
fn tidy_start_done_after_recheck_keeps_checking() {
    let mut koko = live_koko();
    let mut store = Store::default();
    tidy_offer_for(&mut koko, &mut store, "p1");
    m8(&mut koko, &mut store, "tidyStart", &[]);
    // Re-checking the same project supersedes the offer
    // the start was issued against; its done must not
    // claim the fresh check as started.
    m8(&mut koko, &mut store, "tidyCheck", &[Value::str("p1")]);
    done(&mut koko, &mut store, "notes.tidy_start");
    assert!(koko.m8_tidy_note.is_empty());
    assert!(koko.tidy_summary().starts_with("Checking stale notes"));
    fold_offer(&mut koko);
    assert!(koko.m8_tidy_offer.as_ref().is_some_and(|o| o.offer));
}

#[test]
fn tidy_start_in_flight_blocks_second_start_and_snooze() {
    let mut koko = live_koko();
    let mut store = Store::default();
    tidy_offer_for(&mut koko, &mut store, "p1");
    m8(&mut koko, &mut store, "tidyStart", &[]);
    m8(&mut koko, &mut store, "tidyStart", &[]);
    m8(&mut koko, &mut store, "tidySnooze", &[]);
    let frames = staged_texts(&store);
    assert_eq!(
        frames.iter().filter(|f| f.contains("tidy_start")).count(),
        1,
        "{frames:?}"
    );
    assert!(
        !frames.iter().any(|f| f.contains("tidy_snooze")),
        "{frames:?}"
    );
    // A failed start hands the offer back for a retry.
    failed(&mut koko, &mut store, "notes.tidy_start");
    assert!(koko.m8_tidy_offer.as_ref().is_some_and(|o| o.offer));
    m8(&mut koko, &mut store, "tidyStart", &[]);
    let frames = staged_texts(&store);
    assert_eq!(
        frames.iter().filter(|f| f.contains("tidy_start")).count(),
        2,
        "{frames:?}"
    );
    done(&mut koko, &mut store, "notes.tidy_start");
    assert!(koko.m8_tidy_offer.is_none());
    assert!(koko.m8_tidy_note.contains("p1"), "{}", koko.m8_tidy_note);
}

#[test]
fn tidy_start_dead_on_disconnect_settles_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    tidy_offer_for(&mut koko, &mut store, "p1");
    m8(&mut koko, &mut store, "tidyStart", &[]);
    // The socket died with the start in flight: it never
    // answers, so a done after reconnect is not its own
    // and must not consume the re-checked offer. The
    // in-flight guard clears with it, so starting again
    // after reconnect sends for real.
    koko.unwedge_in_flight();
    tidy_offer_for(&mut koko, &mut store, "p1");
    done(&mut koko, &mut store, "notes.tidy_start");
    assert!(koko.m8_tidy_offer.as_ref().is_some_and(|o| o.offer));
    assert!(koko.m8_tidy_note.is_empty());
    m8(&mut koko, &mut store, "tidyStart", &[]);
    let frames = staged_texts(&store);
    assert_eq!(
        frames.iter().filter(|f| f.contains("tidy_start")).count(),
        2,
        "{frames:?}"
    );
}

#[test]
fn members_retry_done_after_switch_keeps_new_panel_ask() {
    let mut koko = live_koko();
    let mut store = Store::default();
    editor(&mut koko, &mut store, "projectMembers", &[Value::str("p1")]);
    fold_members(&mut koko, "api");
    assert!(koko.detail_can_retry());
    editor(&mut koko, &mut store, "projectMembersRetry", &[]);
    // Switch to p2 before p1's retry answers: the done
    // must not re-ask p2's status over its own in-flight
    // ask, whose answer would then drop as stale.
    editor(&mut koko, &mut store, "projectMembers", &[Value::str("p2")]);
    let frames = done(&mut koko, &mut store, "projects.members.retry");
    assert!(
        !frames.iter().any(|f| f.contains("members.status")),
        "{frames:?}"
    );
    fold_members(&mut koko, "web");
    assert_eq!(koko.member_rows()[0].name, "web");
    assert!(koko.detail_can_retry());
}

#[test]
fn members_retry_done_for_open_panel_reasks_status() {
    let mut koko = live_koko();
    let mut store = Store::default();
    editor(&mut koko, &mut store, "projectMembers", &[Value::str("p1")]);
    fold_members(&mut koko, "api");
    editor(&mut koko, &mut store, "projectMembersRetry", &[]);
    let frames = done(&mut koko, &mut store, "projects.members.retry");
    assert!(
        frames.iter().any(|f| f.contains("members.status")),
        "{frames:?}"
    );
    fold_members(&mut koko, "web");
    assert_eq!(koko.member_rows()[0].name, "web");
}

#[test]
fn scan_apply_update_done_after_switch_keeps_new_panel_ask() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // Group p1 in the roots editor with a scan selection
    // ready to apply as a `projects.update`.
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_editor.id = "p1".to_string();
    let project: koko_protocol::projects::ProjectDetail = serde_json::from_value(json!({
        "id": "p1", "name": "group", "path": "/home/u/group",
        "kind": "group",
        "members": [{"path": "api", "name": "api"},
                    {"path": "legacy", "name": "legacy"}]
    }))
    .unwrap();
    koko.m8.fold_projects(vec![project]);
    let scan: koko_protocol::projects::ProjectsScanReposResult = serde_json::from_value(json!({
        "path": "/home/u/group", "name": "group", "is_git": false,
        "candidates": [{"path": "api", "name": "api"},
                       {"path": "web", "name": "web"}],
        "rejected": []
    }))
    .unwrap();
    koko.m8_scan = Some(scan);
    koko.m8_scan_selected = vec!["api".to_string(), "legacy".to_string()];
    assert!(koko.scan_can_apply_members());
    editor(&mut koko, &mut store, "rootsScanApplyMembers", &[]);
    // Another project's members panel opens before the
    // update answers: its done re-asks nothing there.
    editor(&mut koko, &mut store, "projectMembers", &[Value::str("p2")]);
    let frames = done(&mut koko, &mut store, "projects.update");
    assert!(
        !frames.iter().any(|f| f.contains("members.status")),
        "{frames:?}"
    );
    fold_members(&mut koko, "web");
    assert_eq!(koko.member_rows()[0].name, "web");
}

#[test]
fn members_retry_failure_settles_its_call() {
    let mut koko = live_koko();
    let mut store = Store::default();
    editor(&mut koko, &mut store, "projectMembers", &[Value::str("p1")]);
    fold_members(&mut koko, "api");
    editor(&mut koko, &mut store, "projectMembersRetry", &[]);
    failed(&mut koko, &mut store, "projects.members.retry");
    // The failure settled the retry: a later done naming
    // the method is no counted call's and re-asks nothing.
    let frames = done(&mut koko, &mut store, "projects.members.retry");
    assert!(
        !frames.iter().any(|f| f.contains("members.status")),
        "{frames:?}"
    );
}

#[test]
fn tidy_snooze_in_flight_blocks_second_snooze_and_start() {
    let mut koko = live_koko();
    let mut store = Store::default();
    tidy_offer_for(&mut koko, &mut store, "p1");
    m8(&mut koko, &mut store, "tidySnooze", &[]);
    m8(&mut koko, &mut store, "tidySnooze", &[]);
    m8(&mut koko, &mut store, "tidyStart", &[]);
    assert_eq!(
        frame_count(&store, "tidy_snooze"),
        1,
        "{:?}",
        staged_texts(&store)
    );
    assert_eq!(
        frame_count(&store, "tidy_start"),
        0,
        "{:?}",
        staged_texts(&store)
    );
    // A failed snooze hands the offer back for a retry.
    failed(&mut koko, &mut store, "notes.tidy_snooze");
    assert!(koko.m8_tidy_offer.as_ref().is_some_and(|o| o.offer));
    m8(&mut koko, &mut store, "tidySnooze", &[]);
    assert_eq!(
        frame_count(&store, "tidy_snooze"),
        2,
        "{:?}",
        staged_texts(&store)
    );
}

#[test]
fn tidy_snooze_answer_releases_guard() {
    let mut koko = live_koko();
    let mut store = Store::default();
    tidy_offer_for(&mut koko, &mut store, "p1");
    m8(&mut koko, &mut store, "tidySnooze", &[]);
    // The snoozed offer answers: the guard releases, so
    // a fresh check's offer can snooze (or start) again.
    fold_offer_value(&mut koko, false);
    assert!(!koko.m8_tidy_offer.as_ref().is_some_and(|o| o.offer));
    tidy_offer_for(&mut koko, &mut store, "p1");
    m8(&mut koko, &mut store, "tidySnooze", &[]);
    assert_eq!(
        frame_count(&store, "tidy_snooze"),
        2,
        "{:?}",
        staged_texts(&store)
    );
}

#[test]
fn m8_done_clears_only_error_showing_at_issue() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // An error already showing when the call issues
    // clears on its done.
    koko.set_m8_error("old".to_string());
    m8(&mut koko, &mut store, "noteDelete", &[Value::str("n1")]);
    done(&mut koko, &mut store, "notes.delete");
    assert_eq!(koko.m8_error, "");
    // An error raised after the call issued is not that
    // call's to clear.
    m8(&mut koko, &mut store, "noteDelete", &[Value::str("n1")]);
    koko.set_m8_error("later".to_string());
    done(&mut koko, &mut store, "notes.delete");
    assert_eq!(koko.m8_error, "later");
    // A done naming no counted call clears nothing.
    done(&mut koko, &mut store, "schedules.delete");
    assert_eq!(koko.m8_error, "later");
    // A failure settles its counted call: a later done
    // naming the method must not clear its error.
    m8(&mut koko, &mut store, "noteDelete", &[Value::str("n1")]);
    failed(&mut koko, &mut store, "notes.delete");
    assert_eq!(koko.m8_error, "boom");
    done(&mut koko, &mut store, "notes.delete");
    assert_eq!(koko.m8_error, "boom");
}

#[test]
fn editor_save_in_flight_blocks_second_save() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.m8_editor.kind = "schedule".to_string();
    koko.m8_editor.title = "Morning".to_string();
    koko.m8_editor.body = "Summarize".to_string();
    koko.m8_editor.project_id = "p1".to_string();
    koko.m8_editor.time = "09:00".to_string();
    koko.m8_editor.timing_kind = "daily".to_string();
    editor(&mut koko, &mut store, "m8EditorSave", &[]);
    editor(&mut koko, &mut store, "m8EditorSave", &[]);
    assert_eq!(
        frame_count(&store, "schedules.create"),
        1,
        "{:?}",
        staged_texts(&store)
    );
    // A failed save hands the editor back for a retry;
    // its done then closes the editor.
    failed(&mut koko, &mut store, "schedules.create");
    editor(&mut koko, &mut store, "m8EditorSave", &[]);
    assert_eq!(
        frame_count(&store, "schedules.create"),
        2,
        "{:?}",
        staged_texts(&store)
    );
    done(&mut koko, &mut store, "schedules.create");
    assert_eq!(koko.m8_editor.kind, "", "saved editor closes");
}

#[test]
fn members_retry_in_flight_blocks_second_press() {
    let mut koko = live_koko();
    let mut store = Store::default();
    editor(&mut koko, &mut store, "projectMembers", &[Value::str("p1")]);
    fold_members(&mut koko, "api");
    editor(&mut koko, &mut store, "projectMembersRetry", &[]);
    editor(&mut koko, &mut store, "projectMembersRetry", &[]);
    // Arming the copy-large confirm does not let it send
    // behind the retry in flight, and stays armed.
    editor(&mut koko, &mut store, "projectMembersRetryLarge", &[]);
    editor(&mut koko, &mut store, "projectMembersRetryConfirm", &[]);
    assert!(koko.m8_retry_confirm);
    assert_eq!(
        frame_count(&store, "members.retry"),
        1,
        "{:?}",
        staged_texts(&store)
    );
    // The retry's failure settles it; the armed confirm
    // now sends for real.
    failed(&mut koko, &mut store, "projects.members.retry");
    editor(&mut koko, &mut store, "projectMembersRetryConfirm", &[]);
    assert_eq!(
        frame_count(&store, "members.retry"),
        2,
        "{:?}",
        staged_texts(&store)
    );
}

#[test]
fn scan_apply_in_flight_blocks_second_press() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_editor.id = "p1".to_string();
    let project: koko_protocol::projects::ProjectDetail = serde_json::from_value(json!({
        "id": "p1", "name": "group", "path": "/home/u/group",
        "kind": "group",
        "members": [{"path": "api", "name": "api"},
                    {"path": "legacy", "name": "legacy"}]
    }))
    .unwrap();
    koko.m8.fold_projects(vec![project]);
    let scan: koko_protocol::projects::ProjectsScanReposResult = serde_json::from_value(json!({
        "path": "/home/u/group", "name": "group", "is_git": false,
        "candidates": [{"path": "api", "name": "api"},
                       {"path": "web", "name": "web"}],
        "rejected": []
    }))
    .unwrap();
    koko.m8_scan = Some(scan);
    koko.m8_scan_selected = vec!["api".to_string(), "legacy".to_string()];
    editor(&mut koko, &mut store, "rootsScanApplyMembers", &[]);
    editor(&mut koko, &mut store, "rootsScanApplyMembers", &[]);
    assert_eq!(
        frame_count(&store, "projects.update"),
        1,
        "{:?}",
        staged_texts(&store)
    );
    // Its done settles the guard; applying again sends.
    done(&mut koko, &mut store, "projects.update");
    editor(&mut koko, &mut store, "rootsScanApplyMembers", &[]);
    assert_eq!(
        frame_count(&store, "projects.update"),
        2,
        "{:?}",
        staged_texts(&store)
    );
}

#[test]
fn scan_group_create_in_flight_blocks_second_press() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.m8_editor.kind = "roots".to_string();
    let scan = || -> koko_protocol::projects::ProjectsScanReposResult {
        serde_json::from_value(json!({
            "path": "/home/u/group", "name": "group", "is_git": false,
            "candidates": [{"path": "api", "name": "api"},
                           {"path": "web", "name": "web"}],
            "rejected": []
        }))
        .unwrap()
    };
    koko.m8_scan = Some(scan());
    koko.m8_scan_selected = vec!["api".to_string(), "web".to_string()];
    assert!(koko.scan_can_confirm_group());
    editor(&mut koko, &mut store, "rootsScanApplyMembers", &[]);
    editor(&mut koko, &mut store, "rootsScanApplyMembers", &[]);
    assert_eq!(
        frame_count(&store, "projects.add"),
        1,
        "{:?}",
        staged_texts(&store)
    );
    // A failed create settles the guard; confirming
    // again sends, and its answer settles it too.
    failed(&mut koko, &mut store, "projects.add");
    editor(&mut koko, &mut store, "rootsScanApplyMembers", &[]);
    assert_eq!(
        frame_count(&store, "projects.add"),
        2,
        "{:?}",
        staged_texts(&store)
    );
    let added: koko_protocol::projects::ProjectDetail = serde_json::from_value(json!({
        "id": "p9", "name": "group", "path": "/home/u/group",
        "kind": "group",
        "members": [{"path": "api", "name": "api"},
                    {"path": "web", "name": "web"}]
    }))
    .unwrap();
    koko.fold(&mut store, vec![LinkEvent::ProjectAdded(Box::new(added))]);
    assert!(koko.m8_scan.is_none(), "the creating scan clears");
    assert!(!koko.m8_mutation_in_flight("projects.add", "/home/u/group"));
}

#[test]
fn schedule_run_double_press_sends_once_until_its_done() {
    let mut koko = live_koko();
    let mut store = Store::default();
    m8(&mut koko, &mut store, "scheduleRun", &[Value::str("s1")]);
    m8(&mut koko, &mut store, "scheduleRun", &[Value::str("s1")]);
    assert_eq!(
        frame_count(&store, "schedules.run"),
        1,
        "a second press must not run the schedule twice: {:?}",
        staged_texts(&store)
    );
    // A different schedule's run is its own call.
    m8(&mut koko, &mut store, "scheduleRun", &[Value::str("s2")]);
    assert_eq!(frame_count(&store, "schedules.run"), 2);
    // s1's done settles s1's guard only; s2's still holds.
    done(&mut koko, &mut store, "schedules.run");
    m8(&mut koko, &mut store, "scheduleRun", &[Value::str("s2")]);
    assert_eq!(frame_count(&store, "schedules.run"), 2);
    m8(&mut koko, &mut store, "scheduleRun", &[Value::str("s1")]);
    assert_eq!(frame_count(&store, "schedules.run"), 3);
}

#[test]
fn row_delete_double_press_sends_once_until_settled() {
    let mut koko = live_koko();
    let mut store = Store::default();
    for (source, id, method) in [
        ("scheduleDelete", "s1", "schedules.delete"),
        ("noteDelete", "n1", "notes.delete"),
        ("taskDelete", "k1", "tasks.items.delete"),
    ] {
        m8(&mut koko, &mut store, source, &[Value::str(id)]);
        m8(&mut koko, &mut store, source, &[Value::str(id)]);
        assert_eq!(
            frame_count(&store, method),
            1,
            "{source} twice: {:?}",
            staged_texts(&store)
        );
    }
    // A failure settles the guard for a retry; a done
    // settles it the same way.
    failed(&mut koko, &mut store, "notes.delete");
    m8(&mut koko, &mut store, "noteDelete", &[Value::str("n1")]);
    assert_eq!(frame_count(&store, "notes.delete"), 2);
    done(&mut koko, &mut store, "tasks.items.delete");
    m8(&mut koko, &mut store, "taskDelete", &[Value::str("k1")]);
    assert_eq!(frame_count(&store, "tasks.items.delete"), 2);
}

/// A live koko whose dock is a git dock for thread t1.
fn dock_koko() -> Koko {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.dock_switch();
    koko.dock.git = Some(serde_json::from_value(json!({"is_git": true})).unwrap());
    koko
}

fn dock(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    let _ = koko.answer_dock(store, source, args);
}

#[test]
fn dock_stash_pop_double_press_pops_once_until_settled() {
    let mut koko = dock_koko();
    let mut store = Store::default();
    let pop = |koko: &mut Koko, store: &mut Store, index: f64| {
        dock(
            koko,
            store,
            "dockM7StashAction",
            &[Value::Number(index), Value::str("pop")],
        );
    };
    pop(&mut koko, &mut store, 0.0);
    pop(&mut koko, &mut store, 0.0);
    assert_eq!(
        frame_count(&store, "git.stash_pop"),
        1,
        "a second pop would pop the next stash: {:?}",
        staged_texts(&store)
    );
    // A different stash index is its own call.
    pop(&mut koko, &mut store, 1.0);
    assert_eq!(frame_count(&store, "git.stash_pop"), 2);
    // The first pop's failure settles its guard only.
    let context = format!("{}\u{1f}", koko.dock_key);
    koko.fold(
        &mut store,
        vec![LinkEvent::DockFailed {
            method: "git.stash_pop",
            context: Some(context),
            message: "boom".to_string(),
        }],
    );
    pop(&mut koko, &mut store, 1.0);
    assert_eq!(frame_count(&store, "git.stash_pop"), 2);
    pop(&mut koko, &mut store, 0.0);
    assert_eq!(frame_count(&store, "git.stash_pop"), 3);
}

#[test]
fn dock_commit_push_stash_pr_double_press_sends_once() {
    let mut koko = dock_koko();
    let mut store = Store::default();
    for (source, args, method) in [
        ("dockM7Commit", vec![Value::Bool(false)], "git.commit"),
        ("dockM7Push", vec![], "git.push"),
        ("dockM7Stash", vec![Value::Bool(false)], "git.stash_create"),
        (
            "dockM7PullAction",
            vec![Value::Number(7.0), Value::str("merge")],
            "github.pr.action",
        ),
    ] {
        dock(&mut koko, &mut store, source, &args);
        dock(&mut koko, &mut store, source, &args);
        assert_eq!(
            frame_count(&store, method),
            1,
            "{source} twice: {:?}",
            staged_texts(&store)
        );
    }
    // A different PR verb is its own call, and a settled
    // commit can be pressed again.
    dock(
        &mut koko,
        &mut store,
        "dockM7PullAction",
        &[Value::Number(7.0), Value::str("approve")],
    );
    assert_eq!(frame_count(&store, "github.pr.action"), 2);
    let context = format!("{}\u{1f}", koko.dock_key);
    koko.fold(
        &mut store,
        vec![LinkEvent::DockFailed {
            method: "git.commit",
            context: Some(context),
            message: "boom".to_string(),
        }],
    );
    dock(&mut koko, &mut store, "dockM7Commit", &[Value::Bool(false)]);
    assert_eq!(frame_count(&store, "git.commit"), 2);
}

#[test]
fn retry_turn_double_press_sends_prompt_once() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.transcript = Some(TranscriptState {
        thread_id: "t1".to_string(),
        blocks: vec![Block::User {
            id: "m1".to_string(),
            turn_id: "turn1".to_string(),
            seq: 1,
            at: String::new(),
            message: koko_protocol::transcript::UserMessage {
                parts: vec![koko_protocol::transcript::ContentPart::Text {
                    text: "hello again".to_string(),
                }],
            },
        }],
        ..TranscriptState::default()
    });
    let mut store = Store::default();
    let _ = koko.answer_shell(&mut store, "retryTurn", &[]);
    let _ = koko.answer_shell(&mut store, "retryTurn", &[]);
    let _ = koko.answer_shell(
        &mut store,
        "transcriptAction",
        &[Value::str("retry"), Value::str(""), Value::str("")],
    );
    assert_eq!(
        frame_count(&store, "hello again"),
        1,
        "both retry surfaces send once: {:?}",
        staged_texts(&store)
    );
    assert_eq!(koko.pending_sends.sends.len(), 1);
    // Once that send fails, retrying sends again.
    let message_id = koko.pending_sends.sends[0].message_id.clone();
    koko.pending_sends.fail(&message_id, "boom".to_string());
    let _ = koko.answer_shell(&mut store, "retryTurn", &[]);
    assert_eq!(frame_count(&store, "hello again"), 2);
}

#[test]
fn retry_send_resends_only_a_failed_send() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.pending_sends.add(koko_core::composer::PendingSend {
        thread_id: "t1".to_string(),
        message_id: "m1".to_string(),
        parts: vec![koko_protocol::transcript::ContentPart::Text {
            text: "hello".to_string(),
        }],
        delivery: koko_core::composer::Delivery::Send,
        state: koko_core::composer::PendingState::Sending,
        created_ms: 0,
    });
    assert!(
        koko.retry_send(&store, "m1").is_empty(),
        "a sending send already carries its message"
    );
    koko.pending_sends.fail("m1", "boom".to_string());
    assert_eq!(koko.retry_send(&store, "m1").len(), 1);
    assert!(
        koko.retry_send(&store, "m1").is_empty(),
        "the retry itself is now in flight"
    );
}
