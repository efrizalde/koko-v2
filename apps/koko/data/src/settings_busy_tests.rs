//! Settings busy-action double-press and offline wedge.
//! The daemon-update, doctor, harness-update,
//! integrations-change, and storage rows all disable
//! while their call is in flight, but the data arms
//! never checked the busy state they set: a second
//! dispatch before the re-render sent a twin check,
//! update run, agent update, enable/disable, or
//! compaction, and an offline press set the busy flag
//! before the dropped send, wedging the row until a
//! reconnect cycle cleared it. Reopening a tab could
//! also supersede a running update/reclaim: the
//! status/sizes fetch cleared the busy slot or phase
//! under it. Guards now hold only while their own
//! call is in flight (a run may still supersede a
//! check, a reclaim a sizes read, a different
//! agent/row its own), an offline press holds no
//! guard, and the tab fetches skip the slot a busy
//! call owns.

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

fn staged_count(store: &Store, needle: &str) -> usize {
    store
        .staged_sockets()
        .iter()
        .filter_map(|(_, op)| match op {
            SocketOp::Text(frame) => Some(frame),
            _ => None,
        })
        .filter(|frame| frame.contains(needle))
        .count()
}

fn press(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    koko.settings_answer(store, source, args).unwrap();
}

#[test]
fn daemon_update_check_and_run_send_once_until_they_settle() {
    let mut koko = live_koko();
    let mut store = Store::default();
    press(&mut koko, &mut store, "daemonUpdateCheck", &[]);
    press(&mut koko, &mut store, "daemonUpdateCheck", &[]);
    assert_eq!(
        staged_count(&store, "daemon_update.check"),
        1,
        "second check sends no twin check"
    );
    // A run may supersede the check, but never itself.
    press(&mut koko, &mut store, "daemonUpdateRun", &[]);
    press(&mut koko, &mut store, "daemonUpdateRun", &[]);
    press(&mut koko, &mut store, "daemonUpdateCheck", &[]);
    assert_eq!(
        staged_count(&store, "daemon_update.run"),
        1,
        "second run starts no twin update"
    );
    assert_eq!(staged_count(&store, "daemon_update.check"), 1);
    assert!(koko.settings_page.daemon_update_running);
    // Its answer settles both guards (and re-asks status).
    koko.settings_surface_event(&mut store, "settings.daemon_update.run#2", &json!({}));
    assert!(!koko.settings_page.daemon_update_busy);
    assert!(!koko.settings_page.daemon_update_running);
    press(&mut koko, &mut store, "daemonUpdateCheck", &[]);
    assert_eq!(staged_count(&store, "daemon_update.check"), 2);
    // Its failure re-enables the row for a retry.
    koko.settings_surface_failed(&mut store, "settings.daemon_update.check#4", "boom");
    assert!(!koko.settings_page.daemon_update_busy);
    press(&mut koko, &mut store, "daemonUpdateRun", &[]);
    assert_eq!(staged_count(&store, "daemon_update.run"), 2);
}

#[test]
fn doctor_and_harness_send_once_until_they_settle() {
    let mut koko = live_koko();
    let mut store = Store::default();
    press(&mut koko, &mut store, "machineDoctor", &[]);
    press(&mut koko, &mut store, "machineDoctor", &[]);
    assert_eq!(
        staged_count(&store, "network.doctor"),
        1,
        "second press sends no twin check"
    );
    koko.settings_surface_failed(&mut store, "settings.network.doctor#1", "boom");
    assert!(!koko.settings_page.doctor_busy);
    press(&mut koko, &mut store, "machineDoctor", &[]);
    assert_eq!(staged_count(&store, "network.doctor"), 2);

    press(
        &mut koko,
        &mut store,
        "harnessUpdate",
        &[Value::str("codex")],
    );
    press(
        &mut koko,
        &mut store,
        "harnessUpdate",
        &[Value::str("codex")],
    );
    assert_eq!(
        staged_count(&store, "harness_updates.run"),
        1,
        "second press starts no twin agent update"
    );
    assert_eq!(koko.settings_page.harness_busy, ["codex"]);
    // A different agent still runs.
    press(
        &mut koko,
        &mut store,
        "harnessUpdate",
        &[Value::str("claude-code")],
    );
    assert_eq!(staged_count(&store, "harness_updates.run"), 2);
    assert_eq!(koko.settings_page.harness_busy, ["codex", "claude-code"]);
}

#[test]
fn integrations_change_sends_once_until_it_settles() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.integrations = vec![
        json!({"id": "gh", "enabled": true}),
        json!({"id": "linear", "enabled": false}),
    ];
    press(
        &mut koko,
        &mut store,
        "integrationsChange",
        &[Value::str("gh")],
    );
    press(
        &mut koko,
        &mut store,
        "integrationsChange",
        &[Value::str("gh")],
    );
    assert_eq!(
        staged_count(&store, "integrations.change"),
        1,
        "second press re-sends no disable"
    );
    // A different row still goes through.
    press(
        &mut koko,
        &mut store,
        "integrationsChange",
        &[Value::str("linear")],
    );
    assert_eq!(staged_count(&store, "integrations.change"), 2);
    assert_eq!(koko.settings_page.integrations_busy, "linear");
}

