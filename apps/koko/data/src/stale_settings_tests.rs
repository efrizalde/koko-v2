//! Stale settings/picker answers: the single-slot reads
//! outside the shell (integrations and worktrees for the
//! picked project/agent, pairing and machine codes, the
//! network doctor, the daemon-update and storage slots,
//! per-agent harness runs, and the add-project picker's
//! browse/scan) tag each ask with a generation, like the
//! shell surfaces. An answer to a superseded ask must
//! drop instead of painting the old project/folder/code
//! over the current slot or settling the newer ask's
//! busy/loading state.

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
fn stale_integrations_and_worktrees_answers_drop() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.tab = SettingsTab::Integrations;
    settings(
        &mut koko,
        &mut store,
        "integrationsProject",
        &[Value::str("p1")],
    );
    settings(
        &mut koko,
        &mut store,
        "integrationsProject",
        &[Value::str("p2")],
    );
    // The first project's failure and rows land nowhere.
    koko.settings_surface_failed(&mut store, "settings.integrations#1", "boom");
    assert!(!koko.settings_page.integrations_loaded);
    assert!(koko.settings_page.integrations_problem.is_empty());
    koko.settings_surface_event(
        &mut store,
        "settings.integrations#1",
        &json!({"integrations": [{"id": "old", "enabled": true}]}),
    );
    assert!(koko.settings_page.integrations.is_empty());
    assert!(!koko.settings_page.integrations_loaded);
    koko.settings_surface_event(
        &mut store,
        "settings.integrations#2",
        &json!({"integrations": [{"id": "gh", "enabled": false}]}),
    );
    assert_eq!(koko.settings_page.integrations.len(), 1);
    assert!(koko.settings_page.integrations_loaded);
    // A change for p2, then a switch to p3: the change's
    // answer must not clear busy or refetch over p3's ask.
    settings(
        &mut koko,
        &mut store,
        "integrationsChange",
        &[Value::str("gh")],
    );
    assert_eq!(koko.settings_page.integrations_busy, "gh");
    settings(
        &mut koko,
        &mut store,
        "integrationsProject",
        &[Value::str("p3")],
    );
    koko.settings_surface_event(&mut store, "settings.integrations.changed#3", &json!({}));
    assert_eq!(koko.settings_page.integrations_busy, "gh");
    koko.settings_surface_event(
        &mut store,
        "settings.integrations#4",
        &json!({"integrations": [{"id": "linear", "enabled": true}]}),
    );
    assert_eq!(
        koko.settings_page.integrations[0]
            .get("id")
            .and_then(serde_json::Value::as_str),
        Some("linear")
    );

    koko.settings_page.tab = SettingsTab::Projects;
    settings(&mut koko, &mut store, "projectsSelect", &[Value::str("p1")]);
    settings(&mut koko, &mut store, "projectsSelect", &[Value::str("p2")]);
    koko.settings_surface_failed(&mut store, "settings.worktrees#1", "boom");
    assert!(!koko.settings_page.worktrees_loaded);
    assert!(koko.settings_page.worktrees_problem.is_empty());
    koko.settings_surface_event(
        &mut store,
        "settings.worktrees#1",
        &json!({"worktrees": [{"path": "/wt/old"}]}),
    );
    assert!(koko.settings_page.worktrees.is_empty());
    koko.settings_surface_event(
        &mut store,
        "settings.worktrees#2",
        &json!({"worktrees": [{"path": "/wt/new"}]}),
    );
    assert_eq!(koko.settings_page.worktrees.len(), 1);
    assert!(koko.settings_page.worktrees_loaded);
}

