use super::{Link, LinkEvent, PatchInclusion, ProviderRefresh, base64_decode};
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
fn empty_response_is_a_failure_not_a_stall() {
    // Neither result nor error: the pending is gone, so
    // silence would strand the caller. Session-critical
    // kinds fail the connect; a surface call gets its
    // failure event.
    let mut link = Link::new();
    link.on_open();
    let out = link.on_frame(&json!({"id": 1}).to_string());
    assert!(matches!(
        out.events[0],
        LinkEvent::Failed { fatal: true, .. }
    ));

    let mut link = live_link();
    link.surface_call("settings.get", "settings.get", json!({}));
    // live_link consumed ids 1..=4; the surface call is 5.
    let out = link.on_frame(&json!({"id": 5}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::SurfaceFailed { tag, .. } if tag == "settings.get"
    ));
    assert!(link.is_live(), "recoverable, not fatal");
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

#[test]
fn unknown_and_duplicate_responses_are_ignored() {
    let mut link = live_link();
    // An id nobody issued, and a string id (we only issue
    // numbers), fold to nothing and keep the link live.
    let out = link.on_frame(&json!({"id": 999, "result": {"ok": true}}).to_string());
    assert!(out.events.is_empty() && out.send.is_empty());
    let out = link.on_frame(&json!({"id": "5", "result": {"ok": true}}).to_string());
    assert!(out.events.is_empty());
    assert!(link.is_live());
    // The first answer consumes the pending call; a
    // duplicate answer for the same id is dropped.
    link.call_raw("threads.archive", json!({"thread_id": "t1"}));
    let out = link.on_frame(&json!({"id": 5, "result": {"archived": true}}).to_string());
    assert_eq!(out.events.len(), 1);
    let out = link.on_frame(&json!({"id": 5, "result": {"archived": false}}).to_string());
    assert!(out.events.is_empty());
    // A response with neither result nor error still
    // consumes the call (the real answer arriving after
    // it has nothing to fold into), but it surfaces as a
    // failure instead of stranding the caller in silence.
    link.call_raw("threads.archive", json!({"thread_id": "t1"}));
    let out = link.on_frame(&json!({"id": 6}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::Failed { fatal: false, .. }
    ));
    let out = link.on_frame(&json!({"id": 6, "result": {"archived": true}}).to_string());
    assert!(out.events.is_empty());
    assert!(link.is_live());
    // A frame carrying both result and error is an error:
    // the success payload must not fold as if it landed.
    link.call_raw("threads.archive", json!({"thread_id": "t1"}));
    let out = link.on_frame(
        &json!({"id": 7, "result": {"archived": true},
                "error": {"code": -32000, "message": "refused"}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::Failed { message, fatal: false } if message == "refused"
    ));
    assert!(link.is_live());
}

#[test]
fn generic_call_error_fatality_routing() {
    // A plain error on a generic call is recoverable: the
    // problem title wins over the raw message, and the
    // link stays live for the next call.
    let mut link = live_link();
    link.call_raw("threads.archive", json!({"thread_id": "t1"}));
    let out = link.on_frame(
        &json!({"id": 5, "error": {"code": -32000, "message": "raw",
            "data": {"problem": {"kind": "not_found", "title": "No such thread"}}}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::Failed { message, fatal: false } if message == "No such thread"
    ));
    assert!(link.is_live());
    // A retryable permission problem is not fatal; the
    // hint stands in when there is no title.
    link.call_raw("threads.archive", json!({"thread_id": "t1"}));
    let out = link.on_frame(
        &json!({"id": 6, "error": {"code": -32000, "message": "raw",
            "data": {"problem": {"kind": "permission", "hint": "Ask again",
                                 "retryable": true}}}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::Failed { message, fatal: false } if message == "Ask again"
    ));
    assert!(link.is_live());
    // A non-retryable permission problem kills the link;
    // later frames fold to nothing.
    link.call_raw("threads.archive", json!({"thread_id": "t1"}));
    let out = link.on_frame(
        &json!({"id": 7, "error": {"code": -32000, "message": "raw",
            "data": {"problem": {"kind": "permission", "title": "Denied"}}}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::Failed { message, fatal: true } if message == "Denied"
    ));
    assert!(!link.is_live());
    let out = link.on_frame(
        &json!({"method": "event", "params": {"subscription_id": "s1",
            "event": {"seq": 99, "kind": "thread.updated"}}})
        .to_string(),
    );
    assert!(out.events.is_empty(), "dead link ignores frames");

    // Auth codes are fatal even without problem detail.
    let mut link = live_link();
    link.call_raw("threads.archive", json!({"thread_id": "t1"}));
    let out = link.on_frame(
        &json!({"id": 5, "error": {"code": -32001, "message": "unauthorized"}}).to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::Failed { fatal: true, .. }
    ));
    assert!(!link.is_live());
}

#[test]
fn padded_cased_permission_problem_is_fatal() {
    // A padded/cased problem kind is still a permission
    // refusal: non-retryable kills the link instead of
    // reading as a recoverable error.
    let mut link = live_link();
    link.call_raw("threads.archive", json!({"thread_id": "t1"}));
    let out = link.on_frame(
        &json!({"id": 5, "error": {"code": -32000, "message": "raw",
            "data": {"problem": {"kind": " Permission ", "title": "Denied"}}}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::Failed { message, fatal: true } if message == "Denied"
    ));
    assert!(!link.is_live());
}

#[test]
fn queue_calls_gate_on_live_and_route_errors() {
    let message = koko_protocol::composer::QueuedMessage {
        id: "q1".to_string(),
        thread_id: "t1".to_string(),
        ..koko_protocol::composer::QueuedMessage::default()
    };
    // Nothing queues before the session is live.
    let mut link = Link::new();
    assert_eq!(link.queue_add(&message).send.len(), 0);
    assert_eq!(link.queue_list("t1").send.len(), 0);
    assert_eq!(link.queue_remove("t1", "q1").send.len(), 0);

    let mut link = live_link();
    let out = link.queue_add(&message);
    assert_eq!(out.send.len(), 1);
    assert!(out.send[0].contains("queue.add"));
    assert!(out.send[0].contains("\"id\":\"q1\""));
    // A queue.add error names the thread and message.
    let out =
        link.on_frame(&json!({"id": 5, "error": {"code": -32000, "message": "full"}}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::QueueCallFailed { thread_id, message_id, message }
            if thread_id == "t1" && message_id == "q1" && message == "full"
    ));
    assert!(link.is_live());
    let out = link.queue_update(&message);
    assert!(out.send[0].contains("queue.update"));
    let out = link.queue_remove("t1", "q1");
    assert!(out.send[0].contains("queue.remove"));
    // queue.list errors route as composer failures for
    // the thread, not queue-message failures.
    let out = link.queue_list("t1");
    assert!(out.send[0].contains("queue.list"));
    let out =
        link.on_frame(&json!({"id": 8, "error": {"code": -32000, "message": "gone"}}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::ComposerCallFailed { thread_id: Some(t), message }
            if t == "t1" && message == "gone"
    ));
}

#[test]
fn threads_refresh_never_rewinds_last_seq() {
    let mut link = live_link();
    assert_eq!(link.last_seq(), 5);
    // A refresh reporting an older head (list raced the
    // event stream) must not rewind the resubscribe
    // cursor.
    let out = link.refresh_threads(Some(5));
    assert_eq!(out.send.len(), 1);
    let out =
        link.on_frame(&json!({"id": 5, "result": {"threads": [], "head_seq": 3}}).to_string());
    assert!(matches!(out.events[0], LinkEvent::ThreadsRefreshed { .. }));
    assert_eq!(link.last_seq(), 5);
    // A newer head advances it; a missing head keeps it.
    link.refresh_threads(Some(5));
    link.on_frame(&json!({"id": 6, "result": {"threads": [], "head_seq": 12}}).to_string());
    assert_eq!(link.last_seq(), 12);
    link.refresh_threads(Some(12));
    link.on_frame(&json!({"id": 7, "result": {"threads": []}}).to_string());
    assert_eq!(link.last_seq(), 12);
}

#[test]
fn base64_decode_edges() {
    assert_eq!(base64_decode(""), Some(vec![]));
    assert_eq!(base64_decode("aGVsbG8="), Some(b"hello".to_vec()));
    assert_eq!(base64_decode("aGk="), Some(b"hi".to_vec()));
    assert_eq!(base64_decode("aA=="), Some(b"h".to_vec()));
    assert_eq!(
        base64_decode("aGVsbG8td29ybGQ="),
        Some(b"hello-world".to_vec())
    );
    // Whitespace from wrapped terminal output is ignored.
    assert_eq!(base64_decode("aGVs\nbG8= "), Some(b"hello".to_vec()));
    // Bad length, bad alphabet (url-safe spellings too),
    // and padding anywhere but the final slots refuse.
    assert_eq!(base64_decode("aGk"), None);
    assert_eq!(base64_decode("aG!="), None);
    assert_eq!(base64_decode("aG-s"), None);
    assert_eq!(base64_decode("aG_s"), None);
    assert_eq!(base64_decode("===="), None);
    assert_eq!(base64_decode("Y==="), None);
    assert_eq!(base64_decode("=Y=="), None);
    assert_eq!(base64_decode("YQ==YQ=="), Some(b"aa".to_vec()));
}

#[test]
fn oversized_frames_refuse_both_directions() {
    // Inbound: a frame past the cap is refused whole, not
    // parsed, and the link dies recoverably (the credential
    // is not what failed); later frames are ignored.
    let mut link = live_link();
    let oversized = "x".repeat(koko_protocol::error::MAX_FRAME_BYTES + 1);
    let out = link.on_frame(&oversized);
    assert_eq!(out.send.len(), 0);
    assert!(matches!(
        out.events[..],
        [LinkEvent::Failed { fatal: false, .. }]
    ));
    assert!(!link.is_live());
    let out = link.on_frame(&info_frame(5));
    assert_eq!(out.events.len(), 0);
    assert_eq!(out.send.len(), 0);

    // Outbound: an oversized call never reaches the socket
    // (the daemon would drop it and every call in flight);
    // the caller settles with its failure event and the
    // link stays live for the next call.
    let mut link = live_link();
    let blob = "x".repeat(koko_protocol::error::MAX_FRAME_BYTES);
    let out = link.surface_call("settings.get", "settings.get", json!({ "blob": blob }));
    assert_eq!(out.send.len(), 0);
    assert!(matches!(
        out.events[..],
        [LinkEvent::SurfaceFailed { ref tag, .. }] if tag == "settings.get"
    ));
    assert!(link.is_live());
    let out = link.surface_call("settings.get", "settings.get", json!({}));
    assert_eq!(out.send.len(), 1);
}

#[test]
fn heartbeat_only_while_live_and_answer_is_swallowed() {
    let mut link = Link::new();
    assert_eq!(link.heartbeat().send.len(), 0);
    let mut link = live_link();
    let out = link.heartbeat();
    assert_eq!(out.send.len(), 1);
    assert!(out.send[0].contains("daemon.info"));
    // Heartbeat success and failure both fold to nothing and
    // never kill the link.
    let out = link.on_frame(&info_frame(5));
    assert_eq!(out.events.len(), 0);
    link.heartbeat();
    let out = link.on_frame(
        &json!({"id": 6, "error": {"code": -32001, "message": "unauthorized"}}).to_string(),
    );
    assert_eq!(out.events.len(), 0);
    assert!(link.is_live());
}

#[test]
fn refresh_m8_lists_sends_each_list_once_in_order() {
    let mut link = Link::new();
    assert_eq!(link.refresh_m8_lists().send.len(), 0);
    let mut link = live_link();
    let out = link.refresh_m8_lists();
    let methods: Vec<String> = out
        .send
        .iter()
        .map(|frame| {
            serde_json::from_str::<Value>(frame).unwrap()["method"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(
        methods,
        [
            "projects.list",
            "schedules.list",
            "notes.list",
            "tasks.items.list"
        ]
    );
}

#[test]
fn send_and_steer_gate_and_acceptance_fallbacks() {
    let message = koko_protocol::transcript::UserMessage { parts: vec![] };
    let queued = koko_protocol::composer::QueuedMessage {
        id: "q1".into(),
        thread_id: "t1".into(),
        ..Default::default()
    };
    let mut link = Link::new();
    assert_eq!(link.send_message("t1", &message, "m1").send.len(), 0);
    assert_eq!(link.steer_message(&queued).send.len(), 0);

    let mut link = live_link();
    let out = link.send_message("t1", &message, "m1");
    assert!(out.send[0].contains("threads.send"));
    assert!(out.send[0].contains("\"message_id\":\"m1\""));
    // Daemon omits message_id: the client id stands in so the
    // pending bubble can reconcile.
    let out = link
        .on_frame(&json!({"id": 5, "result": {"turn_id": "turn-1", "queued": false}}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::SendAccepted { thread_id, message_id, turn_id, queued: false }
            if thread_id == "t1" && message_id == "m1" && turn_id == "turn-1"
    ));
    // A daemon-echoed id wins; queued sends say so.
    link.steer_message(&queued);
    let out = link.on_frame(
        &json!({"id": 6, "result": {"turn_id": "", "message_id": "m2", "queued": true}})
            .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::SendAccepted { message_id, queued: true, .. } if message_id == "m2"
    ));
    // Send errors name the client message for Retry/Edit.
    link.send_message("t1", &message, "m3");
    let out =
        link.on_frame(&json!({"id": 7, "error": {"code": -32000, "message": "busy"}}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::SendFailed { thread_id, message_id, message }
            if thread_id == "t1" && message_id == "m3" && message == "busy"
    ));
    assert!(link.is_live());
}

#[test]
fn admin_calls_gate_and_encode_their_params() {
    let mut link = Link::new();
    assert_eq!(
        link.providers_list(None, ProviderRefresh::Forced)
            .send
            .len(),
        0
    );
    assert_eq!(link.files_search("p1", "main", None).send.len(), 0);
    assert_eq!(link.compact("t1").send.len(), 0);
    assert_eq!(link.session_clear("t1").send.len(), 0);

    let mut link = live_link();
    let out = link.providers_list(Some("p1"), ProviderRefresh::Forced);
    assert!(out.send[0].contains("providers.list"));
    assert!(out.send[0].contains("\"force_refresh\":true"));
    let out = link.providers_list(None, ProviderRefresh::Cached);
    // Cached omits the flag entirely (serde default false).
    assert!(!out.send[0].contains("force_refresh"));
    let out = link.files_search("p1", "main", Some("t1"));
    assert!(out.send[0].contains("\"limit\":30"));
    // The query echoes back so stale answers can be dropped.
    let out = link.on_frame(&json!({"id": 7, "result": {"files": [], "total": 0}}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::FilesFound { query, total: 0, .. } if query == "main"
    ));
    // Scoped mention search stays inside the project.
    let out = link.search_threads_scoped("p1", "bug");
    assert!(out.send[0].contains("\"all_projects\":false"));
    assert!(out.send[0].contains("\"project_id\":\"p1\""));
    let out = link.search_threads("bug");
    assert!(out.send[0].contains("\"all_projects\":true"));
}

#[test]
fn open_thread_replaces_subscription_and_close_unsubscribes() {
    let mut link = live_link();
    let out = link.open_thread("t1");
    assert_eq!(out.send.len(), 2); // get + subscribe
    let out = link.on_frame(
        &json!({"id": 6, "result": {"subscription_id": "sub-t1", "head_seq": 5,
                                    "replay_ready": false}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::ThreadSubscribed { thread_id, subscription_id, head_seq: 5, .. }
            if thread_id == "t1" && subscription_id == "sub-t1"
    ));
    // The thread subscription's events.ready is not a second
    // Live for the main stream.
    let out = link.on_frame(
        &json!({"method": "events.ready",
                "params": {"subscription_id": "sub-t1", "head_seq": 5}})
        .to_string(),
    );
    assert_eq!(out.events.len(), 0);
    // Opening another thread unsubscribes the old one first.
    let out = link.open_thread("t2");
    assert_eq!(out.send.len(), 3);
    assert!(out.send[0].contains("events.unsubscribe"));
    assert!(out.send[0].contains("sub-t1"));
    assert!(out.send[1].contains("threads.get"));
    // Unsubscribe is fire-and-forget: even an auth-coded error
    // answer folds to nothing.
    let out =
        link.on_frame(&json!({"id": 7, "error": {"code": -32001, "message": "gone"}}).to_string());
    assert_eq!(out.events.len(), 0);
    assert!(link.is_live());
    // Closing with no live thread subscription sends nothing.
    assert_eq!(link.close_thread().send.len(), 0);
}

#[test]
fn thread_subscribe_negative_head_seq_clamps_to_zero() {
    // Seqs start at 0 on the thread subscription too, as
    // on the global one: a malformed negative head must
    // not become a negative cursor for the shell.
    let mut link = live_link();
    link.open_thread("t1");
    let out = link.on_frame(
        &json!({"id": 6, "result": {"subscription_id": " sub-t1 ", "head_seq": -3,
                                    "replay_ready": false}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::ThreadSubscribed { subscription_id, head_seq: 0, .. }
            if subscription_id == "sub-t1"
    ));
}

#[test]
fn null_result_is_a_success_event_not_silence() {
    let mut link = live_link();
    link.call_raw("threads.archive", json!({"thread_id": "t1"}));
    let out = link.on_frame(&json!({"id": 5, "result": null}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::CallSucceeded { method, result }
            if method == "threads.archive" && result.is_null()
    ));
}

#[test]
fn malformed_session_replies_fail_instead_of_stalling() {
    // Projects row missing its required name.
    let mut link = Link::new();
    link.on_open();
    link.on_frame(&info_frame(1));
    let out = link.on_frame(&json!({"id": 2, "result": {"projects": [{"id": "p1"}]}}).to_string());
    assert!(matches!(
        out.events.last(),
        Some(LinkEvent::Failed { fatal: true, .. })
    ));
    assert!(!link.is_live());

    // Subscribe reply missing head_seq.
    let mut link = Link::new();
    link.on_open();
    link.on_frame(&info_frame(1));
    link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
    link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 5}}).to_string());
    let out = link.on_frame(&json!({"id": 4, "result": {"subscription_id": "s1"}}).to_string());
    assert!(matches!(
        out.events.last(),
        Some(LinkEvent::Failed { fatal: true, .. })
    ));
    assert!(!link.is_live());
}

#[test]
fn stray_or_duplicate_events_ready_does_not_go_live() {
    // Before any handshake, a ready frame is not a session.
    let mut link = Link::new();
    let out = link.on_frame(
        &json!({"method": "events.ready",
                "params": {"subscription_id": "sX", "head_seq": 99}})
        .to_string(),
    );
    assert_eq!(out.events.len(), 0);
    assert!(!link.is_live());
    assert_eq!(link.last_seq(), 0);

    // Duplicate ready while live emits no second Live.
    let mut link = live_link();
    let out = link.on_frame(
        &json!({"method": "events.ready",
                "params": {"subscription_id": "s1", "head_seq": 5}})
        .to_string(),
    );
    assert_eq!(out.events.len(), 0);
    assert!(link.is_live());
}

#[test]
fn thread_subscribe_reply_after_close_unsubscribes_itself() {
    let mut link = live_link();
    let out = link.open_thread("t1");
    assert_eq!(out.send.len(), 2); // get id 5, subscribe id 6
    // Deselect before the subscribe reply lands.
    assert_eq!(link.close_thread().send.len(), 0);
    let out = link.on_frame(
        &json!({"id": 6, "result": {"subscription_id": "sub-t1", "head_seq": 5,
                                    "replay_ready": false}})
        .to_string(),
    );
    // No resurrection: the late subscription unsubscribes.
    assert_eq!(out.events.len(), 0);
    assert_eq!(out.send.len(), 1);
    assert!(out.send[0].contains("events.unsubscribe"));
    assert!(out.send[0].contains("sub-t1"));

    // Switching threads before the first reply: the stale
    // reply unsubscribes, the current one still lands.
    let mut link = live_link();
    link.open_thread("t1"); // get 5, subscribe 6
    link.open_thread("t2"); // get 7, subscribe 8
    let out = link.on_frame(
        &json!({"id": 6, "result": {"subscription_id": "sub-t1", "head_seq": 5,
                                    "replay_ready": false}})
        .to_string(),
    );
    assert_eq!(out.events.len(), 0);
    assert!(out.send[0].contains("events.unsubscribe"));
    assert!(out.send[0].contains("sub-t1"));
    let out = link.on_frame(
        &json!({"id": 8, "result": {"subscription_id": "sub-t2", "head_seq": 5,
                                    "replay_ready": false}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::ThreadSubscribed { thread_id, .. } if thread_id == "t2"
    ));
}

#[test]
fn notification_aliases_and_malformed_payloads() {
    let mut link = live_link();
    // Lagged is its own event (driver resubscribes).
    let out = link.on_frame(&json!({"method": "events.lagged", "params": {}}).to_string());
    assert!(matches!(out.events[0], LinkEvent::Lagged));
    // Settings without the nested key fold the params verbatim.
    let out = link
        .on_frame(&json!({"method": "settings.changed", "params": {"theme": "dark"}}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::SettingsChanged { settings } if settings["theme"] == "dark"
    ));
    // Legacy terminal output spellings (id/data) still fold.
    let out = link.on_frame(
        &json!({"method": "terminals.output",
                "params": {"id": "term-9", "data": "hello"}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::TerminalOutput { terminal_id, text }
            if terminal_id == "term-9" && text == "hello"
    ));
    // Malformed typed notifications are dropped, never fatal.
    for frame in [
        json!({"method": "terminal.activity", "params": {"kind": 3}}),
        json!({"method": "projects.changed", "params": {"projects": "nope"}}),
        json!({"method": "event", "params": {"event": {"seq": "9"}}}),
    ] {
        let out = link.on_frame(&frame.to_string());
        assert_eq!(out.events.len(), 0, "{frame}");
    }
    assert!(link.is_live());
    assert_eq!(link.last_seq(), 5);
}

#[test]
fn turn_diff_patch_inclusion_is_encoded() {
    let mut link = live_link();
    let out = link.turn_diff("t1", "turn-1", PatchInclusion::Omit);
    assert!(out.send[0].contains("\"include_patch\":false"));
    let out = link.turn_diff("t1", "turn-1", PatchInclusion::Include);
    assert!(out.send[0].contains("\"include_patch\":true"));
    // A failed diff is a missing card, not a connection failure.
    let out = link
        .on_frame(&json!({"id": 5, "error": {"code": -32000, "message": "no diff"}}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::TurnDiffFailed { thread_id, turn_id }
            if thread_id == "t1" && turn_id == "turn-1"
    ));
    assert!(link.is_live());
}

#[test]
fn admin_and_request_calls_gate_on_live_and_encode_params() {
    // Nothing leaves before the link is live.
    let mut link = Link::new();
    assert_eq!(link.target_get("t1").send, [] as [std::string::String; 0]);
    assert_eq!(
        link.permissions_apply("t1").send,
        [] as [std::string::String; 0]
    );
    assert_eq!(link.accounts_list().send, [] as [std::string::String; 0]);
    assert_eq!(link.git_branches("p1").send, [] as [std::string::String; 0]);
    assert_eq!(
        link.workspace_skip("t1").send,
        [] as [std::string::String; 0]
    );
    assert_eq!(link.refresh_projects().send, [] as [std::string::String; 0]);
    assert_eq!(
        link.load_older("t1", 10, 20).send,
        [] as [std::string::String; 0]
    );
    assert_eq!(
        link.file_patch("t1", "turn1", "src/main.rs").send,
        [] as [std::string::String; 0]
    );
    assert_eq!(
        link.approvals_list(None).send,
        [] as [std::string::String; 0]
    );
    assert_eq!(
        link.thread_answer("t1", "r1", &["yes".into()]).send,
        [] as [std::string::String; 0]
    );
    assert_eq!(
        link.requests_progress(Some("t1")).send,
        [] as [std::string::String; 0]
    );

    let mut link = live_link();
    let frame = |out: super::LinkOutput| {
        assert_eq!(out.send.len(), 1);
        out.send.into_iter().next().unwrap()
    };
    assert!(frame(link.target_get("t1")).contains("threads.target.get"));
    assert!(frame(link.permissions_apply("t1")).contains("threads.permissions.apply"));
    assert!(frame(link.accounts_list()).contains("providers.accounts.list"));
    let branches = frame(link.git_branches("p1"));
    assert!(branches.contains("git.branches"));
    assert!(branches.contains("\"project_id\":\"p1\""));
    assert!(frame(link.workspace_skip("t1")).contains("threads.workspace_skip"));
    assert!(frame(link.refresh_projects()).contains("projects.list"));
    let older = frame(link.load_older("t1", 10, 20));
    assert!(older.contains("threads.get"));
    assert!(older.contains("\"before_seq\":10"));
    let patch = frame(link.file_patch("t1", "turn1", "src/main.rs"));
    assert!(patch.contains("\"include_patch\":true"));
    assert!(patch.contains("\"path\":\"src/main.rs\""));
    // Unscoped lists send an explicit null thread filter.
    assert!(frame(link.approvals_list(None)).contains("\"thread_id\":null"));
    let answer = frame(link.thread_answer("t1", "r1", &["yes".into(), "no".into()]));
    assert!(answer.contains("\"answers\":[\"yes\",\"no\"]"));
    assert!(frame(link.requests_progress(Some("t1"))).contains("\"thread_id\":\"t1\""));
}

#[test]
fn create_thread_gates_on_live_and_keeps_client_ids() {
    let params = koko_protocol::composer::ThreadsCreateParams {
        provider: koko_protocol::model::ProviderInstance {
            kind: "codex".into(),
            instance: "default".into(),
        },
        thread_id: Some("thread-1".into()),
        message_id: Some("msg-1".into()),
        ..Default::default()
    };
    let mut link = Link::new();
    assert_eq!(
        link.create_thread(&params).send,
        [] as [std::string::String; 0]
    );
    let mut link = live_link();
    let out = link.create_thread(&params);
    assert_eq!(out.send.len(), 1);
    assert!(out.send[0].contains("threads.create"));
    assert!(out.send[0].contains("\"thread_id\":\"thread-1\""));
    assert!(out.send[0].contains("\"message_id\":\"msg-1\""));
}

#[test]
fn admin_calls_wait_for_live_stage() {
    let provider = koko_protocol::model::ProviderInstance {
        kind: "codex".to_string(),
        instance: "default".to_string(),
    };
    let update = koko_protocol::composer::ThreadsUpdateParams {
        thread_id: "t1".to_string(),
        title: Some("Renamed".to_string()),
        pinned: None,
        permission_mode: None,
        keep_out_of_older: None,
        move_out_of_older: false,
    };
    let target = koko_protocol::composer::ThreadTargetParams {
        thread_id: "t1".to_string(),
        target: koko_protocol::composer::SessionTarget {
            provider: provider.clone(),
            model: None,
            effort: None,
        },
        inherit_account: false,
    };
    let skills = koko_protocol::composer::SkillsListParams {
        instance: None,
        project_id: "p1".to_string(),
        provider: "codex".to_string(),
        include_other_agents: false,
    };

    // Before the link is live every admin call is a silent
    // no-op: nothing is queued onto a dead transport.
    let mut link = Link::new();
    assert_eq!(link.update_thread(&update).send.len(), 0);
    assert_eq!(link.target_set(&target).send.len(), 0);
    assert_eq!(link.accounts_catalog(&provider, Some("p1")).send.len(), 0);
    assert_eq!(link.skills_list("k1", &skills).send.len(), 0);

    let mut link = live_link();
    let out = link.update_thread(&update);
    assert_eq!(out.send.len(), 1);
    assert!(out.send[0].contains("threads.update"), "{}", out.send[0]);
    assert!(out.send[0].contains("Renamed"), "{}", out.send[0]);
    let out = link.target_set(&target);
    assert_eq!(out.send.len(), 1);
    assert!(
        out.send[0].contains("threads.target.set"),
        "{}",
        out.send[0]
    );
    let out = link.accounts_catalog(&provider, None);
    assert_eq!(out.send.len(), 1);
    assert!(
        out.send[0].contains("providers.accounts.catalog"),
        "{}",
        out.send[0]
    );
    let out = link.skills_list("k1", &skills);
    assert_eq!(out.send.len(), 1);
    assert!(out.send[0].contains("skills.list"), "{}", out.send[0]);
}

#[test]
fn typed_thread_calls_send_expected_params_when_live() {
    let mut link = live_link();
    let out = link.tool_output("t1", "call-9", Some(12));
    assert_eq!(out.send.len(), 1);
    let frame: Value = serde_json::from_str(&out.send[0]).unwrap();
    assert_eq!(frame["method"], "threads.tool_output");
    assert_eq!(frame["params"]["thread_id"], "t1");
    assert_eq!(frame["params"]["tool_call_id"], "call-9");
    assert_eq!(frame["params"]["start_seq"], 12);
    assert_eq!(frame["params"]["include_tool_stream"], true);

    let out = link.tool_output("t1", "call-9", None);
    let frame: Value = serde_json::from_str(&out.send[0]).unwrap();
    assert!(frame["params"].get("start_seq").is_none_or(Value::is_null));

    let out = link.revert("t1", "turn-3");
    let frame: Value = serde_json::from_str(&out.send[0]).unwrap();
    assert_eq!(frame["method"], "threads.revert");
    assert_eq!(
        frame["params"],
        json!({"thread_id": "t1", "turn_id": "turn-3"})
    );

    let out = link.interrupt("t1");
    let frame: Value = serde_json::from_str(&out.send[0]).unwrap();
    assert_eq!(frame["method"], "threads.interrupt");
    assert_eq!(frame["params"], json!({"thread_id": "t1"}));
}

#[test]
fn approval_and_request_actions_send_expected_params_when_live() {
    let mut link = live_link();
    let params = koko_protocol::requests::ApprovalsRespondParams {
        approval_id: "ap-1".to_string(),
        decision: koko_protocol::transcript::ApprovalDecision::Deny {
            reason: Some("not now".to_string()),
        },
    };
    let out = link.approval_respond(&params);
    assert_eq!(out.send.len(), 1);
    let frame: Value = serde_json::from_str(&out.send[0]).unwrap();
    assert_eq!(frame["method"], "approvals.respond");
    assert_eq!(frame["params"]["approval_id"], "ap-1");
    assert_eq!(frame["params"]["decision"], "deny");
    assert_eq!(frame["params"]["reason"], "not now");

    let params = koko_protocol::requests::RequestsActParams {
        approval_id: "ap-2".to_string(),
        action: "paste".to_string(),
        value: Some("code-123".to_string()),
    };
    let out = link.requests_act(&params);
    let frame: Value = serde_json::from_str(&out.send[0]).unwrap();
    assert_eq!(frame["method"], "requests.act");
    assert_eq!(
        frame["params"],
        json!({"approval_id": "ap-2", "action": "paste", "value": "code-123"})
    );
}

#[test]
fn typed_thread_calls_are_noops_before_live() {
    let mut link = Link::new();
    assert_eq!(link.tool_output("t1", "c1", None).send.len(), 0);
    assert_eq!(link.revert("t1", "turn-1").send.len(), 0);
    assert_eq!(link.interrupt("t1").send.len(), 0);
    let respond = koko_protocol::requests::ApprovalsRespondParams {
        approval_id: "ap-1".to_string(),
        decision: koko_protocol::transcript::ApprovalDecision::AllowOnce,
    };
    assert_eq!(link.approval_respond(&respond).send.len(), 0);
    let act = koko_protocol::requests::RequestsActParams {
        approval_id: "ap-1".to_string(),
        action: "cancel".to_string(),
        value: None,
    };
    assert_eq!(link.requests_act(&act).send.len(), 0);
}

#[test]
fn terminal_output_segmented_and_invalid_base64() {
    let mut link = live_link();
    // Concatenated padded segments decode as one stream
    // (the daemon may segment terminal output).
    let out = link.on_frame(
        &json!({"method": "terminal.output",
                "params": {"terminal_id": "t1", "data": "aGk=aGk="}})
        .to_string(),
    );
    assert!(matches!(&out.events[0],
        LinkEvent::TerminalOutput { text, .. } if text == "hihi"));
    // Invalid base64 delivers an empty chunk, never drops the
    // notification or kills the link.
    let out = link.on_frame(
        &json!({"method": "terminal.output",
                "params": {"terminal_id": "t1", "data": "!!!"}})
        .to_string(),
    );
    assert!(matches!(&out.events[0],
        LinkEvent::TerminalOutput { terminal_id, text }
        if terminal_id == "t1" && text.is_empty()));
    assert!(link.is_live());
}

#[test]
fn request_ids_wrap_instead_of_overflowing() {
    // A link that somehow issued i64::MAX requests must keep
    // issuing distinct ids, not overflow-panic (debug builds)
    // or reuse the in-flight id.
    let mut link = Link::new();
    link.next_id = i64::MAX;
    let out = link.on_open();
    assert!(
        out.send[0].contains(&format!("\"id\":{}", i64::MAX)),
        "{}",
        out.send[0]
    );
    let out = link.on_open();
    assert!(
        out.send[0].contains(&format!("\"id\":{}", i64::MIN)),
        "{}",
        out.send[0]
    );
    assert_eq!(link.pending.len(), 2);
}

#[test]
fn m8_seq_wraps_and_lists_done_saturates() {
    let mut link = live_link();
    link.m8_next_seq = u64::MAX;
    let out = link.call_m8(
        koko_protocol::projects::methods::THREADS_SEARCH,
        json!({"query": "x"}),
    );
    assert_eq!(out.send.len(), 1);
    // Wrapped to 0 and recorded as the latest search seq, so
    // its answer is not mistaken for a stale pre-wrap one.
    assert_eq!(link.latest_search_seq, 0);
    // Duplicate list completions can never overflow the u8.
    link.lists_done = u8::MAX;
    let mut out = super::LinkOutput::default();
    link.list_done(&mut out);
    assert_eq!(link.lists_done, u8::MAX);
    assert!(out.send.is_empty(), "already live: no resubscribe");
}

#[test]
fn negative_head_seq_never_becomes_the_cursor() {
    // A malformed negative head must not subscribe (or
    // resubscribe) from a negative cursor: seqs start at 0,
    // so the cursor clamps there and replay covers the gap.
    let mut link = Link::new();
    link.on_open();
    link.on_frame(&info_frame(1));
    link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
    let out =
        link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": -7}}).to_string());
    assert_eq!(out.send.len(), 1);
    assert!(out.send[0].contains("\"after_seq\":0"), "{}", out.send[0]);
    assert_eq!(link.last_seq(), 0);
    // The subscribe reply and events.ready clamp the same way.
    let out = link.on_frame(
        &json!({"id": 4, "result": {"subscription_id": "s1", "head_seq": -3, "replay_ready": false}})
            .to_string(),
    );
    assert!(matches!(out.events[0], LinkEvent::Live { head_seq: 0, .. }));
    assert_eq!(link.last_seq(), 0);
    // A refresh with a negative head keeps the cursor too.
    link.refresh_threads(Some(0));
    link.on_frame(&json!({"id": 5, "result": {"threads": [], "head_seq": -1}}).to_string());
    assert_eq!(link.last_seq(), 0);
}

#[test]
fn blank_terminal_and_subscription_ids_name_nothing() {
    // Blank terminal ids drop in both output spellings
    // instead of collapsing into one phantom buffer.
    let mut link = live_link();
    for frame in [
        json!({"method": "terminal.output",
               "params": {"terminal_id": "  ", "data": "aGkK"}}),
        json!({"method": "terminals.output",
               "params": {"terminal_id": "", "text": "yo"}}),
        json!({"method": "terminals.output", "params": {"text": "yo"}}),
    ] {
        let out = link.on_frame(&frame.to_string());
        assert_eq!(out.events.len(), 0, "{frame}");
    }
    assert!(link.is_live());
    // A blank events.ready id never takes the link live;
    // the real ready still does.
    let mut link = Link::new();
    link.on_open();
    link.on_frame(&info_frame(1));
    link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
    link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 5}}).to_string());
    link.on_frame(
        &json!({"id": 4, "result": {"subscription_id": "s1", "head_seq": 5, "replay_ready": true}})
            .to_string(),
    );
    let out = link.on_frame(
        &json!({"method": "events.ready", "params": {"subscription_id": "  ", "head_seq": 5}})
            .to_string(),
    );
    assert_eq!(out.events.len(), 0);
    assert!(!link.is_live());
    let out = link.on_frame(
        &json!({"method": "events.ready", "params": {"subscription_id": "s1", "head_seq": 5}})
            .to_string(),
    );
    assert!(matches!(out.events[0], LinkEvent::Live { .. }));
    // A blank subscription id in the subscribe reply is an
    // unusable reply, not a live session.
    let mut link = Link::new();
    link.on_open();
    link.on_frame(&info_frame(1));
    link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
    link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 5}}).to_string());
    let out = link.on_frame(
        &json!({"id": 4, "result": {"subscription_id": "  ", "head_seq": 5, "replay_ready": false}})
            .to_string(),
    );
    assert!(matches!(
        out.events[0],
        LinkEvent::Failed { fatal: true, .. }
    ));
    assert!(!link.is_live());
}

