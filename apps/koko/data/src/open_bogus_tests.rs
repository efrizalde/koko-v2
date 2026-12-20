//! Bogus-arg tests for the open/pick arms earlier rounds had
//! not reached: a missing or non-string id read as the
//! explicit "" form (new editor, free-chat draft, all-projects
//! dialog), an unknown menu/palette row closed the open
//! surface, an empty dock row selected/stopped/opened
//! nothing-named state, a bogus coordinator-switch tuple
//! switched with defaults, an empty sign-in/login id sent a
//! daemon call, a bogus slider value persisted opacity 0, an
//! unknown queue id sent a daemon remove, and a bogus review
//! key / settings deep link / dock tab opened empty state.
//! Every bogus arm below must act on nothing; the explicit
//! "" forms and real readings still apply.

use super::*;
use crate::shell_ui::{OpenMenu, ShellPanel};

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

fn shell(koko: &mut Koko, source: &str, args: &[Value]) -> Vec<String> {
    let mut store = Store::default();
    koko.shell_answer(&mut store, source, args)
        .unwrap()
        .unwrap();
    staged_texts(&store)
}

#[test]
fn menu_open_bogus_kind_or_empty_id_keeps_open_menu() {
    let mut koko = Koko::default();
    shell(&mut koko, "menuOpen", &[Value::str("bell")]);
    assert!(matches!(koko.shell.menu, Some(OpenMenu::Bell)));
    for args in [
        vec![],
        vec![Value::str("bogus"), Value::str("t1")],
        vec![Value::str("thread"), Value::str("")],
        vec![Value::str("titlebar")],
        vec![Value::str("project"), Value::Number(1.0)],
        vec![Value::str("child"), Value::str("")],
        vec![Value::str("handoff"), Value::str("")],
    ] {
        shell(&mut koko, "menuOpen", &args);
        assert!(
            matches!(koko.shell.menu, Some(OpenMenu::Bell)),
            "{args:?} replaced the open menu"
        );
    }
    shell(
        &mut koko,
        "menuOpen",
        &[Value::str("thread"), Value::str("t1")],
    );
    assert!(matches!(
        koko.shell.menu,
        Some(OpenMenu::Thread { ref thread_id }) if thread_id == "t1"
    ));
    // Id-less menus still open with no id arg.
    shell(&mut koko, "menuOpen", &[Value::str("app")]);
    assert!(matches!(koko.shell.menu, Some(OpenMenu::App)));
}

#[test]
fn palette_pick_bogus_row_keeps_palette_open() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.shell.palette.open = true;
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::str("bogus")],
        vec![Value::str("cmd:bogus")],
        vec![Value::str("thread:")],
        vec![Value::Number(1.0)],
    ] {
        shell(&mut koko, "palettePick", &args);
        assert!(koko.shell.palette.open, "{args:?} closed the palette");
        assert_eq!(koko.selected_id.as_deref(), Some("t1"));
    }
    shell(&mut koko, "palettePick", &[Value::str("cmd:toggle-dock")]);
    assert!(!koko.shell.palette.open);
    assert!(koko.shell.dock.open);
}

#[test]
fn dock_content_action_empty_row_or_value_acts_on_nothing() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.shell.dock.open = false;
    for (panel, row, action, value) in [
        (ShellPanel::Agents, "", "open", ""),
        (ShellPanel::Agents, "row", "stop", ""),
        (ShellPanel::Agents, "row", "remove-worktree", ""),
        (ShellPanel::Changes, "", "review", ""),
        (ShellPanel::Explorer, "", "open", ""),
        (ShellPanel::Artifacts, "", "open", "visual"),
        (ShellPanel::Artifacts, "v1", "open", "bogus"),
        (ShellPanel::Map, "", "open", ""),
        (ShellPanel::Activity, "", "open", ""),
        (ShellPanel::Tasks, "", "open", ""),
    ] {
        koko.shell.dock.active_panel = panel;
        let frames = shell(
            &mut koko,
            "dockContentAction",
            &[Value::str(row), Value::str(action), Value::str(value)],
        );
        assert!(frames.is_empty(), "{panel:?} {action} sent {frames:?}");
        assert_eq!(koko.selected_id.as_deref(), Some("t1"), "{panel:?}");
        assert!(koko.shell.confirm.is_none(), "{panel:?} armed a confirm");
        assert!(koko.shell.dock.tabs.is_empty(), "{panel:?} opened a tab");
        assert!(!koko.shell.dock.open, "{panel:?} opened the dock");
    }
    // Real rows still open.
    koko.shell.dock.active_panel = ShellPanel::Explorer;
    shell(
        &mut koko,
        "dockContentAction",
        &[
            Value::str("src/main.rs"),
            Value::str("open"),
            Value::str(""),
        ],
    );
    assert_eq!(koko.shell.dock.tabs.len(), 1);
    koko.shell.dock.active_panel = ShellPanel::Artifacts;
    shell(
        &mut koko,
        "dockContentAction",
        &[Value::str("v1"), Value::str("open"), Value::str("visual")],
    );
    assert_eq!(koko.shell.dock.tabs.len(), 2);
}

