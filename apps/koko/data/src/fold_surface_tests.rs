//! Surface-fold identity hardening the earlier rounds left:
//! settings/shell surface results keyed or picked by padded
//! identities, dock comment paths, secret-store targets, the
//! coordinator role bare-kind bypass, and an unrelated
//! `RequestAnswered`/`RequestFailed` wiping the live card.
//! Padded wire identities fold canonical, blank/junk ones
//! act on nothing; real values still apply.

use super::*;
use crate::shell_ui::{CoordPending, ForkUi};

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

#[test]
fn padded_dock_comment_path_and_side_fold_canonical() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.answer_dock(
        &mut store,
        "dockM7CommentOpenLine",
        &[
            Value::str(" src/a.rs "),
            Value::Number(3.0),
            Value::str(" LEFT "),
        ],
    );
    assert_eq!(koko.comment_path, "src/a.rs");
    assert_eq!(koko.comment_side, "LEFT");
    koko.answer_dock(&mut store, "dockM7CommentDraft", &[Value::str("fix")]);
    koko.answer_dock(&mut store, "dockM7CommentQueue", &[]);
    assert_eq!(koko.dock.diff_comments.len(), 1);
    assert_eq!(koko.dock.diff_comments[0].path, "src/a.rs");
    assert_eq!(koko.dock.diff_comments[0].side, "LEFT");
}

#[test]
fn coordinator_role_bare_kind_bypass_sends_nothing() {
    let mut koko = live_koko();
    // No colon used to skip the canonical check entirely.
    for value in [" codex ", "  ", "codex ", "co dex"] {
        assert!(
            koko.shell_coordinator_override("p1", "role:research", value)
                .is_empty(),
            "{value:?} sent an update"
        );
    }
    assert!(koko.shell.coord_overrides.is_empty());
    // A bare canonical kind and the clear values still apply.
    assert_eq!(
        koko.shell_coordinator_override("p1", "role:research", "codex")
            .len(),
        1
    );
    assert_eq!(
        koko.shell_coordinator_override("p1", "role:research", "default")
            .len(),
        1
    );
}

#[test]
fn secret_store_target_folds_and_junk_stores_nothing() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.draft_project_id = Some(" p1 ".to_string());
    koko.requests.manual_secret = true;
    koko.requests.manual_value = "hunter2".to_string();
    koko.requests.secret_name = " API_KEY ".to_string();
    koko.requests.secret_file = " .env.local ".to_string();
    let frames = koko.secret_confirm(&store);
    assert_eq!(frames.len(), 1, "{frames:?}");
    assert!(frames[0].contains("\"project_id\":\"p1\""), "{frames:?}");
    assert!(frames[0].contains("\"name\":\"API_KEY\""), "{frames:?}");
    assert!(frames[0].contains("\"file\":\".env.local\""), "{frames:?}");
    // The drafts adopt the canonical spelling the feedback
    // and `$NAME` replacement will name.
    assert_eq!(koko.requests.secret_name, "API_KEY");
    assert_eq!(koko.requests.secret_file, ".env.local");
    // Blank or inner-whitespace names and blank files store
    // and check nothing, gate or no gate.
    for (name, file) in [
        ("  ", ".env.local"),
        ("MY KEY", ".env.local"),
        ("API_KEY", "  "),
    ] {
        koko.requests.secret_name = name.to_string();
        koko.requests.secret_file = file.to_string();
        assert!(koko.secret_confirm(&store).is_empty(), "{name:?}/{file:?}");
        assert!(koko.secret_check_target().is_empty(), "{name:?}/{file:?}");
    }
    // A padded target still checks canonical.
    koko.requests.secret_name = " API_KEY ".to_string();
    koko.requests.secret_file = " .env ".to_string();
    let frames = koko.secret_check_target();
    assert_eq!(frames.len(), 1, "{frames:?}");
    assert!(frames[0].contains("\"name\":\"API_KEY\""), "{frames:?}");
    assert!(frames[0].contains("\"file\":\".env\""), "{frames:?}");
}