#[test]
fn blank_send_ack_and_terminal_notifications_name_nothing() {
    let message = koko_protocol::transcript::UserMessage { parts: vec![] };
    let mut link = live_link();
    link.send_message("t1", &message, "m1");
    // A blank ack id keeps the stable client id, like an
    // omitted one; a padded echo trims.
    let out = link.on_frame(
        &json!({"id": 5, "result": {"message_id": "  ", "turn_id": "turn-1"}}).to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::SendAccepted { message_id, .. } if message_id == "m1"
    ));
    link.send_message("t1", &message, "m2");
    let out = link.on_frame(
        &json!({"id": 6, "result": {"message_id": " m9 ", "turn_id": " turn-2 "}}).to_string(),
    );
    // The padded turn echo folds too: it must match the
    // transcript turn key, not carry its padding.
    assert!(matches!(
        &out.events[0],
        LinkEvent::SendAccepted { message_id, turn_id, .. }
            if message_id == "m9" && turn_id == "turn-2"
    ));
    // Blank terminal ids drop for exited/activity too, not
    // just output: no phantom buffer events.
    for frame in [
        json!({"method": "terminal.exited", "params": {}}),
        json!({"method": "terminal.exited", "params": {"terminal_id": "  "}}),
        json!({"method": "terminal.activity", "params": {}}),
        json!({"method": "terminal.activity", "params": {"terminal_id": ""}}),
    ] {
        let out = link.on_frame(&frame.to_string());
        assert_eq!(out.events.len(), 0, "{frame}");
    }
    assert!(link.is_live());
}

