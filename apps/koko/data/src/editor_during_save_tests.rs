//! Edit-during-save tests: an editor stays live while
//! its save is in flight, so edits made meanwhile must
//! not be lost or written against the pre-save version.
//! The dock autosave re-dirtied on edit and the next
//! tick dispatched a second write carrying the stale
//! `expected_version`, which the daemon rejects against
//! the version the first write just created; the M8
//! editor's answer closed it over the newer edits; and
//! a generated commit draft overwrote a draft edited
//! while it was being generated.

use super::*;
use koko_core::dock::{DockIntent, EditorTab, SaveState};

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

/// A live koko whose dock is thread t1's, with `a.txt`
/// open at version v1.
fn dock_koko() -> Koko {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.dock_switch();
    koko.dock.editor_tabs.push(EditorTab {
        path: "a.txt".to_string(),
        content: "base".to_string(),
        version: Some("v1".to_string()),
        ..Default::default()
    });
    koko
}

fn dock_intent(koko: &mut Koko, store: &mut Store, intent: DockIntent) -> Vec<String> {
    koko.apply_dock_intent(store, intent)
}

/// Ticks until the autosave debounce fires.
fn tick_autosave(koko: &mut Koko, store: &mut Store) -> Vec<String> {
    let mut frames = Vec::new();
    for _ in 0..koko_core::dock::AUTOSAVE_IDLE_TICKS {
        frames.extend(dock_intent(koko, store, DockIntent::EditorTick));
    }
    frames
}

fn write_frames(frames: &[String]) -> Vec<&String> {
    frames
        .iter()
        .filter(|f| f.contains("files.write"))
        .collect()
}

fn fold_write_answer(koko: &mut Koko, store: &mut Store, version: &str) {
    let context = format!("{}\u{1f}a.txt", koko.dock_key);
    koko.fold(
        store,
        vec![LinkEvent::Dock {
            method: "files.write",
            context: Some(context),
            result: Box::new(koko_client::dock::DockResult::FilesWrite(Box::new(
                koko_protocol::dock::FilesWriteResult {
                    version: version.to_string(),
                    size: 3,
                },
            ))),
        }],
    );
}

#[test]
fn edit_during_autosave_saves_newer_buffer_with_fresh_version() {
    let mut koko = dock_koko();
    let mut store = Store::default();
    dock_intent(
        &mut koko,
        &mut store,
        DockIntent::EditorEdited("one".to_string()),
    );
    let frames = tick_autosave(&mut koko, &mut store);
    assert_eq!(write_frames(&frames).len(), 1, "{frames:?}");
    assert!(
        frames[0].contains("\"expected_version\":\"v1\""),
        "{frames:?}"
    );
    assert_eq!(koko.dock.editor_tabs[0].save, SaveState::Saving);

    // Edit while the write is in flight and let the
    // debounce fire: no second write may dispatch with
    // the stale expected_version.
    dock_intent(
        &mut koko,
        &mut store,
        DockIntent::EditorEdited("two".to_string()),
    );
    let frames = tick_autosave(&mut koko, &mut store);
    assert!(
        write_frames(&frames).is_empty(),
        "second write would carry stale v1: {frames:?}"
    );
    assert_eq!(koko.dock.editor_tabs[0].save, SaveState::Dirty);

    // The first write lands at v2; the newer buffer is
    // still Dirty and saves against v2 on the next tick.
    fold_write_answer(&mut koko, &mut store, "v2");
    assert_eq!(koko.dock.editor_tabs[0].version.as_deref(), Some("v2"));
    assert_eq!(koko.dock.editor_tabs[0].save, SaveState::Dirty);
    let frames = tick_autosave(&mut koko, &mut store);
    assert_eq!(write_frames(&frames).len(), 1, "{frames:?}");
    assert!(frames[0].contains("\"content\":\"two\""), "{frames:?}");
    assert!(
        frames[0].contains("\"expected_version\":\"v2\""),
        "{frames:?}"
    );
    fold_write_answer(&mut koko, &mut store, "v3");
    assert_eq!(koko.dock.editor_tabs[0].save, SaveState::Clean);
}

