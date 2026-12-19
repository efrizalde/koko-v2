use super::{Link, LinkEvent, base64_decode};
use serde_json::{Value, json};

fn info_frame(id: i64) -> String {
    json!({
        "jsonrpc": "2.0", "id": id,
        "result": {
            "version": "0.1.6", "protocol_version": 1,
            "environment_id": "env-1", "hostname": "box", "os": "linux",
            "arch": "x86_64", "data_dir": "/tmp/k", "scopes": ["orchestration:read"],
            "started_at": "2026-12-09T00:00:00Z"
        }
    })
    .to_string()
}

#[test]
fn session_sequence_reaches_live() {
    let mut link = Link::new();
    let out = link.on_open();
    assert_eq!(out.send.len(), 1);
    assert!(out.send[0].contains("daemon.info"));

    let out = link.on_frame(&info_frame(1));
    assert!(matches!(out.events[0], LinkEvent::Info(_)));
    assert_eq!(out.send.len(), 2); // projects + threads

    let out = link.on_frame(
        &json!({"id": 2, "result": {"projects": [{"id": "p1", "name": "Koko"}]}}).to_string(),
    );
    assert!(matches!(out.events[0], LinkEvent::ProjectDetails(_)));
    assert!(matches!(out.events[1], LinkEvent::Projects(_)));
    assert_eq!(out.send.len(), 0);

    let out =
        link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 41}}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::Threads { list, .. } if list.head_seq == Some(41)
    ));
    assert_eq!(out.send.len(), 1);
    assert!(out.send[0].contains("events.subscribe"));
    assert!(out.send[0].contains("\"after_seq\":41"));

    let out = link.on_frame(
        &json!({"id": 4, "result": {"subscription_id": "s1", "head_seq": 41, "replay_ready": true}})
            .to_string(),
    );
    assert_eq!(out.events.len(), 0); // waits for events.ready

    let out = link.on_frame(
        &json!({"method": "events.ready", "params": {"subscription_id": "s1", "head_seq": 41}})
            .to_string(),
    );
    assert!(matches!(out.events[0], LinkEvent::Live { .. }));
    assert!(link.is_live());
}

#[test]
fn protocol_mismatch_is_fatal() {
    let mut link = Link::new();
    link.on_open();
    let mut frame: Value = serde_json::from_str(&info_frame(1)).unwrap();
    frame["result"]["protocol_version"] = json!(2);
    let out = link.on_frame(&frame.to_string());
    assert!(matches!(
        out.events[0],
        LinkEvent::Failed { fatal: true, .. }
    ));
}

#[test]
fn surface_calls_and_settings_notifications_fold() {
    let mut link = Link::new();
    link.on_open();
    link.on_frame(&info_frame(1));
    link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
    link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 5}}).to_string());
    link.on_frame(
        &json!({"id": 4, "result": {"subscription_id": "s1", "head_seq": 5, "replay_ready": false}})
            .to_string(),
    );
    assert!(link.is_live());
    let out = link.surface_call("settings.get", "settings.get", json!({}));
    assert_eq!(out.send.len(), 1);
    assert!(out.send[0].contains("settings.get"));
    let out = link.on_frame(&json!({"id": 5, "result": {"notifications": true}}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::Surface { tag, result }
            if tag == "settings.get" && result["notifications"] == true
    ));
    let out = link.on_frame(
        &json!({"method": "settings.changed", "params": {"settings": {"notifications": false}}})
            .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::SettingsChanged { settings } if settings["notifications"] == false
    ));
    let out = link.on_frame(
        &json!({"method": "usage.limits.changed", "params": {"providers": []}}).to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::Surface { tag, .. } if tag == "usage.limits.changed"
    ));
    link.surface_call("usage.limits", "usage.limits", json!({}));
    let out =
        link.on_frame(&json!({"id": 6, "error": {"code": -32000, "message": "nope"}}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::SurfaceFailed { tag, .. } if tag == "usage.limits"
    ));
}

