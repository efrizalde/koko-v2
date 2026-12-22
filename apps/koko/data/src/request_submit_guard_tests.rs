//! Request-card submit guards: the decline note, the
//! secret-card value, and the pasted login code were
//! consumed before the send they rode on was known to
//! have issued. A second decline press queued the note
//! twice behind the first decline; a secret submit the
//! answer floor / an in-flight answer / a dropped
//! offline frame refused cleared the typed secret with
//! nothing sent; a login code submitted with no live
//! card (or offline) vanished the same way, unlike the
//! callback address beside it. The secret-store strip
//! had no in-flight guard at all, so a double confirm
//! stored the same secret twice and the second
//! failure could paint over the first success. Drafts
//! now clear only once a frame issued, the note queues
//! only behind an issued decline, and the store holds
//! its guard only while its own call is in flight.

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

fn with_card(koko: &mut Koko) {
    let mut state = TranscriptState::new("t1");
    state
        .pending_approvals
        .push(koko_protocol::transcript::ApprovalRequest {
            id: "a1".to_string(),
            thread_id: "t1".to_string(),
            tool_name: "Bash".to_string(),
            ..Default::default()
        });
    koko.transcript = Some(state);
    koko.selected_id = Some("t1".to_string());
    koko.requests_sync();
}

fn count(frames: &[String], needle: &str) -> usize {
    frames.iter().filter(|frame| frame.contains(needle)).count()
}

#[test]
fn decline_note_queues_once_behind_the_decline() {
    let mut koko = live_koko();
    with_card(&mut koko);
    let store = Store::default();
    koko.requests.decline_open = true;
    koko.requests.decline_note = "use the other file".to_string();
    let first = koko.requests_decline_submit(&store);
    assert_eq!(count(&first, "approvals.respond"), 1, "{first:?}");
    assert_eq!(count(&first, "queue.add"), 1, "{first:?}");
    assert!(koko.requests.decline_note.is_empty());
    assert!(!koko.requests.decline_open);
    // A second press before the re-render declines and
    // queues nothing more.
    let second = koko.requests_decline_submit(&store);
    assert!(second.is_empty(), "{second:?}");
    assert_eq!(koko.composer.queue.items.len(), 1);
}

#[test]
fn decline_while_sending_queues_nothing_and_keeps_the_note() {
    let mut koko = live_koko();
    with_card(&mut koko);
    let store = Store::default();
    // An answer for this card is already in flight.
    koko.requests.sending_id = "a1".to_string();
    koko.requests.decline_open = true;
    koko.requests.decline_note = "not that way".to_string();
    assert!(koko.requests_decline_submit(&store).is_empty());
    assert!(koko.composer.queue.items.is_empty());
    assert_eq!(koko.requests.decline_note, "not that way");
    assert!(koko.requests.decline_open);
}

#[test]
fn offline_decline_keeps_the_note_for_the_retry() {
    let mut koko = Koko::default();
    with_card(&mut koko);
    let store = Store::default();
    koko.requests.decline_open = true;
    koko.requests.decline_note = "wait for me".to_string();
    assert!(koko.requests_decline_submit(&store).is_empty());
    assert!(koko.composer.queue.items.is_empty());
    assert_eq!(koko.requests.decline_note, "wait for me");
    assert!(koko.requests.decline_open);
}

#[test]
fn secret_submit_clears_only_once_a_frame_issued() {
    let store = Store::default();
    // Refused while an answer is already sending.
    let mut koko = live_koko();
    with_card(&mut koko);
    koko.requests.sending_id = "a1".to_string();
    koko.requests.secret_value = "hunter2".to_string();
    assert!(koko.secret_submit(&store).is_empty());
    assert_eq!(koko.requests.secret_value, "hunter2");
    // Dropped offline.
    let mut koko = Koko::default();
    with_card(&mut koko);
    koko.requests.secret_value = "hunter2".to_string();
    assert!(koko.secret_submit(&store).is_empty());
    assert_eq!(koko.requests.secret_value, "hunter2");
    // A live submit sends and clears.
    let mut koko = live_koko();
    with_card(&mut koko);
    koko.requests.secret_value = "hunter2".to_string();
    let frames = koko.secret_submit(&store);
    assert_eq!(count(&frames, "approvals.respond"), 1, "{frames:?}");
    assert!(koko.requests.secret_value.is_empty());
}

#[test]
fn login_code_clears_only_once_a_frame_issued() {
    let store = Store::default();
    // No live card names nothing to paste into.
    let mut koko = live_koko();
    koko.requests.code_text = "123456".to_string();
    assert!(koko.login_submit_code(&store).is_empty());
    assert_eq!(koko.requests.code_text, "123456");
    // Dropped offline.
    let mut koko = Koko::default();
    with_card(&mut koko);
    koko.requests.code_text = "123456".to_string();
    assert!(koko.login_submit_code(&store).is_empty());
    assert_eq!(koko.requests.code_text, "123456");
    // A live submit sends and clears.
    let mut koko = live_koko();
    with_card(&mut koko);
    koko.requests.code_text = "123456".to_string();
    let frames = koko.login_submit_code(&store);
    assert_eq!(count(&frames, "requests.act"), 1, "{frames:?}");
    assert!(koko.requests.code_text.is_empty());
}

#[test]
fn secret_store_confirm_sends_once_until_it_settles() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.draft_project_id = Some("p1".to_string());
    koko.requests.manual_secret = true;
    koko.requests.manual_value = "hunter2".to_string();
    koko.requests.secret_name = "API_KEY".to_string();
    koko.requests.secret_file = ".env.local".to_string();
    let first = koko.secret_confirm(&store);
    assert_eq!(count(&first, "secrets.store"), 1, "{first:?}");
    assert!(
        koko.secret_confirm(&store).is_empty(),
        "second confirm stores nothing twice"
    );
    // Its failure re-enables the strip for a retry.
    koko.requests_on_surface_failed("secrets.store#1", "boom");
    assert!(!koko.requests.secret_storing);
    assert_eq!(count(&koko.secret_confirm(&store), "secrets.store"), 1);
    // Its success settles the strip as before.
    koko.requests_on_surface("secrets.store#2", &json!({"gitignore_updated": false}));
    assert!(!koko.requests.secret_storing);
    assert!(!koko.requests.manual_secret);
    assert!(koko.requests.manual_value.is_empty());
}

#[test]
fn offline_secret_store_holds_no_guard() {
    let mut koko = Koko::default();
    let store = Store::default();
    koko.draft_project_id = Some("p1".to_string());
    koko.requests.manual_secret = true;
    koko.requests.manual_value = "hunter2".to_string();
    koko.requests.secret_name = "API_KEY".to_string();
    koko.requests.secret_file = ".env.local".to_string();
    assert!(koko.secret_confirm(&store).is_empty());
    assert!(
        !koko.requests.secret_storing,
        "a dropped confirm must not wedge the strip"
    );
}
