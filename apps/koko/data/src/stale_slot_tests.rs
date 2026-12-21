//! Stale slot answers, remaining surfaces: project
//! updates, the settings document get/update, per-account
//! usage, per-worktree usage/clean lines, and the settings
//! panel reads folded untagged (or under the bare method
//! name another surface also reads). An answer to a
//! superseded ask restored the old project name/space over
//! a newer edit, consumed a newer settings flight or
//! rolled it back, replaced the settings store over an
//! optimistic edit, repainted an older usage/clean line,
//! or painted the panel with the shell usage page's period
//! summary. Each ask now tags its slot by generation; the
//! disconnect unwedge invalidates the document/panel/
//! project asks that died with the socket.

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

fn project(id: &str, name: &str) -> koko_protocol::model::ProjectSummary {
    koko_protocol::model::ProjectSummary {
        id: id.to_string(),
        name: name.to_string(),
        path: "/repo".to_string(),
        is_git: true,
        space_id: None,
    }
}

fn document(notifications: bool) -> serde_json::Value {
    let settings = koko_protocol::settings::Settings {
        notifications,
        ..Default::default()
    };
    serde_json::to_value(settings).unwrap()
}

#[test]
fn stale_project_update_does_not_restore_old_row() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.projects = vec![project("p1", "Newer"), project("p2", "Other")];
    // A rename ask, then a space-move ask of the same
    // project supersedes it; p2's ask is its own slot.
    let stale = koko.tagged_surface("projects.update:p1");
    let current = koko.tagged_surface("projects.update:p1");
    let other = koko.tagged_surface("projects.update:p2");
    koko.shell_on_surface(
        &store,
        &stale,
        &json!({"id": "p1", "name": "Old", "path": "/repo", "space_id": null}),
    );
    assert_eq!(koko.projects[0].name, "Newer");
    // An answer naming a different project than the ask
    // paints nothing over that project's row.
    koko.shell_on_surface(
        &store,
        &current,
        &json!({"id": "p2", "name": "Hijack", "path": "/repo", "space_id": null}),
    );
    assert_eq!(koko.projects[1].name, "Other");
    // The current asks still fold.
    koko.shell_on_surface(
        &store,
        &current,
        &json!({"id": "p1", "name": "Newer", "path": "/repo", "space_id": "sp1"}),
    );
    assert_eq!(koko.projects[0].space_id.as_deref(), Some("sp1"));
    koko.shell_on_surface(
        &store,
        &other,
        &json!({"id": "p2", "name": "Other2", "path": "/repo", "space_id": null}),
    );
    assert_eq!(koko.projects[1].name, "Other2");
    // The disconnect unwedge invalidates an update still
    // in flight: its late answer restores nothing.
    let dead = koko.tagged_surface("projects.update:p1");
    koko.unwedge_in_flight();
    koko.shell_on_surface(
        &store,
        &dead,
        &json!({"id": "p1", "name": "Zombie", "path": "/repo", "space_id": null}),
    );
    assert_eq!(koko.projects[0].name, "Newer");
}

#[test]
fn stale_settings_update_does_not_consume_newer_flight() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        koko_protocol::settings::Settings::default(),
    ));
    // First flight dies and rolls back; the user re-edits
    // under a fresh ask before the dead answer lands.
    let stale = koko.tagged_surface("settings.update");
    let current = koko.tagged_surface("settings.update");
    let params = koko
        .settings_page
        .store
        .as_mut()
        .unwrap()
        .apply(|s| s.notifications = false);
    assert!(params.is_some());
    // The stale success neither adopts its older document
    // nor clears the newer flight; the stale failure
    // neither rolls the edit back nor toasts.
    koko.settings_surface_event(&mut store, &stale, &document(true));
    koko.settings_surface_failed(&mut store, &stale, "boom");
    let settings = koko.settings_page.store.as_ref().unwrap();
    assert!(settings.write_in_flight());
    assert!(!settings.current().notifications);
    assert!(koko.settings_page.toasts.is_empty());
    // The current flight's answer still lands.
    koko.settings_surface_event(&mut store, &current, &document(false));
    let settings = koko.settings_page.store.as_ref().unwrap();
    assert!(!settings.write_in_flight());
    assert!(!settings.current().notifications);
}

