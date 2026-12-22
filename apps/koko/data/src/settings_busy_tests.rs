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
//! call owns. The update-all accessory, revoke-all,
//! add-by-code join, and integrations login had no
//! busy slot at all: a second dispatch sent a twin
//! run-all, revoke-all, join, or login, and the last
//! three shared a fold tag with other rows, so a
//! neighbour's answer could supersede theirs. Each
//! now holds its own guard on its own tag, settled
//! by its answer, failure, or disconnect; a
//! different row still goes through and its settle
//! re-enables nothing of theirs. The host-reported
//! rows (notification access, app update, terminal
//! command) set a busy flag the host report clears,
//! but their arms never checked it either, and the
//! app-update row never disabled; a second dispatch
//! re-fired the host action. The Mixed "use on all
//! machines" pick likewise sent a twin share, and
//! an offline pick wedged its waiting line. Shares
//! of different fields then still superseded each
//! other: the earlier failure dropped silently and
//! the winner's settle cleared every waiting line
//! (and a newer write's share base) wholesale; each
//! share now settles only its own call's fields, a
//! late answer after disconnect settles nothing,
//! and an offline settings retry/open holds no
//! loading flag over its dropped fetch. The share
//! fan-out itself consumed its base before the
//! offline check (and before the network view or a
//! newer write landed), so held fields never
//! re-shared after reconnect; the base now settles
//! only on a sent share, an empty diff, or a loaded
//! single-machine view, and the reconnect and
//! network-view folds retry it. The computer-note
//! save/delete/undo likewise spent their editor,
//! toast, and one undo over dropped offline sends.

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

#[test]
fn harness_update_all_sends_once_until_it_settles() {
    let mut koko = live_koko();
    let mut store = Store::default();
    press(&mut koko, &mut store, "harnessUpdateAll", &[]);
    press(&mut koko, &mut store, "harnessUpdateAll", &[]);
    assert_eq!(
        staged_count(&store, "harness_updates.run_all"),
        1,
        "second press starts no twin run-all"
    );
    assert!(koko.settings_page.harness_update_all_busy);
    // A single agent's update is a different row.
    press(
        &mut koko,
        &mut store,
        "harnessUpdate",
        &[Value::str("codex")],
    );
    assert_eq!(staged_count(&store, "\"harness_updates.run\""), 1);
    // The run-all answer settles only its own guard,
    // even naming the agent still updating singly.
    koko.settings_surface_event(
        &mut store,
        "settings.harness_run_all#1",
        &json!({"kind": "codex"}),
    );
    assert!(!koko.settings_page.harness_update_all_busy);
    assert_eq!(koko.settings_page.harness_busy, ["codex"]);
    press(&mut koko, &mut store, "harnessUpdateAll", &[]);
    assert_eq!(staged_count(&store, "harness_updates.run_all"), 2);
    // Its failure re-enables the accessory for a retry.
    koko.settings_surface_failed(&mut store, "settings.harness_run_all#2", "boom");
    assert!(!koko.settings_page.harness_update_all_busy);
    press(&mut koko, &mut store, "harnessUpdateAll", &[]);
    assert_eq!(staged_count(&store, "harness_updates.run_all"), 3);
}

#[test]
fn token_revoke_all_sends_once_until_it_settles() {
    let mut koko = live_koko();
    let mut store = Store::default();
    press(&mut koko, &mut store, "tokenRevokeAll", &[]);
    press(&mut koko, &mut store, "tokenRevokeAll", &[]);
    assert_eq!(
        staged_count(&store, "access.tokens.revoke_all"),
        1,
        "second press sends no twin revoke-all"
    );
    assert!(koko.settings_page.tokens_revoke_all_busy);
    // A single revoke is a different row, and its
    // answer must not settle the revoke-all guard.
    press(&mut koko, &mut store, "tokenRevoke", &[Value::str("tok-1")]);
    assert_eq!(staged_count(&store, "\"access.tokens.revoke\""), 1);
    koko.settings_surface_event(&mut store, "settings.tokens.changed#1", &json!({}));
    assert!(
        koko.settings_page.tokens_revoke_all_busy,
        "a single revoke settling re-enables nothing"
    );
    // Its own answer settles and re-asks the list.
    koko.settings_surface_event(&mut store, "settings.tokens.revoke_all#1", &json!({}));
    assert!(!koko.settings_page.tokens_revoke_all_busy);
    press(&mut koko, &mut store, "tokenRevokeAll", &[]);
    assert_eq!(staged_count(&store, "access.tokens.revoke_all"), 2);
    koko.settings_surface_failed(&mut store, "settings.tokens.revoke_all#2", "boom");
    assert!(!koko.settings_page.tokens_revoke_all_busy);
    press(&mut koko, &mut store, "tokenRevokeAll", &[]);
    assert_eq!(staged_count(&store, "access.tokens.revoke_all"), 3);
}

