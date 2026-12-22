//! Malformed shell-surface success answers: a daemon answer
//! that names no thread/list/count folded nowhere, wedged
//! its busy/loading state, wiped a cache, or read as an
//! empty result, while the matching failure fold settled
//! and surfaced. Likewise `spaces.list` / `network.status`
//! / `tasks.list` failures had no arm at all. An unreadable
//! answer now settles like its failure; real answers still
//! fold and clear the error.

use super::*;
use crate::shell_ui::{ChangesScope, CoordPending, ForkUi, NewSpaceUi, WorktreeUi};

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

fn thread(id: &str) -> ThreadSummary {
    serde_json::from_value(json!({"id": id, "title": "T", "project_id": "p1"})).unwrap()
}

#[test]
fn malformed_dialog_answers_settle_with_an_error() {
    let mut koko = live_koko();
    let store = Store::default();
    // Coordinator open naming no winner: pending clears
    // (it read busy forever) and the error shows.
    koko.shell.coord_pending = Some(CoordPending {
        project_id: "p1".to_string(),
        optimistic_id: "t-opt".to_string(),
        message_id: "m1".to_string(),
        opening_text: "hello".to_string(),
    });
    koko.shell_on_surface(
        &store,
        "coordinator.open",
        &json!({"thread": {"id": "  "}, "created": false}),
    );
    assert!(koko.shell.coord_pending.is_none());
    assert!(koko.shell.coord_error.contains("no thread"));
    // Switch/setup and refresh likewise; refresh keeps the
    // last known count instead of clearing it.
    koko.shell_on_surface(&store, "coordinator.switch", &json!({"id": ""}));
    assert!(koko.shell.coord_error.contains("switch Coordinator"));
    koko.shell.coord_context_tokens = Some(42);
    koko.shell.coord_refreshing = true;
    koko.shell_on_surface(&store, "coordinator.refresh", &json!({"tokens": "many"}));
    assert!(!koko.shell.coord_refreshing);
    assert_eq!(koko.shell.coord_context_tokens, Some(42));
    assert!(!koko.shell.coord_error.is_empty());
    koko.shell_on_surface(&store, "coordinator.refresh", &json!({"tokens": 7}));
    assert_eq!(koko.shell.coord_context_tokens, Some(7));
    assert!(koko.shell.coord_error.is_empty());
    // Resume naming no thread keeps the dialog, with why.
    koko.shell.sessions.open = true;
    koko.shell.sessions.dialog.opening = true;
    koko.shell_on_surface(&store, "sessions.resume", &json!({"id": "  "}));
    assert!(koko.shell.sessions.open);
    assert!(!koko.shell.sessions.dialog.opening);
    assert!(koko.shell.sessions.error.contains("no thread"));
    // Fork confirm/note likewise; the shown note survives.
    koko.shell.fork = Some(ForkUi {
        mode: "fork",
        thread_id: "t1".to_string(),
        machine_id: None,
        provider_kind: "codex".to_string(),
        note: "keep me".to_string(),
        note_loading: true,
        push_origin: false,
        provision: false,
        sending: true,
        error: String::new(),
    });
    koko.shell_on_surface(&store, "fork.note", &json!({"note": 3}));
    let fork = koko.shell.fork.as_ref().unwrap();
    assert_eq!(fork.note, "keep me");
    assert!(!fork.note_loading);
    assert!(!fork.error.is_empty());
    koko.shell_on_surface(&store, "fork.confirm", &json!({"id": ""}));
    let fork = koko.shell.fork.as_ref().unwrap();
    assert!(!fork.sending);
    assert!(fork.error.contains("no thread"));
}

