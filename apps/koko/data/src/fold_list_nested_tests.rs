//! Tests for nested-identity folding on list/detail paths
//! (`fold.rs`, `link_state.rs`, `helpers::canonical_*`):
//! upserts folded a thread's nested identities, but the
//! full thread list, search hits, and the M8 list/detail
//! folds stored them raw — padded provider/model/project
//! spellings grouped, selected, and matched nothing until
//! some later event replaced the row.

use super::*;

fn fold_one(koko: &mut Koko, event: LinkEvent) {
    koko.fold(&mut Store::default(), vec![event]);
}

fn padded_thread(id: &str) -> serde_json::Value {
    json!({
        "id": id,
        "project_id": " p1 ",
        "title": "One",
        "status": "idle",
        "provider": {"kind": " codex ", "instance": " default "},
        "model": " gpt-x ",
        "effort": " high ",
        "cwd": " /home/u/proj ",
        "worktree": {"path": " /home/u/wt ", "branch": " feat/x "},
        "provider_session_id": " sess-1 ",
        "parent_thread_id": " t0 ",
        "coordinator_project_id": " p1 ",
    })
}

fn assert_thread_canonical(thread: &ThreadSummary) {
    assert_eq!(thread.project_id, "p1");
    assert_eq!(thread.provider.kind, "codex");
    assert_eq!(thread.provider.instance, "default");
    assert_eq!(thread.model.as_deref(), Some("gpt-x"));
    assert_eq!(thread.effort.as_deref(), Some("high"));
    assert_eq!(thread.cwd, "/home/u/proj");
    let worktree = thread.worktree.as_ref().unwrap();
    assert_eq!(worktree["path"], "/home/u/wt");
    assert_eq!(worktree["branch"], "feat/x");
    assert_eq!(thread.provider_session_id.as_deref(), Some("sess-1"));
    assert_eq!(thread.parent_thread_id.as_deref(), Some("t0"));
    assert_eq!(thread.coordinator_project_id.as_deref(), Some("p1"));
    assert!(thread.is_coordinator_of("p1"));
}

#[test]
fn full_list_thread_nested_identities_fold() {
    let mut koko = Koko::default();
    let mut blank_nested = padded_thread("t2");
    blank_nested["model"] = json!("   ");
    blank_nested["parent_thread_id"] = json!("");
    let list: ThreadsListResult = serde_json::from_value(json!({
        "threads": [padded_thread(" t1 "), blank_nested],
    }))
    .unwrap();
    koko.apply_list(&list, ListUpdate::Full);
    assert_eq!(koko.threads.len(), 2);
    assert_thread_canonical(&koko.threads[0]);
    // Blank nested identities name none, not an empty pick.
    assert_eq!(koko.threads[1].model, None);
    assert_eq!(koko.threads[1].parent_thread_id, None);
}

#[test]
fn search_hits_thread_nested_identities_fold() {
    let mut koko = Koko::default();
    fold_one(
        &mut koko,
        LinkEvent::HistorySearch(Box::new(
            serde_json::from_value(json!({
                "threads": [{"thread": padded_thread(" t1 ")}],
            }))
            .unwrap(),
        )),
    );
    assert_eq!(koko.search_results.len(), 1);
    assert_thread_canonical(&koko.search_results[0].thread);

    let hits: Vec<koko_protocol::model::ThreadSearchHit> =
        serde_json::from_value(json!([{"thread": padded_thread("t2")}])).unwrap();
    fold_one(&mut koko, LinkEvent::SearchResults(hits));
    assert_eq!(koko.search_results.len(), 1);
    assert_thread_canonical(&koko.search_results[0].thread);
}