#[test]
fn machine_join_sends_once_until_it_settles() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.join_code = "pair-123".to_string();
    koko.settings_page.join_address = "box.local".to_string();
    press(&mut koko, &mut store, "machineJoin", &[]);
    press(&mut koko, &mut store, "machineJoin", &[]);
    assert_eq!(
        staged_count(&store, "network.join"),
        1,
        "second press sends no twin join"
    );
    assert!(koko.settings_page.machine_join_busy);
    // A status answer landing mid-join paints the
    // machines but must not re-enable Add.
    koko.settings_surface_event(
        &mut store,
        "settings.network.status",
        &json!({"members": []}),
    );
    assert!(koko.settings_page.machine_join_busy);
    // Even an unreadable join answer settles its guard.
    koko.settings_surface_event(&mut store, "settings.network.join#1", &json!({}));
    assert!(!koko.settings_page.machine_join_busy);
    assert!(!koko.settings_page.machines_problem.is_empty());
    press(&mut koko, &mut store, "machineJoin", &[]);
    assert_eq!(staged_count(&store, "network.join"), 2);
    koko.settings_surface_failed(&mut store, "settings.network.join#2", "boom");
    assert!(!koko.settings_page.machine_join_busy);
    assert_eq!(koko.settings_page.machines_problem, "boom");
    press(&mut koko, &mut store, "machineJoin", &[]);
    assert_eq!(staged_count(&store, "network.join"), 3);
}

#[test]
fn integrations_login_sends_once_per_row_until_it_settles() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.integrations = vec![
        json!({"id": "gh", "enabled": true}),
        json!({"id": "linear", "enabled": false}),
    ];
    press(
        &mut koko,
        &mut store,
        "integrationsLogin",
        &[Value::str("gh")],
    );
    press(
        &mut koko,
        &mut store,
        "integrationsLogin",
        &[Value::str("gh")],
    );
    assert_eq!(
        staged_count(&store, "integrations.login"),
        1,
        "second press starts no twin login"
    );
    assert_eq!(koko.settings_page.integrations_login_busy, ["gh"]);
    // A different row's login still goes through.
    press(
        &mut koko,
        &mut store,
        "integrationsLogin",
        &[Value::str("linear")],
    );
    assert_eq!(staged_count(&store, "integrations.login"), 2);
    assert_eq!(koko.settings_page.integrations_login_busy, ["gh", "linear"]);
    // A change on the same row is its own call; the
    // login answer settles neither it nor linear.
    press(
        &mut koko,
        &mut store,
        "integrationsChange",
        &[Value::str("gh")],
    );
    assert_eq!(staged_count(&store, "integrations.change"), 1);
    koko.settings_surface_event(&mut store, "settings.integrations.login:gh#1", &json!({}));
    assert_eq!(koko.settings_page.integrations_login_busy, ["linear"]);
    assert_eq!(koko.settings_page.integrations_busy, "gh");
    // Linear's failure settles only linear.
    koko.settings_surface_failed(&mut store, "settings.integrations.login:linear#1", "boom");
    assert!(koko.settings_page.integrations_login_busy.is_empty());
    assert_eq!(koko.settings_page.integrations_busy, "gh");
    assert_eq!(koko.settings_page.integrations_problem, "boom");
    press(
        &mut koko,
        &mut store,
        "integrationsLogin",
        &[Value::str("gh")],
    );
    assert_eq!(staged_count(&store, "integrations.login"), 3);
}

