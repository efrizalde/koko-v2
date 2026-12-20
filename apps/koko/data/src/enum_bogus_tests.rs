//! Bogus enum/text-arg tests: an unknown enum wire value
//! used to reset the chosen value to the parser's default
//! (filter/sidebar/search-tab/at-filter/editor kind/timing,
//! coordinator overrides), and a missing/non-string text arg
//! read as "" and wiped the live query or editor field.
//! Every arm below must act on nothing and send nothing;
//! the explicit clear values still clear.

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
fn arg_str_opt_distinguishes_missing_and_wrong_type_from_empty() {
    assert_eq!(arg_str_opt(&[Value::str("x")], 0).as_deref(), Some("x"));
    assert_eq!(arg_str_opt(&[Value::str("")], 0).as_deref(), Some(""));
    assert_eq!(arg_str_opt(&[], 0), None);
    assert_eq!(arg_str_opt(&[Value::Number(1.0)], 0), None);
    assert_eq!(arg_str_opt(&[Value::Bool(true)], 0), None);
    assert_eq!(arg_str_opt(&[Value::str("x")], 1), None);
}

#[test]
fn set_filter_bogus_kind_or_agent_keeps_filter() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.answer_m8(
        &mut store,
        "setFilter",
        &[Value::str("pinned"), Value::str("codex")],
    );
    for args in [
        vec![Value::str("bogus"), Value::str("claude")],
        vec![Value::str("PINNED"), Value::str("")],
        vec![Value::str(""), Value::str("")],
        vec![Value::str("working")],
        vec![Value::str("working"), Value::Number(1.0)],
        vec![],
    ] {
        koko.answer_m8(&mut store, "setFilter", &args);
        assert_eq!(koko.filter.threads, ThreadFilterKind::Pinned, "{args:?}");
        assert_eq!(koko.filter.agent.as_deref(), Some("codex"), "{args:?}");
    }
    // Explicit values still apply, including clearing the agent.
    koko.answer_m8(
        &mut store,
        "setFilter",
        &[Value::str("working"), Value::str("")],
    );
    assert_eq!(koko.filter.threads, ThreadFilterKind::Working);
    assert_eq!(koko.filter.agent, None);
}

#[test]
fn sidebar_view_and_search_tab_bogus_keep_chosen() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.answer_m8(&mut store, "setSidebarView", &[Value::str("activity")]);
    for args in [
        vec![Value::str("bogus")],
        vec![Value::str("Activity")],
        vec![Value::str("")],
        vec![Value::Number(1.0)],
        vec![],
    ] {
        koko.answer_m8(&mut store, "setSidebarView", &args);
        assert_eq!(
            koko.sidebar_view,
            koko_core::projects::SidebarView::Activity,
            "{args:?}"
        );
    }
    koko.search_cursor = Some("c1".to_string());
    koko.search_append = true;
    koko.answer_m8(
        &mut store,
        "setSearchTab",
        &[Value::str("archived"), Value::str("rent")],
    );
    assert_eq!(staged_texts(&store).len(), 1, "real tab switch searches");
    koko.search_cursor = Some("c2".to_string());
    koko.search_append = true;
    for args in [
        vec![Value::str("bogus"), Value::str("other")],
        vec![Value::str("all")],
        vec![Value::str("all"), Value::Number(1.0)],
        vec![],
    ] {
        koko.answer_m8(&mut store, "setSearchTab", &args);
        assert_eq!(
            koko.search_tab,
            koko_core::projects::PaletteTab::Archived,
            "{args:?}"
        );
        assert_eq!(koko.search, "rent", "{args:?}");
        assert_eq!(koko.search_cursor.as_deref(), Some("c2"), "{args:?}");
        assert!(koko.search_append, "{args:?}");
    }
    assert_eq!(staged_texts(&store).len(), 1, "bogus tabs sent a search");
}