#[test]
fn padded_subscription_ids_canonicalize_and_match_ready() {
    let mut link = Link::new();
    link.on_open();
    link.on_frame(&info_frame(1));
    link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
    link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 5}}).to_string());
    // The subscribe reply pads the id; events.ready pads it
    // differently. They are the same subscription.
    let out = link.on_frame(
        &json!({"id": 4, "result": {"subscription_id": " s1 ", "head_seq": 5, "replay_ready": true}})
            .to_string(),
    );
    assert_eq!(out.events.len(), 0);
    let out = link.on_frame(
        &json!({"method": "events.ready",
                "params": {"subscription_id": "s1 ", "head_seq": 5}})
        .to_string(),
    );
    assert!(
        matches!(
            &out.events[0],
            LinkEvent::Live { subscription_id, .. } if subscription_id == "s1"
        ),
        "{:?}",
        out.events
    );
    assert!(link.is_live());

    // A padded thread-subscription id is stored and
    // unsubscribed under its canonical spelling.
    let out = link.open_thread("t1");
    assert_eq!(out.send.len(), 2);
    let out = link.on_frame(
        &json!({"id": 6, "result": {"subscription_id": " sub-t1 ", "head_seq": 5,
                                    "replay_ready": false}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::ThreadSubscribed { subscription_id, .. }
            if subscription_id == "sub-t1"
    ));
    let out = link.close_thread();
    assert_eq!(out.send.len(), 1);
    assert!(
        out.send[0].contains("\"subscription_id\":\"sub-t1\""),
        "{}",
        out.send[0]
    );
}