#[test]
fn palette_and_archive_surface_threads_fold_nested() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    let store = Store::default();
    koko.shell_on_surface(
        &store,
        "palette.search",
        &json!({"threads": [{"thread": padded_thread(" t1 ")}]}),
    );
    assert_eq!(koko.shell.palette.hits.len(), 1);
    assert_thread_canonical(&koko.shell.palette.hits[0].thread);

    koko.shell_on_surface(&store, "threads.archive", &padded_thread(" t1 "));
    let archived = koko.shell.archived_selected.as_ref().unwrap();
    assert_thread_canonical(archived);
}

#[test]
fn m8_list_nested_identities_fold() {
    let mut koko = Koko::default();
    fold_one(
        &mut koko,
        LinkEvent::Schedules(Box::new(
            serde_json::from_value(json!({"schedules": [{
                "id": "s1", "name": "One", "prompt": "p",
                "project_id": " p1 ",
                "provider": {"kind": " codex ", "instance": " default "},
                "model": " gpt-x ", "effort": "  ",
                "machine": {"kind": "home"},
                "timing": {"kind": "daily", "time": "09:00"},
                "time_zone": " Asia/Tokyo ",
                "enabled": true,
            }]}))
            .unwrap(),
        )),
    );
    let schedule = &koko.m8.schedules[0];
    assert_eq!(schedule.project_id, "p1");
    assert_eq!(schedule.provider.kind, "codex");
    assert_eq!(schedule.provider.instance, "default");
    assert_eq!(schedule.model.as_deref(), Some("gpt-x"));
    assert_eq!(schedule.effort, None, "blank effort names none");
    assert_eq!(schedule.time_zone, "Asia/Tokyo");

    fold_one(
        &mut koko,
        LinkEvent::Notes(Box::new(
            serde_json::from_value(json!({"notes": [{
                "id": "n1", "scope": "project", "title": "One",
                "project_id": " p1 ", "thread_id": " t1 ",
                "created_by_thread": "  ",
            }]}))
            .unwrap(),
        )),
    );
    let note = &koko.m8.notes[0];
    assert_eq!(note.project_id.as_deref(), Some("p1"));
    assert_eq!(note.thread_id.as_deref(), Some("t1"));
    assert_eq!(note.created_by_thread, None);

    fold_one(
        &mut koko,
        LinkEvent::Tasks(Box::new(
            serde_json::from_value(json!({"tasks": [{
                "id": "k1", "key": " K-1 ", "scope": "project",
                "status": "inbox", "title": "One",
                "project_id": " p1 ",
                "note_ids": [" n1 ", "n1", " ", "n2"],
                "source_note_id": " n0 ",
                "runs": [{
                    "thread_id": " t1 ",
                    "number": 1,
                    "provider": {"kind": " codex ", "instance": " default "},
                    "model": " gpt-x ",
                    "started_at": "2026-12-20T00:00:00Z",
                    "state": "done",
                    "notes": [
                        {"note_id": " n1 ", "revision": 2},
                        {"note_id": "n1", "revision": 3},
                        {"note_id": " ", "revision": 1},
                    ],
                }],
            }]}))
            .unwrap(),
        )),
    );
    let task = &koko.m8.tasks[0];
    assert_eq!(task.key, "K-1");
    assert_eq!(task.project_id.as_deref(), Some("p1"));
    assert_eq!(task.note_ids, ["n1", "n2"], "first mention wins");
    assert_eq!(task.source_note_id.as_deref(), Some("n0"));
    let run = &task.runs[0];
    assert_eq!(run.thread_id, "t1");
    assert_eq!(run.provider.kind, "codex");
    assert_eq!(run.model.as_deref(), Some("gpt-x"));
    assert_eq!(run.notes.len(), 1);
    assert_eq!(run.notes[0].note_id, "n1");
    assert_eq!(run.notes[0].revision, 2, "first mention wins");
}