#[test]
fn search_queries_bogus_arg_keeps_query_and_sends_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.answer_m8(&mut store, "setSearch", &[Value::str("rent")]);
    koko.answer_m8(&mut store, "noteSearch", &[Value::str("lease")]);
    koko.git_graph_query = "fix parser".to_string();
    koko.search_cursor = Some("c1".to_string());
    let sent = staged_texts(&store).len();
    assert!(sent > 0, "real searches send");
    for source in ["setSearch", "noteSearch", "gitGraphSearch"] {
        for args in [vec![], vec![Value::Number(1.0)], vec![Value::Bool(true)]] {
            koko.answer_m8(&mut store, source, &args);
        }
    }
    assert_eq!(koko.search, "rent");
    assert_eq!(koko.search_cursor.as_deref(), Some("c1"));
    assert_eq!(koko.m8_note_search_query, "lease");
    assert!(koko.m8_note_search_pending);
    assert_eq!(koko.git_graph_query, "fix parser");
    assert_eq!(staged_texts(&store).len(), sent, "bogus query sent a call");
    // An explicit empty query still clears.
    koko.answer_m8(&mut store, "setSearch", &[Value::str("")]);
    assert_eq!(koko.search, "");
    koko.answer_m8(&mut store, "noteSearch", &[Value::str("")]);
    assert_eq!(koko.m8_note_search_query, "");
    assert!(!koko.m8_note_search_pending);
}

#[test]
fn composer_filter_bogus_arg_keeps_filter() {
    use koko_core::composer::AtFilter;
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.composer_answer(&mut store, "composerFilter", &[Value::str("files")])
        .unwrap();
    for args in [
        vec![Value::str("bogus")],
        vec![Value::str("")],
        vec![Value::Number(1.0)],
        vec![],
    ] {
        koko.composer_answer(&mut store, "composerFilter", &args)
            .unwrap();
        assert_eq!(koko.composer.at_filter, Some(AtFilter::Files), "{args:?}");
    }
    koko.composer_answer(&mut store, "composerFilter", &[Value::str("all")])
        .unwrap();
    assert_eq!(koko.composer.at_filter, Some(AtFilter::All));
}

#[test]
fn editor_open_bogus_kind_keeps_editor_and_scan() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.title = "draft".to_string();
    koko.m8_scan_selected = vec!["a".to_string()];
    for args in [
        vec![Value::str("bogus"), Value::str("x")],
        vec![Value::str(""), Value::str("x")],
        vec![Value::Number(1.0), Value::str("x")],
        vec![],
    ] {
        koko.answer_m8_editor(&mut store, "m8EditorOpen", &args);
        assert_eq!(koko.m8_editor.kind, "note", "{args:?}");
        assert_eq!(koko.m8_editor.title, "draft", "{args:?}");
        assert_eq!(koko.m8_scan_selected, ["a"], "{args:?}");
    }
}

#[test]
fn editor_edit_bogus_value_timing_and_empty_pickers_keep_fields() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.m8_editor.kind = "schedule".to_string();
    koko.m8_editor.title = "nightly".to_string();
    koko.m8_editor.project_id = "p1".to_string();
    koko.m8_editor.timing_kind = "weekly".to_string();
    koko.m8_editor.time = "08:30".to_string();
    koko.m8_editor.days = "1,3".to_string();
    koko.m8_editor.provider_kind = "codex".to_string();
    koko.m8_editor.provider_instance = "work".to_string();
    koko.m8_editor.model = "gpt-x".to_string();
    // Missing/non-string values wipe nothing.
    for field in [
        "title", "body", "time", "project", "days", "provider", "model",
    ] {
        for args in [
            vec![Value::str(field)],
            vec![Value::str(field), Value::Number(1.0)],
        ] {
            koko.answer_m8_editor(&mut store, "m8EditorEdit", &args);
        }
    }
    // Unknown timing kinds keep kind, time, and days.
    for timing in ["bogus", "", "Daily", "unknown"] {
        koko.answer_m8_editor(
            &mut store,
            "m8EditorEdit",
            &[Value::str("timing"), Value::str(timing)],
        );
    }
    // Empty project/provider name no picker row.
    for field in ["project", "provider"] {
        koko.answer_m8_editor(
            &mut store,
            "m8EditorEdit",
            &[Value::str(field), Value::str("")],
        );
    }
    assert_eq!(koko.m8_editor.title, "nightly");
    assert_eq!(koko.m8_editor.project_id, "p1");
    assert_eq!(koko.m8_editor.timing_kind, "weekly");
    assert_eq!(koko.m8_editor.time, "08:30");
    assert_eq!(koko.m8_editor.days, "1,3");
    assert_eq!(koko.m8_editor.provider_kind, "codex");
    assert_eq!(koko.m8_editor.provider_instance, "work");
    assert_eq!(koko.m8_editor.model, "gpt-x");
    // Real edits still apply, including explicit clears.
    koko.answer_m8_editor(
        &mut store,
        "m8EditorEdit",
        &[Value::str("timing"), Value::str("cron")],
    );
    assert_eq!(koko.m8_editor.timing_kind, "cron");
    assert_eq!(koko.m8_editor.time, "0 9 * * 1");
    koko.answer_m8_editor(
        &mut store,
        "m8EditorEdit",
        &[Value::str("model"), Value::str("")],
    );
    assert_eq!(koko.m8_editor.model, "", "empty model is the default row");
    koko.answer_m8_editor(
        &mut store,
        "m8EditorEdit",
        &[Value::str("title"), Value::str("")],
    );
    assert_eq!(koko.m8_editor.title, "");
}

