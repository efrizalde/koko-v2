//! Bogus-arg tests for padded identity args: `" p1 "` passes
//! a trim-emptiness guard yet matches no row, so toggles and
//! picks persisted a junk padded entry, M8/shell/settings
//! arms sent daemon calls naming it, and a padded editor id
//! wiped the open editor. A padded identity names nothing
//! and must act on nothing; explicit `""` clears/defaults
//! and real ids still apply. Also: a whitespace-only dock
//! path is not the explicit `""` bulk/root form.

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
fn padded_toggle_and_filter_ids_persist_no_junk_entry() {
    let mut koko = Koko::default();
    for source in ["toggleProject", "toggleMore", "toggleOlder"] {
        koko.answer_m8(&mut Store::default(), source, &[Value::str(" p1 ")]);
    }
    assert!(koko.collapsed.is_empty());
    assert!(koko.show_all.is_empty());
    assert!(koko.older_open.is_empty());
    koko.filter.threads = ThreadFilterKind::Pinned;
    koko.filter.agent = Some("claude".to_string());
    koko.answer_m8(
        &mut Store::default(),
        "setFilter",
        &[Value::str("working"), Value::str(" codex ")],
    );
    assert_eq!(koko.filter.threads, ThreadFilterKind::Pinned);
    assert_eq!(koko.filter.agent.as_deref(), Some("claude"));
    // Real ids still apply.
    koko.answer_m8(&mut Store::default(), "toggleProject", &[Value::str("p1")]);
    assert!(koko.collapsed.contains("p1"));
}

#[test]
fn padded_m8_ids_send_no_daemon_call() {
    let mut koko = live_koko();
    let mut store = Store::default();
    for (source, args) in [
        (
            "scheduleSetEnabled",
            vec![Value::str(" s1 "), Value::Bool(false)],
        ),
        ("scheduleRun", vec![Value::str(" s1 ")]),
        ("scheduleDelete", vec![Value::str(" s1 ")]),
        ("scheduleRuns", vec![Value::str(" s1 ")]),
        ("tidyCheck", vec![Value::str(" p1 ")]),
        ("notePin", vec![Value::str(" n1 "), Value::Bool(true)]),
        ("noteDelete", vec![Value::str(" n1 ")]),
        ("taskDelete", vec![Value::str(" t1 ")]),
    ] {
        koko.answer_m8(&mut store, source, &args);
    }
    for (source, args) in [
        (
            "threadOrgAction",
            vec![Value::str(" t1 "), Value::str("settle")],
        ),
        ("pinThread", vec![Value::str(" t1 "), Value::Bool(true)]),
        ("archiveThread", vec![Value::str(" t1 ")]),
        ("projectMembers", vec![Value::str(" p1 ")]),
        ("projectMap", vec![Value::str(" p1 ")]),
    ] {
        koko.answer_m8_editor(&mut store, source, &args);
    }
    assert!(koko.m8_schedule_detail_id.is_empty());
    assert!(koko.m8_tidy_project.is_empty());
    assert!(koko.m8_detail_project.is_empty());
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
fn padded_editor_id_and_picks_keep_open_editor() {
    let mut koko = live_koko();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.id = "n1".to_string();
    koko.m8_editor.title = "draft".to_string();
    koko.m8_editor.project_id = "p1".to_string();
    koko.m8_editor.provider_kind = "claude".to_string();
    koko.m8_editor.model = "opus".to_string();
    let mut store = Store::default();
    for kind in ["schedule", "tags", "roots", "note", "task"] {
        koko.answer_m8_editor(
            &mut store,
            "m8EditorOpen",
            &[Value::str(kind), Value::str(" n1 ")],
        );
        assert_eq!(koko.m8_editor.id, "n1", "{kind} wiped the editor");
        assert_eq!(koko.m8_editor.title, "draft", "{kind}");
        assert!(!koko.m8_editor.loading, "{kind} left it loading");
    }
    for (field, value) in [
        ("project", " p2 "),
        ("provider", " codex "),
        ("model", " gpt "),
    ] {
        koko.answer_m8_editor(
            &mut store,
            "m8EditorEdit",
            &[Value::str(field), Value::str(value)],
        );
    }
    assert_eq!(koko.m8_editor.project_id, "p1");
    assert_eq!(koko.m8_editor.provider_kind, "claude");
    assert_eq!(koko.m8_editor.model, "opus");
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
}

#[test]
fn padded_composer_picks_keep_chosen_target() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.composer.model_agent = "claude".to_string();
    koko.composer.model_cap = 42;
    koko.composer.draft_target.provider.kind = "claude".to_string();
    koko.composer.draft_target.model = Some("opus".to_string());
    koko.composer.draft_target.effort = Some("high".to_string());
    koko.composer.base_branch = Some("main".to_string());
    koko.composer.recents = vec!["claude:opus".to_string()];
    koko.composer.favorites = vec!["claude:opus".to_string()];
    for (source, args) in [
        ("pickAgent", vec![Value::str(" codex ")]),
        ("pickModel", vec![Value::str(" codex "), Value::str("gpt")]),
        ("pickModel", vec![Value::str("codex"), Value::str(" gpt ")]),
        (
            "toggleFavorite",
            vec![Value::str(" codex "), Value::str("gpt")],
        ),
        (
            "toggleFavorite",
            vec![Value::str("codex"), Value::str(" gpt ")],
        ),
        ("pickEffort", vec![Value::str(" high ")]),
        ("pickBranch", vec![Value::str(" main ")]),
    ] {
        koko.composer_answer(&mut store, source, &args).unwrap();
        assert_eq!(koko.composer.model_agent, "claude", "{source}");
        assert_eq!(koko.composer.model_cap, 42, "{source}");
        assert_eq!(
            koko.composer.draft_target.provider.kind, "claude",
            "{source}"
        );
        assert_eq!(
            koko.composer.draft_target.model.as_deref(),
            Some("opus"),
            "{source}"
        );
        assert_eq!(
            koko.composer.draft_target.effort.as_deref(),
            Some("high"),
            "{source}"
        );
        assert_eq!(
            koko.composer.base_branch.as_deref(),
            Some("main"),
            "{source}"
        );
        assert_eq!(koko.composer.recents, ["claude:opus"], "{source}");
        assert_eq!(koko.composer.favorites, ["claude:opus"], "{source}");
        assert!(!koko.composer.persist_dirty, "{source}");
    }
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
}

