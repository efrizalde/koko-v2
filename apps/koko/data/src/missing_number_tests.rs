//! Missing/non-number arg tests: reading a missing or
//! non-number arg as 0.0 is a real reading for the
//! numeric arms below (persist 0, opacity 0, minimum dock
//! width, scroll top 0) instead of acting on nothing. Plus
//! the cancel-turn button, which dispatched a key spelling
//! the request handler never matches and so did nothing.
//! Explicit numeric readings (including 0) still apply.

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
fn request_cancel_turn_interrupts_the_selected_thread() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    let mut state = TranscriptState::new("t1");
    state
        .pending_approvals
        .push(koko_protocol::transcript::ApprovalRequest {
            id: "c1".to_string(),
            thread_id: "t1".to_string(),
            tool_name: "ui_confirm".to_string(),
            ..Default::default()
        });
    koko.transcript = Some(state);
    koko.requests_sync();
    let mut store = Store::default();
    koko.answer_surfaces(&mut store, "requestCancelTurn", &[]);
    let frames = staged_texts(&store);
    assert_eq!(frames.len(), 1, "cancel turn sends one frame: {frames:?}");
    assert!(
        frames[0].contains("threads.interrupt"),
        "cancel turn interrupts: {}",
        frames[0]
    );
}

#[test]
fn settings_number_missing_or_non_number_persists_nothing() {
    let mut koko = Koko::default();
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        koko_protocol::settings::Settings::default(),
    ));
    let value = |koko: &Koko| koko.settings_page.doc().extra.get("bogus_number").cloned();
    let mut store = Store::default();
    for args in [
        vec![Value::str("bogus_number")],
        vec![Value::str("bogus_number"), Value::str("3")],
        vec![Value::str("bogus_number"), Value::Bool(true)],
    ] {
        koko.settings_answer(&mut store, "settingsNumber", &args)
            .unwrap();
        assert_eq!(value(&koko), None, "bogus args {args:?} persisted");
    }
    // An explicit 0 is a real reading and still applies.
    koko.settings_answer(
        &mut store,
        "settingsNumber",
        &[Value::str("bogus_number"), Value::Number(0.0)],
    )
    .unwrap();
    assert_eq!(value(&koko), Some(json!(0)));
}

#[test]
fn settings_local_missing_number_keeps_slider_and_zoom() {
    let mut koko = Koko::default();
    let before = koko.settings_page.prefs.dark_material;
    let zoom = koko.settings_page.prefs.ui_zoom;
    let mut store = Store::default();
    for key in [
        "sidebarOpacity:dark",
        "contentOpacity:dark",
        "blur:dark",
        "zoom",
    ] {
        for args in [
            vec![Value::str(key), Value::str("")],
            vec![Value::str(key), Value::str(""), Value::str("42")],
            vec![Value::str(key), Value::str(""), Value::Bool(true)],
        ] {
            koko.settings_answer(&mut store, "settingsLocal", &args)
                .unwrap();
            assert_eq!(
                koko.settings_page.prefs.dark_material, before,
                "{key} bogus args {args:?} edited the material"
            );
            assert_eq!(koko.settings_page.prefs.ui_zoom, zoom, "{key} moved zoom");
        }
    }
    // A real slider reading still applies.
    koko.settings_answer(
        &mut store,
        "settingsLocal",
        &[
            Value::str("sidebarOpacity:dark"),
            Value::str(""),
            Value::Number(42.0),
            Value::Bool(false),
        ],
    )
    .unwrap();
    assert_eq!(koko.settings_page.prefs.dark_material.sidebar_opacity, 42);
}

#[test]
fn dock_resize_missing_or_non_number_keeps_width() {
    let mut koko = Koko::default();
    let width = koko.shell.dock.width;
    let mut store = Store::default();
    for args in [vec![], vec![Value::str("640")], vec![Value::Bool(true)]] {
        koko.shell_answer(&mut store, "dockResize", &args);
        assert_eq!(koko.shell.dock.width, width, "bogus args {args:?}");
        assert!(!koko.shell.persist_dirty, "bogus args {args:?} persist");
    }
    koko.shell_answer(&mut store, "dockResize", &[Value::Number(640.0)]);
    assert_eq!(koko.shell.dock.width, 640.0);
    assert!(koko.shell.persist_dirty);
}

#[test]
fn tick_missing_scroll_metrics_keep_previous() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.answer_shell(
        &mut store,
        "tick",
        &[
            Value::Number(0.0),
            Value::Number(120.0),
            Value::Number(600.0),
            Value::Number(4000.0),
            Value::str("row-1"),
            Value::Number(12.0),
        ],
    );
    assert_eq!(koko.transcript_scroll_top, 120.0);
    // A tick carrying only the offset (or mistyped metrics)
    // must not snap the recorded scroll position to 0.
    for args in [
        vec![Value::Number(0.0)],
        vec![
            Value::Number(0.0),
            Value::str("120"),
            Value::Bool(true),
            Value::str("4000"),
            Value::str("row-1"),
            Value::Bool(false),
        ],
    ] {
        koko.answer_shell(&mut store, "tick", &args);
        assert_eq!(koko.transcript_scroll_top, 120.0, "bogus args {args:?}");
        assert_eq!(koko.transcript_client_height, 600.0, "bogus args {args:?}");
        assert_eq!(koko.transcript_scroll_height, 4000.0, "bogus args {args:?}");
        assert_eq!(koko.transcript_first_offset, 12.0, "bogus args {args:?}");
    }
}

#[test]
fn palette_and_sessions_move_bogus_delta_moves_nothing() {
    let mut koko = Koko::default();
    let rows = koko.shell_palette_rows().len();
    assert!(rows > 1);
    // A stale selection past the rows: a bogus delta must not
    // clamp it onto a real row nobody picked.
    koko.shell.palette.selected = rows + 10;
    let session = |id: &str| koko_protocol::surfaces::SavedSession {
        provider: "codex".to_string(),
        id: id.to_string(),
        title: format!("Session {id}"),
        cwd: "/alpha".to_string(),
        updated_at: "2026-12-09T00:00:00Z".to_string(),
        model: None,
        thread_id: None,
    };
    koko.shell.sessions.dialog.rows = vec![session("s1"), session("s2")];
    koko.shell.sessions.dialog.selected = 10;
    let mut store = Store::default();
    for args in [
        vec![],
        vec![Value::str("1")],
        vec![Value::Bool(true)],
        vec![Value::Number(0.5)],
        vec![Value::Number(f64::NAN)],
    ] {
        koko.shell_answer(&mut store, "paletteMove", &args);
        assert_eq!(
            koko.shell.palette.selected,
            rows + 10,
            "palette bogus delta {args:?}"
        );
        koko.shell_answer(&mut store, "sessionsMove", &args);
        assert_eq!(
            koko.shell.sessions.dialog.selected, 10,
            "sessions bogus delta {args:?}"
        );
    }
    // Real deltas still move (and clamp the stale selection).
    koko.shell.palette.selected = 0;
    koko.shell_answer(&mut store, "paletteMove", &[Value::Number(1.0)]);
    assert_eq!(koko.shell.palette.selected, 1);
    koko.shell.sessions.dialog.selected = 0;
    koko.shell_answer(&mut store, "sessionsMove", &[Value::Number(1.0)]);
    assert_eq!(koko.shell.sessions.dialog.selected, 1);
}