#[test]
fn stale_codes_doctor_and_harness_answers_drop() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // Pairing: a re-asked code supersedes the first ask,
    // whose late answer would hand out the older code.
    // (A second press while creating sends nothing, so
    // the first ask settles before the re-ask.)
    settings(&mut koko, &mut store, "pairingCreate", &[]);
    koko.settings_surface_event(
        &mut store,
        "settings.pairing.create#1",
        &json!({"code": "OLD", "expires_at": "t1", "endpoints": ["a"]}),
    );
    assert_eq!(koko.settings_page.pairing.code, "OLD");
    settings(&mut koko, &mut store, "pairingCreate", &[]);
    koko.settings_surface_event(
        &mut store,
        "settings.pairing.create#1",
        &json!({"code": "STALE", "expires_at": "t1", "endpoints": ["a"]}),
    );
    assert_eq!(koko.settings_page.pairing.code, "OLD");
    assert!(koko.settings_page.pairing.creating);
    koko.settings_surface_failed(&mut store, "settings.pairing.create#1", "boom");
    assert!(koko.settings_page.pairing.problem.is_empty());
    koko.settings_surface_event(
        &mut store,
        "settings.pairing.create#2",
        &json!({"code": "NEW", "expires_at": "t2", "endpoints": ["b"]}),
    );
    assert_eq!(koko.settings_page.pairing.code, "NEW");
    assert!(!koko.settings_page.pairing.creating);

    settings(&mut koko, &mut store, "machineShowCode", &[]);
    settings(&mut koko, &mut store, "machineShowCode", &[]);
    koko.settings_surface_event(
        &mut store,
        "settings.network.code#1",
        &json!({"code": "OLD", "endpoints": []}),
    );
    assert!(koko.settings_page.machine_code.is_empty());
    koko.settings_surface_event(
        &mut store,
        "settings.network.code#2",
        &json!({"code": "NEW", "endpoints": []}),
    );
    assert_eq!(koko.settings_page.machine_code, "NEW");

    // A second doctor press while busy sends no twin
    // check; after its failure settles, a re-run drops
    // the first run's late answer.
    settings(&mut koko, &mut store, "machineDoctor", &[]);
    settings(&mut koko, &mut store, "machineDoctor", &[]);
    koko.settings_surface_failed(&mut store, "settings.network.doctor#1", "boom");
    assert!(!koko.settings_page.doctor_busy);
    settings(&mut koko, &mut store, "machineDoctor", &[]);
    assert!(koko.settings_page.doctor_busy);
    koko.settings_surface_event(
        &mut store,
        "settings.network.doctor#1",
        &json!({"checks": [{"id": "old"}]}),
    );
    assert!(koko.settings_page.doctor_busy);
    assert!(koko.settings_page.doctor_results.is_empty());
    koko.settings_surface_event(
        &mut store,
        "settings.network.doctor#2",
        &json!({"checks": [{"id": "ts"}]}),
    );
    assert!(!koko.settings_page.doctor_busy);
    assert_eq!(koko.settings_page.doctor_results.len(), 1);

    // Harness runs are per agent: one agent's failure
    // settles only its own busy row. A second press for
    // a busy agent sends no twin run (the row disables
    // while busy); after its failure settles, a re-run
    // drops the first run's late answer.
    settings(
        &mut koko,
        &mut store,
        "harnessUpdate",
        &[Value::str("codex")],
    );
    settings(
        &mut koko,
        &mut store,
        "harnessUpdate",
        &[Value::str("claude-code")],
    );
    settings(
        &mut koko,
        &mut store,
        "harnessUpdate",
        &[Value::str("codex")],
    );
    assert_eq!(koko.settings_page.harness_busy, ["codex", "claude-code"]);
    koko.settings_surface_failed(&mut store, "settings.harness_run:codex#1", "boom");
    assert_eq!(koko.settings_page.harness_busy, ["claude-code"]);
    settings(
        &mut koko,
        &mut store,
        "harnessUpdate",
        &[Value::str("codex")],
    );
    assert_eq!(koko.settings_page.harness_busy, ["claude-code", "codex"]);
    koko.settings_surface_failed(&mut store, "settings.harness_run:claude-code#1", "boom");
    assert_eq!(koko.settings_page.harness_busy, ["codex"]);
    koko.settings_surface_event(
        &mut store,
        "settings.harness_run:codex#1",
        &json!({"kind": "codex"}),
    );
    assert_eq!(
        koko.settings_page.harness_busy,
        ["codex"],
        "the first run's late answer settles nothing"
    );
    koko.settings_surface_event(
        &mut store,
        "settings.harness_run:codex#2",
        &json!({"kind": "codex"}),
    );
    assert!(koko.settings_page.harness_busy.is_empty());
}