#[test]
fn offline_unguarded_presses_hold_no_busy_guard() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.join_code = "pair-123".to_string();
    koko.settings_page.join_address = "box.local".to_string();
    press(&mut koko, &mut store, "harnessUpdateAll", &[]);
    assert!(
        !koko.settings_page.harness_update_all_busy,
        "a dropped run-all must not wedge the accessory"
    );
    press(&mut koko, &mut store, "tokenRevokeAll", &[]);
    assert!(!koko.settings_page.tokens_revoke_all_busy);
    press(&mut koko, &mut store, "machineJoin", &[]);
    assert!(!koko.settings_page.machine_join_busy);
    press(
        &mut koko,
        &mut store,
        "integrationsLogin",
        &[Value::str("gh")],
    );
    assert!(koko.settings_page.integrations_login_busy.is_empty());
    assert!(store.staged_sockets().is_empty());
}

#[test]
fn host_reported_rows_hold_busy_until_the_host_reports() {
    let mut koko = live_koko();
    let mut store = Store::default();
    press(&mut koko, &mut store, "notificationAccess", &[]);
    assert!(koko.settings_page.notification_busy);
    assert_eq!(koko.settings_page.toasts.len(), 1);
    // Dismissed mid-flight, a second dispatch must not
    // re-fire the host action or resurrect the toast.
    press(
        &mut koko,
        &mut store,
        "settingsToastDismiss",
        &[Value::str("notification-test")],
    );
    press(&mut koko, &mut store, "notificationAccess", &[]);
    assert!(koko.settings_page.notification_busy);
    assert!(koko.settings_page.toasts.is_empty());
    // The host report settles the guard; a fresh press
    // goes through again.
    press(
        &mut koko,
        &mut store,
        "settingsNotificationStatus",
        &[Value::str("granted")],
    );
    assert!(!koko.settings_page.notification_busy);
    press(&mut koko, &mut store, "notificationAccess", &[]);
    assert!(koko.settings_page.notification_busy);
    assert_eq!(koko.settings_page.toasts.len(), 1);
    // Check and run share one busy slot: neither
    // re-fires while the other is in flight.
    press(&mut koko, &mut store, "appUpdateCheck", &[]);
    press(&mut koko, &mut store, "appUpdateRun", &[]);
    press(&mut koko, &mut store, "appUpdateCheck", &[]);
    assert!(koko.settings_page.app_update_busy);
    press(
        &mut koko,
        &mut store,
        "settingsAppUpdate",
        &[Value::str("up to date")],
    );
    assert!(!koko.settings_page.app_update_busy);
    press(&mut koko, &mut store, "appUpdateRun", &[]);
    assert!(koko.settings_page.app_update_busy);
    // Install, uninstall, and remove-other likewise.
    press(&mut koko, &mut store, "cliInstall", &[]);
    press(&mut koko, &mut store, "cliUninstall", &[]);
    press(&mut koko, &mut store, "cliRemoveOther", &[]);
    assert!(koko.settings_page.cli_busy);
    press(
        &mut koko,
        &mut store,
        "settingsCli",
        &[Value::str("installed")],
    );
    assert!(!koko.settings_page.cli_busy);
    press(&mut koko, &mut store, "cliUninstall", &[]);
    assert!(koko.settings_page.cli_busy);
}

fn mixed_field(path: &str) -> koko_core::settings_model::NetworkField {
    koko_core::settings_model::NetworkField {
        path: path.to_string(),
        values: vec![koko_core::settings_model::NetworkFieldValue {
            machine_id: "m1".to_string(),
            machine_name: "Box".to_string(),
            is_self: true,
            value: Some(json!(30)),
        }],
        pending_machines: Vec::new(),
    }
}

