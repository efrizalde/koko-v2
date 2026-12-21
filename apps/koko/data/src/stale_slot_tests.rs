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