#[test]
fn storage_refresh_and_reclaim_send_once_until_they_settle() {
    let mut koko = live_koko();
    let mut store = Store::default();
    press(&mut koko, &mut store, "storageRefresh", &[]);
    press(&mut koko, &mut store, "storageRefresh", &[]);
    assert_eq!(
        staged_count(&store, "storage.stats"),
        1,
        "second refresh sends no twin read"
    );
    // A reclaim may supersede the sizes read, but
    // neither itself nor a refresh over it.
    press(&mut koko, &mut store, "storageReclaim", &[]);
    press(&mut koko, &mut store, "storageReclaim", &[]);
    press(&mut koko, &mut store, "storageRefresh", &[]);
    assert_eq!(
        staged_count(&store, "storage.reclaim"),
        1,
        "second press starts no twin compaction"
    );
    assert_eq!(staged_count(&store, "storage.stats"), 1);
    assert_eq!(
        koko.settings_page.storage_phase,
        settings_ui::StoragePhase::Reclaiming
    );
    // Reopening the Storage tab mid-reclaim asks
    // nothing and keeps the phase.
    koko.settings_page.tab = SettingsTab::Storage;
    koko.settings_fetch_tab(&mut store);
    assert_eq!(staged_count(&store, "storage.stats"), 1);
    assert_eq!(
        koko.settings_page.storage_phase,
        settings_ui::StoragePhase::Reclaiming
    );
    // Its answer settles Done and re-asks the sizes.
    koko.settings_surface_event(
        &mut store,
        "settings.storage.reclaim#2",
        &json!({"freed_bytes": 42}),
    );
    assert_eq!(
        koko.settings_page.storage_phase,
        settings_ui::StoragePhase::Done
    );
    assert_eq!(staged_count(&store, "storage.stats"), 2);
    // While images move, reclaim stays refused.
    koko.settings_page.storage_phase = settings_ui::StoragePhase::Moving;
    press(&mut koko, &mut store, "storageReclaim", &[]);
    assert_eq!(staged_count(&store, "storage.reclaim"), 1);
}

#[test]
fn tab_fetch_skips_daemon_status_while_update_busy() {
    let mut koko = live_koko();
    let mut store = Store::default();
    press(&mut koko, &mut store, "daemonUpdateRun", &[]);
    // Reopening Agents/About must not supersede the
    // run's answer or clear its busy slot.
    for tab in [SettingsTab::Agents, SettingsTab::About] {
        koko.settings_page.tab = tab;
        koko.settings_fetch_tab(&mut store);
    }
    assert_eq!(staged_count(&store, "daemon_update.status"), 0);
    assert!(koko.settings_page.daemon_update_busy);
    assert!(koko.settings_page.daemon_update_running);
    // Idle, the fetch asks as before.
    koko.settings_page.daemon_update_busy = false;
    koko.settings_page.daemon_update_running = false;
    koko.settings_fetch_tab(&mut store);
    assert_eq!(staged_count(&store, "daemon_update.status"), 1);
}

#[test]
fn offline_settings_presses_hold_no_busy_guard() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.integrations = vec![json!({"id": "gh", "enabled": true})];
    press(&mut koko, &mut store, "daemonUpdateCheck", &[]);
    assert!(
        !koko.settings_page.daemon_update_busy,
        "a dropped check must not wedge the row"
    );
    press(&mut koko, &mut store, "daemonUpdateRun", &[]);
    assert!(!koko.settings_page.daemon_update_busy);
    assert!(!koko.settings_page.daemon_update_running);
    press(&mut koko, &mut store, "machineDoctor", &[]);
    assert!(!koko.settings_page.doctor_busy);
    press(
        &mut koko,
        &mut store,
        "harnessUpdate",
        &[Value::str("codex")],
    );
    assert!(koko.settings_page.harness_busy.is_empty());
    press(
        &mut koko,
        &mut store,
        "integrationsChange",
        &[Value::str("gh")],
    );
    assert!(koko.settings_page.integrations_busy.is_empty());
    press(&mut koko, &mut store, "storageRefresh", &[]);
    assert_eq!(
        koko.settings_page.storage_phase,
        settings_ui::StoragePhase::Idle,
        "a dropped refresh must not wedge the section"
    );
    press(&mut koko, &mut store, "storageReclaim", &[]);
    assert_eq!(
        koko.settings_page.storage_phase,
        settings_ui::StoragePhase::Idle
    );
    assert!(store.staged_sockets().is_empty());
}