#[test]
fn unrelated_request_settle_keeps_live_card_drafts() {
    let mut koko = Koko::default();
    koko.requests.active_id = "card-1".to_string();
    koko.requests.sending_id = "card-1".to_string();
    koko.requests.secret_value = "hunter2".to_string();
    koko.requests.secret_revealed = true;
    koko.requests.code_text = "123456".to_string();
    koko.requests.login = Some(crate::requests::LoginHandoffUi {
        approval_id: "card-1".to_string(),
        callback_text: "http://localhost/cb?code=x".to_string(),
        ..Default::default()
    });
    // Another request answering/failing touches nothing here.
    koko.requests_on_answered(" other-card ");
    koko.requests_on_failed("other-card", "boom");
    assert_eq!(koko.requests.sending_id, "card-1");
    assert_eq!(koko.requests.secret_value, "hunter2");
    assert!(koko.requests.secret_revealed);
    assert_eq!(koko.requests.code_text, "123456");
    assert_eq!(
        koko.requests.login.as_ref().unwrap().callback_text,
        "http://localhost/cb?code=x"
    );
    assert_eq!(koko.requests.error, "");
    // The live card's own failure banners it and unsticks it.
    koko.requests_on_failed(" card-1 ", "boom");
    assert_eq!(koko.requests.sending_id, "");
    assert_eq!(koko.requests.error, "boom");
    assert_eq!(koko.requests.secret_value, "hunter2");
    // Its own answer (padded spelling) drops the drafts.
    koko.requests_on_answered(" card-1 ");
    assert_eq!(koko.requests.secret_value, "");
    assert!(!koko.requests.secret_revealed);
    assert_eq!(koko.requests.code_text, "");
    assert_eq!(koko.requests.login.as_ref().unwrap().callback_text, "");
}

#[test]
fn settings_surface_identities_fold_canonical() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_surface_event(
        &mut store,
        "settings.providers",
        &json!({
            "providers": [
                {"kind": " codex "},
                {"kind": "codex"},
                {"kind": "  "},
                {"kind": "claude-code"}
            ],
            "coordinator_mcp_servers": {
                " codex ": [" fs ", "fs", "  "],
                "  ": ["junk"]
            }
        }),
    );
    let kinds: Vec<&str> = koko
        .settings_page
        .providers
        .iter()
        .map(|p| p.kind.as_str())
        .collect();
    assert_eq!(kinds, ["codex", "claude-code"]);
    assert_eq!(
        koko.settings_page.coordinator_mcp,
        [("codex".to_string(), vec!["fs".to_string()])]
    );
    koko.settings_surface_event(
        &mut store,
        "settings.accounts",
        &json!({"accounts": [
            {"provider": {"kind": " codex ", "instance": " default "}},
            {"provider": {"kind": "codex", "instance": "default"}},
            {"provider": {"kind": "codex", "instance": "  "}},
            {"provider": {"kind": "  ", "instance": "default"}}
        ]}),
    );
    assert_eq!(koko.settings_page.accounts.len(), 1);
    assert_eq!(koko.settings_page.selected_account, "codex:default");
    koko.settings_surface_event(
        &mut store,
        "settings.account.usage",
        &json!({"kind": " codex ", "instance": " default ", "percent_left": 42.0}),
    );
    koko.settings_surface_event(
        &mut store,
        "settings.account.usage",
        &json!({"kind": "codex", "instance": "  ", "percent_left": 1.0}),
    );
    assert_eq!(koko.settings_page.account_usage.len(), 1);
    assert_eq!(koko.settings_page.account_usage["codex:default"], 42.0);
    koko.settings_page.harness_busy = vec!["codex".to_string(), "claude-code".to_string()];
    koko.settings_surface_event(
        &mut store,
        "settings.harness_updates",
        &json!({"updates": [{"kind": " codex "}, {"kind": "  "}]}),
    );
    assert!(koko.settings_page.harness_updates.contains_key("codex"));
    assert_eq!(koko.settings_page.harness_updates.len(), 1);
    koko.settings_surface_event(
        &mut store,
        "settings.harness_run",
        &json!({"kind": " codex "}),
    );
    assert_eq!(koko.settings_page.harness_busy, ["claude-code"]);
    koko.settings_surface_event(&mut store, "settings.harness_run", &json!({"kind": "  "}));
    assert_eq!(koko.settings_page.harness_busy, ["claude-code"]);
}