#[test]
fn project_folds_nested_identities() {
    let mut koko = Koko::default();
    fold_one(
        &mut koko,
        LinkEvent::Projects(vec![
            serde_json::from_value(json!({
                "id": "p1", "name": "One",
                "path": " /home/u/proj ", "space_id": " sp1 ",
            }))
            .unwrap(),
        ]),
    );
    assert_eq!(koko.projects[0].path, "/home/u/proj");
    assert_eq!(koko.projects[0].space_id.as_deref(), Some("sp1"));

    fold_one(
        &mut koko,
        LinkEvent::ProjectDetails(vec![
            serde_json::from_value(json!({
                "id": "p1", "name": "One",
                "path": " /home/u/proj ", "space_id": " sp1 ",
                "task_prefix": " K ",
                "members": [
                    {"path": " api ", "name": " api "},
                    {"path": "api", "name": "twin"},
                    {"path": "  ", "name": "blank"},
                    {"path": "web", "name": "web"},
                ],
            }))
            .unwrap(),
        ]),
    );
    let detail = &koko.m8.projects[0];
    assert_eq!(detail.path, "/home/u/proj");
    assert_eq!(detail.space_id.as_deref(), Some("sp1"));
    assert_eq!(detail.task_prefix.as_deref(), Some("K"));
    let members: Vec<(&str, &str)> = detail
        .members
        .iter()
        .map(|m| (m.path.as_str(), m.name.as_str()))
        .collect();
    assert_eq!(members, [("api", "api"), ("web", "web")]);
}

#[test]
fn schedule_and_task_detail_nested_identities_fold() {
    let mut koko = Koko::default();
    let detail = LinkEvent::ScheduleDetail(Box::new(
        serde_json::from_value(json!({
            "schedule": {
                "id": " s1 ", "name": "One", "prompt": "p",
                "project_id": " p1 ",
                "provider": {"kind": " codex ", "instance": " default "},
                "model": " gpt-x ",
                "machine": {"kind": "home"},
                "timing": {"kind": "daily", "time": "09:00"},
                "time_zone": " Asia/Tokyo ",
                "enabled": true,
            },
            "runs": [
                {"id": " r1 ", "schedule_id": " s1 ",
                 "started_at": "2026-12-20T00:00:00Z",
                 "machine_id": " m1 ", "thread_id": " t1 ",
                 "trigger": "scheduled", "outcome": "succeeded"},
                {"id": "r1", "schedule_id": "s1",
                 "started_at": "2026-12-20T01:00:00Z",
                 "trigger": "scheduled", "outcome": "succeeded"},
                {"id": " ", "schedule_id": "s1",
                 "started_at": "2026-12-20T02:00:00Z",
                 "trigger": "scheduled", "outcome": "succeeded"},
            ],
        }))
        .unwrap(),
    ));
    assert!(koko.fold_m8_detail(&detail));
    let schedule = &koko.m8.schedules[0];
    assert_eq!(schedule.project_id, "p1");
    assert_eq!(schedule.provider.kind, "codex");
    assert_eq!(schedule.model.as_deref(), Some("gpt-x"));
    assert_eq!(schedule.time_zone, "Asia/Tokyo");
    assert_eq!(koko.m8_schedule_runs.len(), 1, "blank/repeat runs drop");
    let run = &koko.m8_schedule_runs[0];
    assert_eq!(run.id, "r1");
    assert_eq!(run.schedule_id, "s1");
    assert_eq!(run.machine_id, "m1");
    assert_eq!(run.thread_id.as_deref(), Some("t1"));

    let task_detail = LinkEvent::TaskDetail(Box::new(
        serde_json::from_value(json!({"task": {
            "id": " k1 ", "key": " K-1 ", "scope": "project",
            "status": "inbox", "title": "One",
            "project_id": " p1 ", "note_ids": [" n1 ", "n1"],
        }}))
        .unwrap(),
    ));
    assert!(koko.fold_m8_detail(&task_detail));
    let task = &koko.m8.tasks[0];
    assert_eq!(task.key, "K-1");
    assert_eq!(task.project_id.as_deref(), Some("p1"));
    assert_eq!(task.note_ids, ["n1"]);
}