#[test]
fn stale_settings_get_drops_and_never_replaces_a_flight() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // A first read dies, the retry supersedes it.
    let stale = koko.tagged_surface("settings.get");
    let current = koko.tagged_surface("settings.get");
    koko.settings_surface_event(&mut store, &stale, &document(false));
    assert!(koko.settings_page.store.is_none());
    koko.settings_surface_event(&mut store, &current, &document(true));
    assert!(
        koko.settings_page
            .store
            .as_ref()
            .unwrap()
            .current()
            .notifications
    );
    // A retry read landing over an optimistic edit in
    // flight keeps the edit and its flight.
    let params = koko
        .settings_page
        .store
        .as_mut()
        .unwrap()
        .apply(|s| s.notifications = false);
    assert!(params.is_some());
    let retry = koko.tagged_surface("settings.get");
    koko.settings_surface_event(&mut store, &retry, &document(true));
    let settings = koko.settings_page.store.as_ref().unwrap();
    assert!(settings.write_in_flight());
    assert!(!settings.current().notifications);
}

#[test]
fn stale_account_and_worktree_lines_drop_per_key() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // Re-picking the same account supersedes its usage
    // read; another account's read is its own slot.
    let stale = koko.tagged_surface("settings.account.usage:claude:main");
    let current = koko.tagged_surface("settings.account.usage:claude:main");
    let other = koko.tagged_surface("settings.account.usage:codex:main");
    koko.settings_surface_event(
        &mut store,
        &stale,
        &json!({"kind": "claude", "instance": "main", "percent_left": 10.0}),
    );
    assert!(koko.settings_page.account_usage.is_empty());
    koko.settings_surface_event(
        &mut store,
        &current,
        &json!({"kind": "claude", "instance": "main", "percent_left": 80.0}),
    );
    koko.settings_surface_event(
        &mut store,
        &other,
        &json!({"kind": "codex", "instance": "main", "percent_left": 50.0}),
    );
    assert_eq!(koko.settings_page.account_usage["claude:main"], 80.0);
    assert_eq!(koko.settings_page.account_usage["codex:main"], 50.0);
    // Same per worktree path for usage and clean lines.
    let stale = koko.tagged_surface("settings.worktree.usage:/wt/a");
    let current = koko.tagged_surface("settings.worktree.usage:/wt/a");
    koko.settings_surface_event(&mut store, &stale, &json!({"path": "/wt/a", "bytes": 1}));
    assert!(koko.settings_page.worktree_usage.is_empty());
    koko.settings_surface_event(
        &mut store,
        &current,
        &json!({"path": "/wt/a", "bytes": 2048}),
    );
    assert!(koko.settings_page.worktree_usage.contains_key("/wt/a"));
    let stale = koko.tagged_surface("settings.worktree.clean:/wt/a");
    let _current = koko.tagged_surface("settings.worktree.clean:/wt/a");
    koko.settings_surface_event(&mut store, &stale, &json!({"path": "/wt/a", "removed": 3}));
    assert!(koko.settings_page.worktree_clean.is_empty());
}