#[test]
fn events_advance_last_seq_and_unknowns_are_ignored() {
    let mut link = Link::new();
    link.on_open();
    link.on_frame(&info_frame(1));
    link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
    link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 5}}).to_string());
    let out = link.on_frame(
        &json!({"method": "event", "params": {"subscription_id": "s1", "event": {"seq": 9, "kind": "thread.updated"}}})
            .to_string(),
    );
    assert!(matches!(out.events[0], LinkEvent::Event(_)));
    assert_eq!(link.last_seq(), 9);
    let out = link.on_frame(&json!({"method": "future.thing", "params": {}}).to_string());
    assert_eq!(out.events.len(), 0);
    let out = link.on_frame("not json");
    assert_eq!(out.events.len(), 0);
}

fn live_link() -> Link {
    let mut link = Link::new();
    link.on_open();
    link.on_frame(&info_frame(1));
    link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
    link.on_frame(
        &json!({"id": 3, "result": {"threads": [{
            "id": "t1", "title": "Work", "tags": ["urgent"],
            "snoozed_indefinitely": true
        }], "head_seq": 5}})
        .to_string(),
    );
    link.on_frame(
        &json!({"id": 4, "result": {"subscription_id": "s1", "head_seq": 5, "replay_ready": false}})
            .to_string(),
    );
    link.on_frame(
        &json!({"method": "events.ready",
                "params": {"subscription_id": "s1", "head_seq": 5}})
        .to_string(),
    );
    assert!(link.is_live());
    link
}

#[test]
fn dock_call_delivers_typed_result_with_context() {
    let mut link = live_link();
    let out = link.dock_call(
        "files.write",
        json!({"project_id": "p1", "path": "a.txt", "content": "hi"}),
        Some("a.txt".into()),
    );
    assert_eq!(out.send.len(), 1);
    assert!(out.send[0].contains("files.write"));
    let out = link.on_frame(&json!({"id": 5, "result": {"version": "v2", "size": 2}}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::Dock { method, context, result }
            if *method == "files.write"
                && context.as_deref() == Some("a.txt")
                && matches!(&**result, crate::dock::DockResult::FilesWrite(w) if w.version == "v2")
    ));
}

#[test]
fn dock_error_and_malformed_payload_are_inline_not_fatal() {
    let mut link = live_link();
    link.dock_call(
        "git.stage",
        json!({"thread_id": "t1", "paths": ["a.rs"]}),
        None,
    );
    let out = link.on_frame(
        &json!({"id": 5, "error": {"code": -32000, "message": "index locked"}}).to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::DockFailed { method, message, .. }
            if *method == "git.stage" && message == "index locked"
    ));
    assert!(link.is_live());
    link.dock_call("git.status", json!({"thread_id": "t1"}), None);
    let out = link.on_frame(&json!({"id": 6, "result": {"is_git": "nope"}}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::DockFailed { method, .. } if *method == "git.status"
    ));
    assert!(link.is_live());
}

#[test]
fn dock_call_rejects_non_dock_methods_and_pre_live() {
    let mut link = Link::new();
    assert_eq!(link.dock_call("git.status", json!({}), None).send.len(), 0);
    let mut link = live_link();
    // Composer-typed and generic methods do not degrade to dock.
    assert_eq!(
        link.dock_call("git.branches", json!({}), None).send.len(),
        0
    );
    assert_eq!(
        link.dock_call("threads.archive", json!({}), None)
            .send
            .len(),
        0
    );
}

#[test]
fn call_raw_delivers_success_payload() {
    let mut link = live_link();
    let out = link.call_raw("threads.archive", json!({"thread_id": "t1"}));
    assert_eq!(out.send.len(), 1);
    let out = link.on_frame(&json!({"id": 5, "result": {"archived": true}}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::CallSucceeded { method, result }
            if method == "threads.archive" && result["archived"] == true
    ));
}

