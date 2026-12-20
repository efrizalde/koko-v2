//! Tests for wire-identity folding (`fold.rs`,
//! `link_state.rs`): daemon payloads carrying blank, padded,
//! or duplicate ids fold by canonical identity — the action
//! arms refuse padded ids and the restore folds drop them,
//! but list/detail folds stored them raw, keying junk twins
//! beside the real rows.

use super::*;

fn thread(id: &str, project_id: &str, status: &str) -> ThreadSummary {
    serde_json::from_value(json!({
        "id": id,
        "project_id": project_id,
        "title": format!("Thread {id}"),
        "status": status,
    }))
    .unwrap()
}

fn fold_one(koko: &mut Koko, event: LinkEvent) {
    koko.fold(&mut Store::default(), vec![event]);
}

#[test]
fn full_list_folds_blank_padded_and_duplicate_threads() {
    let mut koko = Koko::default();
    let list: ThreadsListResult = serde_json::from_value(json!({
        "threads": [
            {"id": " t1 ", "project_id": " p1 ", "title": "One", "status": "idle"},
            {"id": "t1", "project_id": "p1", "title": "Twin", "status": "idle"},
            {"id": "  ", "project_id": "p1", "title": "Blank", "status": "idle"},
            {"id": "t2", "project_id": "p1", "title": "Two", "status": "idle"},
        ],
        "activity": [
            {"thread_id": " t1 ", "state": "working", "active_agents": 1},
            {"thread_id": "t1", "state": "working", "active_agents": 9},
            {"thread_id": "ghost", "state": "working", "active_agents": 1},
            {"thread_id": " ", "state": "working", "active_agents": 1},
        ],
        "archived": [
            {"project_id": " p1 ", "count": 3},
            {"project_id": "p1", "count": 7},
            {"project_id": " ", "count": 1},
        ],
        "omitted": [{"project_id": " p2", "count": 2}],
    }))
    .unwrap();
    koko.apply_list(&list, ListUpdate::Full);
    let ids: Vec<&str> = koko.threads.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["t1", "t2"], "first mention wins, blank drops");
    assert_eq!(koko.threads[0].title, "One");
    assert_eq!(koko.threads[0].project_id, "p1");
    assert_eq!(koko.activity.len(), 1, "absent/blank activity drops");
    assert_eq!(koko.activity["t1"].active_agents, 1);
    assert_eq!(koko.activity["t1"].thread_id, "t1");
    assert_eq!(koko.archived_counts.len(), 1);
    assert_eq!(koko.archived_counts["p1"], 3, "first count wins");
    assert_eq!(koko.omitted["p2"], 2);
}

#[test]
fn incremental_list_activity_folds_by_identity() {
    let mut koko = Koko::default();
    let full: ThreadsListResult = serde_json::from_value(json!({
        "threads": [
            {"id": "t1", "project_id": "p1", "title": "One", "status": "idle"},
            {"id": "t2", "project_id": "p1", "title": "Two", "status": "idle"},
        ],
        "activity": [{"thread_id": "t2", "state": "working", "active_agents": 1}],
    }))
    .unwrap();
    koko.apply_list(&full, ListUpdate::Full);
    // Refresh returns t1 padded with padded activity, and t2
    // padded with no activity: t1 badges under its canonical
    // id, t2's stale badge clears.
    let page: ThreadsListResult = serde_json::from_value(json!({
        "threads": [
            {"id": " t1 ", "project_id": "p1", "title": "One v2", "status": "idle"},
            {"id": " t2", "project_id": "p1", "title": "Two", "status": "idle"},
        ],
        "activity": [{"thread_id": " t1", "state": "working", "active_agents": 2}],
    }))
    .unwrap();
    koko.apply_list(&page, ListUpdate::Incremental);
    assert_eq!(koko.threads.len(), 2, "padded spellings update in place");
    assert_eq!(koko.threads[0].title, "One v2");
    assert_eq!(koko.activity.len(), 1);
    assert_eq!(koko.activity["t1"].active_agents, 2);
}

