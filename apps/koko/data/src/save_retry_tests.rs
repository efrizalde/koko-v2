//! Edge tests for editor save validation (`m8_state.rs`),
//! link retry/socket staging (`link_state.rs`), and parse /
//! answer dispatch fallbacks (`source.rs`) that had no
//! coverage.

use super::*;
use crate::shapes::ContractValue;

fn endpoint(ws_url: &str) -> Endpoint {
    Endpoint {
        ws_url: ws_url.to_string(),
        token: "tok".to_string(),
    }
}

fn editor(kind: &str) -> Koko {
    let mut koko = Koko::default();
    koko.m8_editor.kind = kind.to_string();
    koko.m8_editor.problems = "stale".to_string();
    koko
}

#[test]
fn save_note_with_blank_title_names_the_problem_and_sends_nothing() {
    let mut store = Store::default();
    for title in ["", "   "] {
        let mut koko = editor("note");
        koko.m8_editor.id = "n1".to_string();
        koko.m8_editor.title = title.to_string();
        koko.socket_open = true;
        koko.socket_resource = Some(1);
        koko.save_m8_editor(&mut store);
        assert_eq!(koko.m8_editor.problems, "Give the note a title.");
        assert!(store.staged_sockets().is_empty(), "nothing sends");
    }
}

#[test]
fn save_task_with_blank_title_names_the_problem() {
    let mut store = Store::default();
    let mut koko = editor("task");
    koko.m8_editor.id = "t1".to_string();
    koko.m8.tasks = vec![
        serde_json::from_value(json!({
            "id": "t1", "key": "ADE-1", "scope": "global",
            "title": "Old", "status": "todo", "priority": 2
        }))
        .unwrap(),
    ];
    koko.m8_editor.title = " \t".to_string();
    koko.save_m8_editor(&mut store);
    assert_eq!(koko.m8_editor.problems, "Give the task a title.");
}

#[test]
fn save_note_with_title_clears_stale_problems() {
    let mut store = Store::default();
    let mut koko = editor("note");
    koko.m8_editor.id = "n1".to_string();
    koko.m8_editor.title = "  Groceries  ".to_string();
    koko.save_m8_editor(&mut store);
    assert_eq!(koko.m8_editor.problems, "");
}

#[test]
fn save_empty_schedule_joins_every_problem() {
    let mut store = Store::default();
    let mut koko = editor("schedule");
    koko.save_m8_editor(&mut store);
    let problems = &koko.m8_editor.problems;
    for expected in [
        "Give the schedule a name.",
        "Write the prompt each run sends.",
        "Choose a project.",
        "Use a 24-hour time like 09:00.",
    ] {
        assert!(problems.contains(expected), "{problems}");
    }
}

#[test]
fn save_valid_daily_schedule_clears_problems() {
    let mut store = Store::default();
    let mut koko = editor("schedule");
    koko.m8_editor.title = "Morning".to_string();
    koko.m8_editor.body = "Summarize overnight".to_string();
    koko.m8_editor.project_id = "p1".to_string();
    koko.m8_editor.time = "09:00".to_string();
    koko.save_m8_editor(&mut store);
    assert_eq!(koko.m8_editor.problems, "");
}

#[test]
fn save_weekly_schedule_without_days_is_refused() {
    let mut store = Store::default();
    let mut koko = editor("schedule");
    koko.m8_editor.title = "Morning".to_string();
    koko.m8_editor.body = "Summarize".to_string();
    koko.m8_editor.project_id = "p1".to_string();
    koko.m8_editor.timing_kind = "weekly".to_string();
    koko.m8_editor.days = " , x".to_string();
    koko.m8_editor.time = "09:00".to_string();
    koko.save_m8_editor(&mut store);
    assert!(
        koko.m8_editor
            .problems
            .contains("Choose at least one weekday."),
        "{}",
        koko.m8_editor.problems
    );
}

