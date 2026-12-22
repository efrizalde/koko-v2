//! Malformed settings success answers: a daemon answer
//! this build cannot read folded nowhere, wedged its
//! loading/busy/write state, wiped a cache to an empty
//! lie, or left stale rows reading current, while the
//! matching failure fold settled and surfaced. An
//! unreadable answer now settles like its failure; real
//! answers still fold and clear the problem.

use super::*;
use crate::settings_ui::StoragePhase;

fn event(koko: &mut Koko, store: &mut Store, tag: &str, result: serde_json::Value) {
    koko.settings_surface_event(store, tag, &result);
}

#[test]
fn malformed_settings_lists_settle_loaded_with_problem() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    // Providers/accounts/ACP/tokens: unreadable first
    // loads claim neither loading-forever nor empty.
    event(
        &mut koko,
        &mut store,
        "settings.providers",
        json!({"providers": "x"}),
    );
    assert!(koko.settings_page.providers_loaded);
    assert!(
        koko.settings_page
            .providers_problem
            .contains("could not read")
    );
    event(
        &mut koko,
        &mut store,
        "settings.accounts",
        json!({"accounts": "x"}),
    );
    assert!(koko.settings_page.accounts_loaded);
    assert!(!koko.settings_page.accounts_problem.is_empty());
    event(
        &mut koko,
        &mut store,
        "settings.acp.agents",
        json!({"agents": "x"}),
    );
    assert!(koko.settings_page.acp_loaded);
    assert!(!koko.settings_page.acp_problem.is_empty());
    event(
        &mut koko,
        &mut store,
        "settings.acp.registry",
        json!({"agents": "x"}),
    );
    assert!(koko.settings_page.acp_registry_loaded);
    assert!(!koko.settings_page.acp_registry_problem.is_empty());
    event(
        &mut koko,
        &mut store,
        "settings.tokens",
        json!({"tokens": "x"}),
    );
    assert!(koko.settings_page.tokens_loaded);
    assert!(!koko.settings_page.tokens_problem.is_empty());
    // A real answer still folds and clears the problem;
    // a later unreadable refresh keeps the cache.
    event(
        &mut koko,
        &mut store,
        "settings.tokens",
        json!({"tokens": [{"id": "tok1", "label": "Laptop"}]}),
    );
    assert_eq!(koko.settings_page.tokens.len(), 1);
    assert!(koko.settings_page.tokens_problem.is_empty());
    event(
        &mut koko,
        &mut store,
        "settings.tokens",
        json!({"tokens": "x"}),
    );
    assert_eq!(koko.settings_page.tokens.len(), 1);
    assert!(!koko.settings_page.tokens_problem.is_empty());
}

#[test]
fn malformed_settings_write_settles_like_failure() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        koko_protocol::settings::Settings::default(),
    ));
    koko.settings_edit(&mut store, "notifications", json!(false));
    assert!(
        koko.settings_page
            .store
            .as_ref()
            .is_some_and(|s| s.write_in_flight())
    );
    // An unreadable saved document confirms nothing: the
    // write settles (not wedged in flight), the edit
    // rolls back, and the save-failed toast shows.
    event(
        &mut koko,
        &mut store,
        "settings.update",
        json!({"notifications": "x"}),
    );
    let settings_store = koko.settings_page.store.as_ref().unwrap();
    assert!(!settings_store.write_in_flight());
    assert!(settings_store.current().notifications);
    assert_eq!(koko.settings_page.toasts.len(), 1);
    assert_eq!(koko.settings_page.toasts[0].id, "settings-save");
}

