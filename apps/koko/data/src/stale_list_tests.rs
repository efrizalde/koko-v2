//! Stale list/status answers: the wholesale list and
//! status fetches (settings tab lists, onboarding detect,
//! spaces/machines/terminals/usage limits) and the
//! changed mutations that paint or refetch them tag each
//! ask with a generation, like the single-slot reads. An
//! answer to a superseded ask must drop instead of
//! reverting the list to the older snapshot, painting
//! its failure over the newer ask, or clearing a
//! confirm/panel/code opened since it was asked.

use super::*;
use koko_core::settings_model::SettingsTab;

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

fn settings(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    koko.settings_answer(store, source, args).unwrap();
}

#[test]
fn stale_settings_list_answers_drop() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.tab = SettingsTab::General;
    koko.settings_fetch_tab(&mut store);
    koko.settings_fetch_tab(&mut store);
    // The first fetch's failure and rows land nowhere:
    // they would settle loaded and revert the lists the
    // second fetch is still asking for.
    koko.settings_surface_failed(&mut store, "settings.providers#1", "boom");
    assert!(!koko.settings_page.providers_loaded);
    assert!(koko.settings_page.providers_problem.is_empty());
    koko.settings_surface_event(
        &mut store,
        "settings.providers#1",
        &json!({"providers": [{"kind": "codex"}]}),
    );
    assert!(koko.settings_page.providers.is_empty());
    koko.settings_surface_event(
        &mut store,
        "settings.providers#2",
        &json!({"providers": [{"kind": "claude-code"}]}),
    );
    assert_eq!(koko.settings_page.providers[0].kind, "claude-code");
    assert!(koko.settings_page.providers_loaded);
    koko.settings_surface_event(
        &mut store,
        "settings.accounts#1",
        &json!({"accounts": [{"provider": {"kind": "codex", "instance": "old"}}]}),
    );
    assert!(koko.settings_page.accounts.is_empty());
    assert!(koko.settings_page.selected_account.is_empty());
    koko.settings_surface_event(
        &mut store,
        "settings.accounts#2",
        &json!({"accounts": [{"provider": {"kind": "codex", "instance": "default"}}]}),
    );
    assert_eq!(koko.settings_page.selected_account, "codex:default");

    // A skills copy paints the inventory slot, so it
    // supersedes the inventory fetch asked before it.
    koko.settings_page.tab = SettingsTab::Skills;
    koko.settings_fetch_tab(&mut store);
    settings(&mut koko, &mut store, "skillsCopy", &[Value::str("s1")]);
    koko.settings_surface_event(
        &mut store,
        "settings.skills#1",
        &json!({"skills": [{"name": "old"}]}),
    );
    assert!(koko.settings_page.skills.is_none());
    koko.settings_surface_event(
        &mut store,
        "settings.skills#2",
        &json!({"skills": [{"name": "new"}]}),
    );
    assert_eq!(
        koko.settings_page.skills.as_ref().unwrap()["skills"][0]["name"],
        "new"
    );

    // An exposure set likewise supersedes the get.
    koko.settings_page.tab = SettingsTab::Devices;
    koko.settings_fetch_tab(&mut store);
    settings(
        &mut koko,
        &mut store,
        "exposureToggle",
        &[Value::Bool(true)],
    );
    koko.settings_surface_event(
        &mut store,
        "settings.exposure#1",
        &json!({"tailscale_mode": "off"}),
    );
    assert!(koko.settings_page.exposure.is_none());
    koko.settings_surface_event(
        &mut store,
        "settings.exposure#2",
        &json!({"tailscale_mode": "magic_dns_ws"}),
    );
    assert_eq!(
        koko.settings_page.exposure.as_ref().unwrap()["tailscale_mode"],
        "magic_dns_ws"
    );
}

#[test]
fn stale_network_answers_keep_shown_code() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.tab = SettingsTab::Machines;
    koko.settings_fetch_tab(&mut store);
    settings(
        &mut koko,
        &mut store,
        "machineRename",
        &[Value::str("m1"), Value::str("new-name")],
    );
    // Status fetch and mutation answer paint one slot:
    // the fetch asked before the rename drops.
    koko.settings_surface_event(
        &mut store,
        "settings.network.status#1",
        &json!({"members": [{"machine_id": "m1", "name": "old-name"}]}),
    );
    assert!(koko.settings_page.network_status.is_none());
    koko.settings_surface_event(
        &mut store,
        "settings.network.changed#2",
        &json!({"members": [{"machine_id": "m1", "name": "new-name"}]}),
    );
    assert!(koko.settings_page.network_status.is_some());

    // A rename asked before the code was shown must not
    // clear the code (or paint its failure) on landing.
    settings(
        &mut koko,
        &mut store,
        "machineRename",
        &[Value::str("m1"), Value::str("newer-name")],
    );
    settings(&mut koko, &mut store, "machineShowCode", &[]);
    koko.settings_surface_event(
        &mut store,
        "settings.network.code#1",
        &json!({"code": "NEW", "endpoints": []}),
    );
    assert_eq!(koko.settings_page.machine_code, "NEW");
    koko.settings_surface_failed(&mut store, "settings.network.changed#3", "boom");
    assert!(koko.settings_page.machines_problem.is_empty());
    koko.settings_surface_event(
        &mut store,
        "settings.network.changed#3",
        &json!({"members": [{"machine_id": "m1", "name": "newer-name"}]}),
    );
    assert_eq!(koko.settings_page.machine_code, "NEW");
}

