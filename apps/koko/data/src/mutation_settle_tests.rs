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
//! (or a snooze) sent a second mutation.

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
    let offer: koko_protocol::projects::TidyOffer =
        serde_json::from_value(json!({"stale": ["a"], "offer": true})).unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::NotesTidyOffer(Box::new(offer))));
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
