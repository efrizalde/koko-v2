//! Stale-editor save tests: an editor whose target never
//! loaded (stale id at open), is still loading, or was
//! deleted under it must not save its blank/default draft
//! over the real record. Plus bogus-id detail arms and
//! non-canonical root row keys, which must act on nothing.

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

#[test]
fn save_note_while_loading_sends_nothing() {
    // Title comes from the list, body only from the detail
    // fetch: saving mid-load used to write the empty body
    // over the real one.
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.id = "n1".to_string();
    koko.m8_editor.title = "Groceries".to_string();
    koko.m8_editor.loading = true;
    koko.save_m8_editor(&mut store);
    assert!(staged_texts(&store).is_empty());
    assert!(
        koko.m8_editor.problems.contains("Still loading"),
        "{}",
        koko.m8_editor.problems
    );
    // Once the detail lands, the same save sends.
    koko.m8_editor.loading = false;
    koko.m8_editor.body = "milk".to_string();
    koko.save_m8_editor(&mut store);
    let frames = staged_texts(&store);
    assert_eq!(frames.len(), 1);
    assert!(frames[0].contains("notes.update"), "{frames:?}");
}

#[test]
fn save_note_deleted_under_editor_sends_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.id = "n1".to_string();
    koko.m8_editor.title = "Groceries".to_string();
    koko.m8_editor.loading = true;
    koko.fold(
        &mut store,
        vec![LinkEvent::NoteDetail(Box::new(
            serde_json::from_value(json!({ "note": null })).unwrap(),
        ))],
    );
    assert!(!koko.m8_editor.loading);
    koko.save_m8_editor(&mut store);
    assert!(staged_texts(&store).is_empty());
    assert!(
        koko.m8_editor.problems.contains("no longer available"),
        "{}",
        koko.m8_editor.problems
    );
}

#[test]
fn save_note_and_tags_with_empty_id_send_nothing() {
    for kind in ["note", "tags"] {
        let mut koko = live_koko();
        let mut store = Store::default();
        koko.m8_editor.kind = kind.to_string();
        koko.m8_editor.title = "Groceries".to_string();
        koko.save_m8_editor(&mut store);
        assert!(staged_texts(&store).is_empty(), "{kind}");
        assert!(
            koko.m8_editor.problems.contains("no longer available"),
            "{kind}: {}",
            koko.m8_editor.problems
        );
    }
}

#[test]
fn save_roots_for_stale_project_sends_nothing() {
    // Opened for a project the list no longer holds: the
    // draft is unloaded, and applying it at revision 0
    // could wipe the real root list.
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_editor.id = "p-gone".to_string();
    koko.m8_editor.roots = vec![koko_protocol::projects::RootDraft {
        id: None,
        path: "/a/docs".to_string(),
        alias: None,
        access: Default::default(),
    }];
    koko.save_m8_editor(&mut store);
    assert!(staged_texts(&store).is_empty());
    assert!(
        koko.m8_editor.problems.contains("no longer available"),
        "{}",
        koko.m8_editor.problems
    );
    // The loaded project saves as before.
    koko.m8.projects = vec![
        serde_json::from_value(json!({ "id": "p-gone", "name": "One", "path": "/one" })).unwrap(),
    ];
    koko.save_m8_editor(&mut store);
    let frames = staged_texts(&store);
    assert_eq!(frames.len(), 1);
    assert!(frames[0].contains("projects.roots.apply"), "{frames:?}");
}

#[test]
fn save_task_for_stale_task_sends_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.m8_editor.kind = "task".to_string();
    koko.m8_editor.id = "t-gone".to_string();
    koko.m8_editor.title = "Ship it".to_string();
    koko.save_m8_editor(&mut store);
    assert!(staged_texts(&store).is_empty());
    assert!(
        koko.m8_editor.problems.contains("no longer available"),
        "{}",
        koko.m8_editor.problems
    );
    koko.m8.tasks = vec![
        serde_json::from_value(json!({
            "id": "t-gone", "key": "ADE-1", "scope": "global",
            "title": "Ship it", "status": "todo", "priority": 2
        }))
        .unwrap(),
    ];
    koko.save_m8_editor(&mut store);
    let frames = staged_texts(&store);
    assert_eq!(frames.len(), 1);
    assert!(frames[0].contains("tasks.items.update"), "{frames:?}");
}

