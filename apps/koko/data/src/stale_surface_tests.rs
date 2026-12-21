//! Stale surface answers: repeated shell surface calls
//! (palette/archived/explorer search, tasks, dock changes
//! reads, sessions list, fork note, worktree, usage,
//! coordinator refresh) tag each ask with a generation.
//! An answer to a superseded ask must drop instead of
//! folding the old query/thread/dialog over the current
//! one or clearing the newer ask's loading state — even
//! when answers arrive in issue order, a load-more page
//! landing after a query edit used to replace the rows
//! and arm the cursor so the new query's answer appended
//! onto the stale page.

use super::*;
use crate::shell_ui::ForkUi;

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

fn hit(id: &str) -> serde_json::Value {
    json!({"thread": {"id": id, "title": id, "status": "archived"}})
}

#[test]
fn stale_palette_answer_and_failure_drop() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.shell_palette_edit("a".to_string());
    koko.shell_palette_edit("ab".to_string());
    assert!(koko.shell.palette.searching);
    // The first query's failure must not settle the second.
    koko.shell_on_surface_failed(&Store::default(), "palette.search#1", "boom");
    assert!(koko.shell.palette.searching);
    // Nor may its hits paint under the new query.
    koko.shell_on_surface(
        &store,
        "palette.search#1",
        &json!({"threads": [hit("t-old")]}),
    );
    assert!(koko.shell.palette.hits.is_empty());
    assert!(koko.shell.palette.searching);
    koko.shell_on_surface(
        &store,
        "palette.search#2",
        &json!({"threads": [hit("t-new")]}),
    );
    assert_eq!(koko.shell.palette.hits.len(), 1);
    assert_eq!(koko.shell.palette.hits[0].thread.id, "t-new");
    assert!(!koko.shell.palette.searching);
    // Reopening invalidates a search still in flight.
    koko.shell_palette_edit("abc".to_string());
    koko.shell_palette_open();
    koko.shell_on_surface(
        &store,
        "palette.search#3",
        &json!({"threads": [hit("t-late")]}),
    );
    assert!(koko.shell.palette.hits.is_empty());
    assert!(!koko.shell.palette.searching);
}

#[test]
fn stale_archived_page_does_not_arm_append() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.shell_archived_open(None);
    koko.shell_on_surface(
        &store,
        "archived.search#1",
        &json!({"threads": [hit("t1")], "next_cursor": "cur-1"}),
    );
    assert_eq!(koko.shell.archived.rows.len(), 1);
    // Load more, then edit the query before either answers.
    koko.shell_archived_fetch();
    koko.shell.archived.query = "new".to_string();
    koko.shell.archived.cursor = None;
    koko.shell_archived_fetch();
    // The stale page lands first (in issue order): it must
    // not replace the rows or restore its cursor.
    koko.shell_on_surface(
        &store,
        "archived.search#2",
        &json!({"threads": [hit("t2")], "next_cursor": "cur-2"}),
    );
    assert_eq!(koko.shell.archived.rows.len(), 1);
    assert_eq!(koko.shell.archived.rows[0].id, "t1");
    assert_eq!(koko.shell.archived.cursor, None);
    assert!(koko.shell.archived.loading);
    // The new query's answer replaces, never appends.
    koko.shell_on_surface(
        &store,
        "archived.search#3",
        &json!({"threads": [hit("t3")]}),
    );
    assert_eq!(koko.shell.archived.rows.len(), 1);
    assert_eq!(koko.shell.archived.rows[0].id, "t3");
    assert!(!koko.shell.archived.loading);
    // A stale failure paints no error over a newer fetch.
    koko.shell_archived_fetch();
    koko.shell_on_surface_failed(&Store::default(), "archived.search#3", "boom");
    assert!(koko.shell.archived.loading);
    assert!(koko.shell.archived.error.is_empty());
}