#[test]
fn coordinator_override_bogus_value_keeps_override_and_sends_nothing() {
    use koko_core::coordinator::CoordinatorRole;
    use koko_core::settings_model::{CoordinatorAutonomy, CoordinatorWorkspace};
    let mut koko = live_koko();
    for (field, value) in [
        ("autonomy", "act"),
        ("workspace", "worktree"),
        ("rotation", "5000"),
        ("push", "on"),
        ("role:research", "codex:gpt-x"),
    ] {
        let frames = koko.shell_coordinator_override("p1", field, value);
        assert_eq!(frames.len(), 1, "{field}={value} sends an update");
    }
    for (field, value) in [
        ("autonomy", "bogus"),
        ("autonomy", ""),
        ("autonomy", "default"),
        ("workspace", "bogus"),
        ("workspace", "default"),
        ("rotation", "bogus"),
        ("rotation", ""),
        ("rotation", "-5"),
        ("push", "bogus"),
        ("push", "default"),
        ("role:research", ":gpt-x"),
        ("role:research", "codex:"),
        ("role:bogus", "codex"),
        ("bogus", "act"),
        ("", "act"),
    ] {
        let frames = koko.shell_coordinator_override("p1", field, value);
        assert!(frames.is_empty(), "{field}={value} sent an update");
    }
    // An empty project names nothing and creates no entry.
    assert!(
        koko.shell_coordinator_override("", "autonomy", "act")
            .is_empty()
    );
    assert!(!koko.shell.coord_overrides.contains_key(""));
    let overrides = &koko.shell.coord_overrides["p1"];
    assert_eq!(overrides.lead_autonomy, Some(CoordinatorAutonomy::Act));
    assert_eq!(
        overrides.lead_workspace,
        Some(CoordinatorWorkspace::Worktree)
    );
    assert_eq!(overrides.rotation_budget_tokens, Some(5000));
    assert_eq!(overrides.lead_push_without_asking, Some(true));
    let role = &overrides.role_defaults[&CoordinatorRole::Research];
    assert_eq!(
        role.provider.as_ref().map(|p| p.kind.as_str()),
        Some("codex")
    );
    assert_eq!(role.model.as_deref(), Some("gpt-x"));
    // The real clear values still clear (and send).
    assert_eq!(
        koko.shell_coordinator_override("p1", "rotation", "default")
            .len(),
        1
    );
    assert_eq!(
        koko.shell_coordinator_override("p1", "role:research", "default")
            .len(),
        1
    );
    let overrides = &koko.shell.coord_overrides["p1"];
    assert_eq!(overrides.rotation_budget_tokens, None);
    assert!(
        !overrides
            .role_defaults
            .contains_key(&CoordinatorRole::Research)
    );
    assert_eq!(overrides.lead_autonomy, Some(CoordinatorAutonomy::Act));
}