#[test]
fn editor_open_bogus_id_keeps_editor_and_scan() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.title = "draft".to_string();
    koko.m8_scan_selected = vec!["a".to_string()];
    for args in [
        vec![Value::str("schedule")],
        vec![Value::str("schedule"), Value::Number(1.0)],
        vec![Value::str("note"), Value::Bool(true)],
        vec![Value::str("roots")],
    ] {
        koko.answer_m8_editor(&mut store, "m8EditorOpen", &args);
        assert_eq!(koko.m8_editor.kind, "note", "{args:?}");
        assert_eq!(koko.m8_editor.title, "draft", "{args:?}");
        assert_eq!(koko.m8_scan_selected, ["a"], "{args:?}");
    }
    // The explicit "" id is the new-schedule form and opens.
    koko.answer_m8_editor(
        &mut store,
        "m8EditorOpen",
        &[Value::str("schedule"), Value::str("")],
    );
    assert_eq!(koko.m8_editor.kind, "schedule");
    assert_eq!(koko.m8_editor.id, "");
}

#[test]
fn roots_preview_empty_project_id_sends_nothing() {
    let mut koko = live_koko();
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_editor.id = String::new();
    koko.m8_editor.body = "/tmp/x".to_string();
    koko.m8_editor.preview = "old".to_string();
    let mut store = Store::default();
    koko.answer_m8_editor(&mut store, "rootsPreview", &[]);
    assert!(staged_texts(&store).is_empty());
    assert_eq!(koko.m8_editor.preview, "old");
    koko.m8_editor.id = "p1".to_string();
    let mut store = Store::default();
    koko.answer_m8_editor(&mut store, "rootsPreview", &[]);
    assert_eq!(staged_texts(&store).len(), 1);
    assert_ne!(koko.m8_editor.preview, "old");
}

#[test]
fn new_draft_bogus_project_keeps_selection() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    for args in [vec![], vec![Value::Number(1.0)], vec![Value::Bool(true)]] {
        let mut store = Store::default();
        koko.answer_shell(&mut store, "newDraft", &args);
        assert_eq!(koko.selected_id.as_deref(), Some("t1"), "{args:?}");
    }
    // The explicit "" project is the free-chat draft form.
    let mut store = Store::default();
    koko.answer_shell(&mut store, "newDraft", &[Value::str("")]);
    assert_eq!(koko.selected_id, None);
    assert_eq!(koko.draft_project_id, None);
}

#[test]
fn archived_and_sessions_open_bogus_project_keeps_dialog_closed() {
    let mut koko = live_koko();
    koko.shell.archived.query = "keep".to_string();
    koko.shell.archived.cursor = Some("page-2".to_string());
    koko.shell.sessions.agent = Some("codex".to_string());
    for source in ["archivedOpen", "sessionsOpen"] {
        for args in [vec![], vec![Value::Number(1.0)], vec![Value::Bool(true)]] {
            let frames = shell(&mut koko, source, &args);
            assert!(frames.is_empty(), "{source} {args:?} fetched");
            assert!(!koko.shell.archived.open, "{source} {args:?}");
            assert!(!koko.shell.sessions.open, "{source} {args:?}");
        }
    }
    assert_eq!(koko.shell.archived.query, "keep");
    assert_eq!(koko.shell.archived.cursor.as_deref(), Some("page-2"));
    assert_eq!(koko.shell.sessions.agent.as_deref(), Some("codex"));
    // The explicit "" project is the all-projects form.
    shell(&mut koko, "archivedOpen", &[Value::str("")]);
    assert!(koko.shell.archived.open);
    assert!(koko.shell.archived.scope_all);
    shell(&mut koko, "sessionsOpen", &[Value::str("")]);
    assert!(koko.shell.sessions.open);
    assert_eq!(koko.shell.sessions.project, None);
}