fn sent_params(out: &super::LinkOutput) -> Value {
    assert_eq!(out.send.len(), 1, "{:?}", out.send);
    let frame: Value = serde_json::from_str(&out.send[0]).unwrap();
    frame["params"].clone()
}

#[test]
fn padded_outbound_identities_fold_and_blank_acts_on_nothing() {
    let mut link = live_link();
    // Padding is not identity: every typed call reaches
    // the daemon (and its pending entry) canonical.
    assert_eq!(sent_params(&link.target_get(" t1 "))["thread_id"], "t1");
    assert_eq!(
        sent_params(&link.permissions_apply(" t1 "))["thread_id"],
        "t1"
    );
    assert_eq!(sent_params(&link.compact(" t1 "))["thread_id"], "t1");
    assert_eq!(sent_params(&link.session_clear(" t1 "))["thread_id"], "t1");
    assert_eq!(sent_params(&link.workspace_skip(" t1 "))["thread_id"], "t1");
    assert_eq!(sent_params(&link.interrupt(" t1 "))["thread_id"], "t1");
    assert_eq!(
        sent_params(&link.load_older(" t1 ", 9, 3))["thread_id"],
        "t1"
    );
    let params = sent_params(&link.tool_output(" t1 ", " call-1 ", None));
    assert_eq!(params["thread_id"], "t1");
    assert_eq!(params["tool_call_id"], "call-1");
    let params = sent_params(&link.turn_diff(" t1 ", " turn-1 ", PatchInclusion::Omit));
    assert_eq!(
        params,
        json!({"thread_id": "t1", "turn_id": "turn-1", "include_patch": false})
    );
    let params = sent_params(&link.file_patch(" t1 ", " turn-1 ", " src/main.rs "));
    assert_eq!(params["path"], "src/main.rs");
    let params = sent_params(&link.revert(" t1 ", " turn-1 "));
    assert_eq!(params, json!({"thread_id": "t1", "turn_id": "turn-1"}));
    let params = sent_params(&link.thread_answer(" t1 ", " req-1 ", &[" yes ".to_string()]));
    assert_eq!(params["request_id"], "req-1");
    // Answers are user text and stay exact.
    assert_eq!(params["answers"], json!([" yes "]));
    assert_eq!(sent_params(&link.queue_list(" t1 "))["thread_id"], "t1");
    let params = sent_params(&link.queue_remove(" t1 ", " msg-1 "));
    assert_eq!(params, json!({"thread_id": "t1", "id": "msg-1"}));
    assert_eq!(sent_params(&link.git_branches(" p1 "))["project_id"], "p1");
    let params = sent_params(&link.files_search(" p1 ", " main ", Some(" t1 ")));
    assert_eq!(params["project_id"], "p1");
    assert_eq!(params["thread_id"], "t1");
    // The search query is user text and stays exact.
    assert_eq!(params["query"], " main ");
    let params = sent_params(&link.files_search("p1", "main", Some("  ")));
    assert_eq!(params.get("thread_id"), None);
    assert_eq!(
        sent_params(&link.search_threads_scoped(" p1 ", "work"))["project_id"],
        "p1"
    );

    // A blank identity names nothing: no frame goes out
    // asking the daemon about no thread/project/turn.
    for out in [
        link.target_get("  "),
        link.permissions_apply(""),
        link.compact(" "),
        link.session_clear(""),
        link.workspace_skip(" "),
        link.interrupt(""),
        link.load_older(" ", 9, 3),
        link.tool_output("t1", " ", None),
        link.turn_diff("t1", "", PatchInclusion::Omit),
        link.file_patch("t1", "turn-1", " "),
        link.revert("", "turn-1"),
        link.thread_answer("t1", " ", &[]),
        link.queue_list(""),
        link.queue_remove("t1", " "),
        link.git_branches(" "),
        link.files_search("", "main", None),
        link.search_threads_scoped(" ", "work"),
    ] {
        assert_eq!(out.send.len(), 0);
    }
}