#[test]
fn stale_panel_reads_drop_and_shell_summary_stays_out() {
    let mut koko = live_koko();
    koko.settings_panel.loading = true;
    // The shell usage page's period summary is not the
    // panel's read: it neither paints nor settles it.
    let shell = koko.tagged_surface("usage.summary");
    koko.fold_settings(&LinkEvent::Surface {
        tag: shell,
        result: json!({"rows": []}),
    });
    assert!(koko.settings_panel.summary.is_none());
    assert!(koko.settings_panel.loading);
    // A refresh supersedes the open's panel reads.
    let stale = koko.tagged_surface("settings.panel.summary");
    let current = koko.tagged_surface("settings.panel.summary");
    koko.fold_settings(&LinkEvent::Surface {
        tag: stale.clone(),
        result: json!({"rows": []}),
    });
    assert!(koko.settings_panel.summary.is_none());
    assert!(koko.settings_panel.loading);
    koko.fold_settings(&LinkEvent::SurfaceFailed {
        tag: stale,
        message: "boom".to_string(),
    });
    assert!(koko.settings_panel.error.is_empty());
    assert!(koko.settings_panel.loading);
    koko.fold_settings(&LinkEvent::Surface {
        tag: current,
        result: json!({"rows": []}),
    });
    assert!(koko.settings_panel.summary.is_some());
    assert!(!koko.settings_panel.loading);
    // Accounts likewise, and the unwedge invalidates a
    // panel read that died with the socket.
    let dead = koko.tagged_surface("settings.panel.accounts");
    koko.unwedge_in_flight();
    koko.fold_settings(&LinkEvent::Surface {
        tag: dead,
        result: json!({"accounts": []}),
    });
    assert!(koko.settings_panel.accounts.is_none());
}

fn pr_transcript(thread_id: &str) -> TranscriptState {
    TranscriptState {
        thread_id: thread_id.to_string(),
        blocks: vec![Block::Marker {
            turn_id: "turn".to_string(),
            seq: 1,
            at: String::new(),
            kind: koko_core::transcript::MarkerKind::PullRequest {
                link: koko_protocol::transcript::PullRequestLink {
                    number: 7,
                    ..Default::default()
                },
            },
        }],
        ..Default::default()
    }
}

#[test]
fn pr_detail_scoped_by_project_and_generation() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.threads = vec![
        serde_json::from_value(json!({"id": "t1", "project_id": "p1", "title": "One"})).unwrap(),
        serde_json::from_value(json!({"id": "t2", "project_id": "p2", "title": "Two"})).unwrap(),
    ];
    // An unknown transcript thread asks nothing and marks
    // nothing: an empty project_id fetched another repo's
    // PR #7 and cached it under this number.
    koko.transcript = Some(pr_transcript("gone"));
    assert!(koko.request_pr_details().is_empty());
    assert!(koko.pr_requested.is_empty());
    // The ask names the transcript thread's project.
    koko.transcript = Some(pr_transcript("t1"));
    let frames = koko.request_pr_details();
    assert_eq!(frames.len(), 1, "{frames:?}");
    assert!(frames[0].contains("\"project_id\":\"p1\""), "{frames:?}");
    // A retry supersedes the first ask: its late answer
    // and late failure both drop (the failure must not
    // clear the retry's requested marker).
    let stale = "pr.detail:p1:7#1".to_string();
    let current = koko.tagged_surface("pr.detail:p1:7");
    koko.fold(
        &mut store,
        vec![LinkEvent::Surface {
            tag: stale.clone(),
            result: json!({"number": 7, "title": "Stale"}),
        }],
    );
    assert!(koko.pr_details.is_empty());
    koko.fold(
        &mut store,
        vec![LinkEvent::SurfaceFailed {
            tag: stale,
            message: "boom".to_string(),
        }],
    );
    assert!(koko.pr_requested.contains(&("p1".to_string(), 7)));
    koko.fold(
        &mut store,
        vec![LinkEvent::Surface {
            tag: current,
            result: json!({"number": 7, "title": "Fix"}),
        }],
    );
    assert_eq!(koko.pr_details[&("p1".to_string(), 7)].title, "Fix");
    // The same number in another project is another PR:
    // it fetches and caches separately instead of showing
    // p1's detail forever.
    koko.transcript = Some(pr_transcript("t2"));
    let frames = koko.request_pr_details();
    assert_eq!(frames.len(), 1, "{frames:?}");
    assert!(frames[0].contains("\"project_id\":\"p2\""), "{frames:?}");
    let tag = koko.tagged_surface("pr.detail:p2:7");
    koko.fold(
        &mut store,
        vec![LinkEvent::Surface {
            tag,
            result: json!({"number": 7, "title": "Other"}),
        }],
    );
    assert_eq!(koko.pr_details[&("p2".to_string(), 7)].title, "Other");
    assert_eq!(koko.pr_details[&("p1".to_string(), 7)].title, "Fix");
}

