//! Malformed answers naming the wrong slot: a harness
//! run naming no/other kind wedged the asked agent's busy
//! row, account/worktree answers painted under a stranger
//! (or vanished naming none), junk percents wiped the
//! shown reading, a harness-update list merged forever
//! and its refusal folded nowhere, a network view naming
//! no lists wiped the shared fields, a phaseless settings
//! login blanked the sign-in shown, an explorer answer
//! naming no list read as an empty project, workspace
//! progress with no create pending hijacked the composer
//! line, a queued send naming another thread vanished
//! from the tray, and a superseded M8 detail cleared the
//! newer ask's error. Each now settles the slot the ask
//! named, keeps its cache, or drops.

use super::*;
use koko_core::composer::{Delivery, PendingSend, PendingState};
use koko_protocol::transcript::ContentPart;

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
    koko
}

#[test]
fn harness_run_answer_settles_the_tagged_kind() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.harness_busy = vec!["codex".to_string(), "claude".to_string()];
    // Naming no kind: the asked row still settles, the
    // other run stays busy.
    let tag = koko.tagged_surface("settings.harness_run:codex");
    koko.settings_surface_event(&mut store, &tag, &json!({}));
    assert_eq!(koko.settings_page.harness_busy, ["claude"]);
    // Naming another kind settles the asked row only:
    // claude's own run is still in flight.
    koko.settings_page.harness_busy = vec!["codex".to_string(), "claude".to_string()];
    let tag = koko.tagged_surface("settings.harness_run:codex");
    koko.settings_surface_event(&mut store, &tag, &json!({"kind": "claude"}));
    assert_eq!(koko.settings_page.harness_busy, ["claude"]);
    // Run-all settles only its own guard: the kind it
    // names may have its own single update in flight.
    koko.settings_page.harness_update_all_busy = true;
    koko.settings_surface_event(
        &mut store,
        "settings.harness_run_all",
        &json!({"kind": " claude "}),
    );
    assert!(!koko.settings_page.harness_update_all_busy);
    assert_eq!(koko.settings_page.harness_busy, ["claude"]);
}

#[test]
fn harness_updates_list_replaces_and_refusal_surfaces() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_surface_event(
        &mut store,
        "settings.harness_updates",
        &json!({"updates": [{"kind": "codex"}, {"kind": "claude"}]}),
    );
    assert_eq!(koko.settings_page.harness_updates.len(), 2);
    // A later list no longer naming codex retires its
    // stale update row instead of offering it forever.
    koko.settings_surface_event(
        &mut store,
        "settings.harness_updates",
        &json!({"updates": [{"kind": "claude"}]}),
    );
    assert!(!koko.settings_page.harness_updates.contains_key("codex"));
    // No list named keeps the cache and says so.
    koko.settings_surface_event(&mut store, "settings.harness_updates", &json!({}));
    assert!(koko.settings_page.harness_updates.contains_key("claude"));
    assert_eq!(koko.settings_page.toasts.len(), 1);
    assert_eq!(koko.settings_page.toasts[0].id, "harness-updates");
    // A refusal surfaces the same way, cache kept.
    koko.settings_surface_failed(&mut store, "settings.harness_updates", "boom");
    assert!(koko.settings_page.harness_updates.contains_key("claude"));
    assert_eq!(koko.settings_page.toasts[0].detail, "boom");
}

#[test]
fn account_usage_answer_paints_only_the_asked_account() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page
        .account_usage
        .insert("claude:main".to_string(), 80.0);
    // Another account's percent must not paint over it.
    let tag = koko.tagged_surface("settings.account.usage:claude:main");
    koko.settings_surface_event(
        &mut store,
        &tag,
        &json!({"kind": "codex", "instance": "main", "percent_left": 10.0}),
    );
    assert_eq!(koko.settings_page.account_usage["claude:main"], 80.0);
    assert!(!koko.settings_page.account_usage.contains_key("codex:main"));
    // Naming no account settles the asked slot.
    let tag = koko.tagged_surface("settings.account.usage:claude:main");
    koko.settings_surface_event(&mut store, &tag, &json!({"percent_left": 55.0}));
    assert_eq!(koko.settings_page.account_usage["claude:main"], 55.0);
    // Junk percents keep the shown reading.
    for junk in [
        json!({"kind": "claude", "instance": "main"}),
        json!({"kind": "claude", "instance": "main", "percent_left": "55"}),
        json!({"kind": "claude", "instance": "main", "percent_left": 150.0}),
        json!({"kind": "claude", "instance": "main", "percent_left": -5.0}),
    ] {
        let tag = koko.tagged_surface("settings.account.usage:claude:main");
        koko.settings_surface_event(&mut store, &tag, &junk);
        assert_eq!(koko.settings_page.account_usage["claude:main"], 55.0);
    }
}