#[test]
fn mixed_use_share_sends_once_until_it_settles() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.network_fields = vec![
        mixed_field("background.session_idle_minutes"),
        mixed_field("background.max_parallel"),
    ];
    let pick = |koko: &mut Koko, store: &mut Store, path: &str| {
        press(
            koko,
            store,
            "settingsMixedUse",
            &[Value::str(path), Value::Number(0.0)],
        );
    };
    pick(&mut koko, &mut store, "background.session_idle_minutes");
    pick(&mut koko, &mut store, "background.session_idle_minutes");
    assert_eq!(
        staged_count(&store, "settings.share"),
        1,
        "second pick sends no twin share"
    );
    // A different field still goes through.
    pick(&mut koko, &mut store, "background.max_parallel");
    assert_eq!(staged_count(&store, "settings.share"), 2);
    // Each share answer settles only its own field's
    // waiting line; the neighbour's stays until its
    // own answer lands, then a fresh pick sends again.
    koko.settings_surface_event(&mut store, "settings.share#2", &json!({}));
    assert!(
        koko.settings_page
            .share_waiting
            .contains_key("background.session_idle_minutes"),
        "the first share is still in flight"
    );
    assert!(
        !koko
            .settings_page
            .share_waiting
            .contains_key("background.max_parallel")
    );
    koko.settings_surface_event(&mut store, "settings.share#1", &json!({}));
    assert!(koko.settings_page.share_waiting.is_empty());
    pick(&mut koko, &mut store, "background.session_idle_minutes");
    assert_eq!(staged_count(&store, "settings.share"), 3);
    // Its failure settles it too, with the toast.
    koko.settings_surface_failed(&mut store, "settings.share#3", "boom");
    assert!(koko.settings_page.share_waiting.is_empty());
    pick(&mut koko, &mut store, "background.session_idle_minutes");
    assert_eq!(staged_count(&store, "settings.share"), 4);
}

#[test]
fn offline_mixed_use_holds_no_waiting_line() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.network_fields = vec![mixed_field("background.session_idle_minutes")];
    press(
        &mut koko,
        &mut store,
        "settingsMixedUse",
        &[
            Value::str("background.session_idle_minutes"),
            Value::Number(0.0),
        ],
    );
    assert!(
        koko.settings_page.share_waiting.is_empty(),
        "a dropped share must not wedge its waiting line"
    );
    assert!(store.staged_sockets().is_empty());
}

fn pick_mixed(koko: &mut Koko, store: &mut Store, path: &str) {
    press(
        koko,
        store,
        "settingsMixedUse",
        &[Value::str(path), Value::Number(0.0)],
    );
}

#[test]
fn concurrent_share_failure_settles_only_its_own_field() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.network_fields = vec![
        mixed_field("background.session_idle_minutes"),
        mixed_field("background.max_parallel"),
    ];
    pick_mixed(&mut koko, &mut store, "background.session_idle_minutes");
    pick_mixed(&mut koko, &mut store, "background.max_parallel");
    // A newer write queued during the shares holds
    // this base for its own fan-out.
    koko.settings_page.share_base = Some(koko_protocol::settings::Settings::default());
    // The earlier share's failure must surface, not
    // drop as superseded by its neighbour.
    koko.settings_surface_failed(&mut store, "settings.share#1", "boom");
    assert_eq!(koko.settings_page.toasts.len(), 1);
    assert!(
        !koko
            .settings_page
            .share_waiting
            .contains_key("background.session_idle_minutes")
    );
    assert!(
        koko.settings_page
            .share_waiting
            .contains_key("background.max_parallel"),
        "the neighbour share is still in flight"
    );
    assert!(
        koko.settings_page.share_base.is_some(),
        "the newer write keeps its share base"
    );
    // A duplicate of the settled failure toasts no
    // second time and settles nothing of the
    // neighbour's.
    koko.settings_surface_failed(&mut store, "settings.share#1", "boom");
    assert_eq!(koko.settings_page.toasts.len(), 1);
    assert!(
        koko.settings_page
            .share_waiting
            .contains_key("background.max_parallel")
    );
    koko.settings_surface_event(&mut store, "settings.share#2", &json!({}));
    assert!(koko.settings_page.share_waiting.is_empty());
    assert!(koko.settings_page.share_in_flight.is_empty());
}