#[test]
fn settings_surface_lists_and_login_fold_canonical() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_surface_event(
        &mut store,
        "settings.acp.agents",
        &json!({"agents": [
            {"instance": " acp-1 "}, {"instance": "acp-1"}, {"instance": " "}
        ]}),
    );
    assert_eq!(koko.settings_page.acp_agents.len(), 1);
    assert_eq!(koko.settings_page.acp_agents[0].instance, "acp-1");
    koko.settings_surface_event(
        &mut store,
        "settings.acp.registry",
        &json!({"agents": [{"id": " reg-1 "}, {"id": "reg-1"}, {"id": ""}]}),
    );
    assert_eq!(koko.settings_page.acp_registry.len(), 1);
    assert_eq!(koko.settings_page.acp_registry[0].id, "reg-1");
    koko.settings_surface_event(
        &mut store,
        "settings.tokens",
        &json!({"tokens": [{"id": " tok-1 "}, {"id": "tok-1"}, {"id": " "}]}),
    );
    assert_eq!(koko.settings_page.tokens.len(), 1);
    assert_eq!(koko.settings_page.tokens[0].id, "tok-1");
    koko.settings_surface_event(
        &mut store,
        "settings.pairing.create",
        &json!({
            "code": " 123456 ",
            "expires_at": " 2026-12-21T00:00:00Z ",
            "endpoints": [" ws://a ", "ws://a", "  "]
        }),
    );
    assert_eq!(koko.settings_page.pairing.code, "123456");
    assert_eq!(koko.settings_page.pairing.endpoints, ["ws://a"]);
    assert_eq!(koko.settings_page.pairing.address, "ws://a");
    koko.settings_surface_event(
        &mut store,
        "settings.network.code",
        &json!({"code": " 654321 ", "endpoints": [" ws://b ", "ws://b", ""]}),
    );
    assert_eq!(koko.settings_page.machine_code, "654321");
    assert_eq!(koko.settings_page.machine_code_endpoints, ["ws://b"]);
    koko.settings_surface_event(
        &mut store,
        "settings.worktree.usage",
        &json!({"path": " /wt/a ", "bytes": 2048}),
    );
    koko.settings_surface_event(
        &mut store,
        "settings.worktree.clean",
        &json!({"path": "  ", "freed_bytes": 1}),
    );
    assert!(koko.settings_page.worktree_usage.contains_key("/wt/a"));
    assert!(koko.settings_page.worktree_clean.is_empty());
    // Login: a blank id keeps the live login, padded folds,
    // and a padded phase still reads as signed in.
    koko.settings_page.add_account.login_id = "login-1".to_string();
    koko.settings_surface_event(
        &mut store,
        "settings.login",
        &json!({"id": "  ", "phase": " waiting "}),
    );
    assert_eq!(koko.settings_page.add_account.login_id, "login-1");
    assert_eq!(koko.settings_page.add_account.phase, "waiting");
    koko.settings_surface_event(
        &mut store,
        "settings.login",
        &json!({
            "id": " login-2 ",
            "phase": " signed_in ",
            "instance": " work ",
            "user_code": " ABCD ",
            "suggested_name": " Work "
        }),
    );
    assert_eq!(koko.settings_page.add_account.login_id, "login-2");
    assert_eq!(koko.settings_page.add_account.phase, "signed_in");
    assert_eq!(koko.settings_page.add_account.instance, "work");
    assert_eq!(koko.settings_page.add_account.user_code, "ABCD");
    assert_eq!(koko.settings_page.add_account.name, "Work");
}