#[test]
fn upsert_and_remove_fold_by_identity() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.upsert_thread(thread("  ", "p1", "idle"), ThreadSource::Event);
    assert!(koko.threads.is_empty(), "blank id lists no junk row");
    koko.upsert_thread(thread(" t1 ", " p1 ", "idle"), ThreadSource::Event);
    assert_eq!(koko.threads[0].id, "t1");
    assert_eq!(koko.threads[0].project_id, "p1");
    koko.unread.insert("t1".to_string());
    // A blank removal removes nothing, selection included.
    koko.remove_thread(" ");
    assert_eq!(koko.threads.len(), 1);
    assert_eq!(koko.selected_id.as_deref(), Some("t1"));
    // An archived padded spelling removes the canonical row.
    koko.upsert_thread(thread("t1 ", "p1", "archived"), ThreadSource::Event);
    assert!(koko.threads.is_empty());
    assert!(koko.unread.is_empty());
    assert_eq!(koko.selected_id, None);
}

#[test]
fn projects_fold_drops_junk_and_seeds_canonical_draft() {
    let mut koko = Koko::default();
    let projects: Vec<ProjectSummary> = serde_json::from_value(json!([
        {"id": " ", "name": "Blank"},
        {"id": " p1 ", "name": "One", "space_id": " s1 "},
        {"id": "p1", "name": "Twin"},
        {"id": "p2", "name": "Two", "space_id": " "},
    ]))
    .unwrap();
    fold_one(&mut koko, LinkEvent::Projects(projects));
    let ids: Vec<&str> = koko.projects.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["p1", "p2"]);
    assert_eq!(koko.projects[0].space_id.as_deref(), Some("s1"));
    assert_eq!(koko.projects[1].space_id, None, "blank space names none");
    assert_eq!(koko.draft_project_id.as_deref(), Some("p1"));
}

#[test]
fn threads_org_folds_canonical_keys() {
    let mut koko = Koko::default();
    let list: ThreadsListResult = serde_json::from_value(json!({
        "threads": [{"id": "t1", "project_id": "p1", "title": "One", "status": "idle"}],
    }))
    .unwrap();
    let org: Vec<koko_protocol::projects::ThreadOrg> = serde_json::from_value(json!([
        {"id": " t1 ", "tags": ["kept"]},
        {"id": " ", "tags": ["junk"]},
    ]))
    .unwrap();
    fold_one(
        &mut koko,
        LinkEvent::Threads {
            list: Box::new(list),
            org,
        },
    );
    assert_eq!(koko.m8.org.len(), 1);
    assert_eq!(koko.m8.org["t1"].id, "t1");
}

#[test]
fn m8_lists_fold_blank_padded_and_duplicate_ids() {
    let mut koko = Koko::default();
    let schedule = |id: &str, name: &str| {
        json!({
            "id": id, "name": name, "prompt": "p", "project_id": "p1",
            "provider": {"kind": "codex", "instance": "default"},
            "machine": {"kind": "home"},
            "timing": {"kind": "daily", "time": "09:00"},
            "enabled": true,
        })
    };
    fold_one(
        &mut koko,
        LinkEvent::Schedules(Box::new(
            serde_json::from_value(json!({"schedules": [
                schedule(" s1 ", "One"),
                schedule("s1", "Twin"),
                schedule(" ", "Blank"),
            ]}))
            .unwrap(),
        )),
    );
    assert_eq!(koko.m8.schedules.len(), 1);
    assert_eq!(koko.m8.schedules[0].id, "s1");
    assert_eq!(koko.m8.schedules[0].name, "One");

    fold_one(
        &mut koko,
        LinkEvent::Notes(Box::new(
            serde_json::from_value(json!({"notes": [
                {"id": " n1 ", "scope": "global", "title": "One"},
                {"id": "n1", "scope": "global", "title": "Twin"},
                {"id": "", "scope": "global", "title": "Blank"},
            ]}))
            .unwrap(),
        )),
    );
    assert_eq!(koko.m8.notes.len(), 1);
    assert_eq!(koko.m8.notes[0].id, "n1");

    fold_one(
        &mut koko,
        LinkEvent::Tasks(Box::new(
            serde_json::from_value(json!({"tasks": [
                {"id": " k1 ", "key": "K-1", "scope": "global", "status": "inbox", "title": "One"},
                {"id": "k1", "key": "K-1", "scope": "global", "status": "inbox", "title": "Twin"},
                {"id": "  ", "key": "K-2", "scope": "global", "status": "inbox", "title": "Blank"},
            ]}))
            .unwrap(),
        )),
    );
    assert_eq!(koko.m8.tasks.len(), 1);
    assert_eq!(koko.m8.tasks[0].id, "k1");
}

