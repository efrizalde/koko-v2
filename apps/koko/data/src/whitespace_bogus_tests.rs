//! Bogus-arg tests for whitespace-only identity args: the
//! empty-id guards read `" "` as a real id/kind, so toggles
//! persisted a junk `" "` entry, M8/shell/onboarding arms sent
//! daemon calls naming nothing, a whitespace editor id wiped
//! the open editor and left a note editor loading forever,
//! and space/machine picks persisted a `" "` filter. A
//! whitespace-only id names nothing and must act on nothing;
//! explicit `""` clears and real ids still apply. Also: a
//! refused dock-tab close (non-closable or unknown key) must
//! not switch the active tab.

use super::*;
use crate::shell_ui::{DockTab, TabKind};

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
fn whitespace_toggle_ids_persist_no_junk_entry() {
    let mut koko = Koko::default();
    for source in ["toggleProject", "toggleMore", "toggleOlder"] {
        koko.answer_m8(&mut Store::default(), source, &[Value::str(" \t")]);
    }
    assert!(koko.collapsed.is_empty());
    assert!(koko.show_all.is_empty());
    assert!(koko.older_open.is_empty());
    // A real id still toggles.
    koko.answer_m8(&mut Store::default(), "toggleProject", &[Value::str("p1")]);
    assert!(koko.collapsed.contains("p1"));
}

#[test]
fn whitespace_m8_ids_send_no_daemon_call() {
    let mut koko = live_koko();
    let mut store = Store::default();
    for (source, args) in [
        (
            "scheduleSetEnabled",
            vec![Value::str(" "), Value::Bool(false)],
        ),
        ("scheduleRun", vec![Value::str(" ")]),
        ("scheduleDelete", vec![Value::str(" ")]),
        ("notePin", vec![Value::str(" "), Value::Bool(true)]),
        ("noteDelete", vec![Value::str(" ")]),
        ("taskDelete", vec![Value::str(" ")]),
    ] {
        koko.answer_m8(&mut store, source, &args);
    }
    for (source, args) in [
        (
            "threadOrgAction",
            vec![Value::str(" "), Value::str("settle")],
        ),
        ("pinThread", vec![Value::str(" "), Value::Bool(true)]),
        ("archiveThread", vec![Value::str(" ")]),
    ] {
        koko.answer_m8_editor(&mut store, source, &args);
    }
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // A real id still sends.
    koko.answer_m8(&mut store, "scheduleRun", &[Value::str("s1")]);
    assert_eq!(staged_texts(&store).len(), 1);
}

#[test]
fn whitespace_editor_id_keeps_open_editor() {
    let mut koko = live_koko();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.id = "n1".to_string();
    koko.m8_editor.title = "draft".to_string();
    let mut store = Store::default();
    for kind in ["schedule", "tags", "roots", "note", "task"] {
        koko.answer_m8_editor(
            &mut store,
            "m8EditorOpen",
            &[Value::str(kind), Value::str(" ")],
        );
        assert_eq!(koko.m8_editor.id, "n1", "{kind} wiped the editor");
        assert_eq!(koko.m8_editor.title, "draft", "{kind}");
        assert!(!koko.m8_editor.loading, "{kind} left it loading");
    }
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // The explicit "" new-editor form still opens.
    koko.answer_m8_editor(
        &mut store,
        "m8EditorOpen",
        &[Value::str("note"), Value::str("")],
    );
    assert_eq!(koko.m8_editor.kind, "note");
    assert_eq!(koko.m8_editor.id, "");
    assert_eq!(koko.m8_editor.title, "");
}

#[test]
fn whitespace_shell_ids_persist_and_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    for source in [
        "markUnread",
        "archiveUndo",
        "unarchiveThread",
        "childToggle",
        "childDismiss",
        "spacePick",
        "machinePick",
    ] {
        koko.shell_answer(&mut store, source, &[Value::str(" ")]);
    }
    assert!(koko.unread.is_empty(), "junk unread entry persisted");
    assert!(koko.children_expanded.is_empty());
    assert!(koko.dismissed_children.is_empty());
    assert_eq!(koko.shell.active_space, None);
    assert_eq!(koko.shell.machine_filter, None);
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // Real ids still apply; explicit "" still clears the picks.
    koko.shell_answer(&mut store, "spacePick", &[Value::str("sp1")]);
    assert_eq!(koko.shell.active_space.as_deref(), Some("sp1"));
    koko.shell_answer(&mut store, "spacePick", &[Value::str("")]);
    assert_eq!(koko.shell.active_space, None);
    koko.shell_answer(&mut store, "markUnread", &[Value::str("t1")]);
    assert!(koko.unread.contains("t1"));
}

#[test]
fn whitespace_menu_anchor_opens_no_menu() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    for kind in ["thread", "titlebar", "project", "child", "handoff"] {
        koko.shell_answer(&mut store, "menuOpen", &[Value::str(kind), Value::str(" ")]);
        assert!(koko.shell.menu.is_none(), "{kind} opened on a blank anchor");
    }
    koko.shell_answer(
        &mut store,
        "menuOpen",
        &[Value::str("thread"), Value::str("t1")],
    );
    assert!(koko.shell.menu.is_some());
}

#[test]
fn whitespace_agent_kind_acts_on_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    for source in [
        "agentPick",
        "agentMakeDefault",
        "agentSignInBrowser",
        "agentSignInTerminal",
    ] {
        koko.onboarding_mutation(&mut store, source, &[Value::str(" ")])
            .unwrap();
    }
    koko.onboarding_mutation(
        &mut store,
        "agentEnabled",
        &[Value::str(" "), Value::Bool(false)],
    )
    .unwrap();
    assert_eq!(koko.onboarding.popover_kind, "");
    assert_eq!(koko.onboarding.picked_agent, None);
    assert!(koko.onboarding.transients.is_empty());
    assert!(koko.onboarding.terminal.is_none());
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // A real kind still picks.
    koko.onboarding_mutation(&mut store, "agentPick", &[Value::str("codex")])
        .unwrap();
    assert_eq!(koko.onboarding.popover_kind, "codex");
}

#[test]
fn refused_dock_tab_close_keeps_active_tab() {
    let mut koko = Koko::default();
    let chat = DockTab::new(
        TabKind::Chat,
        "Chat".to_string(),
        "t1".to_string(),
        String::new(),
    );
    let file = DockTab::new(
        TabKind::File,
        "a.rs".to_string(),
        "t1".to_string(),
        "a.rs".to_string(),
    );
    let (chat_key, file_key) = (chat.key.clone(), file.key.clone());
    koko.shell.dock.tabs = vec![chat, file];
    koko.shell.dock.active_tab = chat_key.clone();
    let mut store = Store::default();
    // The chat tab is not closable: refusing must not switch
    // the active tab to the last one.
    koko.shell_answer(&mut store, "dockTabClose", &[Value::str(&chat_key)]);
    assert_eq!(koko.shell.dock.tabs.len(), 2);
    assert_eq!(koko.shell.dock.active_tab, chat_key);
    // An unknown key likewise switches nothing.
    koko.shell_answer(&mut store, "dockTabClose", &[Value::str("nope")]);
    assert_eq!(koko.shell.dock.active_tab, chat_key);
    // Closing the active closable tab still falls back.
    koko.shell.dock.active_tab = file_key.clone();
    koko.shell_answer(&mut store, "dockTabClose", &[Value::str(&file_key)]);
    assert_eq!(koko.shell.dock.tabs.len(), 1);
    assert_eq!(koko.shell.dock.active_tab, chat_key);
}
