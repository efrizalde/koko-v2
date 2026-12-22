//! Editor save settle tests: a mutation answer closes the
//! editor only when it settles that editor's own save. The
//! done event names just the method, and the same methods
//! ride other surfaces (pin/org share the tags save's
//! `threads.update`, whose answer is a `ThreadUpdated`,
//! not a done), so an unrelated or superseded answer used
//! to wipe the open editor and its unsaved draft — and
//! the tags save's own answer never closed it at all.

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

fn editor(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    let _ = koko.answer_m8_editor(store, source, args).unwrap();
}

fn done(koko: &mut Koko, store: &mut Store, method: &str) {
    koko.fold(
        store,
        vec![LinkEvent::M8CallDone {
            method: method.to_string(),
        }],
    );
}

/// A `threads.update` answer: pin, org, and the tags save
/// all land here, never as `M8CallDone`.
fn thread_updated(koko: &mut Koko, store: &mut Store, id: &str) {
    koko.fold(
        store,
        vec![LinkEvent::ThreadUpdated {
            thread: Box::new(serde_json::from_value(json!({"id": id, "title": "Thread"})).unwrap()),
            org: Box::new(serde_json::from_value(json!({"id": id})).unwrap()),
        }],
    );
}

fn open_note(koko: &mut Koko, store: &mut Store, id: &str, title: &str) {
    editor(
        koko,
        store,
        "m8EditorOpen",
        &[Value::str("note"), Value::str(id)],
    );
    // The detail fetch is still out; settle it by hand so
    // the editor holds a saveable draft.
    koko.m8_editor.loading = false;
    koko.m8_editor.title = title.to_string();
    koko.m8_editor.body = "body".to_string();
}

fn open_tags(koko: &mut Koko, store: &mut Store, id: &str, title: &str) {
    editor(
        koko,
        store,
        "m8EditorOpen",
        &[Value::str("tags"), Value::str(id)],
    );
    editor(
        koko,
        store,
        "m8EditorEdit",
        &[Value::str("title"), Value::str(title)],
    );
}

#[test]
fn unrelated_threads_update_keeps_tags_editor() {
    let mut koko = live_koko();
    let mut store = Store::default();
    open_tags(&mut koko, &mut store, "t1", "wip, tags");
    // Pinning another thread rides the same threads.update
    // the tags save uses; its answer is not the save's.
    editor(
        &mut koko,
        &mut store,
        "pinThread",
        &[Value::str("t2"), Value::Bool(true)],
    );
    thread_updated(&mut koko, &mut store, "t2");
    assert_eq!(koko.m8_editor.kind, "tags");
    assert_eq!(koko.m8_editor.id, "t1");
    assert_eq!(koko.m8_editor.title, "wip, tags");
    // The tags save's own answer closes it.
    editor(&mut koko, &mut store, "m8EditorSave", &[]);
    thread_updated(&mut koko, &mut store, "t1");
    assert_eq!(koko.m8_editor.kind, "", "saved editor closes");
}

#[test]
fn pin_issued_before_tags_save_settles_first() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // Pin first, then open and save tags: answers settle
    // in issue order, so the pin's answer must not consume
    // the save's settle and close the editor early.
    editor(
        &mut koko,
        &mut store,
        "pinThread",
        &[Value::str("t2"), Value::Bool(true)],
    );
    open_tags(&mut koko, &mut store, "t1", "wip");
    editor(&mut koko, &mut store, "m8EditorSave", &[]);
    thread_updated(&mut koko, &mut store, "t2");
    assert_eq!(koko.m8_editor.kind, "tags", "pin answer settles pin");
    thread_updated(&mut koko, &mut store, "t1");
    assert_eq!(koko.m8_editor.kind, "", "save answer closes");
}

#[test]
fn stale_note_save_done_keeps_newer_editor() {
    let mut koko = live_koko();
    let mut store = Store::default();
    open_note(&mut koko, &mut store, "n1", "First");
    editor(&mut koko, &mut store, "m8EditorSave", &[]);
    // Switch editors before the save answers: the answer
    // settles the note, not the draft now open.
    editor(
        &mut koko,
        &mut store,
        "m8EditorOpen",
        &[Value::str("task"), Value::str("k1")],
    );
    editor(
        &mut koko,
        &mut store,
        "m8EditorEdit",
        &[Value::str("title"), Value::str("draft task")],
    );
    done(&mut koko, &mut store, "notes.update");
    assert_eq!(koko.m8_editor.kind, "task");
    assert_eq!(koko.m8_editor.id, "k1");
    assert_eq!(koko.m8_editor.title, "draft task");
}

#[test]
fn double_save_second_done_keeps_reopened_editor() {
    let mut koko = live_koko();
    let mut store = Store::default();
    open_note(&mut koko, &mut store, "n1", "First");
    editor(&mut koko, &mut store, "m8EditorSave", &[]);
    editor(&mut koko, &mut store, "m8EditorSave", &[]);
    done(&mut koko, &mut store, "notes.update");
    assert_eq!(koko.m8_editor.kind, "", "first answer closes");
    // Reopen the same note and draft afresh; the second
    // save's answer already has its editor settled and
    // must not wipe this one.
    open_note(&mut koko, &mut store, "n1", "Second draft");
    done(&mut koko, &mut store, "notes.update");
    assert_eq!(koko.m8_editor.kind, "note");
    assert_eq!(koko.m8_editor.title, "Second draft");
}

#[test]
fn failed_tags_save_then_pin_answer_keeps_editor() {
    let mut koko = live_koko();
    let mut store = Store::default();
    open_tags(&mut koko, &mut store, "t1", "wip");
    editor(&mut koko, &mut store, "m8EditorSave", &[]);
    koko.fold(
        &mut store,
        vec![LinkEvent::M8CallFailed {
            method: "threads.update".to_string(),
            message: "boom".to_string(),
        }],
    );
    assert_eq!(koko.m8_editor.kind, "tags", "failed save keeps draft");
    // The failed save settles nothing later: a pin's answer
    // must not close the editor the failure left open.
    editor(
        &mut koko,
        &mut store,
        "pinThread",
        &[Value::str("t2"), Value::Bool(true)],
    );
    thread_updated(&mut koko, &mut store, "t2");
    assert_eq!(koko.m8_editor.kind, "tags");
    assert_eq!(koko.m8_editor.title, "wip");
}

#[test]
fn unsent_and_disconnected_saves_settle_nothing() {
    // Save while not live: the call drops unsent, so no
    // answer is owed and a later same-method answer (from
    // any surface) is not this editor's.
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.id = "n1".to_string();
    koko.m8_editor.title = "Draft".to_string();
    koko.save_m8_editor(&mut store);
    done(&mut koko, &mut store, "notes.update");
    assert_eq!(koko.m8_editor.kind, "note");
    assert_eq!(koko.m8_editor.title, "Draft");

    // Save live, then the socket drops and reconnects: the
    // in-flight save died with it and settles nothing.
    let mut koko = live_koko();
    let mut store = Store::default();
    open_note(&mut koko, &mut store, "n1", "Draft");
    editor(&mut koko, &mut store, "m8EditorSave", &[]);
    koko.fold(
        &mut store,
        vec![LinkEvent::Live {
            subscription_id: "s2".to_string(),
            head_seq: 9,
        }],
    );
    done(&mut koko, &mut store, "notes.update");
    assert_eq!(koko.m8_editor.kind, "note");
    assert_eq!(koko.m8_editor.title, "Draft");
}