#[test]
fn coordinator_switch_bogus_tuple_sends_nothing() {
    let mut koko = live_koko();
    koko.threads = vec![
        serde_json::from_value(json!({
            "id": "t1", "project_id": "p1", "coordinator_project_id": "p2",
            "title": "Coordinator", "status": "idle",
            "provider": { "kind": "claude-code" }
        }))
        .unwrap(),
    ];
    koko.selected_id = Some("t1".to_string());
    for args in [
        vec![Value::str("codex")],
        vec![
            Value::str("codex"),
            Value::Number(1.0),
            Value::str(""),
            Value::str(""),
        ],
        vec![
            Value::str("codex"),
            Value::str(""),
            Value::Bool(true),
            Value::str(""),
        ],
        vec![
            Value::str("codex"),
            Value::str(""),
            Value::str(""),
            Value::str("bogus"),
        ],
        vec![Value::str("codex"), Value::str(""), Value::str("")],
    ] {
        let frames = shell(&mut koko, "coordinatorSwitch", &args);
        assert!(frames.is_empty(), "{args:?} switched with defaults");
    }
    // Explicit "" model/effort/mode is the default row and sends.
    let frames = shell(
        &mut koko,
        "coordinatorSwitch",
        &[
            Value::str("codex"),
            Value::str(""),
            Value::str(""),
            Value::str(""),
        ],
    );
    assert_eq!(frames.len(), 1);
    let frames = shell(
        &mut koko,
        "coordinatorSwitch",
        &[
            Value::str("codex"),
            Value::str("gpt-x"),
            Value::str("high"),
            Value::str("auto"),
        ],
    );
    assert_eq!(frames.len(), 1);
}

#[test]
fn onboarding_empty_signin_and_login_cancel_send_nothing() {
    let mut koko = live_koko();
    for args in [vec![], vec![Value::str("")], vec![Value::Number(1.0)]] {
        let mut store = Store::default();
        koko.onboarding_mutation(&mut store, "agentSignInTerminal", &args)
            .unwrap();
        assert!(staged_texts(&store).is_empty(), "{args:?} sent sign-in");
        assert!(koko.onboarding.terminal.is_none(), "{args:?}");
    }
    let mut store = Store::default();
    koko.onboarding_mutation(&mut store, "agentSignInTerminal", &[Value::str("codex")])
        .unwrap();
    assert!(koko.onboarding.terminal.is_some());
    // No live login: cancelling sends no daemon call.
    koko.onboarding.login_id = String::new();
    let mut store = Store::default();
    koko.onboarding_mutation(&mut store, "onboardingLoginCancel", &[])
        .unwrap();
    assert!(staged_texts(&store).is_empty());
    koko.onboarding.login_id = "l1".to_string();
    let mut store = Store::default();
    koko.onboarding_mutation(&mut store, "onboardingLoginCancel", &[])
        .unwrap();
    assert_eq!(staged_texts(&store).len(), 1);
}

#[test]
fn prefs_slider_bogus_value_or_name_keeps_opacity() {
    use koko_core::settings_model::ThemePreference;
    let mut koko = Koko::default();
    koko.settings_page.prefs.theme = ThemePreference::Light;
    koko.settings_page.prefs.light_material.sidebar_opacity = 80;
    koko.settings_page.dirty.appearance = false;
    for args in [
        vec![Value::str("sidebarOpacity")],
        vec![Value::str("sidebarOpacity"), Value::str("80")],
        vec![Value::str("sidebarOpacity"), Value::Number(f64::NAN)],
        vec![Value::str("sidebarOpacity"), Value::Number(f64::INFINITY)],
        vec![Value::str("zoomReset"), Value::Number(1.0)],
        vec![Value::str("bogus"), Value::Number(12.0)],
        vec![Value::Number(1.0), Value::Number(12.0)],
    ] {
        let mut store = Store::default();
        koko.onboarding_mutation(&mut store, "prefsSlider", &args)
            .unwrap();
        assert_eq!(
            koko.settings_page.prefs.light_material.sidebar_opacity, 80,
            "{args:?}"
        );
        assert!(
            !koko.settings_page.dirty.appearance,
            "{args:?} dirtied appearance"
        );
    }
    let mut store = Store::default();
    koko.onboarding_mutation(
        &mut store,
        "prefsSlider",
        &[Value::str("sidebarOpacity"), Value::Number(42.0)],
    )
    .unwrap();
    assert_eq!(koko.settings_page.prefs.light_material.sidebar_opacity, 42);
    assert!(koko.settings_page.dirty.appearance);
}