#[test]
fn worktree_lines_paint_only_the_asked_path() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // Another path's size must not paint under its row.
    let tag = koko.tagged_surface("settings.worktree.usage:/wt/a");
    koko.settings_surface_event(&mut store, &tag, &json!({"path": "/wt/b", "bytes": 2048}));
    assert!(koko.settings_page.worktree_usage.is_empty());
    // Naming no path settles the asked row's line.
    let tag = koko.tagged_surface("settings.worktree.usage:/wt/a");
    koko.settings_surface_event(&mut store, &tag, &json!({"bytes": 2048}));
    assert!(koko.settings_page.worktree_usage.contains_key("/wt/a"));
    // Clean likewise.
    let tag = koko.tagged_surface("settings.worktree.clean:/wt/a");
    koko.settings_surface_event(
        &mut store,
        &tag,
        &json!({"path": "/wt/b", "freed_bytes": 1024}),
    );
    assert!(koko.settings_page.worktree_clean.is_empty());
    let tag = koko.tagged_surface("settings.worktree.clean:/wt/a");
    koko.settings_surface_event(&mut store, &tag, &json!({"freed_bytes": 1024}));
    assert!(koko.settings_page.worktree_clean.contains_key("/wt/a"));
}

#[test]
fn network_view_naming_no_lists_keeps_the_cache() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_surface_event(
        &mut store,
        "settings.network_view",
        &json!({
            "machines": [{"id": "m1", "name": "box", "is_self": true, "state": "online"}],
            "fields": [{"path": "notifications", "values": [], "pending": []}]
        }),
    );
    assert!(koko.settings_page.network_loaded);
    assert_eq!(koko.settings_page.network_machines.len(), 1);
    assert_eq!(koko.settings_page.network_fields.len(), 1);
    // Junk naming neither list keeps both under the problem.
    koko.settings_surface_event(&mut store, "settings.network_view", &json!({}));
    assert_eq!(koko.settings_page.network_machines.len(), 1);
    assert_eq!(koko.settings_page.network_fields.len(), 1);
    assert!(!koko.settings_page.network_view_problem.is_empty());
    // A refusal surfaces instead of folding nowhere.
    koko.settings_surface_failed(&mut store, "settings.network_view", "boom");
    assert_eq!(koko.settings_page.network_view_problem, "boom");
    assert_eq!(koko.settings_page.network_fields.len(), 1);
}

#[test]
fn phaseless_settings_login_keeps_or_settles_the_sign_in() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let add = &mut koko.settings_page.add_account;
    add.open = true;
    add.login_id = "login-1".to_string();
    add.phase = "waiting".to_string();
    add.url = "https://example.invalid/sign-in".to_string();
    add.user_code = "ABCD".to_string();
    add.handoff_port = 4173;
    // Phaseless over a live login: the shown sign-in stands.
    koko.settings_surface_event(&mut store, "settings.login", &json!({}));
    let add = &koko.settings_page.add_account;
    assert_eq!(add.phase, "waiting");
    assert_eq!(add.url, "https://example.invalid/sign-in");
    assert_eq!(add.user_code, "ABCD");
    assert_eq!(add.handoff_port, 4173);
    // A later phase naming no url/code/port keeps them.
    koko.settings_surface_event(
        &mut store,
        "settings.login",
        &json!({"id": "login-1", "phase": "waiting"}),
    );
    let add = &koko.settings_page.add_account;
    assert_eq!(add.url, "https://example.invalid/sign-in");
    assert_eq!(add.user_code, "ABCD");
    // Phaseless with no session anywhere settles failed.
    koko.settings_page.add_account.login_id.clear();
    koko.settings_page.add_account.phase = "starting".to_string();
    koko.settings_surface_event(&mut store, "settings.login", &json!({}));
    let add = &koko.settings_page.add_account;
    assert_eq!(add.phase, "failed");
    assert!(!add.problem.is_empty());
}