#[test]
fn malformed_list_answers_keep_the_cache_and_surface() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    // Spaces: unreadable first list claims neither loaded
    // nor empty; a real list loads; a later unreadable
    // refresh keeps it. Failure toasts the same way.
    koko.shell_on_surface(&store, "spaces.list", &json!({"spaces": "x"}));
    assert!(!koko.shell.spaces_loaded);
    assert_eq!(koko.shell.toasts.len(), 1);
    assert_eq!(koko.shell.toasts[0].title, "Unable to load spaces");
    koko.shell_on_surface(
        &store,
        "spaces.list",
        &json!({"spaces": [{"id": "sp1", "name": "One", "position": 0}]}),
    );
    assert!(koko.shell.spaces_loaded);
    assert_eq!(koko.shell.spaces.len(), 1);
    koko.shell_on_surface(&store, "spaces.list", &json!({"spaces": "x"}));
    assert!(koko.shell.spaces_loaded);
    assert_eq!(koko.shell.spaces.len(), 1);
    koko.shell_on_surface_failed(&store, "spaces.list", "boom");
    assert_eq!(koko.shell.spaces.len(), 1);
    assert_eq!(
        koko.shell.toasts.last().unwrap().title,
        "Unable to load spaces"
    );
    // Machines: no list named is not a single machine.
    koko.shell_on_surface(
        &store,
        "network.status",
        &json!({"machines": [
            {"id": "m1", "name": "Box", "local": true},
            {"id": "m2", "name": "Laptop"}
        ]}),
    );
    assert_eq!(koko.shell.machines.len(), 2);
    koko.shell_on_surface(&store, "network.status", &json!({}));
    assert_eq!(koko.shell.machines.len(), 2);
    assert_eq!(
        koko.shell.toasts.last().unwrap().title,
        "Unable to load machines"
    );
    koko.shell_on_surface_failed(&store, "network.status", "boom");
    assert_eq!(koko.shell.machines.len(), 2);
    assert_eq!(
        koko.shell.toasts.last().unwrap().title,
        "Unable to load machines"
    );
    // Tasks: cached rows stay, both ways surface.
    koko.shell.tasks_thread = "t1".to_string();
    koko.shell_on_surface(
        &store,
        "tasks.list",
        &json!({"tasks": [{"id": "task1", "thread_id": "t1"}]}),
    );
    assert_eq!(koko.shell.tasks.len(), 1);
    koko.shell.tasks_loading = true;
    koko.shell_on_surface(&store, "tasks.list", &json!({}));
    assert!(!koko.shell.tasks_loading);
    assert_eq!(koko.shell.tasks.len(), 1);
    assert_eq!(
        koko.shell.toasts.last().unwrap().title,
        "Unable to load tasks"
    );
    koko.shell_on_surface_failed(&store, "tasks.list", "boom");
    assert_eq!(koko.shell.tasks.len(), 1);
    assert_eq!(
        koko.shell.toasts.last().unwrap().title,
        "Unable to load tasks"
    );
    // Usage/archived: cached rows stay under an error line;
    // palette hits of the previous query clear instead.
    koko.shell_on_surface(
        &store,
        "usage.summary",
        &json!({"buckets": [{"key": "k1"}]}),
    );
    assert_eq!(koko.shell.usage.buckets.len(), 1);
    koko.shell_on_surface(&store, "usage.summary", &json!({"buckets": "x"}));
    assert_eq!(koko.shell.usage.buckets.len(), 1);
    assert!(!koko.shell.usage.error.is_empty());
    koko.shell_on_surface(
        &store,
        "archived.search",
        &json!({"threads": [{"thread": {"id": "t9", "title": "Old", "status": "archived"}}],
                "next_cursor": "cur-1"}),
    );
    assert_eq!(koko.shell.archived.rows.len(), 1);
    koko.shell.archived.loading = true;
    koko.shell_on_surface(&store, "archived.search", &json!({"threads": "x"}));
    assert!(!koko.shell.archived.loading);
    assert_eq!(koko.shell.archived.rows.len(), 1);
    assert_eq!(koko.shell.archived.cursor.as_deref(), Some("cur-1"));
    assert!(!koko.shell.archived.error.is_empty());
    koko.shell_on_surface(
        &store,
        "palette.search",
        &json!({"threads": [{"thread": {"id": "t1", "title": "T", "project_id": "p1"}}]}),
    );
    assert_eq!(koko.shell.palette.hits.len(), 1);
    koko.shell_on_surface(&store, "palette.search", &json!({"threads": "x"}));
    assert!(koko.shell.palette.hits.is_empty());
    // Sessions list: unreadable names the provider like a
    // failure and still settles the outstanding count.
    koko.shell.sessions.outstanding = 1;
    koko.shell_on_surface(&store, "sessions.list:codex", &json!({"sessions": "x"}));
    assert_eq!(koko.shell.sessions.outstanding, 0);
    assert_eq!(koko.shell.sessions.errors.len(), 1);
    assert!(koko.shell.sessions.errors[0].contains("no session list"));
}