#[test]
fn save_roots_with_duplicate_alias_marks_only_the_later_row() {
    let mut store = Store::default();
    let mut koko = editor("roots");
    koko.m8_editor.id = "p1".to_string();
    koko.m8.projects =
        vec![serde_json::from_value(json!({ "id": "p1", "name": "One", "path": "/one" })).unwrap()];
    let root = |path: &str, alias: &str| koko_protocol::projects::RootDraft {
        id: None,
        path: path.to_string(),
        alias: Some(alias.to_string()),
        access: Default::default(),
    };
    koko.m8_editor.roots = vec![root("/a/docs", "Docs"), root("/b/docs", "docs")];
    koko.save_m8_editor(&mut store);
    assert_eq!(koko.m8_editor.roots_problems.len(), 2);
    assert_eq!(koko.m8_editor.roots_problems[0], "");
    assert!(
        koko.m8_editor.roots_problems[1].contains("already used"),
        "{}",
        koko.m8_editor.roots_problems[1]
    );
    assert!(koko.m8_editor.problems.contains("already used"));
}

#[test]
fn save_valid_roots_clears_problems() {
    let mut store = Store::default();
    let mut koko = editor("roots");
    koko.m8_editor.id = "p1".to_string();
    koko.m8.projects =
        vec![serde_json::from_value(json!({ "id": "p1", "name": "One", "path": "/one" })).unwrap()];
    koko.m8_editor.roots = vec![koko_protocol::projects::RootDraft {
        id: None,
        path: "/a/docs".to_string(),
        alias: None,
        access: Default::default(),
    }];
    koko.save_m8_editor(&mut store);
    assert_eq!(koko.m8_editor.problems, "");
}

#[test]
fn save_tags_and_unknown_kind_clear_stale_problems() {
    let mut store = Store::default();
    let mut koko = editor("tags");
    koko.m8_editor.id = "t1".to_string();
    koko.m8_editor.title = " a, ,b ,".to_string();
    koko.save_m8_editor(&mut store);
    assert_eq!(koko.m8_editor.problems, "");

    // A closed/unknown editor saves nothing but still drops
    // the previous editor's problem line.
    let mut koko = editor("");
    koko.save_m8_editor(&mut store);
    assert_eq!(koko.m8_editor.problems, "");
}

#[test]
fn retry_with_reconnect_now_mints_a_ticket_immediately() {
    let store = Store::default();
    let mut koko = Koko {
        endpoint: Some(endpoint("ws://127.0.0.1:4173/ws")),
        reconnect_now: true,
        ..Koko::default()
    };
    let answer = koko.retry(&store).unwrap();
    assert!(!koko.reconnect_now, "the flag is consumed");
    match answer {
        Answer::Later(request) => {
            assert_eq!(request.url, "http://127.0.0.1:4173/session");
            assert_eq!(request.method, "POST");
        }
        Answer::Now(value) => panic!("expected Later, got Now({value:?})"),
    }
}

#[test]
fn retry_after_failure_still_mints_a_ticket() {
    let store = Store::default();
    let mut koko = Koko {
        endpoint: Some(endpoint("wss://studio.example.com/ws")),
        failure: Some("boom".to_string()),
        ..Koko::default()
    };
    let answer = koko.retry(&store).unwrap();
    match answer {
        Answer::Later(request) => {
            assert_eq!(request.url, "https://studio.example.com/session");
            assert!(
                request
                    .headers
                    .iter()
                    .any(|(name, value)| name == "authorization" && value == "Bearer tok"),
                "{:?}",
                request.headers
            );
        }
        Answer::Now(value) => panic!("expected Later, got Now({value:?})"),
    }
}

#[test]
fn send_frames_stages_only_while_the_socket_is_open() {
    let mut store = Store::default();
    let mut koko = Koko {
        socket_resource: Some(7),
        ..Koko::default()
    };
    // Closed: frames drop instead of staging on a dead socket.
    koko.send_frames(&mut store, &["one".to_string()]);
    assert!(store.staged_sockets().is_empty());

    koko.socket_open = true;
    koko.send_frames(&mut store, &["one".to_string(), "two".to_string()]);
    let staged = store.staged_sockets();
    assert_eq!(staged.len(), 2);
    assert!(staged.iter().all(|(resource, _)| *resource == 7));
    match &staged[1].1 {
        SocketOp::Text(frame) => assert_eq!(frame, "two"),
        other => panic!("expected text frame, got {other:?}"),
    }

    // Open but no owning resource captured: still nothing.
    let mut store = Store::default();
    koko.socket_resource = None;
    koko.send_frames(&mut store, &["three".to_string()]);
    assert!(store.staged_sockets().is_empty());
}

