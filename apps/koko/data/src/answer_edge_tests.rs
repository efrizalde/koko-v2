//! Answer-arm edge tests: bogus args (empty ids, non-bool
//! state args, zero PR numbers, huge tick offsets) must act
//! on nothing instead of defaulting into a real mutation,
//! plus the dock comment/panel arms and stale fold guards
//! that had no coverage.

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
fn schedule_and_note_state_arms_require_bool_and_id() {
    // A missing/non-bool state arg used to default to
    // Disabled/Unpinned: a bogus arg paused/unpinned for real.
    for (source, args) in [
        ("scheduleSetEnabled", vec![Value::str("s1")]),
        (
            "scheduleSetEnabled",
            vec![Value::str("s1"), Value::str("yes")],
        ),
        (
            "scheduleSetEnabled",
            vec![Value::str(""), Value::Bool(true)],
        ),
        ("notePin", vec![Value::str("n1")]),
        ("notePin", vec![Value::str("n1"), Value::Number(0.0)]),
        ("notePin", vec![Value::str(""), Value::Bool(false)]),
    ] {
        let mut koko = live_koko();
        let mut store = Store::default();
        koko.answer_m8(&mut store, source, &args);
        assert!(staged_texts(&store).is_empty(), "{source} {args:?}");
    }
    // Real bool args still send, both ways.
    for (source, method) in [
        ("scheduleSetEnabled", "schedules.set_enabled"),
        ("notePin", "notes.pin"),
    ] {
        for state in [true, false] {
            let mut koko = live_koko();
            let mut store = Store::default();
            koko.answer_m8(&mut store, source, &[Value::str("x1"), Value::Bool(state)]);
            let frames = staged_texts(&store);
            assert_eq!(frames.len(), 1, "{source} {state}");
            assert!(frames[0].contains(method), "{frames:?}");
        }
    }
}

#[test]
fn delete_and_run_arms_ignore_empty_ids() {
    for source in ["scheduleRun", "scheduleDelete", "noteDelete", "taskDelete"] {
        let mut koko = live_koko();
        let mut store = Store::default();
        koko.answer_m8(&mut store, source, &[Value::str("")]);
        koko.answer_m8(&mut store, source, &[]);
        assert!(staged_texts(&store).is_empty(), "{source}");
        koko.answer_m8(&mut store, source, &[Value::str("x1")]);
        assert_eq!(staged_texts(&store).len(), 1, "{source} real id sends");
    }
}

#[test]
fn pin_and_archive_thread_require_id_and_bool() {
    for args in [
        vec![Value::str("t1")],
        vec![Value::str("t1"), Value::str("false")],
        vec![Value::str(""), Value::Bool(false)],
    ] {
        let mut koko = live_koko();
        let mut store = Store::default();
        koko.answer_m8_editor(&mut store, "pinThread", &args);
        assert!(staged_texts(&store).is_empty(), "{args:?}");
    }
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.answer_m8_editor(
        &mut store,
        "pinThread",
        &[Value::str("t1"), Value::Bool(false)],
    );
    assert_eq!(staged_texts(&store).len(), 1, "explicit unpin sends");
    koko.answer_m8_editor(&mut store, "archiveThread", &[Value::str("")]);
    assert_eq!(staged_texts(&store).len(), 1, "empty archive sends nothing");
    // An id naming no known thread archives nothing; a
    // known row takes the shell archive path (one send,
    // optimistic removal, Undo toast).
    koko.answer_m8_editor(&mut store, "archiveThread", &[Value::str("t1")]);
    assert_eq!(
        staged_texts(&store).len(),
        1,
        "unknown archive sends nothing"
    );
    koko.threads = vec![
        serde_json::from_value(json!({"id": "t1", "title": "One", "project_id": "p1"})).unwrap(),
    ];
    koko.answer_m8_editor(&mut store, "archiveThread", &[Value::str("t1")]);
    assert_eq!(staged_texts(&store).len(), 2);
    assert!(koko.threads.is_empty(), "row removed optimistically");
    assert_eq!(koko.shell.toasts.len(), 1, "Undo toast offered");
}

#[test]
fn thread_org_action_unknown_verb_and_empty_id_send_nothing() {
    for args in [
        vec![Value::str("t1"), Value::str("explode")],
        vec![Value::str("t1"), Value::str("")],
        vec![Value::str(""), Value::str("settle")],
        vec![Value::str("t1")],
    ] {
        let mut koko = live_koko();
        let mut store = Store::default();
        koko.answer_m8_editor(&mut store, "threadOrgAction", &args);
        assert!(staged_texts(&store).is_empty(), "{args:?}");
    }
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.answer_m8_editor(
        &mut store,
        "threadOrgAction",
        &[Value::str("t1"), Value::str("settle")],
    );
    assert_eq!(staged_texts(&store).len(), 1);
}

