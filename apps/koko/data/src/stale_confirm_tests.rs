//! Stale/repeated-action tests for the settings account,
//! ACP, and machine arms: confirm dialogs kept their pending
//! target until the daemon's changed fold cleared it, so a
//! double click (or keyboard repeat) re-sent sign-out /
//! remove / install; the add-account login could be started
//! while closed or already in flight, finished twice, or
//! fed input / cancelled naming no session; an empty ACP
//! secret and a blank machine join rode to the daemon
//! naming nothing. Every stale arm must send nothing; the
//! real first action still sends exactly once.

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

fn settings(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    koko.settings_answer(store, source, args).unwrap();
}

#[test]
fn repeated_account_and_acp_confirms_settle_once() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.sign_out_account = "claude-code:default".to_string();
    koko.settings_page.remove_account = "codex:work".to_string();
    koko.settings_page.acp_install_confirm = "agent-1".to_string();
    koko.settings_page.acp_remove_confirm = "agent-2".to_string();
    for source in [
        "accountSignOutConfirm",
        "accountRemoveConfirm",
        "acpInstallConfirm",
        "acpRemove",
    ] {
        settings(&mut koko, &mut store, source, &[]);
        settings(&mut koko, &mut store, source, &[]);
    }
    assert_eq!(staged_texts(&store).len(), 4, "{:?}", staged_texts(&store));
    assert!(koko.settings_page.sign_out_account.is_empty());
    assert!(koko.settings_page.remove_account.is_empty());
    assert!(koko.settings_page.acp_install_confirm.is_empty());
    assert!(koko.settings_page.acp_remove_confirm.is_empty());
}

#[test]
fn account_start_closed_or_in_flight_sends_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.add_account.kind = "claude-code".to_string();
    koko.settings_page.add_account.mode = "paste".to_string();
    // Dialog closed: a stale start named a default login.
    settings(&mut koko, &mut store, "accountStart", &[]);
    assert!(staged_texts(&store).is_empty());
    assert_eq!(koko.settings_page.add_account.phase, "");
    // Open and idle: the real start sends once, and the
    // repeat while starting does not orphan it.
    koko.settings_page.add_account.open = true;
    settings(&mut koko, &mut store, "accountStart", &[]);
    settings(&mut koko, &mut store, "accountStart", &[]);
    assert_eq!(staged_texts(&store).len(), 1);
    // A failed login may be retried from the same dialog.
    koko.settings_page.add_account.phase = "failed".to_string();
    settings(&mut koko, &mut store, "accountStart", &[]);
    assert_eq!(staged_texts(&store).len(), 2);
}

#[test]
fn account_sign_in_repeat_while_in_flight_sends_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.add_account.open = true;
    koko.settings_page.add_account.phase = "starting".to_string();
    settings(
        &mut koko,
        &mut store,
        "accountSignIn",
        &[Value::str("codex")],
    );
    assert!(staged_texts(&store).is_empty());
    koko.settings_page.add_account.phase = "failed".to_string();
    settings(
        &mut koko,
        &mut store,
        "accountSignIn",
        &[Value::str("codex")],
    );
    assert_eq!(staged_texts(&store).len(), 1);
}

#[test]
fn login_input_cancel_finish_without_session_send_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.add_account.open = true;
    settings(
        &mut koko,
        &mut store,
        "accountLoginInput",
        &[Value::str("123456")],
    );
    // The draft records; no input names session "".
    assert_eq!(koko.settings_page.add_account.paste_code, "123456");
    settings(
        &mut koko,
        &mut store,
        "accountLoginFinish",
        &[Value::Bool(true)],
    );
    settings(&mut koko, &mut store, "accountLoginCancel", &[]);
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    assert!(!koko.settings_page.add_account.open);
}

#[test]
fn login_cancel_clears_session_and_finish_settles_once() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_page.add_account.open = true;
    koko.settings_page.add_account.login_id = "login-1".to_string();
    settings(&mut koko, &mut store, "accountLoginCancel", &[]);
    assert_eq!(staged_texts(&store).len(), 1);
    assert!(koko.settings_page.add_account.login_id.is_empty());
    // Stale finish/input after cancel name no session.
    settings(
        &mut koko,
        &mut store,
        "accountLoginFinish",
        &[Value::Bool(true)],
    );
    settings(
        &mut koko,
        &mut store,
        "accountLoginInput",
        &[Value::str("123456")],
    );
    assert_eq!(staged_texts(&store).len(), 1);

    koko.settings_page.add_account.open = true;
    koko.settings_page.add_account.login_id = "login-2".to_string();
    koko.settings_page.add_account.phase = "signed_in".to_string();
    settings(
        &mut koko,
        &mut store,
        "accountLoginFinish",
        &[Value::Bool(false)],
    );
    settings(
        &mut koko,
        &mut store,
        "accountLoginFinish",
        &[Value::Bool(false)],
    );
    assert_eq!(staged_texts(&store).len(), 2);
    // The failure fold resets phase, so a retry after a
    // real failure still sends.
    koko.settings_page.add_account.phase = "failed".to_string();
    settings(
        &mut koko,
        &mut store,
        "accountLoginFinish",
        &[Value::Bool(false)],
    );
    assert_eq!(staged_texts(&store).len(), 3);
}

#[test]
fn acp_set_secret_empty_or_repeated_sends_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    settings(
        &mut koko,
        &mut store,
        "acpSetSecret",
        &[Value::str("agent-1")],
    );
    assert!(staged_texts(&store).is_empty());
    koko.settings_page
        .acp_form
        .insert("key_value".to_string(), "sk-test".to_string());
    settings(
        &mut koko,
        &mut store,
        "acpSetSecret",
        &[Value::str("agent-1")],
    );
    // The draft is dropped after the first set; the repeat
    // must not send an empty secret over it.
    settings(
        &mut koko,
        &mut store,
        "acpSetSecret",
        &[Value::str("agent-1")],
    );
    assert_eq!(staged_texts(&store).len(), 1);
}

#[test]
fn machine_join_blank_code_or_address_sends_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    settings(&mut koko, &mut store, "machineJoin", &[]);
    koko.settings_page.join_code = "  ".to_string();
    koko.settings_page.join_address = "box.local".to_string();
    settings(&mut koko, &mut store, "machineJoin", &[]);
    koko.settings_page.join_code = "pair-123".to_string();
    koko.settings_page.join_address = " ".to_string();
    settings(&mut koko, &mut store, "machineJoin", &[]);
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    koko.settings_page.join_address = "box.local".to_string();
    settings(&mut koko, &mut store, "machineJoin", &[]);
    assert_eq!(staged_texts(&store).len(), 1);
}