#[test]
fn detail_folds_refuse_blank_and_update_padded() {
    let mut koko = Koko::default();
    let schedule_detail = |id: &str, name: &str| {
        LinkEvent::ScheduleDetail(Box::new(
            serde_json::from_value(json!({"schedule": {
                "id": id, "name": name, "prompt": "p", "project_id": "p1",
                "provider": {"kind": "codex", "instance": "default"},
                "machine": {"kind": "home"},
                "timing": {"kind": "daily", "time": "09:00"},
                "enabled": true,
            }, "runs": []}))
            .unwrap(),
        ))
    };
    assert!(koko.fold_m8_detail(&schedule_detail(" ", "Blank")));
    assert!(koko.m8.schedules.is_empty(), "blank detail lists no junk");
    assert!(koko.m8_schedule_runs_for.is_empty());
    assert!(koko.fold_m8_detail(&schedule_detail(" s1 ", "One")));
    assert!(koko.fold_m8_detail(&schedule_detail("s1", "One v2")));
    assert_eq!(koko.m8.schedules.len(), 1, "padded spelling updates");
    assert_eq!(koko.m8.schedules[0].name, "One v2");
    assert_eq!(koko.m8_schedule_runs_for, "s1");

    let task_detail = |id: &str| {
        LinkEvent::TaskDetail(Box::new(
            serde_json::from_value(json!({"task": {"id": id, "key": "K-1", "scope": "global", "status": "inbox", "title": "Task"}})).unwrap(),
        ))
    };
    assert!(koko.fold_m8_detail(&task_detail("")));
    assert!(koko.m8.tasks.is_empty());
    assert!(koko.fold_m8_detail(&task_detail(" k1 ")));
    assert!(koko.fold_m8_detail(&task_detail("k1")));
    assert_eq!(koko.m8.tasks.len(), 1);
    assert_eq!(koko.m8.tasks[0].id, "k1");

    let hits: koko_protocol::projects::NotesSearchResult =
        serde_json::from_value(json!({"results": [
            {"id": " n1 ", "snippet": "one"},
            {"id": "n1", "snippet": "twin"},
            {"id": " ", "snippet": "blank"},
        ]}))
        .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::NotesSearch(Box::new(hits))));
    assert_eq!(koko.m8_note_search.len(), 1);
    assert_eq!(koko.m8_note_search[0].id, "n1");
    assert_eq!(koko.m8_note_search[0].snippet, "one");
}

#[test]
fn search_hits_fold_by_identity_across_pages() {
    let page = |ids: &[&str]| {
        LinkEvent::HistorySearch(Box::new(
            serde_json::from_value(json!({
                "threads": ids.iter().map(|id| json!({
                    "thread": {"id": id, "project_id": "p1", "title": id, "status": "idle"}
                })).collect::<Vec<_>>(),
                "next_cursor": "c1",
            }))
            .unwrap(),
        ))
    };
    let mut koko = Koko::default();
    fold_one(&mut koko, page(&[" a ", "a", " ", "b"]));
    let ids: Vec<&str> = koko
        .search_results
        .iter()
        .map(|h| h.thread.id.as_str())
        .collect();
    assert_eq!(ids, ["a", "b"]);
    koko.search_append = true;
    fold_one(&mut koko, page(&[" b ", "c"]));
    let ids: Vec<&str> = koko
        .search_results
        .iter()
        .map(|h| h.thread.id.as_str())
        .collect();
    assert_eq!(ids, ["a", "b", "c"], "padded repeat appends no twin");

    let hits: Vec<koko_protocol::model::ThreadSearchHit> = serde_json::from_value(json!([
        {"thread": {"id": " x ", "project_id": "p1", "title": "x", "status": "idle"}},
        {"thread": {"id": "x", "project_id": "p1", "title": "twin", "status": "idle"}},
        {"thread": {"id": "", "project_id": "p1", "title": "blank", "status": "idle"}},
    ]))
    .unwrap();
    fold_one(&mut koko, LinkEvent::SearchResults(hits));
    assert_eq!(koko.search_results.len(), 1);
    assert_eq!(koko.search_results[0].thread.id, "x");
}