#[test]
fn malformed_settings_slots_surface_and_keep_cache() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    // Pairing: unreadable and blank-code answers create
    // no invitation and say so; the shown code survives.
    koko.settings_page.pairing.code = "123456".to_string();
    koko.settings_page.pairing.creating = true;
    event(
        &mut koko,
        &mut store,
        "settings.pairing.create",
        json!({"code": 3}),
    );
    assert!(!koko.settings_page.pairing.creating);
    assert_eq!(koko.settings_page.pairing.code, "123456");
    assert!(!koko.settings_page.pairing.problem.is_empty());
    event(
        &mut koko,
        &mut store,
        "settings.pairing.create",
        json!({"code": "  "}),
    );
    assert_eq!(koko.settings_page.pairing.code, "123456");
    assert!(!koko.settings_page.pairing.problem.is_empty());
    // Storage: "Reading sizes…" settles as failed.
    koko.settings_page.storage_phase = StoragePhase::Loading;
    event(
        &mut koko,
        &mut store,
        "settings.storage.stats",
        json!({"categories": "x"}),
    );
    assert_eq!(koko.settings_page.storage_phase, StoragePhase::Failed);
    // Daemon update: busy settles, problem shows.
    koko.settings_page.daemon_update_busy = true;
    event(
        &mut koko,
        &mut store,
        "settings.daemon_update.check",
        json!({"current": 3}),
    );
    assert!(!koko.settings_page.daemon_update_busy);
    assert!(!koko.settings_page.daemon_update_problem.is_empty());
    // Exposure/computer: no state named is not "off" or
    // "unsupported here"; caches stay under the problem.
    koko.settings_page.exposure = Some(json!({"tailscale": true}));
    event(&mut koko, &mut store, "settings.exposure", json!({}));
    assert_eq!(
        koko.settings_page.exposure.as_ref().unwrap()["tailscale"],
        json!(true)
    );
    assert!(!koko.settings_page.exposure_problem.is_empty());
    koko.settings_page.computer = Some(json!({"supported": true}));
    event(&mut koko, &mut store, "settings.computer", json!({}));
    assert_eq!(
        koko.settings_page.computer.as_ref().unwrap()["supported"],
        json!(true)
    );
    assert!(!koko.settings_page.computer_problem.is_empty());
}

#[test]
fn malformed_settings_raw_lists_keep_the_cache() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    // Integrations/worktrees: no list named is not an
    // empty list; loaded settles with the problem.
    event(
        &mut koko,
        &mut store,
        "settings.integrations",
        json!({"integrations": [{"id": "i1"}]}),
    );
    assert_eq!(koko.settings_page.integrations.len(), 1);
    event(
        &mut koko,
        &mut store,
        "settings.integrations",
        json!({"integrations": "x"}),
    );
    assert!(koko.settings_page.integrations_loaded);
    assert_eq!(koko.settings_page.integrations.len(), 1);
    assert!(!koko.settings_page.integrations_problem.is_empty());
    event(
        &mut koko,
        &mut store,
        "settings.worktrees",
        json!({"worktrees": [{"path": "/tmp/wt"}]}),
    );
    assert_eq!(koko.settings_page.worktrees.len(), 1);
    event(&mut koko, &mut store, "settings.worktrees", json!({}));
    assert!(koko.settings_page.worktrees_loaded);
    assert_eq!(koko.settings_page.worktrees.len(), 1);
    assert!(!koko.settings_page.worktrees_problem.is_empty());
    // Skills/plugins/computer notes likewise.
    koko.settings_page.skills = Some(json!({"skills": [{"name": "s1"}]}));
    event(
        &mut koko,
        &mut store,
        "settings.skills",
        json!({"skills": "x"}),
    );
    assert!(koko.settings_page.skills.is_some());
    assert!(!koko.settings_page.skills_problem.is_empty());
    koko.settings_page.plugins = Some(json!({"plugins": [{"key": "k1"}]}));
    event(&mut koko, &mut store, "settings.plugins", json!({}));
    assert!(koko.settings_page.plugins.is_some());
    assert!(!koko.settings_page.plugins_problem.is_empty());
    event(
        &mut koko,
        &mut store,
        "settings.computer.notes",
        json!({"notes": [{"id": "n1", "app": "Mail"}]}),
    );
    assert_eq!(koko.settings_page.computer_notes.len(), 1);
    event(
        &mut koko,
        &mut store,
        "settings.computer.notes",
        json!({"notes": "x"}),
    );
    assert_eq!(koko.settings_page.computer_notes.len(), 1);
    assert!(!koko.settings_page.computer_notes_problem.is_empty());
}