#[test]
fn stale_explorer_and_tasks_answers_drop() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.projects = serde_json::from_value(json!([{
        "id": "p1", "name": "P", "path": "/repo"
    }]))
    .unwrap_or_default();
    koko.draft_project_id = Some("p1".to_string());
    koko.shell_explorer_search("a".to_string());
    koko.shell_explorer_search("ab".to_string());
    koko.shell_on_surface(
        &store,
        "explorer.search#1",
        &json!({"files": ["src/old.rs"]}),
    );
    assert!(koko.shell.explorer_files.is_empty());
    assert!(koko.shell.explorer_loading);
    koko.shell_on_surface(
        &store,
        "explorer.search#2",
        &json!({"files": ["src/new.rs"]}),
    );
    assert_eq!(koko.shell.explorer_files, ["src/new.rs"]);
    assert!(!koko.shell.explorer_loading);

    koko.selected_id = Some("t1".to_string());
    koko.shell_tasks_fetch();
    koko.selected_id = Some("t2".to_string());
    koko.shell_tasks_fetch();
    koko.shell_on_surface(
        &store,
        "tasks.list#1",
        &json!({"tasks": [{"id": "task-old", "thread_id": "t1"}]}),
    );
    assert!(koko.shell.tasks.is_empty());
    assert!(koko.shell.tasks_loading);
    koko.shell_on_surface(
        &store,
        "tasks.list#2",
        &json!({"tasks": [{"id": "task-new", "thread_id": "t2"}]}),
    );
    assert_eq!(koko.shell.tasks.len(), 1);
    assert_eq!(koko.shell.tasks[0].id, "task-new");
    assert!(!koko.shell.tasks_loading);
    // Switching away without a new fetch: the current
    // generation's answer still names the left thread.
    koko.shell_tasks_fetch();
    koko.selected_id = Some("t3".to_string());
    koko.shell_on_surface(
        &store,
        "tasks.list#3",
        &json!({"tasks": [{"id": "task-late", "thread_id": "t2"}]}),
    );
    assert_eq!(koko.shell.tasks[0].id, "task-new");
    assert!(!koko.shell.tasks_loading);
}

#[test]
fn stale_dock_patch_and_diff_drop() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    koko.shell.changes.thread_id = "t1".to_string();
    koko.shell.changes.expanded_path = "src/a.rs".to_string();
    koko.shell_changes_fetch_patch("src/a.rs");
    koko.shell.changes.expanded_path = "src/b.rs".to_string();
    koko.shell_changes_fetch_patch("src/b.rs");
    // The first file's patch must not paint under the second.
    koko.shell_on_surface(
        &store,
        "dock.patch#1",
        &json!({"files": [{"path": "src/a.rs"}], "patch": "patch-a"}),
    );
    assert_eq!(koko.shell.changes.patch_state, "loading");
    assert!(koko.shell.changes.patch_text.is_empty());
    koko.shell_on_surface_failed(&Store::default(), "dock.patch#1", "boom");
    assert_eq!(koko.shell.changes.patch_state, "loading");
    koko.shell_on_surface(
        &store,
        "dock.patch#2",
        &json!({"files": [{"path": "src/b.rs"}], "patch": "patch-b"}),
    );
    assert_eq!(koko.shell.changes.patch_state, "ready");
    assert_eq!(koko.shell.changes.patch_text, "patch-b");

    koko.shell_changes_fetch_diff();
    koko.shell_changes_fetch_diff();
    koko.shell_on_surface(
        &store,
        "dock.diff#1",
        &json!({"files": [{"path": "src/old.rs"}]}),
    );
    assert!(koko.shell.changes.files.is_empty());
    assert!(koko.shell.changes.loading);
    koko.shell_on_surface(
        &store,
        "dock.diff#2",
        &json!({"files": [{"path": "src/new.rs"}]}),
    );
    assert_eq!(koko.shell.changes.files.len(), 1);
    assert_eq!(koko.shell.changes.files[0].path, "src/new.rs");
    assert!(!koko.shell.changes.loading);
}

#[test]
fn stale_sessions_answer_does_not_finish_fetch() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.shell_sessions_fetch();
    koko.shell_sessions_fetch();
    koko.shell.sessions.outstanding = 1;
    koko.shell_on_surface(
        &store,
        "sessions.list:codex#1",
        &json!({"sessions": [{"provider": "codex", "id": "s-old", "cwd": "/repo"}]}),
    );
    assert!(koko.shell.sessions.partial.is_empty());
    assert_eq!(koko.shell.sessions.outstanding, 1);
    koko.shell_on_surface_failed(&Store::default(), "sessions.list:codex#1", "boom");
    assert!(koko.shell.sessions.errors.is_empty());
    assert_eq!(koko.shell.sessions.outstanding, 1);
    koko.shell_on_surface(
        &store,
        "sessions.list:codex#2",
        &json!({"sessions": [{"provider": "codex", "id": "s-new", "cwd": "/repo"}]}),
    );
    assert_eq!(koko.shell.sessions.partial["codex"][0].id, "s-new");
    assert_eq!(koko.shell.sessions.outstanding, 0);
}