#[test]
fn padded_message_identities_fold_and_blank_sends_nothing() {
    let mut link = live_link();
    let message = koko_protocol::transcript::UserMessage::default();
    let params = sent_params(&link.send_message(" t1 ", &message, " msg-1 "));
    assert_eq!(params["thread_id"], "t1");
    assert_eq!(params["message_id"], "msg-1");
    assert_eq!(link.send_message("t1", &message, " ").send.len(), 0);
    assert_eq!(link.send_message(" ", &message, "msg-1").send.len(), 0);

    let queued = koko_protocol::composer::QueuedMessage {
        id: " msg-2 ".to_string(),
        thread_id: " t1 ".to_string(),
        message: message.clone(),
    };
    let params = sent_params(&link.steer_message(&queued));
    assert_eq!(params["id"], "msg-2");
    assert_eq!(params["thread_id"], "t1");
    let params = sent_params(&link.queue_add(&queued));
    assert_eq!(params["id"], "msg-2");
    let params = sent_params(&link.queue_update(&queued));
    assert_eq!(params["thread_id"], "t1");
    let blank = koko_protocol::composer::QueuedMessage {
        id: " ".to_string(),
        ..queued.clone()
    };
    assert_eq!(link.steer_message(&blank).send.len(), 0);
    assert_eq!(link.queue_add(&blank).send.len(), 0);
    assert_eq!(link.queue_update(&blank).send.len(), 0);

    // Create: blank client ids read as absent, padded
    // members fold to one row each, and branch keys fold
    // onto their member.
    let create = koko_protocol::composer::ThreadsCreateParams {
        project_id: Some(" p1 ".to_string()),
        provider: koko_protocol::model::ProviderInstance {
            kind: " codex ".to_string(),
            instance: " default ".to_string(),
        },
        model: Some("  ".to_string()),
        base_branch: Some(" main ".to_string()),
        thread_id: Some(" ".to_string()),
        message_id: Some(" msg-3 ".to_string()),
        members: Some(vec![
            " api ".to_string(),
            "api".to_string(),
            " ".to_string(),
            "web".to_string(),
        ]),
        base_branches: Some(
            [
                (" api ".to_string(), " dev ".to_string()),
                ("api".to_string(), "other".to_string()),
                (" ".to_string(), "dev".to_string()),
            ]
            .into_iter()
            .collect(),
        ),
        ..Default::default()
    };
    let params = sent_params(&link.create_thread(&create));
    assert_eq!(params["project_id"], "p1");
    assert_eq!(params["provider"]["kind"], "codex");
    assert_eq!(params["provider"]["instance"], "default");
    assert_eq!(params.get("model"), None);
    assert_eq!(params["base_branch"], "main");
    assert_eq!(params.get("thread_id"), None);
    assert_eq!(params["message_id"], "msg-3");
    assert_eq!(params["members"], json!(["api", "web"]));
    assert_eq!(params["base_branches"], json!({"api": "dev"}));

    let mut blank_kind = create;
    blank_kind.provider.kind = " ".to_string();
    assert_eq!(link.create_thread(&blank_kind).send.len(), 0);
}