#[test]
fn stale_visual_frame_url_does_not_overwrite_newer() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.endpoint = Some(Endpoint {
        ws_url: "ws://127.0.0.1:4173/ws".to_string(),
        token: String::new(),
    });
    let stale = koko.tagged_surface("visual.frame:v1");
    let current = koko.tagged_surface("visual.frame:v1");
    koko.fold(
        &mut store,
        vec![LinkEvent::Surface {
            tag: current,
            result: json!({"url": "/frame/new"}),
        }],
    );
    assert_eq!(koko.visual_urls["v1"], "http://127.0.0.1:4173/frame/new");
    koko.fold(
        &mut store,
        vec![LinkEvent::Surface {
            tag: stale,
            result: json!({"ticket": "spent"}),
        }],
    );
    assert_eq!(koko.visual_urls["v1"], "http://127.0.0.1:4173/frame/new");
}

#[test]
fn stale_terminal_create_registers_without_stealing_focus() {
    let mut koko = live_koko();
    let store = Store::default();
    let stale = koko.tagged_surface("terminals.create");
    let current = koko.tagged_surface("terminals.create");
    let frames = koko.shell_on_surface(
        &store,
        &current,
        &json!({"id": "term2", "thread_id": "t1", "command": "sh", "running": true}),
    );
    assert_eq!(frames.len(), 1, "{frames:?}");
    let active = koko.shell.dock.active_tab.clone();
    assert!(!active.is_empty());
    // The superseded create's terminal exists on the
    // daemon: it registers, subscribes, and opens its tab
    // in the background, but focus stays with term2.
    let frames = koko.shell_on_surface(
        &store,
        &stale,
        &json!({"id": "term1", "thread_id": "t1", "command": "sh", "running": true}),
    );
    assert_eq!(frames.len(), 1, "{frames:?}");
    assert!(
        frames[0].contains("\"terminal_id\":\"term1\""),
        "{frames:?}"
    );
    assert_eq!(koko.shell.terminals.len(), 2);
    assert_eq!(koko.shell.dock.tabs.len(), 2);
    assert_eq!(koko.shell.dock.active_tab, active);
}

#[test]
fn stale_login_handoff_does_not_link_on_newer_card() {
    let mut koko = live_koko();
    koko.requests.login = Some(crate::requests::LoginHandoffUi {
        approval_id: "login-2".to_string(),
        machine_id: "env-2".to_string(),
        machine_name: "fedora".to_string(),
        wants_page: false,
        catching: true,
        url: String::new(),
        fallback: None,
        callback_text: String::new(),
    });
    let stale = koko.tagged_surface(crate::requests::LOGIN_HANDOFF_TAG);
    let current = koko.tagged_surface(crate::requests::LOGIN_HANDOFF_TAG);
    koko.requests_on_surface(&stale, &json!({"url": "https://example.test/old"}));
    let state = koko.requests.login.as_ref().unwrap();
    assert!(state.catching && state.url.is_empty());
    koko.requests_on_surface_failed(&stale, "boom");
    let state = koko.requests.login.as_ref().unwrap();
    assert!(state.catching && state.fallback.is_none());
    koko.requests_on_surface(&current, &json!({"url": "https://example.test/new"}));
    let state = koko.requests.login.as_ref().unwrap();
    assert!(!state.catching);
    assert_eq!(state.url, "https://example.test/new");
}

#[test]
fn machines_tab_asks_only_network_status() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_open(&mut store, "machines", "");
    let frames: Vec<String> = store
        .staged_sockets()
        .iter()
        .filter_map(|(_, op)| match op {
            SocketOp::Text(frame) => Some(frame.clone()),
            _ => None,
        })
        .collect();
    assert!(
        frames.iter().any(|frame| frame.contains("network.status")),
        "{frames:?}"
    );
    // The dead `machines.info` ask is gone: nothing folded
    // its answer and the tab renders from network.status.
    assert!(
        frames.iter().all(|frame| !frame.contains("machines.info")),
        "{frames:?}"
    );
}