#[test]
fn save_and_preview_stale_schedule_send_nothing() {
    // Id set but base never loaded: a defaulted draft would
    // rewrite provider/machine/timing unseen.
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.m8_editor.kind = "schedule".to_string();
    koko.m8_editor.id = "s-gone".to_string();
    koko.m8_editor.title = "Morning".to_string();
    koko.m8_editor.body = "Summarize".to_string();
    koko.m8_editor.project_id = "p1".to_string();
    koko.m8_editor.time = "09:00".to_string();
    koko.m8_editor.timing_kind = "daily".to_string();
    assert!(koko.schedule_editor_draft().is_none());
    koko.save_m8_editor(&mut store);
    koko.answer_m8_editor(&mut store, "m8SchedulePreview", &[]);
    assert!(staged_texts(&store).is_empty());
    assert!(
        koko.m8_editor.problems.contains("no longer available"),
        "{}",
        koko.m8_editor.problems
    );
    // A new schedule (empty id) still drafts and creates.
    koko.m8_editor.id.clear();
    assert!(koko.schedule_editor_draft().is_some());
    koko.save_m8_editor(&mut store);
    let frames = staged_texts(&store);
    assert_eq!(frames.len(), 1);
    assert!(frames[0].contains("schedules.create"), "{frames:?}");
}

#[test]
fn project_map_bogus_id_keeps_retry_confirm() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.m8_detail_kind = "members".to_string();
    koko.m8_detail_project = "p1".to_string();
    koko.m8_retry_confirm = true;
    for args in [vec![], vec![Value::str("")], vec![Value::str("  ")]] {
        koko.answer_m8_editor(&mut store, "projectMap", &args);
        assert!(koko.m8_retry_confirm, "{args:?} dismissed the confirm");
        assert_eq!(koko.m8_detail_kind, "members");
        assert_eq!(koko.m8_detail_project, "p1");
    }
    assert!(staged_texts(&store).is_empty());
    // A real map open still clears the confirm and switches.
    koko.answer_m8_editor(&mut store, "projectMap", &[Value::str("p1")]);
    assert!(!koko.m8_retry_confirm);
    assert_eq!(koko.m8_detail_kind, "map");
    let frames = staged_texts(&store);
    assert_eq!(frames.len(), 1);
    assert!(frames[0].contains("projects.map"), "{frames:?}");
}

#[test]
fn whitespace_ids_open_no_detail() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.m8_tidy_project = "p1".to_string();
    for (source, args) in [
        ("scheduleRuns", vec![Value::str("  ")]),
        ("tidyCheck", vec![Value::str(" ")]),
        ("projectMembers", vec![Value::str("\t")]),
    ] {
        koko.answer_m8(&mut store, source, &args);
        koko.answer_m8_editor(&mut store, source, &args);
    }
    assert_eq!(koko.m8_schedule_detail_id, "");
    assert_eq!(koko.m8_tidy_project, "p1", "tidy offer target kept");
    assert_eq!(koko.m8_detail_kind, "");
    assert!(staged_texts(&store).is_empty());
}

#[test]
fn roots_index_keys_must_be_canonical() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let root = |path: &str| koko_protocol::projects::RootDraft {
        id: None,
        path: path.to_string(),
        alias: None,
        access: koko_protocol::projects::RootAccess::ReadOnly,
    };
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_editor.roots = vec![root("/a"), root("/b")];
    for bogus in ["+0", "00", " 0", "0 ", "-0", "0.0"] {
        koko.answer_m8_editor(&mut store, "rootsRemove", &[Value::str(bogus)]);
        assert_eq!(koko.m8_editor.roots.len(), 2, "{bogus:?} removed a root");
    }
    koko.answer_m8_editor(&mut store, "rootsToggleAccess", &[Value::str("+1")]);
    assert_eq!(
        koko.m8_editor.roots[1].access,
        koko_protocol::projects::RootAccess::ReadOnly,
        "bogus key widened access"
    );
    koko.answer_m8_editor(&mut store, "rootsRemove", &[Value::str("0")]);
    assert_eq!(koko.m8_editor.roots.len(), 1);
    assert_eq!(koko.m8_editor.roots[0].path, "/b");
}

#[test]
fn roots_browse_pick_whitespace_keeps_typed_path() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_editor.body = "/keep".to_string();
    koko.m8_editor.problems = "keep me".to_string();
    koko.answer_m8_editor(&mut store, "rootsBrowsePick", &[Value::str("  ")]);
    assert_eq!(koko.m8_editor.body, "/keep");
    assert_eq!(koko.m8_editor.problems, "keep me");
    assert!(staged_texts(&store).is_empty());
    koko.answer_m8_editor(&mut store, "rootsBrowsePick", &[Value::str("/real")]);
    assert_eq!(koko.m8_editor.body, "/real");
    let frames = staged_texts(&store);
    assert_eq!(frames.len(), 1);
    assert!(frames[0].contains("projects.browse"), "{frames:?}");
}