#[test]
fn failed_autosave_with_newer_edits_retries_instead_of_failing() {
    let mut koko = dock_koko();
    let mut store = Store::default();
    dock_intent(
        &mut koko,
        &mut store,
        DockIntent::EditorEdited("one".to_string()),
    );
    tick_autosave(&mut koko, &mut store);
    dock_intent(
        &mut koko,
        &mut store,
        DockIntent::EditorEdited("two".to_string()),
    );
    let context = format!("{}\u{1f}a.txt", koko.dock_key);
    koko.fold(
        &mut store,
        vec![LinkEvent::DockFailed {
            method: "files.write",
            context: Some(context),
            message: "disk full".to_string(),
        }],
    );
    // The failure names the "one" write, not the newer
    // buffer: it stays Dirty and the tick retries it
    // against v1, which the failed write never bumped.
    assert_eq!(koko.dock.editor_tabs[0].save, SaveState::Dirty);
    let frames = tick_autosave(&mut koko, &mut store);
    assert_eq!(write_frames(&frames).len(), 1, "{frames:?}");
    assert!(frames[0].contains("\"content\":\"two\""), "{frames:?}");
    assert!(
        frames[0].contains("\"expected_version\":\"v1\""),
        "{frames:?}"
    );
}

#[test]
fn failed_autosave_without_newer_edits_stays_failed() {
    let mut koko = dock_koko();
    let mut store = Store::default();
    dock_intent(
        &mut koko,
        &mut store,
        DockIntent::EditorEdited("one".to_string()),
    );
    tick_autosave(&mut koko, &mut store);
    let context = format!("{}\u{1f}a.txt", koko.dock_key);
    koko.fold(
        &mut store,
        vec![LinkEvent::DockFailed {
            method: "files.write",
            context: Some(context),
            message: "disk full".to_string(),
        }],
    );
    assert_eq!(koko.dock.editor_tabs[0].save, SaveState::Failed);
    // And the guard settled: editing and ticking saves again.
    dock_intent(
        &mut koko,
        &mut store,
        DockIntent::EditorEdited("two".to_string()),
    );
    let frames = tick_autosave(&mut koko, &mut store);
    assert_eq!(write_frames(&frames).len(), 1, "{frames:?}");
}

#[test]
fn unsent_autosave_stays_dirty_not_saving() {
    // No thread/project context: nothing dispatches, so
    // the tab must not wedge in Saving.
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.dock_key = koko.dock_context().key();
    koko.dock.editor_tabs.push(EditorTab {
        path: "a.txt".to_string(),
        content: "base".to_string(),
        version: Some("v1".to_string()),
        ..Default::default()
    });
    dock_intent(
        &mut koko,
        &mut store,
        DockIntent::EditorEdited("one".to_string()),
    );
    let frames = tick_autosave(&mut koko, &mut store);
    assert!(write_frames(&frames).is_empty(), "{frames:?}");
    assert_eq!(koko.dock.editor_tabs[0].save, SaveState::Dirty);
}