#[test]
fn verb_parsers_reject_unknown_and_case_variants() {
    use crate::answer_dock::{pr_action, stash_action};
    use crate::answer_m8_editor::org_action;
    assert!(stash_action("apply").is_some());
    assert!(stash_action("Apply").is_none());
    assert!(stash_action("").is_none());
    assert!(pr_action("merge").is_some());
    assert!(pr_action("MERGE").is_none());
    assert!(org_action("wake").is_some());
    assert!(org_action("Wake").is_none());
}

#[test]
fn note_editor_open_empty_id_never_loads_or_fetches() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.answer_m8_editor(
        &mut store,
        "m8EditorOpen",
        &[Value::str("note"), Value::str("")],
    );
    assert_eq!(koko.m8_editor.kind, "note");
    assert!(!koko.m8_editor.loading, "no detail can ever match");
    assert!(staged_texts(&store).is_empty());
    koko.answer_m8_editor(
        &mut store,
        "m8EditorOpen",
        &[Value::str("note"), Value::str("n1")],
    );
    assert!(koko.m8_editor.loading);
    assert_eq!(staged_texts(&store).len(), 1);
}

#[test]
fn editor_open_unknown_kind_closes_and_close_clears_scan() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.title = "draft".to_string();
    // An unknown kind keeps the open editor and its draft.
    koko.answer_m8_editor(
        &mut store,
        "m8EditorOpen",
        &[Value::str("bogus"), Value::str("x")],
    );
    assert_eq!(koko.m8_editor.kind, "note");
    assert_eq!(koko.m8_editor.title, "draft");
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_scan_selected = vec!["a".to_string()];
    koko.answer_m8_editor(&mut store, "m8EditorClose", &[]);
    assert_eq!(koko.m8_editor.kind, "");
    assert!(koko.m8_scan_selected.is_empty());
}

#[test]
fn roots_toggle_access_never_widens_unknown() {
    use koko_protocol::projects::{RootAccess, RootDraft};
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.m8_editor.roots = vec![
        RootDraft {
            id: None,
            path: "/a".to_string(),
            alias: None,
            access: RootAccess::Unknown,
        },
        RootDraft {
            id: None,
            path: "/b".to_string(),
            alias: None,
            access: RootAccess::ReadOnly,
        },
        RootDraft {
            id: None,
            path: "/c".to_string(),
            alias: None,
            access: RootAccess::ReadWrite,
        },
    ];
    for i in ["0", "1", "2"] {
        koko.answer_m8_editor(&mut store, "rootsToggleAccess", &[Value::str(i)]);
    }
    assert_eq!(koko.m8_editor.roots[0].access, RootAccess::Unknown);
    assert_eq!(koko.m8_editor.roots[1].access, RootAccess::ReadWrite);
    assert_eq!(koko.m8_editor.roots[2].access, RootAccess::ReadOnly);
    // Bogus indices touch nothing.
    for i in ["3", "-1", "x", "99999999999999999999", ""] {
        koko.answer_m8_editor(&mut store, "rootsToggleAccess", &[Value::str(i)]);
        koko.answer_m8_editor(&mut store, "rootsRemove", &[Value::str(i)]);
    }
    assert_eq!(koko.m8_editor.roots.len(), 3);
    koko.answer_m8_editor(&mut store, "rootsRemove", &[Value::str("1")]);
    assert_eq!(koko.m8_editor.roots.len(), 2);
    assert_eq!(koko.m8_editor.roots[1].path, "/c");
}

#[test]
fn note_detail_for_deleted_note_clears_loading() {
    let mut koko = Koko::default();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.id = "n1".to_string();
    koko.m8_editor.loading = true;
    koko.fold(
        &mut Store::default(),
        vec![LinkEvent::NoteDetail(Box::new(
            serde_json::from_value(json!({ "note": null })).unwrap(),
        ))],
    );
    assert!(!koko.m8_editor.loading, "deleted note cannot stick loading");
}