#[test]
fn padded_params_struct_identities_fold() {
    let mut link = live_link();
    let update = koko_protocol::composer::ThreadsUpdateParams {
        thread_id: " t1 ".to_string(),
        title: Some(" padded title ".to_string()),
        pinned: None,
        permission_mode: None,
        keep_out_of_older: None,
        move_out_of_older: false,
    };
    let params = sent_params(&link.update_thread(&update));
    assert_eq!(params["thread_id"], "t1");
    // Titles are user text and stay exact.
    assert_eq!(params["title"], " padded title ");
    let blank = koko_protocol::composer::ThreadsUpdateParams {
        thread_id: " ".to_string(),
        ..update
    };
    assert_eq!(link.update_thread(&blank).send.len(), 0);

    let target = koko_protocol::composer::ThreadTargetParams {
        thread_id: " t1 ".to_string(),
        target: koko_protocol::composer::SessionTarget {
            provider: koko_protocol::model::ProviderInstance {
                kind: " codex ".to_string(),
                instance: " default ".to_string(),
            },
            model: Some(" gpt ".to_string()),
            effort: Some(" ".to_string()),
        },
        inherit_account: false,
    };
    let params = sent_params(&link.target_set(&target));
    assert_eq!(params["thread_id"], "t1");
    assert_eq!(params["target"]["provider"]["kind"], "codex");
    assert_eq!(params["target"]["model"], "gpt");
    assert_eq!(params["target"].get("effort"), None);

    // A blank optional project is an unscoped list, not
    // a project spelled with spaces.
    let params = sent_params(&link.providers_list(Some("  "), ProviderRefresh::Cached));
    assert_eq!(params.get("project_id"), None);
    let params = sent_params(&link.providers_list(Some(" p1 "), ProviderRefresh::Cached));
    assert_eq!(params["project_id"], "p1");

    let provider = koko_protocol::model::ProviderInstance {
        kind: " codex ".to_string(),
        instance: " default ".to_string(),
    };
    let params = sent_params(&link.accounts_catalog(&provider, Some(" p1 ")));
    assert_eq!(params["provider"]["kind"], "codex");
    assert_eq!(params["project_id"], "p1");
    let blank_provider = koko_protocol::model::ProviderInstance {
        kind: " ".to_string(),
        instance: "default".to_string(),
    };
    assert_eq!(link.accounts_catalog(&blank_provider, None).send.len(), 0);
}

