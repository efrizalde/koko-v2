//! Dock Notes panel rows and open action.

use super::*;
use crate::shell_ui::ShellPanel;

fn note(id: &str, extra: serde_json::Value) -> koko_protocol::projects::NoteSummary {
    let mut value = json!({
        "id": id, "scope": "global", "title": id, "preview": "body",
        "updated_at": "2026-12-19T00:00:00Z", "revision": 2
    });
    value
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    serde_json::from_value(value).unwrap()
}

fn dock_koko() -> Koko {
    let mut koko = Koko {
        projects: vec![
            serde_json::from_value(json!({"id": "p1", "name": "Alpha", "path": "/a"})).unwrap(),
            serde_json::from_value(json!({"id": "p2", "name": "Beta", "path": "/b"})).unwrap(),
        ],
        threads: vec![
            serde_json::from_value(json!({
                "id": "t1", "project_id": "p1", "coordinator_project_id": "p2",
                "title": "Fix parser", "status": "idle",
                "provider": { "kind": "claude-code" }
            }))
            .unwrap(),
        ],
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.shell.dock.panels = vec![ShellPanel::Notes];
    koko.shell.dock.active_panel = ShellPanel::Notes;
    koko
}

#[test]
fn dock_notes_rows_scope_sort_and_labels() {
    let mut koko = dock_koko();
    koko.m8.notes = vec![
        note("global-old", json!({})),
        note(
            "project-new",
            json!({"scope": "project", "project_id": "p1",
                   "updated_at": "2026-12-19T03:00:00Z", "title": "  ",
                   "checklist": {"done": 1, "total": 3}}),
        ),
        note(
            "brief",
            json!({"scope": "project", "project_id": "p2",
                   "project_role": "brief", "pinned": true,
                   "updated_at": "2026-12-19T01:00:00Z"}),
        ),
        note(
            "thread-note",
            json!({"scope": "thread", "thread_id": "t1",
                   "updated_at": "2026-12-19T02:00:00Z"}),
        ),
        // Out of scope for this dock: other project/thread,
        // unknown scope, and soft-deleted.
        note(
            "other-project",
            json!({"scope": "project", "project_id": "p9"}),
        ),
        note(
            "other-thread",
            json!({"scope": "thread", "thread_id": "t9"}),
        ),
        note("unknown", json!({"scope": "future"})),
        note(
            "gone",
            json!({"deleted_at": "2026-12-19T04:00:00Z", "pinned": true}),
        ),
    ];
    let rows = koko.shell_dock_rows();
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    // Pinned first, then most recently updated.
    assert_eq!(ids, ["brief", "project-new", "thread-note", "global-old"]);
    assert!(rows.iter().all(|r| r.kind == "note" && r.action == "open"));
    assert_eq!(rows[0].test_id, "dock-note-brief");
    assert_eq!(rows[0].detail, "Project brief \u{b7} Beta \u{b7} body");
    assert_eq!(rows[0].badge, "Pinned");
    assert_eq!(rows[1].title, "Untitled note");
    assert_eq!(rows[1].detail, "Project \u{b7} Alpha \u{b7} body");
    assert_eq!(rows[1].badge, "1/3");
    assert_eq!(rows[2].detail, "This thread \u{b7} body");
    assert_eq!(rows[3].detail, "Global \u{b7} body");
}

#[test]
fn dock_notes_empty_when_nothing_in_scope() {
    let mut koko = dock_koko();
    // Answered list, nothing in scope: no rows, so the
    // contract renders its loaded-empty copy.
    koko.m8.fold_notes(vec![note(
        "other",
        json!({"scope": "project", "project_id": "p9"}),
    )]);
    assert!(koko.shell_dock_rows().is_empty());
    koko.m8.fold_notes(Vec::new());
    assert!(koko.shell_dock_rows().is_empty());
}

fn fold_notes_answer(koko: &mut Koko, notes: serde_json::Value) {
    koko.fold(
        &mut Store::default(),
        vec![LinkEvent::Notes(Box::new(
            serde_json::from_value(json!({ "notes": notes })).unwrap(),
        ))],
    );
}

#[test]
fn dock_notes_loading_until_first_list_answers() {
    let mut koko = dock_koko();
    // Pre-load: one inert loading row, never the empty copy.
    let rows = koko.shell_dock_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "notes-loading");
    assert_eq!(rows[0].test_id, "dock-notes-loading");
    assert_eq!(rows[0].title, "Loading notes\u{2026}");
    assert_eq!(rows[0].kind, "status");
    assert_eq!(rows[0].action, "");
    let mut store = Store::default();
    koko.shell_dock_content_action(&mut store, &rows[0].id, &rows[0].action, &rows[0].value);
    assert_eq!(koko.m8_editor.kind, "", "loading row opens nothing");
    assert_ne!(koko.shell.rail_page, "notes");

    // An empty answer settles the load: no rows, which is the
    // contract's "No notes for this thread yet." state.
    fold_notes_answer(&mut koko, json!([]));
    assert!(koko.m8.notes_loaded);
    assert!(koko.shell_dock_rows().is_empty());

    // A later answer with notes shows the note rows.
    fold_notes_answer(
        &mut koko,
        json!([{
            "id": "n1", "scope": "global", "title": "Plan",
            "preview": "body", "updated_at": "2026-12-19T00:00:00Z",
            "revision": 2
        }]),
    );
    let rows = koko.shell_dock_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "n1");
    assert_eq!(rows[0].kind, "note");
    assert_eq!(rows[0].action, "open");
}