#[test]
fn dock_notifications_are_typed() {
    let mut link = live_link();
    let out = link.on_frame(
        &json!({"method": "terminal.activity", "params": {"terminal_id": "term-1", "kind": "command_finished", "exit_code": 0}})
            .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::TerminalActivity(n) if n.terminal_id == "term-1"
    ));
    let out = link.on_frame(
        &json!({"method": "previews.open_requested", "params": {"thread_id": "t1", "target": "http://localhost:3000"}})
            .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::PreviewOpenRequested(n) if n.thread_id == "t1"
    ));
}

#[test]
fn m8_calls_and_notifications_fold_typed() {
    let mut link = live_link();
    // Org rode beside the initial thread list.
    // (Asserted via a refresh round-trip below.)
    let out = link.refresh_m8_lists();
    assert_eq!(out.send.len(), 4);
    assert!(out.send[1].contains("schedules.list"));
    // ids: 5 projects, 6 schedules, 7 notes, 8 tasks
    let out = link.on_frame(
        &json!({"id": 6, "result": {"schedules": [{
            "id": "s1", "name": "Daily", "prompt": "p",
            "project_id": "p1",
            "provider": {"kind": "codex", "instance": "default"},
            "machine": {"kind": "home"},
            "timing": {"kind": "daily", "time": "09:00"},
            "enabled": true
        }]}})
        .to_string(),
    );
    assert!(matches!(&out.events[0], LinkEvent::Schedules(list)
        if list.schedules[0].name == "Daily"));
    // Mutation answers done; failure surfaces typed.
    let out = link.call_m8("schedules.run", json!({"id": "s1"}));
    assert_eq!(out.send.len(), 1);
    let out = link.on_frame(&json!({"id": 9, "result": {}}).to_string());
    assert!(matches!(&out.events[0], LinkEvent::M8CallDone { method }
        if method == "schedules.run"));
    link.call_m8("schedules.delete", json!({"id": "s1"}));
    let out =
        link.on_frame(&json!({"id": 10, "error": {"code": -32000, "message": "nope"}}).to_string());
    assert!(
        matches!(&out.events[0], LinkEvent::M8CallFailed { method, .. }
        if method == "schedules.delete")
    );
    // Changed notifications fold; unknown ones still ignored.
    let out = link.on_frame(
        &json!({"method": "schedules.changed",
                "params": {"deleted_id": "s1", "attention": "paused"}})
        .to_string(),
    );
    assert!(matches!(&out.events[0], LinkEvent::SchedulesChanged(note)
        if note.deleted_id.as_deref() == Some("s1")));
    // History search page keeps its cursor.
    link.call_m8(
        "threads.search",
        json!({"all_projects": true, "archived_only": true}),
    );
    let out = link
        .on_frame(&json!({"id": 11, "result": {"threads": [], "next_cursor": "c2"}}).to_string());
    assert!(matches!(&out.events[0], LinkEvent::HistorySearch(page)
        if page.next_cursor.as_deref() == Some("c2")));
}

#[test]
fn projects_add_group_answer_folds_typed() {
    let mut link = live_link();
    link.call_m8(
        "projects.add",
        json!({"path": "/home/u/group", "kind": "group",
               "members": ["api", "web"]}),
    );
    let out = link.on_frame(
        &json!({"id": 5, "result": {
            "id": "p9", "name": "group", "path": "/home/u/group",
            "kind": "group",
            "members": [{"path": "api", "name": "api"},
                        {"path": "web", "name": "web"}]
        }})
        .to_string(),
    );
    assert!(matches!(&out.events[0], LinkEvent::ProjectAdded(project)
        if project.id == "p9"
            && project.kind == koko_protocol::projects::ProjectKind::Group
            && project.members.len() == 2));
    // A malformed add answer surfaces, never drops silently.
    link.call_m8("projects.add", json!({"path": "/x"}));
    let out = link.on_frame(&json!({"id": 6, "result": {"nope": true}}).to_string());
    assert!(
        matches!(&out.events[0], LinkEvent::M8CallFailed { method, .. }
        if method == "projects.add")
    );
}