#[test]
fn note_detail_for_other_note_keeps_pending_loading() {
    let mut koko = Koko::default();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.id = "n2".to_string();
    koko.m8_editor.loading = true;
    koko.fold(
        &mut Store::default(),
        vec![LinkEvent::NoteDetail(Box::new(
            serde_json::from_value(json!({
                "note": {
                    "id": "n1", "scope": "global", "title": "Old",
                    "revision": 3, "body": "stale"
                }
            }))
            .unwrap(),
        ))],
    );
    assert!(koko.m8_editor.loading, "n2's own fetch is still pending");
    assert_eq!(koko.m8_editor.title, "");
}

#[test]
fn create_arms_trim_titles_and_skip_blank() {
    for source in ["noteCreate", "taskCreate"] {
        let mut koko = live_koko();
        let mut store = Store::default();
        for title in ["", "   ", "\t\n"] {
            koko.answer_m8(&mut store, source, &[Value::str(title)]);
        }
        assert!(staged_texts(&store).is_empty(), "{source} blank");
        koko.answer_m8(&mut store, source, &[Value::str("  Groceries  ")]);
        let frames = staged_texts(&store);
        assert_eq!(frames.len(), 1, "{source}");
        assert!(frames[0].contains("Groceries"), "{frames:?}");
        assert!(!frames[0].contains("  Groceries"), "title is trimmed");
    }
}

#[test]
fn tidy_arms_require_project_and_live_offer() {
    for source in ["tidyStart", "tidySnooze"] {
        let mut koko = live_koko();
        let mut store = Store::default();
        koko.answer_m8(&mut store, source, &[]);
        koko.m8_tidy_project = "p1".to_string();
        koko.answer_m8(&mut store, source, &[]);
        koko.m8_tidy_offer = Some(serde_json::from_value(json!({ "offer": false })).unwrap());
        koko.answer_m8(&mut store, source, &[]);
        assert!(staged_texts(&store).is_empty(), "{source} without offer");
        koko.m8_tidy_offer = Some(serde_json::from_value(json!({ "offer": true })).unwrap());
        koko.answer_m8(&mut store, source, &[]);
        assert_eq!(staged_texts(&store).len(), 1, "{source} with offer");
    }
}

#[test]
fn note_search_blank_clears_results_and_pending() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.answer_m8(&mut store, "noteSearch", &[Value::str("rent")]);
    assert!(koko.m8_note_search_pending);
    assert_eq!(staged_texts(&store).len(), 1);
    koko.answer_m8(&mut store, "noteSearch", &[Value::str("  ")]);
    assert!(!koko.m8_note_search_pending);
    assert!(koko.m8_note_search.is_empty());
    assert_eq!(staged_texts(&store).len(), 1, "blank search sends nothing");
}

#[test]
fn search_tab_switch_drops_cursor_and_bogus_tab_is_active() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.search_cursor = Some("c1".to_string());
    koko.search_append = true;
    koko.answer_m8(
        &mut store,
        "setSearchTab",
        &[Value::str("archived"), Value::str("rent")],
    );
    assert_eq!(koko.search_tab, koko_core::projects::PaletteTab::Archived);
    assert_eq!(koko.search_cursor, None);
    assert!(!koko.search_append);
    // A bogus tab (or missing query) keeps tab and query.
    koko.answer_m8(&mut store, "setSearchTab", &[Value::str("bogus")]);
    assert_eq!(koko.search_tab, koko_core::projects::PaletteTab::Archived);
    assert_eq!(koko.search, "rent", "missing query arg keeps the query");
    koko.answer_m8(
        &mut store,
        "setSearchTab",
        &[Value::str("active"), Value::str("")],
    );
    assert_eq!(koko.search_tab, koko_core::projects::PaletteTab::Active);
    assert_eq!(koko.search, "");
}

#[test]
fn load_more_search_without_cursor_or_link_sends_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.answer_m8_editor(&mut store, "loadMoreSearch", &[]);
    assert!(staged_texts(&store).is_empty());
    assert!(!koko.search_append);
    koko.search_cursor = Some("c1".to_string());
    koko.answer_m8_editor(&mut store, "loadMoreSearch", &[]);
    assert_eq!(staged_texts(&store).len(), 1);
    assert!(koko.search_append);
}

#[test]
fn dock_panel_unknown_path_is_noop() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    assert_eq!(koko.dock.tab, koko_core::dock::DockTab::Files);
    koko.answer_dock(&mut store, "dockM7Panel", &[Value::str("bogus")]);
    assert_eq!(koko.dock.tab, koko_core::dock::DockTab::Files);
    koko.answer_dock(&mut store, "dockM7Panel", &[Value::str("changes")]);
    assert_eq!(koko.dock.tab, koko_core::dock::DockTab::Changes);
    koko.answer_dock(&mut store, "dockM7Panel", &[Value::str("explorer")]);
    assert_eq!(koko.dock.tab, koko_core::dock::DockTab::Files);
}