#[test]
fn padded_catalog_and_approval_identities_fold() {
    let mut link = live_link();
    let skills = koko_protocol::composer::SkillsListParams {
        instance: Some(" default ".to_string()),
        project_id: " p1 ".to_string(),
        provider: " codex ".to_string(),
        include_other_agents: false,
    };
    let params = sent_params(&link.skills_list(" key-1 ", &skills));
    assert_eq!(params["project_id"], "p1");
    assert_eq!(params["provider"], "codex");
    assert_eq!(params["instance"], "default");
    assert_eq!(link.skills_list(" ", &skills).send.len(), 0);

    let respond = koko_protocol::requests::ApprovalsRespondParams {
        approval_id: " ap-1 ".to_string(),
        decision: koko_protocol::transcript::ApprovalDecision::AllowOnce,
    };
    assert_eq!(
        sent_params(&link.approval_respond(&respond))["approval_id"],
        "ap-1"
    );
    let blank = koko_protocol::requests::ApprovalsRespondParams {
        approval_id: " ".to_string(),
        ..respond
    };
    assert_eq!(link.approval_respond(&blank).send.len(), 0);

    let act = koko_protocol::requests::RequestsActParams {
        approval_id: " ap-2 ".to_string(),
        action: " paste ".to_string(),
        value: Some(" code-123 ".to_string()),
    };
    let params = sent_params(&link.requests_act(&act));
    assert_eq!(params["approval_id"], "ap-2");
    assert_eq!(params["action"], "paste");
    // The pasted value stays exact.
    assert_eq!(params["value"], " code-123 ");
    let blank = koko_protocol::requests::RequestsActParams {
        action: " ".to_string(),
        ..act
    };
    assert_eq!(link.requests_act(&blank).send.len(), 0);

    // Optional thread filters: blank reads as unfiltered.
    assert_eq!(
        sent_params(&link.approvals_list(Some(" t1 ")))["thread_id"],
        "t1"
    );
    assert_eq!(
        sent_params(&link.approvals_list(Some(" ")))["thread_id"],
        Value::Null
    );
    assert_eq!(
        sent_params(&link.requests_progress(Some(" t1 ")))["thread_id"],
        "t1"
    );
    assert_eq!(
        sent_params(&link.requests_progress(Some("")))["thread_id"],
        Value::Null
    );
}

#[test]
fn padded_methods_tags_and_open_thread_fold() {
    let mut link = live_link();
    let out = link.call_raw(" threads.list ", json!({}));
    assert_eq!(out.send.len(), 1);
    assert!(out.send[0].contains("\"threads.list\""), "{}", out.send[0]);
    assert_eq!(link.call_raw(" ", json!({})).send.len(), 0);

    let out = link.surface_call(" settings.get ", " settings.get ", json!({}));
    assert_eq!(out.send.len(), 1);
    assert!(out.send[0].contains("\"settings.get\""), "{}", out.send[0]);
    assert_eq!(
        link.surface_call(" ", "settings.get", json!({})).send.len(),
        0
    );
    assert_eq!(
        link.surface_call("settings.get", " ", json!({})).send.len(),
        0
    );

    // A padded M8 method still registers for staleness
    // and its thread id folds in params and pending.
    let out = link.call_m8(" threads.find ", json!({"thread_id": " t1 ", "query": "x"}));
    assert_eq!(sent_params(&out)["thread_id"], "t1");
    let out = link.call_m8("threads.find", json!({"thread_id": " ", "query": "y"}));
    assert_eq!(sent_params(&out).get("thread_id"), None);
    assert_eq!(link.call_m8(" ", json!({})).send.len(), 0);

    // Dock methods stay exact by design (a near-miss
    // spelling is not silently canonicalized).
    assert_eq!(
        link.dock_call(" files.write ", json!({"path": "a.txt"}), None)
            .send
            .len(),
        0
    );

    // Opening a padded thread fetches and subscribes
    // canonical; opening a blank one neither fetches
    // nor tears down the live subscription.
    let out = link.open_thread(" t1 ");
    assert_eq!(out.send.len(), 2);
    assert!(out.send.iter().all(|frame| !frame.contains(" t1 ")));
    let frame: Value = serde_json::from_str(&out.send[0]).unwrap();
    let get_id = frame["id"].as_i64().unwrap();
    link.on_frame(
        &json!({"id": get_id, "result": {"thread": {"id": "t1"}, "transcript": []}}).to_string(),
    );
    let frame: Value = serde_json::from_str(&out.send[1]).unwrap();
    let sub_id = frame["id"].as_i64().unwrap();
    link.on_frame(
        &json!({"id": sub_id, "result": {"subscription_id": "sub-t1", "head_seq": 5,
                                         "replay_ready": false}})
        .to_string(),
    );
    assert_eq!(link.open_thread("  ").send.len(), 0);
    let out = link.close_thread();
    assert_eq!(out.send.len(), 1);
    assert!(out.send[0].contains("\"sub-t1\""), "{}", out.send[0]);
}