#[test]
fn terminal_output_notifications_decode_to_text() {
    let mut link = live_link();
    // `terminal.output` data is base64 ("hi\n").
    let out = link.on_frame(
        &json!({"method": "terminal.output",
                "params": {"terminal_id": "t1", "data": "aGkK"}})
        .to_string(),
    );
    assert!(matches!(&out.events[0],
        LinkEvent::TerminalOutput { terminal_id, text }
        if terminal_id == "t1" && text == "hi\n"));
    // Legacy `terminals.output` carries plain text.
    let out = link.on_frame(
        &json!({"method": "terminals.output",
                "params": {"terminal_id": "t1", "text": "yo"}})
        .to_string(),
    );
    assert!(matches!(&out.events[0],
        LinkEvent::TerminalOutput { text, .. } if text == "yo"));
    assert_eq!(base64_decode("aGk="), Some(b"hi".to_vec()));
    assert_eq!(base64_decode("aGk"), None);
    assert_eq!(base64_decode("a!=="), None);
}

#[test]
fn m8_decode_failure_and_stale_search_surface_honestly() {
    let mut link = live_link();
    link.call_m8("schedules.list", json!({}));
    let out = link.on_frame(&json!({"id": 5, "result": {"schedules": "nope"}}).to_string());
    assert!(matches!(&out.events[0],
        LinkEvent::M8CallFailed { method, message }
        if method == "schedules.list" && message.contains("did not decode")));
    // Two palette queries: the older answer arriving last is dropped.
    link.call_m8("threads.search", json!({"query": "a"}));
    link.call_m8("threads.search", json!({"query": "ab"}));
    let out = link
        .on_frame(&json!({"id": 7, "result": {"threads": [], "next_cursor": "new"}}).to_string());
    assert!(matches!(&out.events[0], LinkEvent::HistorySearch(page)
        if page.next_cursor.as_deref() == Some("new")));
    let out = link
        .on_frame(&json!({"id": 6, "result": {"threads": [], "next_cursor": "old"}}).to_string());
    assert!(out.events.is_empty());
    // Same for commit-graph searches: only the latest page folds.
    link.call_m8("git.log", json!({"thread_id": "t1", "query": "a"}));
    link.call_m8("git.log", json!({"thread_id": "t1", "query": "ab"}));
    let out =
        link.on_frame(&json!({"id": 9, "result": {"commits": [], "branch": "new"}}).to_string());
    assert!(
        matches!(&out.events[0], LinkEvent::GitLog { thread_id, result }
        if thread_id == "t1" && result.branch.as_deref() == Some("new"))
    );
    let out =
        link.on_frame(&json!({"id": 8, "result": {"commits": [], "branch": "old"}}).to_string());
    assert!(out.events.is_empty());
}