#[test]
fn queue_remove_unknown_id_sends_nothing() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.composer.queue.items = vec![koko_protocol::composer::QueuedMessage {
        id: "q1".to_string(),
        thread_id: "t1".to_string(),
        message: koko_protocol::transcript::UserMessage {
            parts: vec![koko_protocol::transcript::ContentPart::Text {
                text: "one".to_string(),
            }],
        },
    }];
    koko.composer.queue.editing = Some("q1".to_string());
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::str("missing")],
        vec![Value::Number(1.0)],
    ] {
        let mut store = Store::default();
        koko.composer_answer(&mut store, "queueRemove", &args)
            .unwrap();
        assert!(staged_texts(&store).is_empty(), "{args:?} sent a remove");
        assert_eq!(koko.composer.queue.items.len(), 1, "{args:?}");
        assert_eq!(koko.composer.queue.editing.as_deref(), Some("q1"));
    }
    let mut store = Store::default();
    koko.composer_answer(&mut store, "queueRemove", &[Value::str("q1")])
        .unwrap();
    assert_eq!(staged_texts(&store).len(), 1);
    assert!(koko.composer.queue.items.is_empty());
}

#[test]
fn transcript_review_bogus_key_opens_no_tab() {
    let mut koko = Koko::default();
    koko.shell.dock.open = false;
    for args in [
        vec![Value::str("review")],
        vec![Value::str("review"), Value::str(""), Value::str("")],
        vec![Value::str("review"), Value::str(""), Value::str("files:")],
        vec![Value::str("review"), Value::str(""), Value::str("turn1")],
    ] {
        let mut store = Store::default();
        koko.answer_shell(&mut store, "transcriptAction", &args);
        assert!(koko.shell.dock.tabs.is_empty(), "{args:?} opened a tab");
        assert!(!koko.shell.dock.open, "{args:?} opened the dock");
    }
    let mut store = Store::default();
    koko.answer_shell(
        &mut store,
        "transcriptAction",
        &[
            Value::str("review"),
            Value::str(""),
            Value::str("files:turn1"),
        ],
    );
    assert_eq!(koko.shell.dock.tabs.len(), 1);
    assert_eq!(koko.shell.dock.tabs[0].ref_id, "turn1");
}

#[test]
fn settings_open_bogus_deep_link_keeps_anchor() {
    let mut koko = Koko::default();
    koko.settings_page.open = false;
    koko.settings_page.anchor = "keep".to_string();
    for args in [
        vec![],
        vec![Value::Number(1.0), Value::str("x")],
        vec![Value::str("general")],
        vec![Value::str("general"), Value::Bool(true)],
    ] {
        koko.settings_answer(&mut Store::default(), "settingsOpen", &args)
            .unwrap();
        assert!(!koko.settings_page.open, "{args:?} opened settings");
        assert_eq!(koko.settings_page.anchor, "keep", "{args:?}");
    }
    // The explicit "","" deep link opens at the chosen tab.
    koko.settings_answer(
        &mut Store::default(),
        "settingsOpen",
        &[Value::str(""), Value::str("")],
    )
    .unwrap();
    assert!(koko.settings_page.open);
    assert_eq!(koko.settings_page.anchor, "");
}

#[test]
fn dock_open_tab_bogus_title_or_ref_opens_nothing() {
    let mut koko = Koko::default();
    koko.shell.dock.open = false;
    for args in [
        vec![Value::str("file")],
        vec![Value::str("file"), Value::str("main.rs")],
        vec![Value::str("file"), Value::str("main.rs"), Value::str("")],
        vec![
            Value::str("file"),
            Value::Number(1.0),
            Value::str("src/main.rs"),
        ],
    ] {
        shell(&mut koko, "dockOpenTab", &args);
        assert!(koko.shell.dock.tabs.is_empty(), "{args:?} opened a tab");
        assert!(!koko.shell.dock.open, "{args:?} opened the dock");
    }
    shell(
        &mut koko,
        "dockOpenTab",
        &[
            Value::str("file"),
            Value::str("main.rs"),
            Value::str("src/main.rs"),
        ],
    );
    assert_eq!(koko.shell.dock.tabs.len(), 1);
    assert!(koko.shell.dock.open);
}