#[test]
fn close_socket_stages_close_and_marks_closed() {
    let mut store = Store::default();
    let mut koko = Koko {
        socket_open: true,
        socket_resource: Some(3),
        ..Koko::default()
    };
    koko.close_socket(&mut store, "resubscribe");
    assert!(!koko.socket_open);
    let staged = store.staged_sockets();
    assert_eq!(staged.len(), 1);
    match &staged[0].1 {
        SocketOp::Close { code, reason } => {
            assert_eq!(*code, 1000);
            assert_eq!(reason, "resubscribe");
        }
        other => panic!("expected close, got {other:?}"),
    }

    // Already closed: no second close stages, state stands.
    koko.close_socket(&mut store, "again");
    assert_eq!(store.staged_sockets().len(), 1);
    assert!(!koko.socket_open);
}

#[test]
fn parse_tick_and_persist_replies_answer_ok() {
    let mut store = Store::default();
    let mut koko = Koko::default();
    for source in ["tick", "toggleProject", "toggleMore", "setFilter"] {
        let answer = koko
            .parse(
                &mut store,
                source,
                &[],
                Outcome::Storage(b"not json".to_vec()),
            )
            .unwrap();
        match answer {
            Answer::Now(value) => {
                assert!(Reply::from_value(&value).unwrap().ok, "{source}");
            }
            Answer::Later(request) => panic!("{source}: expected Now, got Later({})", request.url),
        }
    }
}

#[test]
fn parse_and_answer_unknown_sources_are_named_errors() {
    let mut store = Store::default();
    let mut koko = Koko::default();
    let err = koko
        .parse(&mut store, "nopeSource", &[], Outcome::Storage(Vec::new()))
        .unwrap_err();
    assert!(matches!(err, DataError::UnknownSource(name) if name == "nopeSource"));
    let err = koko.answer(&mut store, "nopeSource", &[]).unwrap_err();
    assert!(matches!(err, DataError::UnknownSource(name) if name == "nopeSource"));
}

#[test]
fn storage_request_wraps_the_versioned_envelope() {
    let request = crate::host::storage_request(
        "fs.atomicWriteFile",
        json!({ "path": "app:/data/x.json", "text": "{}" }),
    );
    let payload: serde_json::Value =
        serde_json::from_slice(request.storage.as_deref().unwrap()).unwrap();
    assert_eq!(payload["version"], 1);
    assert_eq!(payload["op"], "fs.atomicWriteFile");
    assert_eq!(payload["args"]["path"], "app:/data/x.json");
    assert_eq!(payload["args"]["text"], "{}");
}

#[test]
fn fold_event_activity_kinds_offline_send_nothing() {
    let mut koko = Koko::default();
    for kind in [
        "runtime_task_updated",
        "turn_started",
        "request_created",
        "message_queued",
    ] {
        let event = koko_protocol::model::RawEvent {
            seq: 1,
            thread_id: Some("t1".to_string()),
            at: None,
            kind: Some(kind.to_string()),
            body: json!({}),
        };
        // Offline: the refresh the event wants cannot send,
        // and must not be marked in flight for later.
        assert!(koko.fold_event(&event).is_empty(), "{kind}");
        assert!(!koko.refresh_in_flight, "{kind}");
    }
}

#[test]
fn fold_event_archived_unknown_thread_keeps_the_list() {
    let mut koko = Koko::default();
    let event = koko_protocol::model::RawEvent {
        seq: 1,
        thread_id: Some("ghost".to_string()),
        at: None,
        kind: Some("thread_archived".to_string()),
        body: json!({}),
    };
    assert!(koko.fold_event(&event).is_empty());
    assert!(koko.threads.is_empty());
    assert!(!koko.refresh_in_flight);
}

#[test]
fn fold_event_without_a_kind_is_ignored() {
    let mut koko = Koko::default();
    let event = koko_protocol::model::RawEvent {
        seq: 1,
        thread_id: None,
        at: None,
        kind: None,
        body: json!({ "thread": { "id": "t1" } }),
    };
    assert!(koko.fold_event(&event).is_empty());
    assert!(koko.threads.is_empty());
}