#[test]
fn info_machine_ids_fold_canonical() {
    let info = serde_json::from_value(json!({
        "version": "0.1.6",
        "protocol_version": 1,
        "environment_id": " env-1 ",
        "hostname": "box",
        "os": "linux",
        "arch": "x86_64",
        "data_dir": "/tmp/k",
        "scopes": [],
        "started_at": "2026-12-09T00:00:00Z",
        "machine_id": "env-1",
        "features": [],
    }))
    .unwrap();
    let mut koko = Koko::default();
    fold_one(&mut koko, LinkEvent::Info(Box::new(info)));
    assert_eq!(koko.requests.local_machine_ids, ["env-1"]);
}

#[test]
fn note_detail_padded_id_fills_the_editor() {
    let mut koko = Koko::default();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.id = "n1".to_string();
    koko.m8_editor.loading = true;
    fold_one(
        &mut koko,
        LinkEvent::NoteDetail(Box::new(
            serde_json::from_value(json!({
                "note": {"id": " n1 ", "scope": "global", "title": "Kept", "revision": 3, "body": "text"}
            }))
            .unwrap(),
        )),
    );
    assert_eq!(koko.m8_editor.title, "Kept");
    assert!(!koko.m8_editor.loading);
}

#[test]
fn project_added_folds_by_identity() {
    let mut koko = Koko::default();
    let added = |id: &str, name: &str| {
        LinkEvent::ProjectAdded(Box::new(
            serde_json::from_value(json!({"id": id, "name": name})).unwrap(),
        ))
    };
    fold_one(&mut koko, added(" ", "Blank"));
    assert!(koko.m8.projects.is_empty(), "blank id lists no junk row");
    fold_one(&mut koko, added(" p1 ", "One"));
    fold_one(&mut koko, added("p1", "One v2"));
    assert_eq!(koko.m8.projects.len(), 1);
    assert_eq!(koko.m8.projects[0].id, "p1");
    assert_eq!(koko.m8.projects[0].name, "One v2");
}

#[test]
fn stale_thread_events_match_by_identity_not_spelling() {
    // A blank find answer folds into nothing: the find bar's
    // empty thread id is "no search", not a match.
    let mut koko = Koko::default();
    let find = |thread_id: &str| LinkEvent::ThreadFind {
        thread_id: thread_id.to_string(),
        result: Box::new(
            serde_json::from_value(json!({"hits": [], "truncated": false, "through_seq": 0}))
                .unwrap(),
        ),
    };
    fold_one(&mut koko, find(""));
    assert_eq!(koko.shell.find.thread_id, "");
    // Git log for the selected thread folds under a padded
    // spelling; a blank one never clears the loading line.
    koko.selected_id = Some("t1".to_string());
    koko.git_graph_loading = true;
    let log = |thread_id: &str| LinkEvent::GitLog {
        thread_id: thread_id.to_string(),
        result: Box::new(serde_json::from_value(json!({"commits": []})).unwrap()),
    };
    fold_one(&mut koko, log(" "));
    assert!(koko.git_graph_loading, "blank id names no thread");
    fold_one(&mut koko, log(" t1 "));
    assert!(!koko.git_graph_loading, "padded spelling is the thread");
}