#[test]
fn dock_comment_open_line_normalizes_line_and_side() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.comment_draft = "old".to_string();
    for (line, side) in [
        (Value::Number(-3.0), "left"),
        (Value::Number(1e30), "RIGHT"),
        (Value::Number(2.5), "MIDDLE"),
        (Value::str("7"), "LEFT"),
    ] {
        koko.answer_dock(
            &mut store,
            "dockM7CommentOpenLine",
            &[Value::str("src/a.rs"), line, Value::str(side)],
        );
        assert_eq!(koko.comment_path, "src/a.rs");
        assert_eq!(koko.comment_line, 0, "bogus line is file-level");
        assert_eq!(koko.comment_draft, "", "opening clears the draft");
        let expected = if side == "LEFT" { "LEFT" } else { "RIGHT" };
        assert_eq!(koko.comment_side, expected, "{side}");
    }
    koko.answer_dock(
        &mut store,
        "dockM7CommentOpenLine",
        &[
            Value::str("src/a.rs"),
            Value::Number(42.0),
            Value::str("LEFT"),
        ],
    );
    assert_eq!(koko.comment_line, 42);
    assert_eq!(koko.comment_side, "LEFT");
}

#[test]
fn dock_comment_queue_requires_path_and_nonblank_draft() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.answer_dock(&mut store, "dockM7CommentDraft", &[Value::str("note")]);
    koko.answer_dock(&mut store, "dockM7CommentQueue", &[]);
    assert!(koko.dock.diff_comments.is_empty(), "no path, no queue");
    assert_eq!(koko.comment_draft, "note", "draft survives the no-op");
    koko.answer_dock(&mut store, "dockM7CommentOpen", &[Value::str("src/a.rs")]);
    koko.answer_dock(&mut store, "dockM7CommentDraft", &[Value::str("  ")]);
    koko.answer_dock(&mut store, "dockM7CommentQueue", &[]);
    assert!(koko.dock.diff_comments.is_empty(), "blank draft, no queue");
    koko.answer_dock(&mut store, "dockM7CommentDraft", &[Value::str("fix this")]);
    koko.answer_dock(&mut store, "dockM7CommentQueue", &[]);
    assert_eq!(koko.dock.diff_comments.len(), 1);
    assert_eq!(koko.dock.diff_comments[0].body, "fix this");
    assert_eq!(koko.comment_path, "", "queue consumes the composer");
    assert_eq!(koko.comment_draft, "");
}

#[test]
fn dock_stash_and_pull_arms_reject_bogus_args() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    let mut store = Store::default();
    for (source, args) in [
        (
            "dockM7StashAction",
            vec![Value::Number(-1.0), Value::str("drop")],
        ),
        (
            "dockM7StashAction",
            vec![Value::Number(0.0), Value::str("explode")],
        ),
        (
            "dockM7StashAction",
            vec![Value::Number(1e30), Value::str("pop")],
        ),
        (
            "dockM7PullAction",
            vec![Value::Number(0.0), Value::str("merge")],
        ),
        (
            "dockM7PullAction",
            vec![Value::Number(-2.0), Value::str("merge")],
        ),
        (
            "dockM7PullAction",
            vec![Value::Number(7.0), Value::str("explode")],
        ),
    ] {
        koko.answer_dock(&mut store, source, &args);
        assert!(staged_texts(&store).is_empty(), "{source} {args:?}");
    }
}

#[test]
fn tick_clamps_utc_offset_to_real_range() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let tick = |koko: &mut Koko, store: &mut Store, offset: f64| {
        koko.answer_shell(
            store,
            "tick",
            &[
                Value::Number(offset),
                Value::Number(0.0),
                Value::Number(0.0),
                Value::Number(0.0),
                Value::str(""),
                Value::Number(0.0),
            ],
        );
    };
    tick(&mut koko, &mut store, -540.0);
    assert_eq!(koko.utc_offset_min, -540);
    // A bogus huge offset casts to i64::MAX; label math
    // multiplies by 60_000 and would overflow.
    tick(&mut koko, &mut store, 1e30);
    assert_eq!(koko.utc_offset_min, 840);
    tick(&mut koko, &mut store, -1e30);
    assert_eq!(koko.utc_offset_min, -840);
    // A NaN offset names no offset: the live one stays
    // instead of snapping row times to UTC.
    tick(&mut koko, &mut store, f64::NAN);
    assert_eq!(koko.utc_offset_min, -840);
}