#[test]
fn stale_changed_answers_keep_newer_confirms() {
    let mut koko = live_koko();
    let mut store = Store::default();
    settings(
        &mut koko,
        &mut store,
        "accountRemove",
        &[Value::str("codex:default")],
    );
    settings(&mut koko, &mut store, "accountRemoveConfirm", &[]);
    // A second confirm opened while the first removal is
    // in flight: its answer must not clear the new
    // target or paint its failure over it.
    settings(
        &mut koko,
        &mut store,
        "accountRemove",
        &[Value::str("codex:work")],
    );
    koko.settings_surface_failed(&mut store, "settings.accounts.changed#2", "boom");
    assert!(koko.settings_page.accounts_problem.is_empty());
    koko.settings_surface_event(&mut store, "settings.accounts.changed#2", &json!({}));
    assert_eq!(koko.settings_page.remove_account, "codex:work");

    settings(&mut koko, &mut store, "acpInstall", &[Value::str("agent1")]);
    settings(&mut koko, &mut store, "acpInstallConfirm", &[]);
    settings(
        &mut koko,
        &mut store,
        "acpPanel",
        &[Value::str("inst1"), Value::str("edit")],
    );
    koko.settings_surface_event(&mut store, "settings.acp.changed#2", &json!({}));
    assert_eq!(koko.settings_page.acp_panel, "inst1:edit");
}

#[test]
fn stale_onboarding_and_shell_list_answers_drop() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.onboarding_detect(&mut store);
    koko.onboarding_detect(&mut store);
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.providers#1",
        &json!({"providers": [{"kind": "codex"}]}),
    );
    assert!(koko.onboarding.providers.is_empty());
    assert!(!koko.onboarding.detected);
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.providers#2",
        &json!({"providers": [{"kind": "claude-code"}]}),
    );
    assert_eq!(koko.onboarding.providers[0].kind, "claude-code");
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.accounts#1",
        &json!({"accounts": [{"provider": {"kind": "codex", "instance": "old"}}]}),
    );
    assert!(koko.onboarding.accounts.is_empty());
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.accounts#2",
        &json!({"accounts": [{"provider": {"kind": "codex", "instance": "default"}}]}),
    );
    assert_eq!(koko.onboarding.accounts.len(), 1);

    koko.shell_refresh_spaces();
    koko.shell_refresh_spaces();
    koko.shell_on_surface(
        &store,
        "spaces.list#1",
        &json!({"spaces": [{"id": "old", "name": "Old", "position": 0}]}),
    );
    assert!(koko.shell.spaces.is_empty());
    assert!(!koko.shell.spaces_loaded);
    koko.shell_on_surface(
        &store,
        "spaces.list#2",
        &json!({"spaces": [{"id": "new", "name": "New", "position": 0}]}),
    );
    assert_eq!(koko.shell.spaces[0].id, "new");

    koko.shell_on_connected();
    koko.shell_on_connected();
    koko.shell_on_surface(
        &store,
        "network.status#1",
        &json!({"machines": [{"id": "old"}]}),
    );
    assert!(koko.shell.machines.is_empty());
    koko.shell_on_surface(
        &store,
        "network.status#2",
        &json!({"machines": [{"id": "new"}]}),
    );
    assert_eq!(koko.shell.machines.len(), 1);

    koko.selected_id = Some("t1".to_string());
    koko.shell_terminals_list();
    koko.shell_terminals_list();
    koko.shell_on_surface(
        &store,
        "terminals.list#1",
        &json!({"terminals": [{"id": "term-old", "thread_id": "t1", "command": "sh"}]}),
    );
    assert!(koko.shell.terminals.is_empty());
    koko.shell_on_surface(
        &store,
        "terminals.list#2",
        &json!({"terminals": [{"id": "term-new", "thread_id": "t1", "command": "sh"}]}),
    );
    assert_eq!(koko.shell.terminals[0].id, "term-new");
}

#[test]
fn stale_usage_limits_drop_behind_fetch_and_push() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.shell_usage_fetch();
    koko.shell_usage_fetch();
    koko.shell_on_surface_failed(&Store::default(), "usage.limits#1", "boom");
    assert!(koko.shell.usage.loading);
    assert!(koko.shell.usage.error.is_empty());
    koko.shell_on_surface(
        &store,
        "usage.limits#1",
        &json!({"providers": [{"provider": "old"}]}),
    );
    assert!(koko.shell.usage.limits.is_null());
    koko.shell_on_surface(
        &store,
        "usage.limits#2",
        &json!({"providers": [{"provider": "new"}]}),
    );
    assert_eq!(koko.shell.usage.limits["providers"][0]["provider"], "new");

    // The changed push is newer than the fetch still in
    // flight: the fetch answer drops behind it, in the
    // shell slot and in the settings panel alike.
    koko.shell_usage_fetch();
    koko.shell_on_surface(
        &store,
        "usage.limits.changed",
        &json!({"providers": [{"provider": "push"}]}),
    );
    koko.shell_on_surface(
        &store,
        "usage.limits#3",
        &json!({"providers": [{"provider": "old"}]}),
    );
    assert_eq!(koko.shell.usage.limits["providers"][0]["provider"], "push");
    koko.settings_panel.loading = true;
    koko.fold_settings(&LinkEvent::Surface {
        tag: "usage.limits#3".to_string(),
        result: json!({"providers": [{"provider": "pi"}]}),
    });
    assert!(koko.settings_panel.limits.is_none());
    assert!(koko.settings_panel.loading);
}