#[test]
fn explorer_answer_naming_no_list_keeps_files_and_toasts() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    let store = &mut Store::default();
    koko.shell.explorer_files = vec!["src/a.rs".to_string()];
    koko.shell.explorer_loading = true;
    koko.fold(
        store,
        vec![LinkEvent::Surface {
            tag: "explorer.search".to_string(),
            result: json!({}),
        }],
    );
    assert!(!koko.shell.explorer_loading);
    assert_eq!(koko.shell.explorer_files, ["src/a.rs"]);
    assert_eq!(koko.shell.toasts.len(), 1);
    assert_eq!(koko.shell.toasts[0].title, "Unable to load files");
    // A refusal toasts too, cache kept.
    koko.fold(
        store,
        vec![LinkEvent::SurfaceFailed {
            tag: "explorer.search".to_string(),
            message: "boom".to_string(),
        }],
    );
    assert_eq!(koko.shell.explorer_files, ["src/a.rs"]);
    assert_eq!(koko.shell.toasts.len(), 2);
    assert_eq!(koko.shell.toasts[1].body, "boom");
    // A real empty list still folds as empty.
    koko.fold(
        store,
        vec![LinkEvent::Surface {
            tag: "explorer.search".to_string(),
            result: json!({"files": []}),
        }],
    );
    assert!(koko.shell.explorer_files.is_empty());
}

#[test]
fn workspace_progress_without_a_pending_create_drops() {
    let mut koko = Koko::default();
    let store = &mut Store::default();
    let progress = |thread_id: &str| LinkEvent::WorkspaceProgress {
        progress: Box::new(
            serde_json::from_value(json!({
                "thread_id": thread_id, "done": 1, "total": 2,
            }))
            .unwrap(),
        ),
    };
    // No create pending: nothing is preparing.
    koko.fold(store, vec![progress("t-new")]);
    assert!(koko.composer.workspace_line.is_empty());
    // Pending, but the progress names no thread.
    koko.composer.create_pending = Some(crate::composer::CreatePending {
        thread_id: "t-new".to_string(),
        message_id: "m1".to_string(),
        parts: Vec::new(),
        key: "project:free".to_string(),
    });
    koko.fold(store, vec![progress("  ")]);
    assert!(koko.composer.workspace_line.is_empty());
    // The pending create's own progress still paints,
    // and another create's skip does not clear it.
    koko.fold(store, vec![progress("t-new")]);
    assert_eq!(koko.composer.workspace_line, "Preparing workspace… 1 of 2");
    koko.fold(
        store,
        vec![LinkEvent::WorkspaceSkipped {
            thread_id: "t-other".to_string(),
            skipped: true,
        }],
    );
    assert_eq!(koko.composer.workspace_line, "Preparing workspace… 1 of 2");
    koko.fold(
        store,
        vec![LinkEvent::WorkspaceSkipped {
            thread_id: "t-new".to_string(),
            skipped: true,
        }],
    );
    assert!(koko.composer.workspace_line.is_empty());
}

#[test]
fn queued_send_naming_another_thread_keeps_its_tray_row() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    let store = &mut Store::default();
    for (message_id, answered_thread) in [("m1", "t-other"), ("m2", "  ")] {
        koko.pending_sends.add(PendingSend {
            message_id: message_id.to_string(),
            thread_id: "t1".to_string(),
            parts: vec![ContentPart::Text {
                text: "hello".to_string(),
            }],
            state: PendingState::Sending,
            delivery: Delivery::Send,
            created_ms: 0,
        });
        koko.fold(
            store,
            vec![LinkEvent::SendAccepted {
                thread_id: answered_thread.to_string(),
                message_id: message_id.to_string(),
                turn_id: String::new(),
                queued: true,
            }],
        );
        let row = koko
            .composer
            .queue
            .items
            .iter()
            .find(|item| item.id == message_id)
            .unwrap();
        assert_eq!(row.thread_id, "t1");
    }
}

#[test]
fn superseded_m8_detail_keeps_the_newer_error() {
    let mut koko = live_koko();
    let mut store = Store::default();
    let members = |name: &str| {
        let status: koko_protocol::projects::ProjectsMembersStatusResult =
            serde_json::from_value(json!({
                "members": [{"path": name, "name": name, "status": "ok"}],
                "pending": []
            }))
            .unwrap();
        LinkEvent::MembersStatus(Box::new(status))
    };
    // Two asks: the first answer is superseded and must
    // not clear the error raised since; the current one
    // applies and clears it.
    let _ = koko
        .answer_m8_editor(&mut store, "projectMembers", &[Value::str("p1")])
        .unwrap();
    let _ = koko
        .answer_m8_editor(&mut store, "projectMembers", &[Value::str("p2")])
        .unwrap();
    koko.m8_error = "boom".to_string();
    assert!(koko.fold_m8_detail(&members("api")));
    assert_eq!(koko.m8_error, "boom");
    assert!(koko.fold_m8_detail(&members("web")));
    assert!(koko.m8_error.is_empty());
    // A task detail naming no task applies nothing and
    // clears nothing; a real one clears.
    koko.m8_error = "boom".to_string();
    let missing: koko_protocol::projects::TaskItemsGetResult =
        serde_json::from_value(json!({"task": null})).unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::TaskDetail(Box::new(missing))));
    assert_eq!(koko.m8_error, "boom");
}