#[test]
fn settings_network_view_identities_fold_canonical() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_surface_event(
        &mut store,
        "settings.network_view",
        &json!({
            "machines": [
                {"id": " m1 ", "name": " Box ", "is_self": true, "state": " online "},
                {"id": "m1", "name": "Twin"},
                {"id": "  ", "name": "Nobody"}
            ],
            "fields": [
                {
                    "path": " background.session_idle_minutes ",
                    "values": [
                        {"machine_id": " m1 ", "value": 30},
                        {"machine_id": "  ", "value": 1}
                    ],
                    "pending": [" m1 ", "  "]
                },
                {"path": "background. junk", "values": []},
                {"path": "  ", "values": []}
            ]
        }),
    );
    assert_eq!(
        koko.settings_page.network_machines,
        [(
            "m1".to_string(),
            "Box".to_string(),
            true,
            "online".to_string()
        )]
    );
    assert_eq!(koko.settings_page.network_fields.len(), 1);
    let field = &koko.settings_page.network_fields[0];
    assert_eq!(field.path, "background.session_idle_minutes");
    assert_eq!(field.values.len(), 1);
    assert_eq!(field.values[0].machine_id, "m1");
    assert_eq!(field.values[0].machine_name, "Box");
    assert!(field.values[0].is_self);
    assert_eq!(field.pending_machines, ["Box"]);
}

#[test]
fn shell_surface_thread_folds_select_canonical() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    koko.shell_on_surface(
        &store,
        "threads.archive",
        &json!({"id": " t1 ", "title": "Old", "project_id": " p1 "}),
    );
    let archived = koko.shell.archived_selected.as_ref().unwrap();
    assert_eq!(archived.id, "t1");
    assert_eq!(archived.project_id, "p1");
    // Resume: blank keeps the dialog, padded selects canonical.
    koko.shell.sessions.open = true;
    koko.shell_on_surface(
        &store,
        "sessions.resume",
        &json!({"id": "  ", "title": "X"}),
    );
    assert!(koko.shell.sessions.open);
    assert_eq!(koko.selected_id.as_deref(), Some("t1"));
    koko.shell_on_surface(
        &store,
        "sessions.resume",
        &json!({"thread": {"id": " t2 ", "title": "Back"}}),
    );
    assert!(!koko.shell.sessions.open);
    assert_eq!(koko.selected_id.as_deref(), Some("t2"));
    // Fork confirm: blank keeps the sheet, padded selects.
    koko.shell.fork = Some(ForkUi {
        mode: "fork",
        thread_id: "t2".to_string(),
        machine_id: None,
        provider_kind: "codex".to_string(),
        note: String::new(),
        note_loading: false,
        push_origin: false,
        provision: false,
        sending: true,
        error: String::new(),
    });
    koko.shell_on_surface(&store, "fork.confirm", &json!({"id": "", "title": "X"}));
    assert!(koko.shell.fork.is_some());
    koko.shell_on_surface(
        &store,
        "fork.confirm",
        &json!({"id": " t3 ", "title": "Fork"}),
    );
    assert!(koko.shell.fork.is_none());
    assert_eq!(koko.selected_id.as_deref(), Some("t3"));
    // Coordinator open with a blank winner resends nowhere.
    koko.shell.coord_pending = Some(CoordPending {
        project_id: "p1".to_string(),
        optimistic_id: "t-opt".to_string(),
        message_id: "m1".to_string(),
        opening_text: "hello".to_string(),
    });
    let frames = koko.shell_on_surface(
        &store,
        "coordinator.open",
        &json!({"thread": {"id": "  ", "title": "Coord"}, "created": false}),
    );
    assert!(frames.is_empty(), "{frames:?}");
    assert_eq!(koko.selected_id.as_deref(), Some("t3"));
}