#[test]
fn padded_notification_methods_still_route() {
    // Padding is not part of a method name: a padded
    // events.ready is the ready that takes the link live,
    // and padded terminal/preview/changed notifications
    // fold like their canonical spellings.
    let mut link = Link::new();
    link.on_open();
    link.on_frame(&info_frame(1));
    link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
    link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 5}}).to_string());
    link.on_frame(
        &json!({"id": 4, "result": {"subscription_id": "s1", "head_seq": 5, "replay_ready": true}})
            .to_string(),
    );
    let out = link.on_frame(
        &json!({"method": " events.ready ", "params": {"subscription_id": "s1", "head_seq": 5}})
            .to_string(),
    );
    assert!(matches!(out.events[0], LinkEvent::Live { .. }));
    assert!(link.is_live());

    let out = link.on_frame(
        &json!({"method": " terminal.output ",
                "params": {"terminal_id": " term-1 ", "data": "aGkK"}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::TerminalOutput { terminal_id, text }
            if terminal_id == "term-1" && text == "hi\n"
    ));
    // Legacy spelling canonicalizes the id the same way.
    let out = link.on_frame(
        &json!({"method": "terminals.output",
                "params": {"terminal_id": " term-1", "text": "yo"}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::TerminalOutput { terminal_id, .. } if terminal_id == "term-1"
    ));
    let out = link.on_frame(
        &json!({"method": "terminal.exited",
                "params": {"terminal_id": "term-1 ", "exit_code": 0}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::TerminalExited(n) if n.terminal_id == "term-1"
    ));
    let out = link.on_frame(
        &json!({"method": "terminal.activity",
                "params": {"terminal_id": " term-1", "thread_id": " t1 ",
                           "kind": "command_finished"}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::TerminalActivity(n)
            if n.terminal_id == "term-1" && n.thread_id.as_deref() == Some("t1")
    ));
    // A blank activity thread reads as absent, not an id
    // spelled with spaces.
    let out = link.on_frame(
        &json!({"method": "terminal.activity",
                "params": {"terminal_id": "term-1", "thread_id": "  ",
                           "kind": "output"}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::TerminalActivity(n) if n.thread_id.is_none()
    ));
}

#[test]
fn blank_preview_and_progress_notifications_name_nothing() {
    let mut link = live_link();
    // A blank preview target opens a preview of nothing;
    // padded target/thread/title fold canonical, and a
    // blank title reads as absent.
    let out = link.on_frame(
        &json!({"method": "previews.open_requested",
                "params": {"thread_id": "t1", "target": "  "}})
        .to_string(),
    );
    assert_eq!(out.events.len(), 0);
    let out = link.on_frame(
        &json!({"method": "previews.open_requested",
                "params": {"thread_id": " t1 ", "target": " http://localhost:3000 ",
                           "title": "  "}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::PreviewOpenRequested(n)
            if n.thread_id == "t1"
                && n.target == "http://localhost:3000"
                && n.title.is_none()
    ));
    // Progress for a blank approval/thread names no card
    // or thread; padded ids fold canonical.
    let out = link.on_frame(
        &json!({"method": "requests.progress",
                "params": {"approval_id": " ", "thread_id": "t1"}})
        .to_string(),
    );
    assert_eq!(out.events.len(), 0);
    let out = link.on_frame(
        &json!({"method": "requests.progress",
                "params": {"approval_id": " a1 ", "thread_id": " t1 ",
                           "method": " browser "}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::RequestProgress { progress }
            if progress.approval_id == "a1"
                && progress.thread_id == "t1"
                && progress.method.as_deref() == Some("browser")
    ));
    let out = link.on_frame(
        &json!({"method": "threads.workspace_progress",
                "params": {"thread_id": "", "done": 1, "total": 2}})
        .to_string(),
    );
    assert_eq!(out.events.len(), 0);
    let out = link.on_frame(
        &json!({"method": "threads.workspace_progress",
                "params": {"thread_id": " t1 ", "done": 1, "total": 2,
                           "current": " api ", "step": " "}})
        .to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::WorkspaceProgress { progress }
            if progress.thread_id == "t1"
                && progress.current.as_deref() == Some("api")
                && progress.step.is_none()
    ));
    assert!(link.is_live());
}

#[test]
fn changed_notification_deleted_ids_fold_canonical() {
    // A padded deleted/purged id removes nothing under its
    // canonical key; a blank one deletes nothing at all.
    let mut link = live_link();
    let out = link.on_frame(
        &json!({"method": "schedules.changed", "params": {"deleted_id": " s1 "}}).to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::SchedulesChanged(note) if note.deleted_id.as_deref() == Some("s1")
    ));
    let out = link
        .on_frame(&json!({"method": "notes.changed", "params": {"purged_id": "  "}}).to_string());
    assert!(matches!(
        &out.events[0],
        LinkEvent::NotesChanged(note) if note.purged_id.is_none()
    ));
    let out = link.on_frame(
        &json!({"method": "tasks.items.changed", "params": {"deleted_id": " k1"}}).to_string(),
    );
    assert!(matches!(
        &out.events[0],
        LinkEvent::TasksChanged(note) if note.deleted_id.as_deref() == Some("k1")
    ));
}

#[test]
fn blank_target_kind_sends_nothing() {
    let mut link = live_link();
    // A blank provider kind names no harness to target, as
    // on create/catalog: nothing goes out.
    let target = koko_protocol::composer::ThreadTargetParams {
        thread_id: "t1".to_string(),
        target: koko_protocol::composer::SessionTarget {
            provider: koko_protocol::model::ProviderInstance {
                kind: "  ".to_string(),
                instance: "default".to_string(),
            },
            model: None,
            effort: None,
        },
        inherit_account: false,
    };
    assert_eq!(link.target_set(&target).send.len(), 0);
    // Blank and unknown dock methods still send nothing.
    assert_eq!(link.dock_call("  ", json!({}), None).send.len(), 0);
    assert_eq!(
        link.dock_call("threads.archive", json!({}), None)
            .send
            .len(),
        0
    );
}

#[test]
fn subscribe_and_ready_heads_never_rewind_the_list_head() {
    // The list established head 41; a subscribe reply and an
    // events.ready reporting older heads (raced/malformed)
    // must not move the reported head or cursor backwards.
    let mut link = Link::new();
    link.on_open();
    link.on_frame(&info_frame(1));
    link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
    link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 41}}).to_string());
    let out = link.on_frame(
        &json!({"id": 4, "result": {"subscription_id": "s1", "head_seq": 7, "replay_ready": true}})
            .to_string(),
    );
    assert_eq!(out.events.len(), 0);
    assert_eq!(link.last_seq(), 41);
    let out = link.on_frame(
        &json!({"method": "events.ready", "params": {"subscription_id": "s1", "head_seq": 9}})
            .to_string(),
    );
    assert!(matches!(
        out.events[0],
        LinkEvent::Live { head_seq: 41, .. }
    ));
    assert_eq!(link.last_seq(), 41);
    // The no-replay-ready path reports the same floor.
    let mut link = Link::new();
    link.on_open();
    link.on_frame(&info_frame(1));
    link.on_frame(&json!({"id": 2, "result": {"projects": []}}).to_string());
    link.on_frame(&json!({"id": 3, "result": {"threads": [], "head_seq": 41}}).to_string());
    let out = link.on_frame(
        &json!({"id": 4, "result": {"subscription_id": "s1", "head_seq": 7, "replay_ready": false}})
            .to_string(),
    );
    assert!(matches!(
        out.events[0],
        LinkEvent::Live { head_seq: 41, .. }
    ));
    assert_eq!(link.last_seq(), 41);
}

#[test]
fn foreign_subscription_event_does_not_poison_last_seq() {
    let mut link = live_link();
    assert_eq!(link.last_seq(), 5);
    // A stale subscription's frame: folding it would jump
    // the resubscribe cursor past unseen seqs 6..99.
    let out = link.on_frame(
        &json!({"method": "event", "params": {"subscription_id": "stale-sub",
                "event": {"seq": 99, "kind": "thread.updated"}}})
        .to_string(),
    );
    assert_eq!(out.events.len(), 0);
    assert_eq!(link.last_seq(), 5);
    // Our own subscription (padded spelling included) folds.
    let out = link.on_frame(
        &json!({"method": "event", "params": {"subscription_id": " s1 ",
                "event": {"seq": 6, "kind": "thread.updated"}}})
        .to_string(),
    );
    assert!(matches!(out.events[0], LinkEvent::Event(_)));
    assert_eq!(link.last_seq(), 6);
}

#[test]
fn terminal_output_split_multibyte_char_is_carried() {
    let mut link = live_link();
    // "é" is 0xC3 0xA9; PTY chunking split it across frames.
    let out = link.on_frame(
        &json!({"method": "terminal.output",
                "params": {"terminal_id": "t1", "data": "ww=="}})
        .to_string(),
    );
    assert!(matches!(&out.events[0],
        LinkEvent::TerminalOutput { text, .. } if text.is_empty()));
    let out = link.on_frame(
        &json!({"method": "terminal.output",
                "params": {"terminal_id": "t1", "data": "qQ=="}})
        .to_string(),
    );
    assert!(matches!(&out.events[0],
        LinkEvent::TerminalOutput { text, .. } if text == "é"));
    // A different terminal's carry is independent, and an
    // incomplete tail flushes (lossily) ahead of its exit.
    link.on_frame(
        &json!({"method": "terminal.output",
                "params": {"terminal_id": "t2", "data": "ww=="}})
        .to_string(),
    );
    let out = link.on_frame(
        &json!({"method": "terminal.exited",
                "params": {"terminal_id": "t2", "exit_code": 0}})
        .to_string(),
    );
    assert_eq!(out.events.len(), 2);
    assert!(matches!(&out.events[0],
        LinkEvent::TerminalOutput { terminal_id, text }
        if terminal_id == "t2" && text == "\u{fffd}"));
    assert!(matches!(out.events[1], LinkEvent::TerminalExited(_)));
}

#[test]
fn malformed_revert_result_reports_failure_not_success() {
    let mut link = live_link();
    link.revert("t1", "turn-3");
    let out = link.on_frame(&json!({"id": 5, "result": "nope"}).to_string());
    assert!(matches!(&out.events[0],
        LinkEvent::RevertFailed { thread_id, turn_id, .. }
        if thread_id == "t1" && turn_id == "turn-3"));
    // A decodable result still reports the revert.
    link.revert("t1", "turn-4");
    let out = link.on_frame(
        &json!({"id": 6, "result": {"commit": "abc", "conversation_rewound": true}}).to_string(),
    );
    assert!(matches!(&out.events[0],
        LinkEvent::Reverted { turn_id, result, .. }
        if turn_id == "turn-4" && result.commit == "abc"));
}