#[test]
fn m8_offset_pages_answer_page_events_and_find_stale_drops() {
    let mut link = live_link();
    // Next git.log page: offset rides the event so core
    // appends instead of replacing the graph.
    link.call_m8(
        "git.log",
        json!({"thread_id": "t1", "limit": 100, "offset": 100}),
    );
    let out =
        link.on_frame(&json!({"id": 5, "result": {"commits": [], "has_more": true}}).to_string());
    assert!(matches!(&out.events[0],
        LinkEvent::GitLogPage { thread_id, offset, result }
        if thread_id == "t1" && *offset == 100 && result.has_more));
    // First page (no offset) keeps the replace event.
    link.call_m8("git.log", json!({"thread_id": "t1", "limit": 100}));
    let out = link.on_frame(&json!({"id": 6, "result": {"commits": []}}).to_string());
    assert!(matches!(&out.events[0], LinkEvent::GitLog { .. }));
    // A restarted graph search stales an in-flight next
    // page from the previous search.
    link.call_m8("git.log", json!({"thread_id": "t1", "offset": 200}));
    link.call_m8("git.log", json!({"thread_id": "t1", "query": "new"}));
    let out = link.on_frame(&json!({"id": 7, "result": {"commits": []}}).to_string());
    assert!(out.events.is_empty(), "stale next page dropped");
    let out = link.on_frame(&json!({"id": 8, "result": {"commits": []}}).to_string());
    assert!(matches!(&out.events[0], LinkEvent::GitLog { .. }));
    // threads.find: stale query answers and errors drop
    // like palette/graph; offset pages answer page events.
    link.call_m8("threads.find", json!({"thread_id": "t1", "query": "a"}));
    link.call_m8(
        "threads.find",
        json!({"thread_id": "t1", "query": "ab", "offset": 500}),
    );
    let out =
        link.on_frame(&json!({"id": 9, "error": {"code": -32000, "message": "old"}}).to_string());
    assert!(out.events.is_empty(), "stale find error dropped");
    let out = link.on_frame(
        &json!({"id": 10, "result": {"hits": [], "truncated": true,
                "total": 900, "through_seq": 3}})
        .to_string(),
    );
    assert!(matches!(&out.events[0],
        LinkEvent::ThreadFindPage { thread_id, offset, result }
        if thread_id == "t1" && *offset == 500
            && result.total == Some(900)));
    link.call_m8("threads.find", json!({"thread_id": "t1", "query": "ab"}));
    let out =
        link.on_frame(&json!({"id": 11, "result": {"hits": [], "through_seq": 3}}).to_string());
    assert!(matches!(&out.events[0], LinkEvent::ThreadFind { .. }));
}

#[test]
fn m8_detail_and_org_answers_fold_typed() {
    let mut link = live_link();
    // schedules.get: detail + runs, not dropped to M8CallDone.
    link.call_m8("schedules.get", json!({"id": "s1"}));
    let out = link.on_frame(
        &json!({"id": 5, "result": {"schedule": {
            "id": "s1", "name": "Daily", "prompt": "p",
            "project_id": "p1",
            "provider": {"kind": "codex", "instance": "default"},
            "machine": {"kind": "home"},
            "timing": {"kind": "daily", "time": "09:00"},
            "enabled": true
        }, "runs": []}})
        .to_string(),
    );
    assert!(matches!(&out.events[0], LinkEvent::ScheduleDetail(d)
        if d.schedule.name == "Daily"));
    // threads.update (org action): summary + org fold at once.
    link.call_m8(
        "threads.update",
        json!({"thread_id": "t1", "tags": ["urgent"]}),
    );
    let out = link.on_frame(
        &json!({"id": 6, "result": {
            "id": "t1", "title": "Work", "tags": ["urgent"],
            "snoozed_indefinitely": true
        }})
        .to_string(),
    );
    assert!(matches!(&out.events[0],
        LinkEvent::ThreadUpdated { thread, org }
        if thread.id == "t1" && org.tags == ["urgent"]
            && org.snoozed_indefinitely));
    // notes.search: stale query answer dropped like palette.
    link.call_m8("notes.search", json!({"query": "a"}));
    link.call_m8("notes.search", json!({"query": "ab"}));
    let out = link.on_frame(
        &json!({"id": 8, "result": {"results": [
            {"id": "n1", "snippet": "ab"}]}})
        .to_string(),
    );
    assert!(matches!(&out.events[0], LinkEvent::NotesSearch(h)
        if h.results[0].id == "n1"));
    let out = link.on_frame(&json!({"id": 7, "result": {"results": []}}).to_string());
    assert!(out.events.is_empty());
    // tasks.items.get + roots preview decode typed.
    link.call_m8("tasks.items.get", json!({"id": "k1"}));
    let out = link.on_frame(&json!({"id": 9, "result": {"task": null}}).to_string());
    assert!(matches!(&out.events[0], LinkEvent::TaskDetail(d)
        if d.task.is_none()));
    link.call_m8("projects.roots.preview", json!({"project_id": "p1"}));
    let out =
        link.on_frame(&json!({"id": 10, "result": {"candidates": [], "revision": 3}}).to_string());
    assert!(matches!(&out.events[0], LinkEvent::RootsPreview(p)
        if p.revision == 3));
}