#[test]
fn shell_surface_lists_fold_canonical() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.shell_on_surface(
        &store,
        "archived.search",
        &json!({
            "threads": [
                {"thread": {"id": " t1 ", "title": "A", "status": "archived"}},
                {"thread": {"id": "t1", "title": "Twin", "status": "archived"}},
                {"thread": {"id": "  ", "title": "Nobody", "status": "archived"}},
                {"thread": {"id": "t2", "title": "Live", "status": "idle"}}
            ],
            "next_cursor": " cur-1 "
        }),
    );
    assert_eq!(koko.shell.archived.rows.len(), 1);
    assert_eq!(koko.shell.archived.rows[0].id, "t1");
    assert_eq!(koko.shell.archived.cursor.as_deref(), Some("cur-1"));
    assert!(koko.shell.archived.has_more);
    koko.shell_on_surface(
        &store,
        "palette.search",
        &json!({"threads": [
            {"thread": {"id": " t1 ", "title": "A", "project_id": " p1 "}},
            {"thread": {"id": "t1", "title": "Twin"}},
            {"thread": {"id": "", "title": "Nobody"}}
        ]}),
    );
    assert_eq!(koko.shell.palette.hits.len(), 1);
    assert_eq!(koko.shell.palette.hits[0].thread.id, "t1");
    assert_eq!(koko.shell.palette.hits[0].thread.project_id, "p1");
    koko.shell_on_surface(
        &store,
        "spaces.list",
        &json!({"spaces": [
            {"id": " sp1 ", "name": "One", "position": 1},
            {"id": "sp1", "name": "Twin", "position": 0},
            {"id": " ", "name": "Nobody", "position": 2}
        ]}),
    );
    assert_eq!(koko.shell.spaces.len(), 1);
    assert_eq!(koko.shell.spaces[0].id, "sp1");
    koko.shell_on_surface(
        &store,
        "tasks.list",
        &json!({"tasks": [
            {"id": " task1 ", "thread_id": " t1 "},
            {"id": "task1", "thread_id": "t1"},
            {"id": " ", "thread_id": "t1"}
        ]}),
    );
    assert_eq!(koko.shell.tasks.len(), 1);
    assert_eq!(koko.shell.tasks[0].id, "task1");
    assert_eq!(koko.shell.tasks[0].thread_id, "t1");
    koko.shell_on_surface(
        &store,
        "explorer.search",
        &json!({"files": [" src/a.rs ", "src/a.rs", "  ", "src/b.rs"]}),
    );
    assert_eq!(koko.shell.explorer_files, ["src/a.rs", "src/b.rs"]);
    koko.shell.sessions.outstanding = 1;
    koko.shell_on_surface(
        &store,
        "sessions.list: codex ",
        &json!({"sessions": [
            {"provider": " codex ", "id": " s1 ", "cwd": " /repo "},
            {"provider": "codex", "id": "s1", "cwd": "/repo"},
            {"provider": "codex", "id": " ", "cwd": "/repo"}
        ]}),
    );
    let partial = &koko.shell.sessions.partial["codex"];
    assert_eq!(partial.len(), 1);
    assert_eq!(partial[0].id, "s1");
    assert_eq!(partial[0].provider, "codex");
    assert_eq!(partial[0].cwd, "/repo");
}