#[test]
fn stale_fork_note_and_worktree_answers_drop() {
    let mut koko = live_koko();
    let store = Store::default();
    let fork = |thread_id: &str| ForkUi {
        mode: "move",
        thread_id: thread_id.to_string(),
        machine_id: None,
        provider_kind: String::new(),
        note: String::new(),
        note_loading: false,
        push_origin: false,
        provision: false,
        sending: false,
        error: String::new(),
    };
    koko.shell.fork = Some(fork("t1"));
    koko.shell_fork_pick_machine("m1");
    // Sheet reopened for another thread, another machine.
    koko.shell.fork = Some(fork("t2"));
    koko.shell_fork_pick_machine("m2");
    koko.shell_on_surface(&store, "fork.note#1", &json!({"note": "for t1"}));
    let sheet = koko.shell.fork.as_ref().unwrap();
    assert!(sheet.note.is_empty());
    assert!(sheet.note_loading);
    koko.shell_on_surface(&store, "fork.note#2", &json!({"note": "for t2"}));
    let sheet = koko.shell.fork.as_ref().unwrap();
    assert_eq!(sheet.note, "for t2");
    assert!(!sheet.note_loading);

    koko.shell_open_worktree("t1");
    koko.shell_open_worktree("t2");
    koko.shell_on_surface(
        &store,
        "worktree.inspect#1",
        &json!({"exists": true, "path": "/wt/t1"}),
    );
    let dialog = koko.shell.worktree.as_ref().unwrap();
    assert_eq!(dialog.thread_id, "t2");
    assert!(dialog.inspection.is_none());
    assert!(dialog.busy);
    koko.shell_on_surface_failed(&Store::default(), "worktree.inspect#1", "boom");
    let dialog = koko.shell.worktree.as_ref().unwrap();
    assert!(dialog.busy);
    assert!(dialog.error.is_empty());
    koko.shell_on_surface(
        &store,
        "worktree.inspect#2",
        &json!({"exists": true, "path": "/wt/t2"}),
    );
    let dialog = koko.shell.worktree.as_ref().unwrap();
    assert!(dialog.inspection.is_some());
    assert!(!dialog.busy);
}

#[test]
fn thread_switch_clears_coordinator_context() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    koko.shell.coord_context_tokens = Some(42);
    koko.shell.coord_refreshing = true;
    koko.next_surface_generation("coordinator.refresh");
    koko.shell_select_thread("t2");
    assert_eq!(koko.shell.coord_context_tokens, None);
    assert!(!koko.shell.coord_refreshing);
    // The in-flight refresh answer lands nowhere.
    koko.shell_on_surface(
        &store,
        "coordinator.refresh#1",
        &json!({"context_used_tokens": 99}),
    );
    assert_eq!(koko.shell.coord_context_tokens, None);
}

#[test]
fn stale_usage_summary_drops() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.shell_usage_fetch();
    koko.shell.usage.period = "7d".to_string();
    koko.shell_usage_fetch();
    koko.shell_on_surface(
        &store,
        "usage.summary#1",
        &json!({"buckets": [{"key": "old"}]}),
    );
    assert!(koko.shell.usage.buckets.is_empty());
    assert!(koko.shell.usage.loading);
    koko.shell_on_surface_failed(&Store::default(), "usage.summary#1", "boom");
    assert!(koko.shell.usage.loading);
    assert!(koko.shell.usage.error.is_empty());
    koko.shell_on_surface(
        &store,
        "usage.summary#2",
        &json!({"buckets": [{"key": "new"}]}),
    );
    assert_eq!(koko.shell.usage.buckets.len(), 1);
    assert_eq!(koko.shell.usage.buckets[0].key, "new");
    assert!(!koko.shell.usage.loading);
}