#[test]
fn generated_commit_draft_keeps_draft_edited_meanwhile() {
    let mut koko = dock_koko();
    let mut store = Store::default();
    dock_intent(
        &mut koko,
        &mut store,
        DockIntent::EditCommitDraft("wip".to_string()),
    );
    let frames = dock_intent(&mut koko, &mut store, DockIntent::RequestCommitDraft);
    assert_eq!(
        frames
            .iter()
            .filter(|f| f.contains("git.commit_draft"))
            .count(),
        1,
        "{frames:?}"
    );
    // A second ask while one is in flight sends nothing.
    let frames = dock_intent(&mut koko, &mut store, DockIntent::RequestCommitDraft);
    assert!(
        frames.iter().all(|f| !f.contains("git.commit_draft")),
        "{frames:?}"
    );
    // Editing meanwhile makes the answer stale.
    dock_intent(
        &mut koko,
        &mut store,
        DockIntent::EditCommitDraft("my own words".to_string()),
    );
    let context = format!("{}\u{1f}", koko.dock_key);
    koko.fold(
        &mut store,
        vec![LinkEvent::Dock {
            method: "git.commit_draft",
            context: Some(context),
            result: Box::new(koko_client::dock::DockResult::GitCommitDraft(Box::new(
                koko_protocol::dock::GitCommitDraftResult {
                    message: "generated".to_string(),
                },
            ))),
        }],
    );
    assert_eq!(koko.dock.commit_draft, "my own words");
    // The ask settled, so asking again works and its
    // answer lands when the draft is untouched.
    let frames = dock_intent(&mut koko, &mut store, DockIntent::RequestCommitDraft);
    assert_eq!(
        frames
            .iter()
            .filter(|f| f.contains("git.commit_draft"))
            .count(),
        1,
        "{frames:?}"
    );
    let context = format!("{}\u{1f}", koko.dock_key);
    koko.fold(
        &mut store,
        vec![LinkEvent::Dock {
            method: "git.commit_draft",
            context: Some(context),
            result: Box::new(koko_client::dock::DockResult::GitCommitDraft(Box::new(
                koko_protocol::dock::GitCommitDraftResult {
                    message: "generated".to_string(),
                },
            ))),
        }],
    );
    assert_eq!(koko.dock.commit_draft, "generated");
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

#[test]
fn m8_edit_during_note_save_keeps_editor_and_adopts_revision() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.m8.notes = vec![
        serde_json::from_value(json!({
            "id": "n1", "scope": "global", "title": "First", "revision": 4
        }))
        .unwrap(),
    ];
    editor(
        &mut koko,
        &mut store,
        "m8EditorOpen",
        &[Value::str("note"), Value::str("n1")],
    );
    koko.m8_editor.loading = false;
    koko.m8_editor.body = "body".to_string();
    editor(&mut koko, &mut store, "m8EditorSave", &[]);
    // Edit while the save is in flight: its answer must
    // not close the editor over the newer draft.
    editor(
        &mut koko,
        &mut store,
        "m8EditorEdit",
        &[Value::str("title"), Value::str("First, edited")],
    );
    done(&mut koko, &mut store, "notes.update");
    assert_eq!(koko.m8_editor.kind, "note");
    assert_eq!(koko.m8_editor.title, "First, edited");
    assert!(koko.m8_editor.saved_revision_pending);
    // The re-listed row carries the bumped revision;
    // adopting it keeps the next save off the stale one.
    koko.fold(
        &mut store,
        vec![LinkEvent::Notes(Box::new(
            serde_json::from_value(json!({"notes": [{
                "id": "n1", "scope": "global", "title": "First", "revision": 5
            }]}))
            .unwrap(),
        ))],
    );
    assert_eq!(koko.m8_editor.revision, 5);
    assert!(!koko.m8_editor.saved_revision_pending);
    // Saving the newer draft now closes on its answer.
    editor(&mut koko, &mut store, "m8EditorSave", &[]);
    done(&mut koko, &mut store, "notes.update");
    assert_eq!(koko.m8_editor.kind, "", "saved editor closes");
}

#[test]
fn m8_unedited_save_still_closes_and_create_closes_over_edits() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.m8_editor.kind = "tags".to_string();
    koko.m8_editor.id = "t1".to_string();
    koko.m8_editor.title = "wip".to_string();
    editor(&mut koko, &mut store, "m8EditorSave", &[]);
    koko.fold(
        &mut store,
        vec![LinkEvent::ThreadUpdated {
            thread: Box::new(serde_json::from_value(json!({"id": "t1", "title": "T"})).unwrap()),
            org: Box::new(serde_json::from_value(json!({"id": "t1"})).unwrap()),
        }],
    );
    assert_eq!(koko.m8_editor.kind, "", "unedited save closes");

    // A schedule create has no id to update: staying
    // open would let a second save duplicate it, so it
    // closes even over edits made during the save.
    koko.m8_editor.kind = "schedule".to_string();
    koko.m8_editor.title = "Morning".to_string();
    koko.m8_editor.body = "Summarize".to_string();
    koko.m8_editor.project_id = "p1".to_string();
    koko.m8_editor.time = "09:00".to_string();
    koko.m8_editor.timing_kind = "daily".to_string();
    editor(&mut koko, &mut store, "m8EditorSave", &[]);
    editor(
        &mut koko,
        &mut store,
        "m8EditorEdit",
        &[Value::str("title"), Value::str("Morning, edited")],
    );
    done(&mut koko, &mut store, "schedules.create");
    assert_eq!(koko.m8_editor.kind, "", "create closes");
}