#[test]
fn shell_surface_terminals_and_project_fold_canonical() {
    let mut koko = live_koko();
    let store = Store::default();
    let frames = koko.shell_on_surface(
        &store,
        "terminals.create",
        &json!({"id": "  ", "thread_id": "t1", "command": "sh"}),
    );
    assert!(frames.is_empty(), "{frames:?}");
    assert!(koko.shell.terminals.is_empty());
    assert!(koko.shell.dock.tabs.is_empty());
    let frames = koko.shell_on_surface(
        &store,
        "terminals.create",
        &json!({"id": " term1 ", "thread_id": " t1 ", "command": "sh", "running": true}),
    );
    assert_eq!(frames.len(), 1, "{frames:?}");
    assert!(
        frames[0].contains("\"terminal_id\":\"term1\""),
        "{frames:?}"
    );
    assert_eq!(koko.shell.terminals.len(), 1);
    assert_eq!(koko.shell.terminals[0].id, "term1");
    assert_eq!(koko.shell.terminals[0].thread_id, "t1");
    koko.shell_on_surface(
        &store,
        "terminals.list",
        &json!({"terminals": [
            {"id": "term1", "thread_id": "t1", "command": "sh"},
            {"id": " term2 ", "thread_id": " t1 ", "command": "  "},
            {"id": " ", "thread_id": "t1", "command": "sh"}
        ]}),
    );
    assert_eq!(koko.shell.terminals.len(), 2);
    assert_eq!(koko.shell.terminals[1].id, "term2");
    assert_eq!(koko.shell.terminals[1].title, "Terminal");
    koko.projects = vec![koko_protocol::model::ProjectSummary {
        id: "p1".to_string(),
        name: "Old".to_string(),
        path: "/repo".to_string(),
        is_git: true,
        space_id: None,
    }];
    koko.shell_on_surface(
        &store,
        "projects.update",
        &json!({"id": " p1 ", "name": "New", "path": "/repo", "space_id": " sp1 "}),
    );
    assert_eq!(koko.projects[0].name, "New");
    assert_eq!(koko.projects[0].id, "p1");
    assert_eq!(koko.projects[0].space_id.as_deref(), Some("sp1"));
}

#[test]
fn shell_surface_dock_changes_fold_canonical() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    koko.shell.changes.thread_id = " t1 ".to_string();
    koko.shell.changes.turn_id = "turn1".to_string();
    koko.shell.changes.commit = "abc123".to_string();
    koko.shell.changes.expanded_path = "src/a.rs".to_string();
    koko.shell_on_surface(
        &store,
        "dock.checkpoints",
        &json!({"checkpoints": [
            {"thread_id": "t1", "turn_id": " turn1 "},
            {"thread_id": "t1", "turn_id": "turn1"},
            {"thread_id": "t1", "turn_id": " "}
        ]}),
    );
    assert_eq!(koko.shell.changes.checkpoints.len(), 1);
    assert_eq!(koko.shell.changes.checkpoints[0].turn_id, "turn1");
    assert_eq!(koko.shell.changes.turn_id, "turn1");
    koko.shell_on_surface(
        &store,
        "dock.gitlog",
        &json!({"commits": [
            {"hash": " abc123 ", "subject": "one"},
            {"hash": "abc123", "subject": "twin"},
            {"hash": " ", "subject": "nobody"}
        ]}),
    );
    assert_eq!(koko.shell.changes.commits.len(), 1);
    assert_eq!(koko.shell.changes.commits[0].hash, "abc123");
    assert_eq!(koko.shell.changes.commit, "abc123");
    koko.shell_on_surface(
        &store,
        "dock.diff",
        &json!({
            "from": " main ",
            "files": [
                {"path": " src/a.rs "},
                {"path": "src/a.rs"},
                {"path": "  "}
            ]
        }),
    );
    assert_eq!(koko.shell.changes.diff_from, "main");
    assert_eq!(koko.shell.changes.files.len(), 1);
    assert_eq!(koko.shell.changes.files[0].path, "src/a.rs");
    assert_eq!(koko.shell.changes.expanded_path, "src/a.rs");
    koko.shell_on_surface(
        &store,
        "dock.patch",
        &json!({"files": [{"path": " src/a.rs ", "binary": true}]}),
    );
    assert_eq!(koko.shell.changes.patch_state, "binary");
}