#[test]
fn malformed_mutation_answers_resync_or_surface() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    koko.threads = vec![thread("t1")];
    // Archive naming another thread: the optimistic row
    // removal resyncs, as on failure. Archiving an
    // unselected thread legitimately paints no bar and
    // resyncs nothing.
    let frames = koko.shell_on_surface(
        &store,
        "threads.archive:t1",
        &json!({"id": "t2", "title": "Other", "project_id": "p1"}),
    );
    assert!(
        frames.iter().any(|frame| frame.contains("threads.list")),
        "{frames:?}"
    );
    let frames = koko.shell_on_surface(
        &store,
        "threads.archive:t2",
        &json!({"id": "t2", "title": "Other", "project_id": "p1"}),
    );
    assert!(frames.is_empty(), "{frames:?}");
    assert!(koko.shell.archived_selected.is_none());
    // Undo naming no thread: bar stays, error shows.
    koko.shell_on_surface(&store, "threads.unarchive:t1", &json!({"id": ""}));
    assert!(!koko.shell.archived.error.is_empty());
    // Project update mismatched/unreadable resyncs the list
    // instead of keeping the optimistic edit.
    let frames = koko.shell_on_surface(
        &store,
        "projects.update:p1",
        &json!({"id": "p2", "name": "Other"}),
    );
    assert!(
        frames.iter().any(|frame| frame.contains("projects.list")),
        "{frames:?}"
    );
    // Child worktree removal naming another child surfaces.
    koko.shell_on_surface(
        &store,
        "delegations.worktree_remove:c1",
        &json!({"id": "c2", "project_id": "p1"}),
    );
    assert!(koko.shell.changes.status_error.contains("no thread"));
    // Space create naming no space: entry closes, project
    // unmoved, and the toast says so (refresh still asks).
    koko.shell.new_space = Some(NewSpaceUi {
        project_id: "p1".to_string(),
        name: "New".to_string(),
        sending: true,
        rename_space_id: None,
    });
    let frames = koko.shell_on_surface(&store, "spaces.create", &json!({"id": "  "}));
    assert!(koko.shell.new_space.is_none());
    assert!(
        frames.iter().any(|frame| frame.contains("spaces.list")),
        "{frames:?}"
    );
    assert_eq!(koko.shell.toasts.last().unwrap().title, "Project not moved");
    // A palette create owes no move: no toast for it.
    let toasts = koko.shell.toasts.len();
    koko.shell.new_space = Some(NewSpaceUi {
        project_id: String::new(),
        name: "Palette".to_string(),
        sending: true,
        rename_space_id: None,
    });
    koko.shell_on_surface(
        &store,
        "spaces.create",
        &json!({"id": "sp2", "name": "Palette", "position": 1}),
    );
    assert_eq!(koko.shell.toasts.len(), toasts);
    // Worktree inspection naming no `exists` is not a
    // removed worktree: inspection and error settle, the
    // thread keeps its worktree.
    koko.threads[0].worktree = Some(
        serde_json::from_value(json!({
            "path": "/tmp/wt", "branch": "feat"
        }))
        .unwrap(),
    );
    koko.shell.worktree = Some(WorktreeUi {
        thread_id: "t1".to_string(),
        inspection: None,
        error: String::new(),
        busy: true,
        force: false,
        delete_branch: false,
    });
    koko.shell_on_surface(&store, "worktree.inspect", &json!({}));
    let worktree = koko.shell.worktree.as_ref().unwrap();
    assert!(!worktree.busy);
    assert!(!worktree.error.is_empty());
    assert!(worktree.inspection.is_none());
    assert!(koko.threads[0].worktree.is_some());
}

#[test]
fn malformed_changes_answers_settle_loading() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    koko.shell.changes.thread_id = "t1".to_string();
    // Checkpoints unreadable in Turn scope settles like
    // its failure fold instead of loading forever.
    koko.shell.changes.scope = ChangesScope::Turn;
    koko.shell.changes.loading = true;
    koko.shell_on_surface(&store, "dock.checkpoints", &json!({"checkpoints": "x"}));
    assert!(!koko.shell.changes.loading);
    assert!(koko.shell.changes.loaded);
    assert!(!koko.shell.changes.diff_error.is_empty());
    // Git log unreadable in Commit scope likewise.
    koko.shell.changes.scope = ChangesScope::Commit;
    koko.shell.changes.loading = true;
    koko.shell.changes.loaded = false;
    koko.shell_on_surface(&store, "dock.gitlog", &json!({"commits": "x"}));
    assert!(!koko.shell.changes.loading);
    assert!(koko.shell.changes.loaded);
    assert!(!koko.shell.changes.diff_error.is_empty());
    // A real answer still folds after the malformed one.
    koko.shell.changes.loading = true;
    koko.shell_on_surface(
        &store,
        "dock.gitlog",
        &json!({"commits": [{"hash": "abc1234", "subject": "init"}]}),
    );
    assert_eq!(koko.shell.changes.commits.len(), 1);
    assert_eq!(koko.shell.changes.commit, "abc1234");
}