#[test]
fn padded_shell_ids_persist_and_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.shell.active_space = Some("sp1".to_string());
    koko.shell.machine_filter = Some("m1".to_string());
    for (source, args) in [
        ("markUnread", vec![Value::str(" t1 ")]),
        ("archiveUndo", vec![Value::str(" t1 ")]),
        ("unarchiveThread", vec![Value::str(" t1 ")]),
        ("childToggle", vec![Value::str(" t1 ")]),
        ("childDismiss", vec![Value::str(" t1 ")]),
        ("spacePick", vec![Value::str(" sp2 ")]),
        ("machinePick", vec![Value::str(" m2 ")]),
        ("selectThreadShell", vec![Value::str(" t1 ")]),
        ("sessionsAgent", vec![Value::str(" codex ")]),
        ("sessionsProject", vec![Value::str(" p1 ")]),
        ("menuOpen", vec![Value::str("thread"), Value::str(" t1 ")]),
    ] {
        koko.shell_answer(&mut store, source, &args)
            .unwrap()
            .unwrap();
    }
    assert!(koko.unread.is_empty(), "junk unread entry persisted");
    assert!(koko.children_expanded.is_empty());
    assert!(koko.dismissed_children.is_empty());
    assert_eq!(koko.shell.active_space.as_deref(), Some("sp1"));
    assert_eq!(koko.shell.machine_filter.as_deref(), Some("m1"));
    assert_eq!(koko.selected_id, None);
    assert!(koko.shell.menu.is_none());
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // Real ids still apply; explicit "" still clears the picks.
    koko.shell_answer(&mut store, "spacePick", &[Value::str("")])
        .unwrap()
        .unwrap();
    assert_eq!(koko.shell.active_space, None);
    koko.shell_answer(&mut store, "markUnread", &[Value::str("t1")])
        .unwrap()
        .unwrap();
    assert!(koko.unread.contains("t1"));
}

#[test]
fn whitespace_dock_path_acts_on_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.comment_path = "src/a.rs".to_string();
    koko.comment_draft = "note".to_string();
    for source in [
        "dockM7CommentOpen",
        "dockM7CommentOpenLine",
        "dockM7ToggleChecked",
        "dockM7OpenFile",
        "dockM7PreviewOpen",
        "dockM7Stage",
        "dockM7Unstage",
        "dockM7Discard",
        "dockM7OpenFolder",
    ] {
        koko.answer_dock(&mut store, source, &[Value::str(" \t")]);
        assert_eq!(koko.comment_path, "src/a.rs", "{source}");
        assert_eq!(koko.comment_draft, "note", "{source}");
        assert!(koko.dock.checked.is_empty(), "{source}");
    }
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
}

#[test]
fn padded_settings_ids_keep_selection_and_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.selected_account = "claude-code:default".to_string();
    koko.settings_page.add_account.kind = "claude-code".to_string();
    for (source, args) in [
        ("accountSelect", vec![Value::str(" codex:default ")]),
        ("accountSelect", vec![Value::str(" ")]),
        ("accountAddProvider", vec![Value::str(" codex ")]),
        ("accountAddProvider", vec![Value::str(" ")]),
    ] {
        koko.settings_answer(&mut store, source, &args).unwrap();
        assert_eq!(
            koko.settings_page.selected_account, "claude-code:default",
            "{source}"
        );
        assert_eq!(
            koko.settings_page.add_account.kind, "claude-code",
            "{source}"
        );
    }
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
}