#[test]
fn toggle_disclosure_patch_fetch_guards() {
    let mut koko = live_koko();
    koko.transcript = Some(TranscriptState::new("t1"));
    let mut store = Store::default();
    // Empty key and empty turn/path fetch nothing.
    for key in ["", "patch::src/a.rs", "patch:turn1:", "patch:"] {
        koko.answer_shell(
            &mut store,
            "toggleDisclosure",
            &[Value::str(key), Value::Bool(false)],
        );
    }
    assert!(staged_texts(&store).is_empty());
    assert!(koko.transcript.as_ref().unwrap().patches.is_empty());
    // A real patch key fetches once; collapsing refetches never.
    koko.answer_shell(
        &mut store,
        "toggleDisclosure",
        &[Value::str("patch:turn1:src/a.rs"), Value::Bool(false)],
    );
    assert_eq!(staged_texts(&store).len(), 1);
    koko.answer_shell(
        &mut store,
        "toggleDisclosure",
        &[Value::str("patch:turn1:src/a.rs"), Value::Bool(true)],
    );
    koko.answer_shell(
        &mut store,
        "toggleDisclosure",
        &[Value::str("patch:turn1:src/a.rs"), Value::Bool(false)],
    );
    assert_eq!(staged_texts(&store).len(), 1, "patch state is cached");
}

#[test]
fn transcript_action_bogus_params_act_on_nothing() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.threads = vec![
        serde_json::from_value(json!({
            "id": "t1", "project_id": "p1", "title": "T", "status": "idle"
        }))
        .unwrap(),
    ];
    let mut store = Store::default();
    let act = |koko: &mut Koko, store: &mut Store, action: &str, params: &str, key: &str| {
        koko.answer_shell(
            store,
            "transcriptAction",
            &[Value::str(action), Value::str(params), Value::str(key)],
        );
    };
    act(&mut koko, &mut store, "undo", "", "files:");
    act(&mut koko, &mut store, "undo", "", "bogus");
    act(&mut koko, &mut store, "merge", "0", "");
    act(&mut koko, &mut store, "merge", "x", "");
    act(&mut koko, &mut store, "pr-detail", "", "");
    act(&mut koko, &mut store, "pr-detail", "0", "");
    act(&mut koko, &mut store, "open-browser", "", "");
    act(&mut koko, &mut store, "explode", "", "");
    assert!(staged_texts(&store).is_empty());
    assert!(koko.shell.confirm.is_none(), "no PR #0 merge confirm");
    assert!(koko.shell.dock.tabs.is_empty(), "no bogus PR tab");
    // Real params still work.
    act(&mut koko, &mut store, "merge", "7", "");
    assert!(koko.shell.confirm.is_some());
    act(&mut koko, &mut store, "undo", "", "files:turn1");
    assert_eq!(staged_texts(&store).len(), 1, "revert sends");
}

#[test]
fn heartbeat_and_stop_turn_need_live_selection() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.answer_shell(&mut store, "heartbeat", &[]);
    koko.answer_shell(&mut store, "stopTurn", &[]);
    assert!(staged_texts(&store).is_empty());
    let mut koko = live_koko();
    koko.answer_shell(&mut store, "heartbeat", &[]);
    assert_eq!(staged_texts(&store).len(), 1, "live heartbeat probes");
    koko.answer_shell(&mut store, "stopTurn", &[]);
    assert_eq!(staged_texts(&store).len(), 1, "no selection, no interrupt");
    koko.selected_id = Some("t1".to_string());
    koko.answer_shell(&mut store, "stopTurn", &[]);
    assert_eq!(staged_texts(&store).len(), 2);
}

#[test]
fn reconnect_clears_fatal_and_failure() {
    let mut koko = Koko {
        fatal: true,
        failure: Some("boom".to_string()),
        endpoint: Some(Endpoint {
            ws_url: "ws://127.0.0.1:4173/ws".to_string(),
            token: "secret".to_string(),
        }),
        ..Koko::default()
    };
    let mut store = Store::default();
    koko.answer_shell(&mut store, "reconnect", &[]);
    assert!(!koko.fatal);
    assert_eq!(koko.failure, None);
    assert!(koko.reconnect_now);
    assert!(koko.endpoint.is_none(), "no socket: re-resolve endpoint");
}