#[test]
fn share_answer_after_disconnect_settles_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.network_fields = vec![mixed_field("background.session_idle_minutes")];
    pick_mixed(&mut koko, &mut store, "background.session_idle_minutes");
    let dead = koko.settings_page.share_in_flight[0].0;
    koko.unwedge_in_flight();
    assert!(koko.settings_page.share_waiting.is_empty());
    assert!(koko.settings_page.share_in_flight.is_empty());
    // Re-picked after reconnect, the dead call's late
    // answers must not clear the new waiting line or
    // toast over it.
    pick_mixed(&mut koko, &mut store, "background.session_idle_minutes");
    assert_eq!(koko.settings_page.share_waiting.len(), 1);
    koko.settings_surface_failed(&mut store, &format!("settings.share#{dead}"), "boom");
    assert!(koko.settings_page.toasts.is_empty());
    assert_eq!(koko.settings_page.share_waiting.len(), 1);
    koko.settings_surface_event(&mut store, &format!("settings.share#{dead}"), &json!({}));
    assert_eq!(koko.settings_page.share_waiting.len(), 1);
    let live = koko.settings_page.share_in_flight[0].0;
    koko.settings_surface_event(&mut store, &format!("settings.share#{live}"), &json!({}));
    assert!(koko.settings_page.share_waiting.is_empty());
}

#[test]
fn offline_settings_retry_and_open_hold_no_loading() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.read_problem = "could not read".to_string();
    press(&mut koko, &mut store, "settingsRetry", &[]);
    assert_eq!(
        koko.settings_page.read_problem, "could not read",
        "an offline retry keeps its retry row"
    );
    assert!(!koko.settings_page.loading);
    koko.settings_open(&mut store, "general", "");
    assert!(
        !koko.settings_page.loading,
        "an offline open holds no loading over the dropped fetch"
    );
    assert!(store.staged_sockets().is_empty());
    // Live, both fetch for real.
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.read_problem = "could not read".to_string();
    press(&mut koko, &mut store, "settingsRetry", &[]);
    assert!(koko.settings_page.read_problem.is_empty());
    assert!(koko.settings_page.loading);
    assert_eq!(staged_count(&store, "settings.get"), 1);
}

fn pending_share(koko: &mut Koko) {
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        serde_json::from_value(json!({ "notifications": false })).expect("settings doc"),
    ));
    koko.settings_page.share_base = Some(koko_protocol::settings::Settings::default());
    koko.settings_page.network_machines = vec![
        ("m1".to_string(), "Box".to_string(), true, String::new()),
        ("m2".to_string(), "Laptop".to_string(), false, String::new()),
    ];
    koko.settings_page.network_loaded = true;
}

#[test]
fn offline_share_fanout_keeps_base_and_reshares_after_reconnect() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    pending_share(&mut koko);
    koko.share_changed_fields(&mut store);
    assert!(
        koko.settings_page.share_base.is_some(),
        "an offline fan-out must not consume the share base"
    );
    assert!(koko.settings_page.share_waiting.is_empty());
    assert!(store.staged_sockets().is_empty());
    // The disconnect unwedge keeps it too, and marks
    // the machine list stale for the retry.
    koko.unwedge_in_flight();
    assert!(koko.settings_page.share_base.is_some());
    assert!(!koko.settings_page.network_loaded);
    // Reconnect: the Live fold re-asks the network
    // view instead of trusting the stale list, and
    // the share waits for its answer.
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
    koko.fold(
        &mut store,
        vec![LinkEvent::Live {
            subscription_id: "s1".to_string(),
            head_seq: 5,
        }],
    );
    assert_eq!(staged_count(&store, "settings.network_view"), 1);
    assert_eq!(staged_count(&store, "settings.share"), 0);
    assert!(koko.settings_page.share_base.is_some());
    // The fresh view lands: the held fields share.
    koko.settings_surface_event(
        &mut store,
        "settings.network_view",
        &json!({
            "machines": [
                {"id": "m1", "name": "Box", "is_self": true, "state": "online"},
                {"id": "m2", "name": "Laptop", "is_self": false, "state": "online"}
            ],
            "fields": []
        }),
    );
    assert_eq!(staged_count(&store, "settings.share"), 1);
    assert!(
        koko.settings_page
            .share_waiting
            .contains_key("notifications"),
        "the held field fans out after reconnect"
    );
    assert!(koko.settings_page.share_base.is_none());
}