#[test]
fn malformed_machine_answers_keep_cache_and_code() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    // Network status naming no members keeps the cache
    // and the machine code, under the problem.
    event(
        &mut koko,
        &mut store,
        "settings.network.status",
        json!({"members": [{"machine_id": "m1"}]}),
    );
    assert!(koko.settings_page.network_status.is_some());
    koko.settings_page.machine_code = "654321".to_string();
    event(&mut koko, &mut store, "settings.network.status", json!({}));
    assert_eq!(
        koko.settings_page.network_status.as_ref().unwrap()["members"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(koko.settings_page.machine_code, "654321");
    assert!(!koko.settings_page.machines_problem.is_empty());
    // A blank machine code wipes nothing.
    event(
        &mut koko,
        &mut store,
        "settings.network.code",
        json!({"code": " "}),
    );
    assert_eq!(koko.settings_page.machine_code, "654321");
    assert!(!koko.settings_page.machine_code_problem.is_empty());
    // Doctor naming no checks is not a clean bill of
    // health: last results stay, busy settles.
    event(
        &mut koko,
        &mut store,
        "settings.network.doctor",
        json!({"checks": [{"id": "c1", "title": "Tailscale"}]}),
    );
    assert_eq!(koko.settings_page.doctor_results.len(), 1);
    koko.settings_page.doctor_busy = true;
    event(&mut koko, &mut store, "settings.network.doctor", json!({}));
    assert!(!koko.settings_page.doctor_busy);
    assert_eq!(koko.settings_page.doctor_results.len(), 1);
    assert!(!koko.settings_page.doctor_problem.is_empty());
}

#[test]
fn malformed_panel_answers_settle_with_error() {
    let mut koko = Koko::default();
    let surface = |tag: &str, result: serde_json::Value| LinkEvent::Surface {
        tag: tag.to_string(),
        result,
    };
    // Fetch answers unreadable: loading settles, error
    // shows, cache stays.
    koko.settings_panel.loading = true;
    koko.fold_settings(&surface("usage.limits", json!({"providers": "x"})));
    assert!(!koko.settings_panel.loading);
    assert!(koko.settings_panel.error.contains("could not read"));
    assert!(koko.settings_panel.limits.is_none());
    koko.fold_settings(&surface(
        "usage.limits",
        json!({"providers": [{"provider": "pi"}]}),
    ));
    assert_eq!(
        koko.settings_panel
            .limits
            .as_ref()
            .map(|l| l.providers.len()),
        Some(1)
    );
    koko.settings_panel.loading = true;
    koko.fold_settings(&surface("settings.panel.summary", json!({"rows": "x"})));
    assert!(!koko.settings_panel.loading);
    assert!(!koko.settings_panel.error.is_empty());
    koko.settings_panel.loading = true;
    koko.fold_settings(&surface(
        "settings.panel.accounts",
        json!({"accounts": "x"}),
    ));
    assert!(!koko.settings_panel.loading);
    assert!(!koko.settings_panel.error.is_empty());
    // The changed push is no fetch: unreadable drops
    // without settling loading or painting an error.
    koko.settings_panel.loading = true;
    koko.settings_panel.error.clear();
    koko.fold_settings(&surface("usage.limits.changed", json!({"providers": "x"})));
    assert!(koko.settings_panel.loading);
    assert!(koko.settings_panel.error.is_empty());
    assert_eq!(
        koko.settings_panel
            .limits
            .as_ref()
            .map(|l| l.providers.len()),
        Some(1)
    );
}