#[test]
fn dock_notes_failed_list_shows_error_until_a_list_answers() {
    let mut koko = dock_koko();
    koko.fold(
        &mut Store::default(),
        vec![LinkEvent::M8CallFailed {
            method: "notes.list".to_string(),
            message: "daemon gone".to_string(),
        }],
    );
    let rows = koko.shell_dock_rows();
    assert_eq!(rows.len(), 1, "failure settles, no loading line");
    assert_eq!(rows[0].id, "notes-error");
    assert_eq!(rows[0].test_id, "dock-notes-error");
    assert_eq!(rows[0].title, "Couldn't load notes.");
    assert_eq!(rows[0].detail, "daemon gone");
    assert_eq!(rows[0].action, "");

    // Notes already folded stay visible over a re-list failure.
    fold_notes_answer(
        &mut koko,
        json!([{
            "id": "n1", "scope": "global", "title": "Plan",
            "preview": "body", "updated_at": "2026-12-19T00:00:00Z",
            "revision": 2
        }]),
    );
    assert_eq!(koko.m8.notes_error, "", "answer clears failure");
    koko.fold(
        &mut Store::default(),
        vec![LinkEvent::M8CallFailed {
            method: "notes.list".to_string(),
            message: "daemon gone".to_string(),
        }],
    );
    let rows = koko.shell_dock_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "n1");
}

#[test]
fn dock_note_open_loads_editor_and_bogus_id_opens_nothing() {
    let mut koko = dock_koko();
    koko.m8.notes = vec![note("n1", json!({"title": "Plan"}))];
    let mut store = Store::default();
    koko.shell_dock_content_action(&mut store, "bogus", "open", "");
    assert_eq!(koko.m8_editor.kind, "");
    assert_ne!(koko.shell.rail_page, "notes");

    koko.shell_dock_content_action(&mut store, "n1", "open", "");
    assert_eq!(koko.shell.rail_page, "notes");
    assert_eq!(koko.m8_editor.kind, "note");
    assert_eq!(koko.m8_editor.id, "n1");
    assert_eq!(koko.m8_editor.title, "Plan");
    assert_eq!(koko.m8_editor.revision, 2);
    assert!(koko.m8_editor.loading, "body fetch in flight");
}

#[test]
fn dock_project_brief_row_opens_brief_or_stays_inert() {
    let mut koko = dock_koko();
    koko.shell.dock.active_panel = ShellPanel::Project;
    // Pre-load, no brief in cache proves nothing yet.
    let rows = koko.shell_dock_rows();
    let brief = rows.iter().find(|r| r.id == "brief").unwrap();
    assert_eq!(brief.detail, "Loading notes\u{2026}");
    assert_eq!(brief.action, "");
    assert_eq!(brief.value, "");

    koko.m8.fold_notes(Vec::new());
    let rows = koko.shell_dock_rows();
    let brief = rows.iter().find(|r| r.id == "brief").unwrap();
    assert_eq!(brief.detail, "No brief saved yet.");
    assert_eq!(brief.action, "");
    assert_eq!(brief.value, "");

    koko.m8.notes = vec![note(
        "brief-1",
        json!({"scope": "project", "project_id": "p2",
               "project_role": "brief", "title": "Beta brief"}),
    )];
    let rows = koko.shell_dock_rows();
    let brief = rows.iter().find(|r| r.id == "brief").unwrap().clone();
    assert_eq!(brief.action, "open");
    assert_eq!(brief.value, "brief-1");
    let mut store = Store::default();
    koko.shell_dock_content_action(&mut store, &brief.id, &brief.action, &brief.value);
    assert_eq!(koko.m8_editor.kind, "note");
    assert_eq!(koko.m8_editor.id, "brief-1");
    assert_eq!(koko.shell.rail_page, "notes");
}

#[test]
fn notes_page_empty_copy_waits_for_first_load() {
    let mut koko = dock_koko();
    assert_eq!(koko.notes_empty(), "Loading notes\u{2026}");
    fold_notes_answer(&mut koko, json!([]));
    assert_eq!(koko.notes_empty(), "No notes yet.");
    fold_notes_answer(
        &mut koko,
        json!([{
            "id": "n1", "scope": "global", "title": "Plan",
            "preview": "body", "updated_at": "2026-12-19T00:00:00Z",
            "revision": 2
        }]),
    );
    assert_eq!(koko.notes_empty(), "");
}