#[test]
fn stale_daemon_update_and_storage_answers_drop() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // Check, then run: the check's late failure must not
    // settle the run's busy slot or paint its problem.
    settings(&mut koko, &mut store, "daemonUpdateCheck", &[]);
    settings(&mut koko, &mut store, "daemonUpdateRun", &[]);
    koko.settings_surface_failed(&mut store, "settings.daemon_update.check#1", "boom");
    assert!(koko.settings_page.daemon_update_busy);
    assert!(koko.settings_page.daemon_update_problem.is_empty());
    koko.settings_surface_event(&mut store, "settings.daemon_update.run#2", &json!({}));
    // The run fold re-asks status under the next generation.
    koko.settings_surface_event(
        &mut store,
        "settings.daemon_update.status#3",
        &json!({"current": "1.0", "available": "1.1"}),
    );
    assert!(!koko.settings_page.daemon_update_busy);
    assert_eq!(
        koko.settings_page
            .daemon_update
            .as_ref()
            .and_then(|status| status.available.as_deref()),
        Some("1.1")
    );

    // Refresh, then reclaim: the refresh's late failure
    // must not fail the reclaim's phase.
    settings(&mut koko, &mut store, "storageRefresh", &[]);
    settings(&mut koko, &mut store, "storageReclaim", &[]);
    koko.settings_surface_failed(&mut store, "settings.storage.stats#1", "boom");
    assert_eq!(
        koko.settings_page.storage_phase,
        settings_ui::StoragePhase::Reclaiming
    );
    koko.settings_surface_event(
        &mut store,
        "settings.storage.reclaim#2",
        &json!({"freed_bytes": 42}),
    );
    assert_eq!(
        koko.settings_page.storage_phase,
        settings_ui::StoragePhase::Done
    );
    assert_eq!(koko.settings_page.freed_bytes, 42);
}

#[test]
fn stale_picker_browse_and_scan_answers_drop() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.browse_folder(&mut store, "/a");
    koko.browse_folder(&mut store, "/b");
    // The folder since left must not repaint the picker
    // (its path is the add target) or settle loading.
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.browse#1",
        &json!({"path": "/a", "directories": [{"name": "x", "path": "/a/x"}]}),
    );
    assert!(koko.onboarding.add_project.path.is_empty());
    assert!(koko.onboarding.add_project.loading);
    koko.onboarding_surface_failed("onboarding.browse#1", "boom");
    assert!(koko.onboarding.add_project.loading);
    assert!(koko.onboarding.add_project.problem.is_empty());
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.browse#2",
        &json!({"path": "/b", "directories": [{"name": "y", "path": "/b/y"}]}),
    );
    assert_eq!(koko.onboarding.add_project.path, "/b");
    assert!(!koko.onboarding.add_project.loading);

    // Scan one folder, back out, scan another: the first
    // scan's members must not arm under the second.
    koko.onboarding.add_project.group = true;
    koko.onboarding.add_project.purpose = crate::onboarding_ui::AddProjectPurpose::Shell;
    koko.onboarding.add_project.path = "/a".to_string();
    koko.add_project_add(&mut store);
    assert!(koko.onboarding.add_project.scan_loading);
    koko.onboarding_answer(&mut store, "addProjectBack", &[])
        .unwrap();
    koko.onboarding.add_project.path = "/b".to_string();
    koko.add_project_add(&mut store);
    assert!(koko.onboarding.add_project.scan_loading);
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.scan_repos#1",
        &json!({"path": "/a", "name": "a", "is_git": false, "candidates": [{"path": "/a/x", "name": "x"}], "rejected": []}),
    );
    assert!(koko.onboarding.add_project.scan.is_none());
    assert!(koko.onboarding.add_project.scan_loading);
    koko.onboarding_surface_failed("onboarding.scan_repos#1", "boom");
    assert!(koko.onboarding.add_project.scan_loading);
    assert!(koko.onboarding.add_project.problem.is_empty());
    // Backing out invalidated generation 1, so the second
    // scan asks as generation 3.
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.scan_repos#3",
        &json!({"path": "/b", "name": "b", "is_git": false, "candidates": [{"path": "/b/y", "name": "y"}], "rejected": []}),
    );
    let scan = koko.onboarding.add_project.scan.as_ref().unwrap();
    assert_eq!(scan.path, "/b");
    assert!(!koko.onboarding.add_project.scan_loading);

    // Closing the picker invalidates a browse in flight.
    koko.browse_folder(&mut store, "/c");
    koko.onboarding_answer(&mut store, "addProjectClose", &[])
        .unwrap();
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.browse#3",
        &json!({"path": "/c", "directories": []}),
    );
    assert_eq!(koko.onboarding.add_project.path, "/b");
}