#[test]
fn share_fanout_waits_for_network_view_and_write_flight() {
    // The view has not landed: an empty machine list
    // is unknown, not single, so the base holds. A
    // loaded single-machine view settles it.
    let mut koko = live_koko();
    let mut store = Store::default();
    pending_share(&mut koko);
    koko.settings_page.network_machines.clear();
    koko.settings_page.network_loaded = false;
    koko.share_changed_fields(&mut store);
    assert!(koko.settings_page.share_base.is_some());
    assert_eq!(staged_count(&store, "settings.share"), 0);
    koko.settings_surface_event(
        &mut store,
        "settings.network_view",
        &json!({
            "machines": [
                {"id": "m1", "name": "Box", "is_self": true, "state": "online"}
            ],
            "fields": []
        }),
    );
    assert!(
        koko.settings_page.share_base.is_none(),
        "nobody to share with settles the base"
    );
    assert_eq!(staged_count(&store, "settings.share"), 0);

    // A newer write in flight: its fields are not in
    // the confirmed document yet, so an early retry
    // (a neighbour share's network-view refresh) must
    // not consume the base ahead of its landing.
    let mut koko = live_koko();
    let mut store = Store::default();
    pending_share(&mut koko);
    koko.settings_page
        .store
        .as_mut()
        .expect("settings store")
        .apply_patch("notifications", json!(true))
        .expect("patch queues");
    koko.share_changed_fields(&mut store);
    assert!(koko.settings_page.share_base.is_some());
    assert_eq!(staged_count(&store, "settings.share"), 0);
    koko.settings_surface_event(
        &mut store,
        "settings.update",
        &json!({ "notifications": false }),
    );
    assert_eq!(staged_count(&store, "settings.share"), 1);
    assert!(koko.settings_page.share_base.is_none());
}

#[test]
fn offline_computer_note_save_delete_undo_keep_state() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.computer_notes =
        vec![json!({"id": "n1", "app": "Mail", "text": "be brief"})];
    koko.settings_page.note_edit = "n1".to_string();
    koko.settings_page.note_text = "draft".to_string();
    press(
        &mut koko,
        &mut store,
        "computerNoteSave",
        &[Value::str("n1")],
    );
    assert_eq!(
        koko.settings_page.note_edit, "n1",
        "an offline save keeps the editor and its draft"
    );
    assert_eq!(koko.settings_page.note_text, "draft");
    press(
        &mut koko,
        &mut store,
        "computerNoteDelete",
        &[Value::str("n1")],
    );
    assert!(
        koko.settings_page.deleted_note.is_none(),
        "an offline delete arms no undo"
    );
    assert!(
        koko.settings_page.toasts.is_empty(),
        "an offline delete claims no deletion"
    );
    koko.settings_page.deleted_note = Some(json!({"id": "n1", "app": "Mail", "text": "be brief"}));
    press(&mut koko, &mut store, "computerNoteUndo", &[]);
    assert!(
        koko.settings_page.deleted_note.is_some(),
        "an offline undo keeps the one undo"
    );
    assert!(store.staged_sockets().is_empty());

    // Live, all three go through as before.
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.computer_notes =
        vec![json!({"id": "n1", "app": "Mail", "text": "be brief"})];
    koko.settings_page.note_edit = "n1".to_string();
    koko.settings_page.note_text = "draft".to_string();
    press(
        &mut koko,
        &mut store,
        "computerNoteSave",
        &[Value::str("n1")],
    );
    assert_eq!(koko.settings_page.note_edit, "");
    press(
        &mut koko,
        &mut store,
        "computerNoteDelete",
        &[Value::str("n1")],
    );
    assert!(koko.settings_page.deleted_note.is_some());
    assert_eq!(koko.settings_page.toasts.len(), 1);
    press(&mut koko, &mut store, "computerNoteUndo", &[]);
    assert!(koko.settings_page.deleted_note.is_none());
    assert_eq!(staged_count(&store, "computer.notes.set"), 3);
}
